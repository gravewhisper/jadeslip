use super::*;

fn names_in(parts: &[(&str, usize)]) -> Vec<SplitName> {
    let mut counts = Counts::default();
    for (ix, (text, times)) in parts.iter().enumerate() {
        for _ in 0..*times {
            counts.add(ChapterIx(ix as u32), text);
        }
    }
    judge(&counts)
}

fn only(parts: &[(&str, usize)]) -> SplitName {
    let mut names = names_in(parts);
    assert_eq!(names.len(), 1, "{names:?}");
    names.remove(0)
}

fn spelled(name: &SplitName) -> Vec<&str> {
    name.spellings
        .iter()
        .map(|spelling| spelling.name.as_str())
        .collect()
}

fn joined_text(text: &str, swaps: &[(&str, &str)]) -> String {
    let swaps = swaps
        .iter()
        .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
        .collect();
    let mut out = text.to_owned();
    for (at, to) in swaps_in(text, &swaps).into_iter().rev() {
        out.replace_range(at, &to);
    }
    out
}

#[test]
fn a_name_the_book_also_writes_joined_is_sure() {
    let name = only(&[
        ("Then Xia Qing Yue's sword fell. Xia Qing Yue, smiling.", 3),
        ("Xia Qingyue left.", 1),
    ]);
    assert_eq!((name.count, name.joined, name.tier), (6, 1, NameTier::Sure));
    assert_eq!(spelled(&name), ["Xia Qingyue"]);
    assert_eq!(
        name.reasons,
        [NameReason::Joined {
            name: "Xia Qingyue".to_owned(),
            count: 1
        }]
    );
    assert_eq!(name.first.before, "Then ");
    assert_eq!(name.first.matched, "Xia Qing Yue");
}

#[test]
fn evidence_for_the_surname_makes_a_name_likely() {
    let likely = |extra: &str| {
        let found = names_in(&[("Jun Mo Xie ran.", 5), (extra, 2)]);
        let name = found.iter().find(|name| name.split == "Jun Mo Xie");
        (name.unwrap().tier, name.unwrap().reasons.clone())
    };
    let named = "Jun".to_owned();
    assert_eq!(likely("Nothing here."), (NameTier::Pattern, vec![]));
    assert_eq!(
        likely("The Jun family."),
        (
            NameTier::Likely,
            vec![NameReason::Clan {
                name: named.clone(),
                count: 2
            }]
        )
    );
    assert_eq!(
        likely("Young Master Jun!"),
        (
            NameTier::Likely,
            vec![NameReason::Titled {
                name: named.clone(),
                count: 2
            }]
        )
    );
    assert_eq!(
        likely("Jun Wu Yi. Jun Wu Yi. Jun Wu Yi."),
        (
            NameTier::Likely,
            vec![NameReason::Others {
                surname: named,
                count: 1
            }]
        )
    );
    assert_eq!(
        likely("So Mo Xie ran."),
        (
            NameTier::Likely,
            vec![NameReason::Alone {
                name: "Mo Xie".to_owned(),
                count: 2
            }]
        )
    );
}

#[test]
fn a_given_name_used_alone_joins_too() {
    let name = only(&[("Jun Mo Xie. Then Mo Xie ran.", 5)]);
    assert_eq!(
        name.swaps(&name.spellings[0]),
        [("Jun Mo Xie", "Jun Moxie"), ("Mo Xie", "Moxie")].map(|(from, to)| NameSwap {
            from: from.to_owned(),
            to: to.to_owned()
        })
    );
}

#[test]
fn an_apostrophe_parts_a_vowel() {
    assert_eq!(join(&["Xue", "Er"], '\''), "Xue'er");
    assert_eq!(join(&["Chang", "E"], '\u{2019}'), "Chang\u{2019}e");
    assert_eq!(join(&["Qing", "Yue"], '\''), "Qingyue");
    assert_eq!(
        spelled(&only(&[("Feng Xue Er\u{2019}s horse.", 5)])),
        ["Feng Xue\u{2019}er"]
    );
}

#[test]
fn common_words_only_block_the_start_of_a_run() {
    assert!(names_in(&[("You Can Die.", 9), ("Man Gu Zhu.", 9), ("A Li Na.", 9)]).is_empty());
    assert!(
        names_in(&[
            ("Lin Feng. Lin Feng.", 9),
            ("Wong Tai Man.", 9),
            ("Ho Man Tin.", 9)
        ])
        .is_empty()
    );
    assert_eq!(only(&[("Luo Xin Ran.", 5)]).split, "Luo Xin Ran");
    assert_eq!(only(&[("Chi Xuan Wu Hen.", 5)]).tier, NameTier::Look);
    assert_eq!(
        joined_text("Can Xia Qing Yue win?", &[("Xia Qing Yue", "Xia Qingyue")]),
        "Can Xia Qingyue win?"
    );
}

#[test]
fn a_two_syllable_surname_needs_the_book_behind_it() {
    let unsure = only(&[("Zhong Li Dun.", 5)]);
    assert_eq!(unsure.tier, NameTier::Look);
    assert_eq!(spelled(&unsure), ["Zhongli Dun", "Zhong Lidun"]);
    let settled = only(&[("Zhong Li Dun.", 5), ("The Zhongli Clan.", 2)]);
    assert_eq!(settled.tier, NameTier::Likely);
    let other = only(&[("Zhong Li Dun.", 5), ("Zhong Lidun.", 2)]);
    assert_eq!(other.tier, NameTier::Sure);
    assert_eq!(spelled(&other)[0], "Zhong Lidun");
    assert_eq!(
        spelled(&only(&[("Ai Xin Jue Luo Hao.", 5)])),
        ["Aixinjueluo Hao"]
    );
}

#[test]
fn doubtful_names_need_a_look() {
    let flags = |parts: &[(&str, usize)], split: &str| {
        let names = names_in(parts);
        let name = names.into_iter().find(|name| name.split == split).unwrap();
        assert_eq!(name.tier, NameTier::Look);
        name.flags
    };
    assert_eq!(
        flags(&[("Di Wei Ge Wu.", 5)], "Di Wei Ge Wu"),
        [NameReason::Syllables { count: 4 }]
    );
    assert_eq!(
        flags(&[("Emperor Bai Yu Lang.", 5)], "Bai Yu Lang"),
        [NameReason::AfterTitle {
            title: "Emperor".to_owned()
        }]
    );
    assert_eq!(
        flags(
            &[("The Yang Gang. Join the Tian Yang Gang.", 5)],
            "Tian Yang Gang"
        ),
        [NameReason::AfterThe]
    );
    assert_eq!(
        flags(&[("Xiao Yu Lang.", 5)], "Xiao Yu Lang"),
        [NameReason::Nickname {
            word: "Xiao".to_owned()
        }]
    );
    assert_eq!(
        flags(&[("Han Yin Xue.", 5), ("Han Ying Xue.", 50)], "Han Yin Xue"),
        [NameReason::Typo {
            name: "Han Ying Xue".to_owned(),
            count: 50
        }]
    );
}

#[test]
fn a_hero_known_by_two_words_keeps_them() {
    let name = only(&[("Dan Chen Xiang.", 5), ("Chen Xiang.", 50)]);
    assert_eq!(name.tier, NameTier::Look);
    assert_eq!(
        name.flags,
        [NameReason::KnownAs {
            name: "Chen Xiang".to_owned(),
            count: 50
        }]
    );
    assert_eq!(name.spellings[0].alone, None);
}

#[test]
fn a_two_word_clan_keeps_its_spelling() {
    let clan = ("The Gu Yue Clan. Gu Yue Village.", 3);
    let name = only(&[clan, ("Gu Yue Qing Shu. Qing Shu.", 5)]);
    assert_eq!(name.tier, NameTier::Look);
    assert_eq!(spelled(&name), ["Gu Yue Qingshu", "Guyue Qingshu"]);
    assert_eq!(name.spellings[0].alone.as_ref().unwrap().joined, "Qingshu");
    let left = |parts: &[(&str, usize)]| {
        let name = only(parts);
        assert_eq!(name.tier, NameTier::Left);
        name.reasons
    };
    assert_eq!(
        left(&[clan, ("Gu Yue Bo.", 5)]),
        [NameReason::OneSyllable {
            clan: "Gu Yue".to_owned(),
            count: 3
        }]
    );
    assert_eq!(
        left(&[clan, ("Gu Yue Mo Chen.", 5), ("The Mo family branch.", 2)]),
        [NameReason::Branch {
            clan: "Gu Yue".to_owned(),
            branch: "Mo".to_owned(),
            count: 2
        }]
    );
}

#[test]
fn sounds_pills_and_places_are_left_alone() {
    let reason = |text: &str| {
        let name = only(&[(text, 5)]);
        assert_eq!(name.tier, NameTier::Left);
        assert!(name.spellings.is_empty());
        name.reasons[0].clone()
    };
    assert_eq!(reason("Hei Hei Hei!"), NameReason::Repeated);
    assert_eq!(reason("Qi Shen Dan."), NameReason::Pill);
    assert_eq!(
        reason("Yuan Shi Tao School."),
        NameReason::Thing {
            word: "School".to_owned()
        }
    );
}

#[test]
fn joining_touches_only_the_whole_name() {
    let swaps = [("Jun Mo Xie", "Jun Moxie"), ("Mo Xie", "Moxie")];
    let text = "Jun Mo Xie\u{2019}s Mo Xie, Zhang Mo Xie, Mo Xie Sect, Mo Xie'er, \
                Jun Mo Xie-er, Jun\nMo Xie Er, JUN MO XIE, mo xie, Jun\u{a0}Mo Xie.";
    assert_eq!(
        joined_text(text, &swaps),
        "Jun Moxie\u{2019}s Moxie, Zhang Mo Xie, Mo Xie Sect, Mo Xie'er, \
         Jun Mo Xie-er, Jun\nMo Xie Er, JUN MO XIE, mo xie, Jun Moxie."
    );
}

#[test]
fn a_namesake_far_from_the_full_name_is_left_alone() {
    let mut counts = Counts::default();
    for ix in 0..5 {
        counts.add(ChapterIx(ix), "Lu Zhong Tian ran. The Lu Clan.");
        counts.add(ChapterIx(ix + 500), "Zhong Tian sat. Zhong Tian.");
    }
    let name = judge(&counts).remove(0);
    assert_eq!(name.spellings[0].alone, None);
    assert_eq!(
        name.reasons,
        [NameReason::Clan {
            name: "Lu".to_owned(),
            count: 5
        }]
    );
}

#[test]
fn a_longer_title_is_not_a_given_name_used_alone() {
    let swaps = [("Feng Chen", "Fengchen")];
    let text = "His Feng Chen Curse, a Divine Feng Chen, Brother Feng Chen. Even Feng Chen ran.";
    assert_eq!(
        joined_text(text, &swaps),
        "His Feng Chen Curse, a Divine Feng Chen, Brother Fengchen. Even Fengchen ran."
    );
}

#[test]
fn a_long_surname_the_book_joins_wins_over_its_split_clan() {
    let name = only(&[("Mu Rong Ling. The Mu Rong Clan.", 5), ("Murong Ling.", 2)]);
    assert_eq!(
        (name.tier, spelled(&name)[0]),
        (NameTier::Sure, "Murong Ling")
    );
}
