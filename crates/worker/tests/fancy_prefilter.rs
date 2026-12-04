use fancy_regex::{Expander, RegexBuilder};
use jadeslip_core::{Case, DEFAULT_LIMITS, FancyEngine, PatternEngine, Reader};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

const LIMIT: usize = 1_000_000;
const SAMPLED_CHAPTERS: usize = 4;

const OWNER: &str = r"\b(?:NSFW|breasts?|voluminous|huge\s+bust|erotic|moan|lewd|busty|her\s+chest|lecher|allur\w*|well-developed|lascivious|soft\s+body|well-endowed|seduc\w*|bosoms?|soft\s+peaks|perky|voluptuous|curvaceous|jade\s+rabbits?|twin\s+mountains?|butt(?:ocks)?|well-rounded|elastic|grop\w*|fondl\w*|knead\w*|squeez\w*|nipples?|plump|lust(?:ful|y|ed|fulness)?(?!\s*(points?|system))|rape|pleasurable|bulge|sexy|sex|ass|curves?|curvy|cleavage|buxom|twin\s+peaks?|vixen|ample\s+chest|full\s+chest|boobs?|tits?|seductress|provocative|temptress|sultry)\b";

const PATTERNS: &[&str] = &[
    OWNER,
    r"\b(?:allur\w|seduc\w|lust(?:ful|y)?(?!\s*(points?|system))|ass|sex)\b",
    r"\b(?:allur\w|seduc\w|ass|sex)\b|\blust(?:ful|y|ed)?(?!\s*(points?|system))\b",
    r"(?<=[a-z])the",
    r"the(?=[a-z])",
    r"(?<![a-z])she(?![a-z])",
    r"\w+(?=!)",
    r"\b\w+\b",
    r"(?<=\s)\w+",
    r"a(?!b)|ab",
    r"(?:ab|a)(?=b)",
    r"(?=a)",
    r"\b",
    r"x*(?!y)",
    r"(?>a+)b",
    r"\bass\b",
    r"(?m)^\w+",
    r"(\w+)(?=,)",
    r"(?<word>lust\w*)(?!\s*points)",
    r"(?<!\p{L})straße",
    r"\Bss\b",
    r"\b\w{3}\b(?!\s+points)",
    r"(?<=é)\w+",
    r"\bé\w*",
    r"(?<!\w)(\w)\w*(?=\W|$)",
    r"(\w+) \1",
];

const TEMPLATES: &[&str] = &["<$0>", "[${1}]"];

const WORDS: &str = "lust lusty Lusted points system ass bass Ass é café straße STRASSE the she \
    Shea hello world ! , — naïve ÉLAN x y xy ſex \u{212a}iss ﬀ aab ab a b alluring seduce sex sexy Σ 日本";

type Found = Vec<(usize, usize, Option<String>)>;

fn alone(regex: &fancy_regex::Regex, text: &str, template: Option<&str>) -> Option<Found> {
    let Some(template) = template else {
        return regex
            .find_iter(text)
            .map(|found| found.ok().map(|found| (found.start(), found.end(), None)))
            .collect();
    };
    regex
        .captures_iter(text)
        .map(|captures| {
            let captures = captures.ok()?;
            let whole = captures.get(0)?;
            let replaced = Expander::default().expansion(template, &captures);
            Some((whole.start(), whole.end(), Some(replaced)))
        })
        .collect()
}

fn engine(
    compiled: &<FancyEngine as PatternEngine>::Compiled,
    text: &str,
    template: Option<&str>,
) -> Option<Found> {
    let mut found = Vec::new();
    FancyEngine::matches(compiled, text, template, &mut |start, end, replaced| {
        found.push((start, end, replaced));
        true
    })
    .ok()?;
    Some(found)
}

fn compare(label: &str, texts: &[String]) -> usize {
    let mut compared = 0;
    for pattern in PATTERNS {
        for case in [Case::Sensitive, Case::Insensitive] {
            let regex = RegexBuilder::new(pattern)
                .case_insensitive(case == Case::Insensitive)
                .backtrack_limit(LIMIT)
                .build()
                .unwrap();
            let compiled = FancyEngine::compile(pattern, case, Some(LIMIT)).unwrap();
            for template in [None, Some(TEMPLATES[0]), Some(TEMPLATES[1])] {
                for (ix, text) in texts.iter().enumerate() {
                    let Some(expected) = alone(&regex, text, template) else {
                        continue;
                    };
                    let actual = engine(&compiled, text, template);
                    assert_eq!(
                        actual.as_ref(),
                        Some(&expected),
                        "{label} text {ix}: {pattern} {case:?} {template:?}"
                    );
                    compared += expected.len();
                }
            }
        }
    }
    compared
}

fn generated() -> Vec<String> {
    let words: Vec<&str> = WORDS.split(' ').collect();
    let gaps = [" ", " ", " ", "", "\n", "-", "é", "’", "  ", "\t"];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut roll = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    (0..60)
        .map(|_| {
            let length = roll(400);
            let mut text = String::new();
            for _ in 0..length {
                text.push_str(words[roll(words.len())]);
                text.push_str(gaps[roll(gaps.len())]);
            }
            text
        })
        .collect()
}

fn book_texts(path: &Path) -> Vec<String> {
    let reader = Reader::open(File::open(path).unwrap(), DEFAULT_LIMITS).unwrap();
    let rows: Vec<_> = reader.rows().iter().filter(|row| !row.is_nav).collect();
    let every = if std::env::var_os("JADESLIP_DIFF_FULL").is_some() {
        1
    } else {
        rows.len().div_ceil(SAMPLED_CHAPTERS).max(1)
    };
    rows.into_iter()
        .step_by(every)
        .filter_map(|row| reader.visible_text(row.ix).ok())
        .map(|visible| visible.as_str().to_owned())
        .collect()
}

fn books() -> Vec<PathBuf> {
    let dir = std::env::var_os("JADESLIP_DIFF_BOOKS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/real"),
        PathBuf::from,
    );
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "epub"))
        .collect();
    paths.sort();
    paths
}

#[test]
fn the_engine_finds_what_fancy_regex_alone_finds_on_generated_text() {
    assert!(compare("generated", &generated()) > 0);
}

#[test]
fn the_engine_finds_what_fancy_regex_alone_finds_on_real_books() {
    for path in books() {
        compare(&path.display().to_string(), &book_texts(&path));
    }
}
