mod scan;

#[cfg(test)]
mod tests;

use crate::book::Reader;
use crate::replace::unique_chapters;
use crate::search::{ByteBudget, MODEL_BYTES_PER_SOURCE_BYTE, SearchOptions, SearchScope};
use crate::{Book, CancelToken, ChapterIx, Error};
use scan::{Counts, Run};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};

const MIN_SEEN: u32 = 5;
const MIN_BACKED: u32 = 2;
const MIN_CLAN: u32 = 3;
const MIN_BRANCH: u32 = 2;
const TYPO_TIMES: u32 = 10;
const KNOWN_TIMES: u32 = 10;
const PILL: &str = "Dan";
const NICKNAMES: [&str; 4] = ["A", "Da", "Lao", "Xiao"];
const LONG_SURNAMES: [&str; 2] = ["ai xin jue luo", "ye he na la"];
const SURNAMES: &[&str] = &[
    "bai li",
    "bei gong",
    "bei ming",
    "bei tang",
    "chang sun",
    "chun yu",
    "dan tai",
    "di wu",
    "dong fang",
    "dong guo",
    "du gu",
    "duan mu",
    "gong liang",
    "gong sun",
    "gong ye",
    "gu liang",
    "he lian",
    "huang fu",
    "hu yan",
    "le zheng",
    "ling hu",
    "mo qi",
    "mu rong",
    "na lan",
    "nan gong",
    "nan men",
    "ou yang",
    "pu yang",
    "qi diao",
    "shang guan",
    "shen tu",
    "si kong",
    "si kou",
    "si ma",
    "si tu",
    "tai shi",
    "tai shu",
    "tan tai",
    "tuo ba",
    "wan yan",
    "wei chi",
    "wei sheng",
    "wen ren",
    "wu ma",
    "xi men",
    "xia hou",
    "xian yu",
    "xuan yuan",
    "yu chi",
    "yu wen",
    "yue zheng",
    "zhang sun",
    "zhong li",
    "zhu ge",
    "zong zheng",
    "zuo qiu",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NameTier {
    Sure,
    Likely,
    Pattern,
    Look,
    Left,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NameReason {
    Joined {
        name: String,
        count: u32,
    },
    KnownSurname {
        surname: String,
    },
    Clan {
        name: String,
        count: u32,
    },
    Titled {
        name: String,
        count: u32,
    },
    Others {
        surname: String,
        count: u32,
    },
    Alone {
        name: String,
        count: u32,
    },
    KeptClan {
        clan: String,
        count: u32,
    },
    Syllables {
        count: u32,
    },
    AfterTitle {
        title: String,
    },
    AfterThe,
    Nickname {
        word: String,
    },
    Unsettled {
        surname: String,
        short: String,
    },
    Typo {
        name: String,
        count: u32,
    },
    KnownAs {
        name: String,
        count: u32,
    },
    Repeated,
    Pill,
    Thing {
        word: String,
    },
    OneSyllable {
        clan: String,
        count: u32,
    },
    Branch {
        clan: String,
        branch: String,
        count: u32,
    },
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct NameSpelling {
    pub name: String,
    pub surname: String,
    pub alone: Option<AloneName>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct AloneName {
    pub split: String,
    pub joined: String,
    pub count: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FirstUse {
    pub chapter: ChapterIx,
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SplitName {
    pub split: String,
    pub count: u32,
    pub joined: u32,
    pub tier: NameTier,
    pub flags: Vec<NameReason>,
    pub reasons: Vec<NameReason>,
    pub spellings: Vec<NameSpelling>,
    pub first: FirstUse,
}

#[derive(Debug)]
pub struct SplitNames {
    pub names: Vec<SplitName>,
    pub words: u64,
    pub unreadable: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NameSwap {
    pub from: String,
    pub to: String,
}

impl NameTier {
    pub fn starts_ticked(self) -> bool {
        matches!(self, NameTier::Sure | NameTier::Likely)
    }
}

impl SplitName {
    pub fn swaps(&self, spelling: &NameSpelling) -> Vec<NameSwap> {
        let alone = spelling.alone.as_ref().map(|alone| NameSwap {
            from: alone.split.clone(),
            to: alone.joined.clone(),
        });
        let full = NameSwap {
            from: self.split.clone(),
            to: spelling.name.clone(),
        };
        std::iter::once(full).chain(alone).collect()
    }
}

fn join(words: &[&str], apostrophe: char) -> String {
    let mut joined = String::new();
    for word in words {
        let lower = word.to_ascii_lowercase();
        if joined.is_empty() {
            joined.push_str(word);
            continue;
        }
        if lower.starts_with(['a', 'e', 'o']) {
            joined.push(apostrophe);
        }
        joined.push_str(&lower);
    }
    joined
}

fn one_letter_apart(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let same = short
        .bytes()
        .zip(long.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let (short_rest, long_rest) = (&short[same..], &long[same..]);
    match long.len() - short.len() {
        0 => !short_rest.is_empty() && short_rest[1..] == long_rest[1..],
        1 => *short_rest == long_rest[1..],
        _ => false,
    }
}

fn leaves_alone(words: &[&str], run: &Run) -> Option<NameReason> {
    if words.iter().all(|word| *word == words[0]) {
        return Some(NameReason::Repeated);
    }
    if words.last() == Some(&PILL) {
        return Some(NameReason::Pill);
    }
    let followed: u32 = run.things.values().sum();
    if followed * 2 <= run.seen {
        return None;
    }
    most(&run.things).map(|word| NameReason::Thing { word })
}

fn most(counts: &HashMap<&'static str, u32>) -> Option<String> {
    counts
        .iter()
        .max_by_key(|(word, count)| (**count, std::cmp::Reverse(**word)))
        .map(|(word, _)| (*word).to_owned())
}

fn surname_len(words: &[&str]) -> usize {
    let start = |count: usize| {
        words
            .get(..count)
            .map(|words| words.join(" ").to_ascii_lowercase())
    };
    let known = |count: usize, list: &[&str]| {
        words.len() > count && start(count).is_some_and(|start| list.contains(&start.as_str()))
    };
    if known(4, &LONG_SURNAMES) {
        4
    } else if known(2, SURNAMES) {
        2
    } else {
        1
    }
}

fn uses(counts: &Counts, name: &str, words: &[&str]) -> u32 {
    let seen = counts.runs.get(name).map_or(0, |run| run.seen);
    let given = join(&words[words.len() - 2..], '\'');
    let surname = &words[..words.len() - 2];
    let spellings = [surname.join(" "), join(surname, '\'')].map(|one| format!("{one} {given}"));
    let written = spellings.iter().map(|spelling| counts.joined_as(spelling));
    seen + written.max().unwrap_or_default()
}

fn known_as(counts: &Counts, words: &[&str], used: u32) -> Option<NameReason> {
    let name = words[words.len() - 2..].join(" ");
    let count = counts.pair(&name)?.count;
    (count >= used * KNOWN_TIMES).then_some(NameReason::KnownAs { name, count })
}

struct Judge<'a> {
    counts: &'a Counts,
    apostrophe: char,
    names: Vec<(&'a str, u32)>,
    known: HashSet<String>,
}

impl<'a> Judge<'a> {
    fn new(counts: &'a Counts) -> Judge<'a> {
        let names: Vec<(&str, u32)> = counts
            .runs
            .iter()
            .filter(|(name, run)| {
                let words: Vec<&str> = name.split(' ').collect();
                run.seen >= MIN_SEEN && leaves_alone(&words, run).is_none()
            })
            .map(|(name, run)| (name.as_str(), run.seen))
            .collect();
        let known = names
            .iter()
            .filter_map(|(name, _)| {
                let words: Vec<&str> = name.split(' ').collect();
                match known_as(counts, &words, uses(counts, name, &words)) {
                    Some(NameReason::KnownAs { name, .. }) => Some(name),
                    _ => None,
                }
            })
            .collect();
        Judge {
            counts,
            apostrophe: counts.apostrophe(),
            names,
            known,
        }
    }

    fn spelling(&self, run: &Run, surname: &[&str], joined: bool, given: &[&str]) -> NameSpelling {
        let surname = if joined {
            join(surname, self.apostrophe)
        } else {
            surname.join(" ")
        };
        let joined = join(given, self.apostrophe);
        let name = format!("{surname} {joined}");
        let split = given.join(" ");
        let alone = self
            .used_alone(run, &name, given)
            .filter(|_| !self.known.contains(&split))
            .map(|count| AloneName {
                split,
                joined,
                count,
            });
        NameSpelling {
            name,
            surname,
            alone,
        }
    }

    fn places(&self, run: &Run, name: &str) -> BTreeSet<u32> {
        let written = self.counts.written(name).into_iter();
        run.chapters
            .iter()
            .copied()
            .chain(written.flat_map(|uses| uses.chapters()))
            .collect()
    }

    fn used_alone(&self, run: &Run, name: &str, given: &[&str]) -> Option<u32> {
        let uses = self.counts.pair(&given.join(" "))?;
        (uses.count > uses.in_titles && uses.mostly_near(&self.places(run, name)))
            .then_some(uses.count)
    }

    fn others(&self, name: &str, surname: &str) -> u32 {
        let prefix = format!("{surname} ");
        self.names
            .iter()
            .filter(|(other, _)| {
                other.starts_with(&prefix)
                    && !other.starts_with(name)
                    && !name.starts_with(other)
                    && !one_letter_apart(name, other)
            })
            .count() as u32
    }

    fn typo_of(&self, name: &str, seen: u32) -> Option<NameReason> {
        self.names
            .iter()
            .filter(|(other, count)| *count >= seen * TYPO_TIMES && one_letter_apart(name, other))
            .max_by_key(|(other, count)| (*count, std::cmp::Reverse(*other)))
            .map(|(other, count)| NameReason::Typo {
                name: (*other).to_owned(),
                count: *count,
            })
    }

    fn doubts(&self, name: &str, run: &Run) -> Vec<NameReason> {
        let words: Vec<&str> = name.split(' ').collect();
        let used = uses(self.counts, name, &words);
        [
            self.typo_of(name, run.seen),
            known_as(self.counts, &words, used),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn evidence(&self, name: &str, run: &Run, surname: &[&str], given: &[&str]) -> Vec<NameReason> {
        let split = surname.join(" ");
        let joined = join(surname, self.apostrophe);
        let both = |of: &dyn Fn(&str) -> u32| {
            if split == joined {
                of(&split)
            } else {
                of(&split) + of(&joined)
            }
        };
        let mut reasons = Vec::new();
        let clans = both(&|name| self.counts.clan(name));
        if clans >= MIN_BACKED {
            reasons.push(NameReason::Clan {
                name: joined.clone(),
                count: clans,
            });
        }
        let titled = both(&|name| self.counts.titled(name));
        if titled >= MIN_BACKED {
            reasons.push(NameReason::Titled {
                name: joined.clone(),
                count: titled,
            });
        }
        let others = self.others(name, &split);
        if others > 0 {
            reasons.push(NameReason::Others {
                surname: joined,
                count: others,
            });
        }
        reasons.extend(self.given_alone(run, &split, given));
        reasons
    }

    fn given_alone(&self, run: &Run, surname: &str, given: &[&str]) -> Vec<NameReason> {
        if given.len() < 2 {
            return Vec::new();
        }
        let joined = join(given, self.apostrophe);
        let name = format!("{surname} {joined}");
        let written = self
            .counts
            .written(&joined)
            .filter(|uses| uses.mostly_near(&self.places(run, &name)))
            .map(|uses| uses.count)
            .filter(|count| *count >= MIN_BACKED)
            .map(|count| NameReason::Joined {
                name: joined,
                count,
            });
        let alone = self
            .used_alone(run, &name, given)
            .filter(|count| *count >= MIN_BACKED)
            .map(|count| NameReason::Alone {
                name: given.join(" "),
                count,
            });
        written.into_iter().chain(alone).collect()
    }

    fn two_word_clan(&self, words: &[&str]) -> Option<(String, u32)> {
        let clan = words[..2].join(" ");
        let count = self.counts.clan(&clan);
        (count >= MIN_CLAN && count * 2 >= self.counts.clan(words[0])).then_some((clan, count))
    }

    fn in_clan(&self, name: &str, run: &Run, clan: String, count: u32) -> SplitName {
        let words: Vec<&str> = name.split(' ').collect();
        let given = &words[2..];
        let left = |reason| self.left(name, run, reason);
        if given.len() == 1 {
            return left(NameReason::OneSyllable { clan, count });
        }
        let branch = self.counts.branch(given[0]);
        if branch >= MIN_BRANCH {
            return left(NameReason::Branch {
                clan,
                branch: given[0].to_owned(),
                count: branch,
            });
        }
        let spellings = vec![
            self.spelling(run, &words[..2], false, given),
            self.spelling(run, &words[..2], true, given),
        ];
        let alone = self.given_alone(run, &clan, given);
        let mut reasons = vec![NameReason::KeptClan { clan, count }];
        reasons.extend(alone);
        let flags = self.doubts(name, run);
        self.named(name, run, spellings, flags, reasons, NameTier::Look)
    }

    fn left(&self, name: &str, run: &Run, reason: NameReason) -> SplitName {
        SplitName {
            split: name.to_owned(),
            count: run.seen,
            joined: 0,
            tier: NameTier::Left,
            flags: Vec::new(),
            reasons: vec![reason],
            spellings: Vec::new(),
            first: run.first.clone(),
        }
    }

    fn named(
        &self,
        name: &str,
        run: &Run,
        mut spellings: Vec<NameSpelling>,
        flags: Vec<NameReason>,
        mut reasons: Vec<NameReason>,
        tier: NameTier,
    ) -> SplitName {
        let written = |spelling: &NameSpelling| self.counts.joined_as(&spelling.name);
        spellings.sort_by_key(|spelling| std::cmp::Reverse(written(spelling)));
        let joined = written(&spellings[0]);
        if joined > 0 {
            reasons.insert(
                0,
                NameReason::Joined {
                    name: spellings[0].name.clone(),
                    count: joined,
                },
            );
        }
        let tier = if !flags.is_empty() {
            NameTier::Look
        } else if joined > 0 {
            NameTier::Sure
        } else {
            tier
        };
        SplitName {
            split: name.to_owned(),
            count: run.seen,
            joined,
            tier,
            flags,
            reasons,
            spellings,
            first: run.first.clone(),
        }
    }

    fn spellings(&self, run: &Run, words: &[&str], surname: usize) -> Vec<NameSpelling> {
        if surname == 4 {
            return vec![self.spelling(run, &words[..4], true, &words[4..])];
        }
        let short = self.spelling(run, &words[..1], false, &words[1..]);
        let long = || self.spelling(run, &words[..2], true, &words[2..]);
        let kept = || self.spelling(run, &words[..2], false, &words[2..]);
        match (surname, words.len()) {
            (1, 3) => vec![short],
            (1, _) => vec![short, long(), kept()],
            (_, 3) => vec![long(), short],
            _ => vec![long(), kept()],
        }
    }

    fn judge(&self, name: &str, run: &Run) -> Option<SplitName> {
        let words: Vec<&str> = name.split(' ').collect();
        if let Some(reason) = leaves_alone(&words, run) {
            return (run.seen >= MIN_SEEN).then(|| self.left(name, run, reason));
        }
        let long = surname_len(&words);
        let (surname, given) = words.split_at(long);
        let spellings = self.spellings(run, &words, long);
        let written = spellings
            .iter()
            .map(|spelling| self.counts.joined_as(&spelling.name))
            .max()
            .unwrap_or_default();
        if written == 0
            && let Some((clan, count)) = self.two_word_clan(&words)
        {
            return (run.seen >= MIN_SEEN).then(|| self.in_clan(name, run, clan, count));
        }
        if run.seen < MIN_SEEN && (written == 0 || run.seen + written < MIN_SEEN) {
            return None;
        }
        let backed = self.evidence(name, run, surname, given);
        let joined = join(surname, self.apostrophe);
        let mut flags = self.doubts(name, run);
        if written == 0 {
            if long == 1 && words.len() > 3 {
                flags.push(NameReason::Syllables {
                    count: words.len() as u32,
                });
            }
            if long == 2 && self.counts.joined_as(&joined) < MIN_BACKED {
                flags.push(NameReason::Unsettled {
                    surname: joined.clone(),
                    short: words[0].to_owned(),
                });
            }
            let ranked: u32 = run.ranked.values().sum();
            if ranked * 2 > run.seen
                && let Some(title) = most(&run.ranked)
            {
                flags.push(NameReason::AfterTitle { title });
            }
            if run.articled * 4 > run.seen {
                flags.push(NameReason::AfterThe);
            }
            if NICKNAMES.contains(&words[0]) && backed.is_empty() {
                flags.push(NameReason::Nickname {
                    word: words[0].to_owned(),
                });
            }
        }
        let tier = if backed.is_empty() {
            NameTier::Pattern
        } else {
            NameTier::Likely
        };
        let mut reasons = Vec::new();
        if long > 1 {
            reasons.push(NameReason::KnownSurname { surname: joined });
        }
        reasons.extend(backed);
        Some(self.named(name, run, spellings, flags, reasons, tier))
    }
}

fn judge(counts: &Counts) -> Vec<SplitName> {
    let judge = Judge::new(counts);
    let mut names: Vec<SplitName> = counts
        .runs
        .iter()
        .filter_map(|(name, run)| judge.judge(name, run))
        .collect();
    names.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.split.cmp(&b.split)));
    names
}

pub(crate) fn swaps_in(text: &str, swaps: &HashMap<String, String>) -> Vec<(Range<usize>, String)> {
    scan::runs(text)
        .into_iter()
        .filter_map(|run| Some((run.at, swaps.get(&run.name)?.clone())))
        .collect()
}

fn unread() -> Error {
    Error::Book("The names in this book could not be read.".to_owned())
}

impl Book {
    pub fn split_names(
        &self,
        options: &SearchOptions,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<SplitNames, Error> {
        let (_, reader) = self.snapshot();
        names_of(&reader, &self.budget(), options, cancel, progress)
    }
}

pub(crate) fn names_of(
    reader: &Reader<File>,
    budget: &Arc<ByteBudget>,
    options: &SearchOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(u32, u32),
) -> Result<SplitNames, Error> {
    let chapters = unique_chapters(reader, SearchScope::Whole);
    let (next, stopped) = (AtomicUsize::new(0), AtomicBool::new(false));
    let (done, finished) = mpsc::channel();
    let count_chapters = |done: mpsc::Sender<bool>| {
        let mut counts = Counts::default();
        while let Some(chapter) = chapters.get(next.fetch_add(1, Ordering::Relaxed)) {
            let size = reader
                .rev_of(*chapter)
                .map_or(0, |rev| u64::from(rev.inflated_len));
            let Some(_permit) = budget.acquire(size * MODEL_BYTES_PER_SOURCE_BYTE, &stopped) else {
                break;
            };
            let text = reader.visible_text(*chapter);
            if let Ok(text) = &text {
                counts.add(*chapter, text.as_str());
            }
            let _ = done.send(text.is_ok());
        }
        counts
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..options.threads.max(1))
            .map(|_| {
                let done = done.clone();
                scope.spawn(|| count_chapters(done))
            })
            .collect();
        drop(done);
        let (mut read, mut unreadable) = (0, 0);
        for is_readable in finished {
            read += 1;
            unreadable += u32::from(!is_readable);
            progress(read, chapters.len() as u32);
            if cancel.is_cancelled() {
                stopped.store(true, Ordering::Relaxed);
            }
        }
        let mut counts = Counts::default();
        for worker in workers {
            counts.merge(worker.join().map_err(|_| unread())?);
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(SplitNames {
            names: judge(&counts),
            words: counts.words,
            unreadable,
        })
    })
}
