use super::fold_char;
use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::OnceLock;

const LEADS: &[&str] = &[
    "please visit",
    "visit",
    "follow current novels on",
    "follow current novels at",
    "new novel chapters are published on",
    "new novel chapters are published at",
    "the most uptodate novels are published on",
    "this chapter is updated by",
    "this chapter upload daily at",
    "this chapter upload first at",
    "updated from",
    "updated by",
    "update by",
    "read latest chapters at",
    "read new chapters at",
    "read more at",
    "read the latest stories on",
    "your favorite stories at",
    "new chapters will be fully updated at",
    "find new updates at",
    "explore uptodate stories at",
    "top novel updates on",
    "new stories at",
    "check for new stories on",
    "this novel is available on",
    "the novel will be updated first on",
    "the source of this content is",
    "you can also listen on",
    "only allowed on",
    "your next read awaits at",
];

const TRAILS: &[&str] = &[
    "for the best novel reading experience",
    "website to read fastest update",
    "for extra chapters",
    "only",
];

const SENTENCE_ENDS: &[char] = &['.', '!', '?', '…', '”', '"', '’', '☜', '」', '』', ':', '*'];

const CLOSERS: &[char] = &[')', ']', '\'', '’', '"', '”', '」', '』', '*'];

const GREEK: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";

const MAX_NAME_WORDS: usize = 4;
const MAX_NAME_LETTERS: usize = 24;
const SHORT_WORD: usize = 4;
const MAX_RUN: usize = 160;

#[derive(Clone, Copy)]
enum Fold {
    Letter(char),
    Dot,
    Space,
    Drop,
    Keep(char),
}

fn math_letter(code: u32) -> Option<char> {
    let letter = |at: u32| char::from_u32(u32::from(b'a') + at % 26);
    match code {
        0x1D400..=0x1D6A3 => letter((code - 0x1D400) % 52),
        0x1D6A4 => Some('i'),
        0x1D6A5 => Some('j'),
        0x1D6A8..=0x1D7C9 => GREEK
            .chars()
            .nth(((code - 0x1D6A8) % 58) as usize)
            .and_then(look_alike),
        0x1D7CE..=0x1D7FF => char::from_digit((code - 0x1D7CE) % 10, 10),
        _ => None,
    }
}

fn look_alike(ch: char) -> Option<char> {
    Some(match ch {
        'Α' | 'α' | 'А' | 'а' | 'ɐ' | 'ɑ' => 'a',
        'Β' | 'β' | 'В' | 'ь' | 'ℬ' => 'b',
        'С' | 'с' | 'ℂ' | 'ℭ' => 'c',
        'ԁ' => 'd',
        'Ε' | 'ε' | 'ϵ' | 'Е' | 'е' | 'ℯ' | 'ℰ' | '℮' => 'e',
        'ℱ' => 'f',
        'ɡ' | 'ℊ' => 'g',
        'Η' | 'Н' | 'ℋ' | 'ℌ' | 'ℍ' | 'ℎ' => 'h',
        'Ι' | 'ι' | 'І' | 'і' | 'ı' | 'ɩ' | 'ℐ' | 'ℑ' => 'i',
        'Ј' | 'ј' | 'ȷ' => 'j',
        'Κ' | 'κ' | 'ϰ' | 'К' | 'к' => 'k',
        'Ɩ' | 'ӏ' | 'ℒ' | 'ℓ' => 'l',
        'Μ' | 'М' | 'м' | 'ℳ' => 'm',
        'Ν' | 'η' | 'ℕ' => 'n',
        'Ο' | 'ο' | 'О' | 'о' | 'ℴ' | '૦' | '०' => 'o',
        'Ρ' | 'ρ' | 'ϱ' | 'Р' | 'р' | 'ℙ' => 'p',
        'Ԛ' | 'ԛ' | 'ℚ' => 'q',
        'ℛ' | 'ℜ' | 'ℝ' => 'r',
        'Ѕ' | 'ѕ' => 's',
        'Τ' | 'τ' | 'Т' | 'т' => 't',
        'υ' => 'u',
        'ν' | 'Ѵ' | 'ѵ' | 'ʋ' => 'v',
        'Χ' | 'χ' | 'Х' | 'х' => 'x',
        'Υ' | 'У' | 'у' => 'y',
        'Ζ' | 'ℤ' | 'ℨ' => 'z',
        'à'..='å' | 'À'..='Å' | 'ā' | 'ă' | 'ą' | '\u{1EA0}'..='\u{1EB7}' => 'a',
        'ç' | 'Ç' => 'c',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'ė' | 'ę' | 'ě' | '\u{1EB8}'..='\u{1EC7}' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'į' | '\u{1EC8}'..='\u{1ECB}' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'ő' | '\u{1ECC}'..='\u{1EE3}' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'ů' | 'ű' | '\u{1EE4}'..='\u{1EF1}' => 'u',
        'ý' | 'ÿ' | 'Ý' | '\u{1EF2}'..='\u{1EF9}' => 'y',
        _ => return None,
    })
}

fn fold(ch: char) -> Fold {
    let ch = fold_char(ch);
    match ch {
        '0' => Fold::Letter('o'),
        '1' => Fold::Letter('l'),
        '3' => Fold::Letter('e'),
        'a'..='z' | '2' | '4'..='9' => Fold::Letter(ch),
        'A'..='Z' => Fold::Letter(ch.to_ascii_lowercase()),
        '.' | ',' | '、' | '·' | '*' | '`' => Fold::Dot,
        '/' | '(' | ')' | '[' | ']' | '_' | '|' | '\'' | '-' | '\u{300}'..='\u{36F}' => Fold::Drop,
        _ if ch.is_whitespace() => Fold::Space,
        _ => match math_letter(ch as u32).or_else(|| look_alike(ch)) {
            Some(letter) => fold(letter),
            None => Fold::Keep(ch),
        },
    }
}

fn disguised(ch: char) -> bool {
    !ch.is_whitespace() && !ch.is_ascii_alphabetic() && ch != '.'
}

fn looks_alike(ch: char) -> bool {
    !ch.is_ascii() && matches!(fold(ch), Fold::Letter(_))
}

fn literal_tag(rest: &str) -> usize {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r"^</?[A-Za-z]{1,12}>").expect("the literal tag pattern compiles")
        })
        .find(rest)
        .map_or(0, |found| found.end())
}

struct Folded {
    text: String,
    at: Vec<usize>,
    starts: Vec<(usize, usize)>,
    raw_len: usize,
}

impl Folded {
    fn of(raw: &str) -> Folded {
        let mut text = String::with_capacity(raw.len());
        let mut at = Vec::with_capacity(raw.len());
        let mut starts = vec![(0, 0)];
        let mut after_end = false;
        let mut spaces = 0;
        let mut previous = ' ';
        let mut tag_end = 0;
        for (offset, ch) in raw.char_indices() {
            if ch == '<' && offset >= tag_end {
                tag_end = offset + literal_tag(&raw[offset..]);
            }
            let folded = if offset < tag_end {
                Fold::Drop
            } else {
                fold(ch)
            };
            if ch.is_whitespace() {
                spaces += 1;
            } else {
                let glued = previous.is_lowercase() && ch.is_uppercase();
                let disguise_starts = spaces > 0 && looks_alike(ch);
                if after_end || glued || disguise_starts || spaces > 1 || ch == '<' {
                    starts.push((text.len(), offset));
                }
                after_end = SENTENCE_ENDS.contains(&ch);
                spaces = 0;
            }
            previous = ch;
            let emitted = match folded {
                Fold::Letter(letter) if text.ends_with(letter) => None,
                Fold::Letter(letter) => Some(letter),
                Fold::Dot => Some('.'),
                Fold::Space if text.is_empty() || text.ends_with(' ') => None,
                Fold::Space => Some(' '),
                Fold::Drop => None,
                Fold::Keep(kept) => Some(kept),
            };
            if let Some(out) = emitted {
                text.push(out);
                at.extend(std::iter::repeat_n(offset, out.len_utf8()));
            }
        }
        starts.dedup_by_key(|(at, _)| *at);
        Folded {
            text,
            at,
            starts,
            raw_len: raw.len(),
        }
    }

    fn raw(&self, folded: usize) -> usize {
        self.at.get(folded).copied().unwrap_or(self.raw_len)
    }
}

fn squeezed(phrase: &str) -> String {
    let mut out = String::with_capacity(phrase.len());
    for ch in phrase.chars() {
        if !(ch.is_ascii_alphabetic() && out.ends_with(ch)) {
            out.push(ch);
        }
    }
    regex::escape(&out)
}

fn alternation(phrases: &[&str]) -> String {
    let mut squeezed: Vec<String> = phrases.iter().map(|phrase| squeezed(phrase)).collect();
    squeezed.sort_by_key(|phrase| std::cmp::Reverse(phrase.len()));
    squeezed.join("|")
}

const NAME: &str = r"(?P<name>[a-z0-9][a-z0-9 ]*?)";
const TLD_FULL: &str = r"c\.?o\.?m|n\.?e\.?t|o\.?r\.?g";
const TLD_PART: &str = "co|cm|om|nt|et|ne|c|m|o|n|t|e";

fn tail_patterns() -> &'static [Regex; 2] {
    static PATTERNS: OnceLock<[Regex; 2]> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [TLD_FULL, TLD_PART].map(|tld| {
            Regex::new(&format!(
                r"^(?P<dots>[ .]*)(?:(?P<lead>{}) ?)?{NAME}? ?(?:\.|dot) ?(?P<tld>{tld})(?: (?:{}))?[ .!]*$",
                alternation(LEADS),
                alternation(TRAILS)
            ))
            .expect("the glued tail pattern compiles")
        })
    })
}

fn head_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(&format!(r"^{NAME} ?(?:\.|dot) ?(?P<tld>{TLD_FULL}) "))
            .expect("the glued head pattern compiles")
    })
}

struct Domain<'a> {
    lead: bool,
    name: &'a str,
    tld: String,
    name_raw: &'a str,
    tld_raw: &'a str,
}

impl Domain<'_> {
    fn of<'a>(found: &Captures<'a>, folded: &Folded, base: usize, raw: &'a str) -> Domain<'a> {
        let tld = found.name("tld").expect("every pattern names a tld");
        let name = found.name("name");
        let name_start = name.map_or(tld.start(), |name| name.start());
        let tld_start = folded.raw(base + tld.start());
        Domain {
            lead: found.name("lead").is_some(),
            name: name.map_or("", |name| name.as_str()),
            tld: tld.as_str().replace('.', ""),
            name_raw: &raw[folded.raw(base + name_start)..tld_start],
            tld_raw: &raw[tld_start..folded.raw(base + tld.end())],
        }
    }

    fn watermark(&self) -> bool {
        let full = matches!(self.tld.as_str(), "com" | "net" | "org");
        let tld_alike = self.tld_raw.chars().any(looks_alike);
        if !full && !tld_alike {
            return false;
        }
        let letters: String = self.name.chars().filter(|ch| *ch != ' ').collect();
        if letters.is_empty() {
            return full || self.lead || self.tld == "m";
        }
        let words: Vec<&str> = self
            .name
            .split(' ')
            .filter(|word| !word.is_empty())
            .collect();
        let long = words.iter().filter(|word| word.len() > SHORT_WORD).count();
        if words.len() > MAX_NAME_WORDS || long > 1 || letters.len() > MAX_NAME_LETTERS {
            return false;
        }
        let number = |word: &str| {
            word.chars().any(|ch| ch.is_ascii_digit())
                && word
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || matches!(fold(ch), Fold::Drop))
        };
        if self.name_raw.split_whitespace().any(number) {
            return false;
        }
        if !full && (letters.len() < 2 || self.tld.len() < 2) {
            return false;
        }
        let novel = letters.contains("nov");
        let disguise = self
            .name_raw
            .chars()
            .chain(self.tld_raw.chars())
            .any(disguised);
        if self.lead {
            return novel || disguise;
        }
        let alike = words.len() == 1 && self.name_raw.chars().any(looks_alike);
        disguise && (novel || alike)
    }
}

fn inside_quote(before: &str) -> bool {
    let opened = before.matches('“').count();
    let closed = before.matches('”').count();
    opened > closed || before.matches('"').count() % 2 == 1
}

fn glued_tail(raw: &str, folded: &Folded) -> Option<Range<usize>> {
    let floor = folded.text.len().saturating_sub(MAX_RUN);
    folded
        .starts
        .iter()
        .filter(|&&(start, _)| start >= floor)
        .find_map(|&(start, raw_start)| {
            let before = &raw[..raw_start];
            let watermark = tail_patterns().iter().any(|pattern| {
                pattern
                    .captures(&folded.text[start..])
                    .is_some_and(|found| {
                        let dotted = found
                            .name("dots")
                            .is_some_and(|dots| dots.as_str().contains('.'));
                        !(start > 0 && dotted) && Domain::of(&found, folded, start, raw).watermark()
                    })
            });
            if !watermark || inside_quote(before) {
                return None;
            }
            let kept = raw[raw_start..].trim_start_matches(CLOSERS);
            let start = if raw_start > 0 && kept.len() < raw.len() - raw_start {
                raw.len() - kept.len()
            } else {
                before.trim_end().len()
            };
            Some(start..raw.len())
        })
}

fn glued_head(raw: &str, folded: &Folded) -> Option<Range<usize>> {
    let found = head_pattern().captures(&folded.text)?;
    let domain = Domain::of(&found, folded, 0, raw);
    if domain.lead || !domain.watermark() {
        return None;
    }
    let tld_end = folded.raw(found.name("tld")?.end());
    let rest = &raw[tld_end..];
    let end = raw.len() - rest.trim_start().len();
    (end < raw.len()).then_some(0..end)
}

pub(crate) fn watermark_run(raw: &str) -> Option<Range<usize>> {
    let folded = Folded::of(raw);
    if !folded.text.contains('.') && !folded.text.contains(" dot ") {
        return None;
    }
    glued_tail(raw, &folded).or_else(|| glued_head(raw, &folded))
}
