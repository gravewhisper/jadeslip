use super::FirstUse;
use crate::pinyin;
use crate::{ChapterIx, search};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

const LONGEST_RUN: usize = 5;
const LONGEST_WORD: usize = 24;
const NEAR: u32 = 10;
const NEVER_FIRST: [&str; 14] = [
    "A", "Can", "Die", "Ha", "He", "Hen", "Lie", "Man", "Me", "Men", "Pen", "Run", "She", "You",
];
const ARTICLES: [&str; 2] = ["The", "the"];
const CLANS: [&str; 4] = ["Clan", "Family", "clan", "family"];
const BRANCHES: [&str; 4] = ["Branch", "Faction", "branch", "faction"];
const PEOPLE: [&str; 10] = [
    "Elder",
    "Granny",
    "Madam",
    "Madame",
    "Master",
    "Matriarch",
    "Miss",
    "Mister",
    "Mistress",
    "Patriarch",
];
const RANKS: [&str; 14] = [
    "Abbot",
    "Daoist",
    "Emperor",
    "Empress",
    "Immortal",
    "King",
    "Monk",
    "Nun",
    "Queen",
    "Reverend",
    "Saint",
    "Sovereign",
    "Taoist",
    "Venerable",
];
const KIN: &[&str] = &[
    "Ancestor",
    "Aunt",
    "Auntie",
    "Big",
    "Boss",
    "Bro",
    "Brother",
    "Cousin",
    "Disciple",
    "Fairy",
    "Father",
    "General",
    "God",
    "Grandfather",
    "Grandma",
    "Grandmother",
    "Grandpa",
    "Junior",
    "Lady",
    "Leader",
    "Little",
    "Lord",
    "Mother",
    "Mr",
    "Mrs",
    "Ms",
    "Old",
    "Prince",
    "Princess",
    "Protector",
    "Senior",
    "Sir",
    "Sis",
    "Sister",
    "Teacher",
    "Uncle",
    "Young",
];
const THINGS: &[&str] = &[
    "Academy",
    "Alley",
    "Alliance",
    "Art",
    "Arts",
    "Association",
    "Avenue",
    "Axe",
    "Blade",
    "Bow",
    "Bridge",
    "Building",
    "Canon",
    "Canyon",
    "Cave",
    "Cavern",
    "Church",
    "City",
    "Classic",
    "Company",
    "Continent",
    "Corporation",
    "Country",
    "County",
    "Court",
    "Desert",
    "District",
    "Domain",
    "Dynasty",
    "Empire",
    "Enterprise",
    "Finger",
    "Fist",
    "Flower",
    "Forest",
    "Formation",
    "Fruit",
    "Furnace",
    "Garden",
    "Gate",
    "Gorge",
    "Grass",
    "Group",
    "Guild",
    "Hall",
    "Hospital",
    "Hotel",
    "Inn",
    "Institute",
    "Island",
    "Islands",
    "Kingdom",
    "Lake",
    "Lane",
    "Manor",
    "Manual",
    "Market",
    "Monastery",
    "Mountain",
    "Mountains",
    "Nation",
    "Ocean",
    "Pagoda",
    "Palace",
    "Palm",
    "Park",
    "Pass",
    "Pavilion",
    "Peak",
    "Pill",
    "Pills",
    "Plains",
    "Plaza",
    "Powder",
    "Prefecture",
    "Province",
    "Range",
    "Realm",
    "Region",
    "Restaurant",
    "Ridge",
    "River",
    "Road",
    "Ruins",
    "Saber",
    "School",
    "Scripture",
    "Sea",
    "Sect",
    "Spear",
    "Square",
    "Station",
    "Street",
    "Sutra",
    "Sword",
    "Technique",
    "Temple",
    "Tower",
    "Town",
    "Tree",
    "Tribe",
    "University",
    "Valley",
    "Village",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Syllable,
    Joined,
    Capital,
    Plain,
}

struct Word<'a> {
    at: Range<usize>,
    text: &'a str,
    kind: Kind,
    follows: bool,
    owns: bool,
}

#[derive(Debug)]
pub(crate) struct NameRun {
    pub(crate) at: Range<usize>,
    pub(crate) name: String,
}

#[derive(Default)]
pub(super) struct Uses {
    pub(super) count: u32,
    pub(super) in_titles: u32,
    chapters: BTreeMap<u32, u32>,
}

pub(super) struct Run {
    pub(super) seen: u32,
    pub(super) chapters: BTreeSet<u32>,
    pub(super) articled: u32,
    pub(super) ranked: HashMap<&'static str, u32>,
    pub(super) things: HashMap<&'static str, u32>,
    pub(super) first: FirstUse,
}

#[derive(Default)]
pub(super) struct Counts {
    pub(super) runs: HashMap<String, Run>,
    pairs: HashMap<String, Uses>,
    clans: HashMap<String, u32>,
    branches: HashMap<String, u32>,
    titled: HashMap<String, u32>,
    joined: HashMap<String, Uses>,
    curly: u64,
    straight: u64,
    pub(super) words: u64,
}

fn is_apostrophe(ch: char) -> bool {
    matches!(ch, '\'' | '\u{2019}')
}

fn kind_of(text: &str, seen: &mut HashMap<String, Kind>) -> Kind {
    if !text.starts_with(char::is_uppercase) {
        return Kind::Plain;
    }
    if text.len() > LONGEST_WORD {
        return Kind::Capital;
    }
    if let Some(kind) = seen.get(text) {
        return *kind;
    }
    let lower = text.to_ascii_lowercase();
    let kind = if text.chars().skip(1).any(char::is_uppercase) {
        Kind::Capital
    } else if pinyin::is_syllable(&lower) {
        Kind::Syllable
    } else if lower
        .split(is_apostrophe)
        .all(pinyin::is_spelled_in_syllables)
    {
        Kind::Joined
    } else {
        Kind::Capital
    };
    seen.insert(text.to_owned(), kind);
    kind
}

fn words_in(text: &str) -> Vec<Word<'_>> {
    let mut kinds = HashMap::new();
    let mut words: Vec<Word> = Vec::with_capacity(text.len() / 6);
    let mut chars = text.char_indices().peekable();
    let mut end = 0;
    while let Some((start, ch)) = chars.next() {
        if !ch.is_alphanumeric() {
            continue;
        }
        let mut stop = start + ch.len_utf8();
        while let Some(&(at, ch)) = chars.peek() {
            let inside = ch.is_alphanumeric()
                || (is_apostrophe(ch) || ch == '-')
                    && text[at + ch.len_utf8()..].starts_with(char::is_alphanumeric);
            if !inside {
                break;
            }
            stop = at + ch.len_utf8();
            chars.next();
        }
        let whole = &text[start..stop];
        let owned = whole
            .strip_suffix("'s")
            .or_else(|| whole.strip_suffix("\u{2019}s"));
        let word = owned.unwrap_or(whole);
        words.push(Word {
            at: start..start + word.len(),
            text: word,
            kind: kind_of(word, &mut kinds),
            follows: end > 0 && matches!(&text[end..start], " " | "\u{a0}"),
            owns: owned.is_some(),
        });
        end = stop;
    }
    words
}

fn groups<'w, 'a>(words: &'w [Word<'a>]) -> impl Iterator<Item = Range<usize>> + use<'w, 'a> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from
            + words[from..]
                .iter()
                .position(|word| word.kind == Kind::Syllable)?;
        let more = words[start..]
            .windows(2)
            .take_while(|pair| pair[1].kind == Kind::Syllable && pair[1].follows && !pair[0].owns)
            .count();
        from = start + more + 1;
        Some(start..from)
    })
}

fn before<'w, 'a>(words: &'w [Word<'a>], at: usize) -> Option<&'w Word<'a>> {
    (at > 0 && words[at].follows && !words[at - 1].owns).then(|| &words[at - 1])
}

fn after<'w, 'a>(words: &'w [Word<'a>], end: usize) -> Option<&'w Word<'a>> {
    words
        .get(end)
        .filter(|word| word.follows && !words[end - 1].owns)
}

fn touches_a_name(words: &[Word], group: &Range<usize>) -> bool {
    [before(words, group.start), after(words, group.end)]
        .into_iter()
        .flatten()
        .any(|word| {
            word.kind == Kind::Joined || word.kind == Kind::Capital && word.text.contains('-')
        })
}

fn among(list: &'static [&'static str], word: Option<&Word>) -> Option<&'static str> {
    let word = word?;
    list.iter().find(|entry| **entry == word.text).copied()
}

fn name_of(words: &[Word]) -> String {
    let parts: Vec<&str> = words.iter().map(|word| word.text).collect();
    parts.join(" ")
}

fn name_at<'w, 'a>(
    words: &'w [Word<'a>],
    group: &Range<usize>,
) -> Option<(Range<usize>, &'w [Word<'a>])> {
    let blocked = group.len() > 2 && NEVER_FIRST.contains(&words[group.start].text);
    let name = group.start + usize::from(blocked)..group.end;
    let long_enough = name.len() > 2 || !blocked && name.len() == 2;
    (long_enough && name.len() <= LONGEST_RUN && !touches_a_name(words, group))
        .then(|| (name.clone(), &words[name]))
}

fn stands_alone(words: &[Word], at: usize, end: usize) -> bool {
    let capital = |word: &&Word| word.kind == Kind::Capital;
    let titled = |word: &Word| {
        [&PEOPLE[..], &RANKS, KIN]
            .iter()
            .any(|list| list.contains(&word.text))
    };
    let led = before(words, at).filter(capital);
    let starts = |word: &Word| !word.follows || titled(word);
    led.is_none_or(starts) && after(words, end).filter(capital).is_none()
}

pub(crate) fn runs(text: &str) -> Vec<NameRun> {
    let words = words_in(text);
    groups(&words)
        .filter_map(|group| {
            let (at, name) = name_at(&words, &group)?;
            let clan = among(&CLANS, after(&words, at.end));
            let alone = || clan.is_none() && stands_alone(&words, at.start, at.end);
            (name.len() > 2 || alone()).then(|| NameRun {
                at: name[0].at.start..name[name.len() - 1].at.end,
                name: name_of(name),
            })
        })
        .collect()
}

fn plain(name: &str) -> String {
    name.chars().filter(|ch| !is_apostrophe(*ch)).collect()
}

fn bump(counts: &mut HashMap<String, u32>, name: String) {
    *counts.entry(name).or_default() += 1;
}

fn merge<K: Eq + std::hash::Hash>(into: &mut HashMap<K, u32>, from: HashMap<K, u32>) {
    for (key, count) in from {
        *into.entry(key).or_default() += count;
    }
}

impl Uses {
    fn add(&mut self, chapter: ChapterIx) {
        self.count += 1;
        *self.chapters.entry(chapter.0).or_default() += 1;
    }

    fn merge(&mut self, other: Uses) {
        self.count += other.count;
        self.in_titles += other.in_titles;
        for (chapter, count) in other.chapters {
            *self.chapters.entry(chapter).or_default() += count;
        }
    }

    pub(super) fn chapters(&self) -> impl Iterator<Item = u32> {
        self.chapters.keys().copied()
    }

    pub(super) fn mostly_near(&self, chapters: &BTreeSet<u32>) -> bool {
        let near: u32 = self
            .chapters
            .iter()
            .filter(|(chapter, _)| {
                let around = chapter.saturating_sub(NEAR)..=chapter.saturating_add(NEAR);
                chapters.range(around).next().is_some()
            })
            .map(|(_, count)| count)
            .sum();
        near * 3 >= self.count * 2
    }
}

impl Counts {
    pub(super) fn add(&mut self, chapter: ChapterIx, text: &str) {
        let words = words_in(text);
        self.words += words.len() as u64;
        for word in &words {
            let curly = word.text.contains('\u{2019}')
                || word.owns && text[word.at.end..].starts_with('\u{2019}');
            let straight =
                word.text.contains('\'') || word.owns && text[word.at.end..].starts_with('\'');
            self.curly += u64::from(curly);
            self.straight += u64::from(straight);
        }
        for group in groups(&words) {
            self.add_group(chapter, text, &words, group);
        }
        self.add_joined(chapter, &words);
    }

    fn add_group(&mut self, chapter: ChapterIx, text: &str, words: &[Word], group: Range<usize>) {
        let (led, next) = (before(words, group.start), after(words, group.end));
        let name = name_of(&words[group.clone()]);
        let clan = among(&CLANS, next);
        if group.len() <= 2 {
            let branch = among(&BRANCHES, next).or_else(|| {
                let branch = after(words, group.end + 1);
                clan.and_then(|_| among(&BRANCHES, branch))
            });
            if branch.is_some() {
                bump(&mut self.branches, name.clone());
            } else if clan.is_some() {
                bump(&mut self.clans, name.clone());
            }
        }
        if group.len() == 1 {
            if clan.is_none() && among(&PEOPLE, led).is_some() {
                bump(&mut self.titled, name);
            }
            return;
        }
        let Some((at, name)) = name_at(words, &group) else {
            return;
        };
        if name.len() == 2 {
            if clan.is_some() {
                return;
            }
            let uses = self.pairs.entry(name_of(name)).or_default();
            if stands_alone(words, at.start, at.end) {
                uses.add(chapter);
            } else {
                uses.in_titles += 1;
            }
            return;
        }
        if at != group {
            return;
        }
        let run = match self.runs.entry(name_of(name)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let (start, end) = (words[at.start].at.start, words[at.end - 1].at.end);
                entry.insert(Run {
                    seen: 0,
                    chapters: BTreeSet::new(),
                    articled: 0,
                    ranked: HashMap::new(),
                    things: HashMap::new(),
                    first: FirstUse {
                        chapter,
                        before: search::snippet_before(text, start).to_owned(),
                        matched: text[start..end].to_owned(),
                        after: search::snippet_after(text, end).to_owned(),
                    },
                })
            }
        };
        run.seen += 1;
        run.chapters.insert(chapter.0);
        run.articled += u32::from(among(&ARTICLES, led).is_some());
        if let Some(rank) = among(&RANKS, led) {
            *run.ranked.entry(rank).or_default() += 1;
        }
        if let Some(thing) = among(THINGS, next).or(clan) {
            *run.things.entry(thing).or_default() += 1;
        }
    }

    fn add_joined(&mut self, chapter: ChapterIx, words: &[Word]) {
        for (at, word) in words.iter().enumerate() {
            if word.kind != Kind::Joined {
                continue;
            }
            let next = after(words, at + 1);
            if among(&CLANS, next).is_some() {
                bump(&mut self.clans, plain(word.text));
            } else if among(&PEOPLE, before(words, at)).is_some() {
                bump(&mut self.titled, plain(word.text));
            }
            let mut write = |name: String| self.joined.entry(name).or_default().add(chapter);
            write(plain(word.text));
            let mut full = plain(word.text);
            let mut from = at;
            while let Some(before) = before(words, from)
                && matches!(before.kind, Kind::Syllable | Kind::Joined)
                && at - from < 2
            {
                full = format!("{} {full}", plain(before.text));
                write(full.clone());
                from -= 1;
            }
            if let Some(next) = next
                && next.kind == Kind::Syllable
            {
                write(format!("{} {}", plain(word.text), next.text));
            }
        }
    }

    pub(super) fn merge(&mut self, other: Counts) {
        for (name, run) in other.runs {
            match self.runs.entry(name) {
                Entry::Vacant(entry) => {
                    entry.insert(run);
                }
                Entry::Occupied(mut entry) => {
                    let kept = entry.get_mut();
                    kept.seen += run.seen;
                    kept.chapters.extend(run.chapters);
                    kept.articled += run.articled;
                    merge(&mut kept.ranked, run.ranked);
                    merge(&mut kept.things, run.things);
                    if run.first.chapter < kept.first.chapter {
                        kept.first = run.first;
                    }
                }
            }
        }
        merge(&mut self.clans, other.clans);
        merge(&mut self.branches, other.branches);
        merge(&mut self.titled, other.titled);
        for (into, from) in [
            (&mut self.pairs, other.pairs),
            (&mut self.joined, other.joined),
        ] {
            for (name, uses) in from {
                into.entry(name).or_default().merge(uses);
            }
        }
        self.curly += other.curly;
        self.straight += other.straight;
        self.words += other.words;
    }

    pub(super) fn pair(&self, name: &str) -> Option<&Uses> {
        self.pairs.get(name)
    }

    pub(super) fn clan(&self, name: &str) -> u32 {
        self.clans.get(name).copied().unwrap_or_default()
    }

    pub(super) fn branch(&self, name: &str) -> u32 {
        self.branches.get(name).copied().unwrap_or_default()
    }

    pub(super) fn titled(&self, name: &str) -> u32 {
        self.titled.get(name).copied().unwrap_or_default()
    }

    pub(super) fn written(&self, name: &str) -> Option<&Uses> {
        self.joined.get(&plain(name))
    }

    pub(super) fn joined_as(&self, name: &str) -> u32 {
        self.written(name).map_or(0, |uses| uses.count)
    }

    pub(super) fn apostrophe(&self) -> char {
        if self.curly > self.straight {
            '\u{2019}'
        } else {
            '\''
        }
    }
}
