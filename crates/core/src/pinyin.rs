use std::collections::HashMap;
use std::sync::OnceLock;

const SYLLABLES: &[&str] = &[
    "a", "ai", "an", "ang", "ao", "ba", "bai", "ban", "bang", "bao", "bei", "ben", "beng", "bi",
    "bian", "biao", "bie", "bin", "bing", "bo", "bu", "ca", "cai", "can", "cang", "cao", "ce",
    "cen", "ceng", "cha", "chai", "chan", "chang", "chao", "che", "chen", "cheng", "chi", "chong",
    "chou", "chu", "chua", "chuai", "chuan", "chuang", "chui", "chun", "chuo", "ci", "cong", "cou",
    "cu", "cuan", "cui", "cun", "cuo", "da", "dai", "dan", "dang", "dao", "de", "dei", "den",
    "deng", "di", "dia", "dian", "diao", "die", "ding", "diu", "dong", "dou", "du", "duan", "dui",
    "dun", "duo", "e", "ei", "en", "eng", "er", "fa", "fan", "fang", "fei", "fen", "feng", "fo",
    "fou", "fu", "ga", "gai", "gan", "gang", "gao", "ge", "gei", "gen", "geng", "gong", "gou",
    "gu", "gua", "guai", "guan", "guang", "gui", "gun", "guo", "ha", "hai", "han", "hang", "hao",
    "he", "hei", "hen", "heng", "hong", "hou", "hu", "hua", "huai", "huan", "huang", "hui", "hun",
    "huo", "ji", "jia", "jian", "jiang", "jiao", "jie", "jin", "jing", "jiong", "jiu", "ju",
    "juan", "jue", "jun", "ka", "kai", "kan", "kang", "kao", "ke", "kei", "ken", "keng", "kong",
    "kou", "ku", "kua", "kuai", "kuan", "kuang", "kui", "kun", "kuo", "la", "lai", "lan", "lang",
    "lao", "le", "lei", "leng", "li", "lia", "lian", "liang", "liao", "lie", "lin", "ling", "liu",
    "long", "lou", "lu", "luan", "lue", "lun", "luo", "lv", "lve", "ma", "mai", "man", "mang",
    "mao", "me", "mei", "men", "meng", "mi", "mian", "miao", "mie", "min", "ming", "miu", "mo",
    "mou", "mu", "na", "nai", "nan", "nang", "nao", "ne", "nei", "nen", "neng", "ni", "nian",
    "niang", "niao", "nie", "nin", "ning", "niu", "nong", "nou", "nu", "nuan", "nue", "nuo", "nv",
    "nve", "o", "ou", "pa", "pai", "pan", "pang", "pao", "pei", "pen", "peng", "pi", "pian",
    "piao", "pie", "pin", "ping", "po", "pou", "pu", "qi", "qia", "qian", "qiang", "qiao", "qie",
    "qin", "qing", "qiong", "qiu", "qu", "quan", "que", "qun", "ran", "rang", "rao", "re", "ren",
    "reng", "ri", "rong", "rou", "ru", "ruan", "rui", "run", "ruo", "sa", "sai", "san", "sang",
    "sao", "se", "sen", "seng", "sha", "shai", "shan", "shang", "shao", "she", "shei", "shen",
    "sheng", "shi", "shou", "shu", "shua", "shuai", "shuan", "shuang", "shui", "shun", "shuo",
    "si", "song", "sou", "su", "suan", "sui", "sun", "suo", "ta", "tai", "tan", "tang", "tao",
    "te", "teng", "ti", "tian", "tiao", "tie", "ting", "tong", "tou", "tu", "tuan", "tui", "tun",
    "tuo", "wa", "wai", "wan", "wang", "wei", "wen", "weng", "wo", "wu", "xi", "xia", "xian",
    "xiang", "xiao", "xie", "xin", "xing", "xiong", "xiu", "xu", "xuan", "xue", "xun", "ya", "yan",
    "yang", "yao", "ye", "yi", "yin", "ying", "yo", "yong", "you", "yu", "yuan", "yue", "yun",
    "za", "zai", "zan", "zang", "zao", "ze", "zei", "zen", "zeng", "zha", "zhai", "zhan", "zhang",
    "zhao", "zhe", "zhei", "zhen", "zheng", "zhi", "zhong", "zhou", "zhu", "zhua", "zhuai",
    "zhuan", "zhuang", "zhui", "zhun", "zhuo", "zi", "zong", "zou", "zu", "zuan", "zui", "zun",
    "zuo",
];

const LONGEST_SYLLABLE: usize = 6;

struct Pinyin {
    table: HashMap<String, Vec<&'static str>>,
    longest: usize,
}

fn pinyin() -> &'static Pinyin {
    static TABLE: OnceLock<Pinyin> = OnceLock::new();
    TABLE.get_or_init(|| {
        let initials: [(&str, &[&str]); 22] = [
            ("zh", &["dʒ"]),
            ("ch", &["tʃ"]),
            ("sh", &["ʃ"]),
            ("b", &["b"]),
            ("p", &["p"]),
            ("m", &["m"]),
            ("f", &["f"]),
            ("d", &["d"]),
            ("t", &["t"]),
            ("n", &["n"]),
            ("l", &["l"]),
            ("g", &["ɡ"]),
            ("k", &["k"]),
            ("h", &["h"]),
            ("j", &["dʒ"]),
            ("q", &["tʃ"]),
            ("x", &["ʃ"]),
            ("r", &["ɹ"]),
            ("z", &["d", "z"]),
            ("c", &["t", "s"]),
            ("s", &["s"]),
            ("", &[]),
        ];
        let finals: [(&str, &[&str]); 34] = [
            ("a", &["ɑː"]),
            ("o", &["ɔː"]),
            ("e", &["ʌ"]),
            ("ai", &["aɪ"]),
            ("ei", &["eɪ"]),
            ("ao", &["aʊ"]),
            ("ou", &["oʊ"]),
            ("an", &["ɑː", "n"]),
            ("en", &["ə", "n"]),
            ("ang", &["ɑː", "ŋ"]),
            ("eng", &["ʌ", "ŋ"]),
            ("ong", &["ʊ", "ŋ"]),
            ("er", &["ɑː", "ɹ"]),
            ("i", &["iː"]),
            ("ia", &["j", "ɑː"]),
            ("iao", &["j", "aʊ"]),
            ("ie", &["j", "ɛ"]),
            ("iu", &["j", "oʊ"]),
            ("ian", &["j", "ɛ", "n"]),
            ("in", &["iː", "n"]),
            ("iang", &["j", "ɑː", "ŋ"]),
            ("ing", &["iː", "ŋ"]),
            ("iong", &["j", "ʊ", "ŋ"]),
            ("u", &["uː"]),
            ("ua", &["w", "ɑː"]),
            ("uo", &["w", "ɔː"]),
            ("uai", &["w", "aɪ"]),
            ("ui", &["w", "eɪ"]),
            ("uan", &["w", "ɑː", "n"]),
            ("un", &["w", "ə", "n"]),
            ("uang", &["w", "ɑː", "ŋ"]),
            ("ue", &["w", "ɛ"]),
            ("ve", &["w", "ɛ"]),
            ("v", &["uː"]),
        ];
        let y_w: [(&str, &[&str]); 24] = [
            ("yi", &["iː"]),
            ("ya", &["j", "ɑː"]),
            ("yo", &["j", "ɔː"]),
            ("ye", &["j", "ɛ"]),
            ("yao", &["j", "aʊ"]),
            ("you", &["j", "oʊ"]),
            ("yan", &["j", "ɛ", "n"]),
            ("yin", &["iː", "n"]),
            ("yang", &["j", "ɑː", "ŋ"]),
            ("ying", &["iː", "ŋ"]),
            ("yong", &["j", "ʊ", "ŋ"]),
            ("yu", &["j", "uː"]),
            ("yue", &["j", "w", "ɛ"]),
            ("yuan", &["j", "w", "ɛ", "n"]),
            ("yun", &["j", "uː", "n"]),
            ("wu", &["w", "uː"]),
            ("wa", &["w", "ɑː"]),
            ("wo", &["w", "ɔː"]),
            ("wai", &["w", "aɪ"]),
            ("wei", &["w", "eɪ"]),
            ("wan", &["w", "ɑː", "n"]),
            ("wen", &["w", "ə", "n"]),
            ("wang", &["w", "ɑː", "ŋ"]),
            ("weng", &["w", "ə", "ŋ"]),
        ];
        let palatal = ["j", "q", "x"];
        let retroflex = ["zh", "ch", "sh", "r", "z", "c", "s"];
        let mut table: HashMap<String, Vec<&'static str>> = HashMap::new();
        for (syllable, sounds) in y_w {
            table.insert(syllable.to_owned(), sounds.to_vec());
        }
        for (initial, start) in initials {
            for (fin, end) in finals {
                let mut end: Vec<&'static str> = end.to_vec();
                if palatal.contains(&initial) {
                    match fin {
                        "u" => end = vec!["uː"],
                        "ue" => end = vec!["w", "ɛ"],
                        "uan" => end = vec!["w", "ɛ", "n"],
                        "un" => end = vec!["uː", "n"],
                        _ if !fin.starts_with('i') => continue,
                        _ => {}
                    }
                } else if (retroflex.contains(&initial) || ["g", "k", "h", "f"].contains(&initial))
                    && fin.starts_with('i')
                    && fin != "i"
                {
                    continue;
                }
                if fin == "i" && retroflex.contains(&initial) {
                    end = vec!["ɚ"];
                }
                if (fin == "ve" || fin == "v") && initial != "n" && initial != "l" {
                    continue;
                }
                if initial.is_empty()
                    && (fin.starts_with('i') || fin.starts_with('u') || fin.starts_with('v'))
                {
                    continue;
                }
                if fin == "er" && !initial.is_empty() {
                    continue;
                }
                let mut sounds = start.to_vec();
                sounds.extend(end);
                table.insert(format!("{initial}{fin}"), sounds);
            }
        }
        let longest = table.keys().map(String::len).max().unwrap_or(1);
        Pinyin { table, longest }
    })
}

pub fn split(word: &str) -> Option<Vec<String>> {
    let table = pinyin();
    fn go(word: &str, table: &Pinyin) -> Option<Vec<String>> {
        if word.is_empty() {
            return Some(Vec::new());
        }
        for size in (1..=table.longest.min(word.len())).rev() {
            let (head, tail) = word.split_at(size);
            if table.table.contains_key(head)
                && let Some(mut rest) = go(tail, table)
            {
                rest.insert(0, head.to_owned());
                return Some(rest);
            }
        }
        None
    }
    if word.is_empty() || !word.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    go(word, table)
}

pub fn is_syllable(word: &str) -> bool {
    SYLLABLES.binary_search(&word).is_ok()
}

pub fn is_spelled_in_syllables(word: &str) -> bool {
    word.is_empty()
        || word.is_ascii()
            && (1..=word.len().min(LONGEST_SYLLABLE))
                .any(|end| is_syllable(&word[..end]) && is_spelled_in_syllables(&word[end..]))
}

pub fn sounds(syllable: &str) -> Option<&'static [&'static str]> {
    pinyin().table.get(syllable).map(Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_into_their_longest_syllables() {
        assert_eq!(split("qingyue").unwrap(), ["qing", "yue"]);
        assert_eq!(split("xian").unwrap(), ["xian"]);
        assert_eq!(split("mengxuan").unwrap(), ["meng", "xuan"]);
        assert!(split("hello").is_none());
        assert!(split("Qing").is_none());
        assert!(split("").is_none());
    }

    #[test]
    fn a_syllable_has_its_sounds() {
        assert_eq!(sounds("yue"), Some(["j", "w", "ɛ"].as_slice()));
        assert_eq!(sounds("qingyue"), None);
    }

    #[test]
    fn only_spellings_the_language_has_are_syllables() {
        assert!(
            ["yue", "zhuang", "e", "lv", "qiong"]
                .into_iter()
                .all(is_syllable)
        );
        assert!(
            !["so", "go", "fun", "tin", "wong", ""]
                .into_iter()
                .any(is_syllable)
        );
        assert!(
            ["nangong", "qingyue", "xian"]
                .into_iter()
                .all(is_spelled_in_syllables)
        );
        assert!(
            !["hello", "nangongs", "épée"]
                .into_iter()
                .any(is_spelled_in_syllables)
        );
        assert!(SYLLABLES.iter().all(|word| word.len() <= LONGEST_SYLLABLE));
        assert!(SYLLABLES.is_sorted());
        assert!(SYLLABLES.iter().all(|word| sounds(word).is_some()));
    }
}
