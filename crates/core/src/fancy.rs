use crate::{Case, PatternEngine};
use fancy_regex::{Assertion, Expander, Expr, Regex, RegexBuilder, RegexInput};

const MISSES_ALLOWED: usize = 16;
const BYTES_PER_MISS: usize = 256;

pub struct FancyEngine;

pub struct Compiled {
    exact: Regex,
    candidates: Option<regex::Regex>,
}

fn relaxed(expr: &Expr, out: &mut String) -> Option<bool> {
    let mut dropped = false;
    match expr {
        Expr::Empty | Expr::Any { .. } | Expr::Literal { .. } | Expr::Delegate { .. } => {
            expr.to_str(out, 3);
        }
        Expr::Assertion(
            Assertion::StartText
            | Assertion::EndText
            | Assertion::StartLine { .. }
            | Assertion::StartLineOniguruma { .. }
            | Assertion::EndLine { .. },
        ) => expr.to_str(out, 3),
        Expr::Assertion(_) | Expr::LookAround(..) => dropped = true,
        Expr::Concat(children) | Expr::Alt(children) => {
            out.push_str("(?:");
            for (ix, child) in children.iter().enumerate() {
                if ix > 0 && matches!(expr, Expr::Alt(_)) {
                    out.push('|');
                }
                dropped |= relaxed(child, out)?;
            }
            out.push(')');
        }
        Expr::Group(child) => {
            out.push_str("(?:");
            dropped |= relaxed(child, out)?;
            out.push(')');
        }
        Expr::AtomicGroup(child) => {
            out.push_str("(?:");
            relaxed(child, out)?;
            out.push(')');
            dropped = true;
        }
        Expr::Repeat { child, lo, hi, .. } => {
            out.push_str("(?:");
            dropped |= relaxed(child, out)?;
            out.push(')');
            if *hi == usize::MAX {
                out.push_str(&format!("{{{lo},}}"));
            } else {
                out.push_str(&format!("{{{lo},{hi}}}"));
            }
        }
        _ => return None,
    }
    Some(dropped)
}

fn candidates(pattern: &str, case: Case) -> Option<regex::Regex> {
    let flagged = match case {
        Case::Insensitive => format!("(?i){pattern}"),
        Case::Sensitive => pattern.to_owned(),
    };
    let tree = Expr::parse_tree(&flagged).ok()?;
    let mut out = String::new();
    relaxed(&tree.expr, &mut out)?
        .then(|| regex::Regex::new(&out).ok())
        .flatten()
}

fn next<'t, T>(
    compiled: &Compiled,
    text: &'t str,
    from: usize,
    misses: &mut usize,
    run: impl Fn(RegexInput<'t, str>) -> fancy_regex::Result<Option<T>>,
) -> Result<Option<T>, String> {
    let allowed = MISSES_ALLOWED + text.len() / BYTES_PER_MISS;
    let mut at = from;
    while let Some(candidates) = compiled.candidates.as_ref().filter(|_| *misses <= allowed) {
        let Some(candidate) = candidates.find_at(text, at) else {
            return Ok(None);
        };
        let start = candidate.start();
        let input = RegexInput::new(text).from_pos(start).anchored(true);
        if let Some(found) = run(input).map_err(|error| error.to_string())? {
            return Ok(Some(found));
        }
        *misses += 1;
        at = start + text[start..].chars().next().map_or(1, char::len_utf8);
        if at > text.len() {
            return Ok(None);
        }
    }
    run(RegexInput::new(text).from_pos(at)).map_err(|error| error.to_string())
}

fn each<'t, T>(
    compiled: &Compiled,
    text: &'t str,
    run: impl Fn(RegexInput<'t, str>) -> fancy_regex::Result<Option<T>>,
    span: impl Fn(&T) -> (usize, usize),
    emit: &mut dyn FnMut(usize, usize, T) -> bool,
) -> Result<(), String> {
    let mut from = 0;
    let mut last_end = None;
    let mut misses = 0;
    while from <= text.len() {
        let Some(found) = next(compiled, text, from, &mut misses, &run)? else {
            break;
        };
        let (start, end) = span(&found);
        if start == end {
            from = end + text[end..].chars().next().map_or(1, char::len_utf8);
            if last_end == Some(end) {
                continue;
            }
        } else {
            from = end;
        }
        last_end = Some(end);
        if !emit(start, end, found) {
            break;
        }
    }
    Ok(())
}

impl PatternEngine for FancyEngine {
    type Compiled = Compiled;

    fn compile(
        pattern: &str,
        case: Case,
        backtrack_limit: Option<usize>,
    ) -> Result<Compiled, String> {
        let exact = RegexBuilder::new(pattern)
            .case_insensitive(case == Case::Insensitive)
            .backtrack_limit(backtrack_limit.unwrap_or(usize::MAX))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Compiled {
            exact,
            candidates: candidates(pattern, case),
        })
    }

    fn check_template(compiled: &Compiled, template: &str) -> Result<(), String> {
        Expander::default()
            .check(template, &compiled.exact)
            .map_err(|_| {
                "The replacement names a group this pattern does not have. Write ${1} to join a group to a letter."
                    .to_owned()
            })
    }

    fn matches(
        compiled: &Compiled,
        text: &str,
        template: Option<&str>,
        emit: &mut dyn FnMut(usize, usize, Option<String>) -> bool,
    ) -> Result<(), String> {
        let exact = &compiled.exact;
        if compiled.candidates.is_none() {
            return exact_matches(exact, text, template, emit);
        }
        let Some(template) = template else {
            return each(
                compiled,
                text,
                |input| exact.find_input(input),
                |found| (found.start(), found.end()),
                &mut |start, end, _| emit(start, end, None),
            );
        };
        let expander = Expander::default();
        each(
            compiled,
            text,
            |input| exact.captures_input(input),
            |captures| {
                captures
                    .get(0)
                    .map_or((0, 0), |whole| (whole.start(), whole.end()))
            },
            &mut |start, end, captures| {
                emit(start, end, Some(expander.expansion(template, &captures)))
            },
        )
    }
}

fn exact_matches(
    exact: &Regex,
    text: &str,
    template: Option<&str>,
    emit: &mut dyn FnMut(usize, usize, Option<String>) -> bool,
) -> Result<(), String> {
    let Some(template) = template else {
        for found in exact.find_iter(text) {
            let found = found.map_err(|error| error.to_string())?;
            if !emit(found.start(), found.end(), None) {
                break;
            }
        }
        return Ok(());
    };
    let expander = Expander::default();
    for captures in exact.captures_iter(text) {
        let captures = captures.map_err(|error| error.to_string())?;
        let whole = captures.get(0).ok_or("a match has no whole group")?;
        let replaced = expander.expansion(template, &captures);
        if !emit(whole.start(), whole.end(), Some(replaced)) {
            break;
        }
    }
    Ok(())
}
