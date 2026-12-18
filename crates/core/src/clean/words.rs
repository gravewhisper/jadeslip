use std::collections::HashSet;
use std::ops::Range;
use std::sync::OnceLock;

const HIDDEN: &str = "
    anal anus arse arsehole arseholes ass asses asshole assholes badass badasses bastard bastardly
    bastards bastardy batshit bitch bitched bitches bitching bitchy blowjob blowjobs bollocks boob boobs
    breast breasts brothel brothels bullcrap bullshit bullshits bullshitted bullshitting butt buttocks butts
    balls clit clitoris cock cockblock cockblocked cockblocking cockroach cockroaches cocks
    cocksucker cocksuckers cocktail cocktails cocky crap crappy cum cumming cums cunt cunts damn
    damned damning damnit dammit deepthroat deepthroated deepthroating dick dickhead dickheads dicks dickwad dicky
    dildo dildos dipshit dipshits dogshit dumbass dumbasses erection erections fag faggot faggots
    fatass fellatio fuck fucked fucker fuckers fuckin fucking fucks fucktard fucktards goddamn goddamned goddammit handjob handjobs hell hellish
    homosexual homosexuality homosexuals horny horseshit jackass jackasses kickass lust lustful
    masturbate masturbated masturbating masturbation molest molested molesting motherfucker
    motherfuckers motherfucking nipple nipples nuts orgasm orgasms orgy peacock peacocks penis
    penises piss pissed pisses pissing porn porno pornographic pornography prick pricks prostitute
    prostitutes prostitution pussies pussy rape raped raper rapes raping rapist rapists retard
    retarded retards screw screwed screwing semen sex sexes sexual sexuality sexually sexy shit
    shitface shithead shitheads shithole shitless shitload shits shitstorm shitted shitting shitty slut
    sluts slutty smartass sodomy sperm testicle testicles threesome threesomes tits titties
    titfuck titfucking vagina vaginal vaginas virgin virginity virgins whore whores wtf
";

const CONSONANT_HIDDEN: &str = "
    a*s a*ses a*shole a*sholes as*hole as*holes ba*tard bas*ard bast*rd bi*ch bi*ches bit*h bit*hes
    fu*k fu*ks fu*ked fu*ker fu*kers fu*king fuc*ed fuc*er fuc*ers fuc*ing motherfuc*er
    motherfu*ker motherfu*kers motherfuc*ers smarta*s dumba*s jacka*s bada*s fata*s pus*y pu*sy pus*ies
    pu*sies se*ual se*ually se*uality cun*s di*k di*ks dic*s co*k co*ks coc*s
";

const MASKS: &[(&str, &str)] = &[
    ("*ss", "ass"),
    ("*ssed", "assed"),
    ("*sses", "asses"),
    ("*sshole", "asshole"),
    ("*ssholes", "assholes"),
    ("a**hole", "asshole"),
    ("a**holes", "assholes"),
    ("bullsh**", "bullshit"),
    ("f*king", "fucking"),
    ("f**k", "fuck"),
    ("f**ks", "fucks"),
    ("f**ked", "fucked"),
    ("f**ker", "fucker"),
    ("f**kers", "fuckers"),
    ("f**king", "fucking"),
    ("mother*cker", "motherfucker"),
    ("mother*ckers", "motherfuckers"),
    ("mother*cking", "motherfucking"),
    ("motherf**ker", "motherfucker"),
    ("motherf**kers", "motherfuckers"),
    ("motherf**king", "motherfucking"),
    ("motherf***er", "motherfucker"),
    ("motherf***ers", "motherfuckers"),
    ("motherf***ing", "motherfucking"),
    ("pu**y", "pussy"),
    ("pu**ies", "pussies"),
    ("s**ual", "sexual"),
    ("s**ually", "sexually"),
];

const CUT_SHORT: &[&str] = &[
    "sh", "shi", "fu", "fuc", "bi", "bit", "pu", "pus", "sl", "cun", "dic", "motherf",
];

const DOTTED: &str = "
    accumulate accumulated accumulates accumulating accumulation adult adults altitude ambassador
    ambassadors amusement aptitude asexual assassin assassinate assassinated assassination
    assassins assault assaulted assaulting assemble assembled assembly assert asserted assess
    assessed assessment asset assets assign assigned assignment assist assistance assistant
    assistants assisted assisting associate associated association assorted assume assumed assumes
    assuming assumption assurance assurances assure assured assuring attitude attitudes
    battleship battleships bass bloodlust bluster blustering brass cherish cherished cherishing
    chastity circumstance circumstances class classes classic classical classmate classmates
    classroom cluster clustered clusters cocked compass compassion compassionate competition
    competitions competitor constitution cucumber cumbersome document documented documents draped
    drapes ejaculate ejaculated ejaculating ejaculation embarrass embarrassed embarrassing
    embarrassment embassy encompass encompassed encompassing entitled entity fetish flustered
    friendship friendships glass glasses god goddess goddesses gods grape grapes grass gratitude
    harass harassed harassing harassment hass hassle hello hypersexual identity identities
    illustrate illustrated illustrious impasse institution kinship labia leadership lustily lusting
    luster lusterless lustrous lustrously lusty mass massacre massacred massage massaged massages
    massaging masses massive membership moaning moanings moans multitude naked nakedness
    ownership participate participated participates participating participation partition pass
    passage passages passed passenger passengers passerby passersby passes passing passion
    passionate passionately passions passive passively password petition practitioner practitioners
    quantity reassure reassured reassuring relationship relationships repetition sexist shield
    shielded shielding shields shift shifted shifting shine shined shines shining shiny ship ships
    shirt shirts shiver shivered shivering shivers snatch snatched space spaces spaceship
    spaceships spacious sparse sparsely spatial sturdy substitute surpass surpassed surpasses
    surpassing titan titanic titans title titled titles trespass trespassed trespassing unblushing
    unsurpassed update updated updates vassal vassals vulva worship worshiped worshipped
    worshipping
";

const MAX_UNSURE: usize = 10;
const MIN_SPELLED_OUT: usize = 5;
const SHORT_INITIALS: usize = 5;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) at: Range<usize>,
    pub(crate) fixed: Option<String>,
}

fn words(list: &'static str) -> HashSet<&'static str> {
    list.split_whitespace().collect()
}

fn hidden() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| words(HIDDEN))
}

fn consonant_hidden() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| words(CONSONANT_HIDDEN))
}

fn dotted() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| words(DOTTED))
}

fn is_vowel(letter: u8) -> bool {
    matches!(letter, b'a' | b'e' | b'i' | b'o' | b'u')
}

fn fits(mask: &str, word: &str) -> bool {
    mask.len() == word.len()
        && mask
            .bytes()
            .zip(word.bytes())
            .all(|(shown, letter)| shown == letter || shown == b'*')
}

fn hides_vowels(mask: &str, word: &str) -> bool {
    mask.bytes()
        .zip(word.bytes())
        .all(|(shown, letter)| shown != b'*' || is_vowel(letter))
}

fn word_behind(mask: &str) -> Option<&'static str> {
    if let Some((_, word)) = MASKS.iter().find(|(known, _)| *known == mask) {
        return Some(word);
    }
    if mask.contains("**") || mask.starts_with('*') || mask.ends_with('*') {
        return None;
    }
    let whole = mask.replace('*', "");
    if let Some(word) = hidden().get(whole.as_str()) {
        return Some(word);
    }
    let known = consonant_hidden().contains(mask);
    let mut behind = hidden()
        .iter()
        .filter(|word| fits(mask, word) && (known || hides_vowels(mask, word)));
    let word = behind.next()?;
    behind.next().is_none().then_some(*word)
}

fn cased_like(word: &str, shown: &str) -> String {
    let mut letters = shown.chars().filter(char::is_ascii_alphabetic);
    let loud = letters.clone().count() >= 2 && letters.all(|ch| ch.is_ascii_uppercase());
    if loud {
        return word.to_ascii_uppercase();
    }
    let mut out = word.to_owned();
    if shown.starts_with(|ch: char| ch.is_ascii_uppercase())
        && let Some(first) = out.get_mut(..1)
    {
        first.make_ascii_uppercase();
    }
    out
}

fn may_hide_a_word(mask: &str) -> bool {
    let letters = mask.bytes().filter(u8::is_ascii_alphabetic).count();
    let first = mask.find('*').unwrap_or_default();
    let last = mask.rfind('*').unwrap_or_default();
    let (left, right) = (first, mask.len() - last - 1);
    let stars = mask.len() - letters;
    if mask.len() > MAX_UNSURE || left == 0 {
        return false;
    }
    if right == 0 {
        return stars >= 2
            && first + stars == mask.len()
            && (left == 1 || CUT_SHORT.contains(&&mask[..left]));
    }
    left.min(right) <= 2 && mask.len() >= 4 && (letters >= 3 || stars >= 2)
}

fn starred(text: &str, at: Range<usize>) -> Option<Word> {
    let token = &text[at.clone()];
    let lower = token.to_ascii_lowercase();
    let word = |from: usize, to: usize, fixed: Option<&str>| Word {
        at: at.start + from..at.start + to,
        fixed: fixed.map(|word| cased_like(word, &token[from..to])),
    };
    if let Some(found) = word_behind(&lower) {
        return Some(word(0, token.len(), Some(found)));
    }
    let from = token.len() - token.trim_start_matches('*').len();
    let to = token.trim_end_matches('*').len();
    let core = lower.get(from..to).filter(|core| core.contains('*'));
    if let Some(core) = core {
        let found = word_behind(core);
        return (found.is_some() || may_hide_a_word(core)).then(|| word(from, to, found));
    }
    (from == 0 && may_hide_a_word(&lower)).then(|| word(0, token.len(), None))
}

fn spelled_out(text: &str, at: Range<usize>) -> Option<Word> {
    let token = &text[at.clone()];
    let pieces: Vec<&str> = token
        .split('.')
        .map(|piece| piece.trim_start_matches('+'))
        .filter(|piece| !piece.is_empty())
        .collect();
    let letters = pieces.concat();
    if pieces.len() < 3 || pieces.iter().all(|piece| piece.len() > 1) {
        return None;
    }
    let shouted = letters.chars().all(|ch| ch.is_ascii_uppercase());
    if shouted && letters.len() < SHORT_INITIALS {
        return None;
    }
    let lower = letters.to_ascii_lowercase();
    let known = hidden().contains(lower.as_str()) || dotted().contains(lower.as_str());
    let singles = pieces.iter().take_while(|piece| piece.len() == 1).count();
    let masked = singles >= MIN_SPELLED_OUT || token.contains(".+");
    if !known && (!masked || shouted || lower.contains("www") || lower.len() > 2 * MAX_UNSURE) {
        return None;
    }
    let mut end = at.end;
    if token.ends_with('.') {
        let rest = &text[at.end..];
        let runs_on = rest.starts_with([',', ';', ':', '!', '?', '\'', '’'])
            || rest
                .strip_prefix(' ')
                .is_some_and(|next| next.starts_with(|ch: char| ch.is_lowercase()));
        if !runs_on {
            end -= 1;
        }
    }
    Some(Word {
        at: at.start..end,
        fixed: known.then_some(letters),
    })
}

fn bounded(text: &str, at: &Range<usize>) -> bool {
    let joined = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '@' | '/' | '\\');
    !text[..at.start].ends_with(joined) && !text[at.end..].starts_with(joined)
}

fn runs(text: &str, part: impl Fn(u8) -> bool) -> impl Iterator<Item = Range<usize>> {
    let bytes = text.as_bytes();
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from + bytes[from..].iter().position(|byte| part(*byte))?;
        let len = bytes[start..].iter().position(|byte| !part(*byte));
        from = len.map_or(bytes.len(), |len| start + len);
        Some(start..from)
    })
}

pub(crate) fn hidden_words(text: &str) -> Vec<Word> {
    let mut found = Vec::new();
    if text.contains('*') {
        found.extend(
            runs(text, |byte| byte.is_ascii_alphabetic() || byte == b'*')
                .filter(|at| text[at.clone()].contains('*') && bounded(text, at))
                .filter_map(|at| starred(text, at)),
        );
    }
    if text.contains('.') {
        found.extend(
            runs(text, |byte| {
                byte.is_ascii_alphabetic() || matches!(byte, b'.' | b'+')
            })
            .map(|at| {
                let token = &text[at.clone()];
                let led = token.len() - token.trim_start_matches(['.', '+']).len();
                at.start + led..at.end
            })
            .filter(|at| {
                let token = &text[at.clone()];
                token.bytes().filter(|byte| *byte == b'.').count() >= 2
                    && !token.contains("..")
                    && bounded(text, at)
            })
            .filter_map(|at| spelled_out(text, at)),
        );
        found.sort_by_key(|word| word.at.start);
    }
    found
}

pub(crate) fn hidden_as(text: &str, hidden: &str, word: &str) -> Vec<(Range<usize>, String)> {
    let plain = text.to_ascii_lowercase();
    let wanted = hidden.to_ascii_lowercase();
    let apart = |at: &Range<usize>| {
        let before = text[..at.start].chars().next_back();
        let mut after = text[at.end..].chars();
        let (next, second) = (after.next(), after.next());
        let dotted = next == Some('.') && second.is_some_and(char::is_alphanumeric);
        !before.is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '*' | '.' | '+'))
            && !next.is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '*' | '+'))
            && !dotted
    };
    plain
        .match_indices(&wanted)
        .map(|(at, _)| at..at + wanted.len())
        .filter(apart)
        .map(|at| {
            let shown = &text[at.clone()];
            let fixed = if word.bytes().any(|byte| byte.is_ascii_uppercase()) && shown == hidden {
                word.to_owned()
            } else {
                cased_like(&word.to_ascii_lowercase(), shown)
            };
            (at, fixed)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(text: &str) -> String {
        let mut out = String::new();
        let mut from = 0;
        for word in hidden_words(text) {
            if let Some(fix) = word.fixed {
                out.push_str(&text[from..word.at.start]);
                out.push_str(&fix);
                from = word.at.end;
            }
        }
        out + &text[from..]
    }

    fn unsure(text: &str) -> Vec<&str> {
        hidden_words(text)
            .into_iter()
            .filter(|word| word.fixed.is_none())
            .map(|word| &text[word.at])
            .collect()
    }

    fn untouched(text: &str) {
        assert_eq!(hidden_words(text), [], "{text}");
    }

    #[test]
    fn starred_words_get_their_letters_back() {
        for (shown, word) in [
            ("f*ck", "fuck"),
            ("F*ck!", "Fuck!"),
            ("F*CK", "FUCK"),
            ("f*king", "fucking"),
            ("f**k", "fuck"),
            ("fu*k", "fuck"),
            ("sh*t", "shit"),
            ("b*tches", "bitches"),
            ("b*stard", "bastard"),
            ("a*s", "ass"),
            ("d*mned", "damned"),
            ("r*pe", "rape"),
            ("pu**y", "pussy"),
            ("c*cks", "cocks"),
            ("s*x", "sex"),
            ("f*ck*ng", "fucking"),
            ("motherf*cker", "motherfucker"),
            ("mother*cking", "motherfucking"),
            ("her *ss off", "her ass off"),
            ("b*itch", "bitch"),
            ("c*ckroach", "cockroach"),
        ] {
            assert_eq!(fixed(shown), word);
        }
    }

    #[test]
    fn only_the_hidden_word_changes() {
        assert_eq!(fixed("“F*ck’s sake,” he said."), "“Fuck’s sake,” he said.");
        assert_eq!(
            fixed("a half-*ssed, s-sh*tty plan"),
            "a half-assed, s-shitty plan"
        );
        assert_eq!(fixed("*f*ck this* and sh*t**"), "*fuck this* and shit**");
    }

    #[test]
    fn stars_that_hide_nothing_stay() {
        for text in [
            "squelch*squelch",
            "whoosh**whoosh",
            "intelligence* and power*",
            "I* will see him* again*",
            "*knock* *knock*",
            "***the end",
            "3*x and x*y",
            "n0v*lbin",
            "*squelch-squelch*",
            "* * *",
            "beautiful***",
            "sex* and ass*",
            "*TL note",
        ] {
            untouched(text);
        }
    }

    #[test]
    fn words_with_more_than_one_reading_are_only_reported() {
        for text in [
            "b**t", "b*****d", "f****r", "f***", "a**", "s***", "w*tch", "da*n", "s*ut", "sh**",
            "f***ing", "b**ch",
        ] {
            assert_eq!(unsure(text), [text]);
            assert_eq!(fixed(text), text);
        }
    }

    #[test]
    fn dotted_words_close_up() {
        for (shown, word) in [
            ("b.r.e.a.s.t.s", "breasts"),
            ("go to h.e.l.l.", "go to hell."),
            ("f.u.c.k. you", "fuck you"),
            ("B.A.S.T.A.R.D", "BASTARD"),
            ("f.u.c.ked", "fucked"),
            ("pa.s.sed a compet.i.tion", "passed a competition"),
            ("their relations.h.i.+p", "their relationship"),
            ("the G.o.d Realm", "the God Realm"),
        ] {
            assert_eq!(fixed(shown), word);
        }
        assert_eq!(unsure("Cang s.h.i.+tian"), ["s.h.i.+tian"]);
    }

    #[test]
    fn initials_links_and_stutters_stay() {
        for text in [
            "a.k.a. him",
            "an S.O.S. call",
            "S.E.X.",
            "the C.E.O.",
            "at 9 p.m. sharp",
            "i.e. this",
            "y-y-y-you d-a-r-l-i-n-g",
            "www.a.b.c.d.com",
            "said.n.then",
            "wait...h.e",
            "J.R.R. Tolkien",
            "a.b@c.d.e",
        ] {
            untouched(text);
        }
    }

    #[test]
    fn a_word_the_reader_fixed_changes_everywhere_it_stands_alone() {
        let fixed = |text: &str, hidden: &str, word: &str| {
            let mut out = text.to_owned();
            for (at, word) in hidden_as(text, hidden, word).into_iter().rev() {
                out.replace_range(at, &word);
            }
            out
        };
        assert_eq!(
            fixed("B**t, b**t! “B**T” ab**t b**ts b**t* b**t.", "b**t", "boot"),
            "Boot, boot! “BOOT” ab**t b**ts b**t* boot."
        );
        assert_eq!(
            fixed("F*** f**** f***.", "f***", "fuck"),
            "Fuck f**** fuck."
        );
        assert_eq!(
            fixed("d.e.m.o.n d.e.m.o.n.s D.e.m.o.n.", "d.e.m.o.n", "demon"),
            "demon d.e.m.o.n.s Demon."
        );
        assert_eq!(fixed("t***y t***y", "t***y", "Tiffany"), "Tiffany Tiffany");
        assert_eq!(fixed("é***", "é***", "épée"), "épée");
    }
}
