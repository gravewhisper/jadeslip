use super::*;
use crate::Original;

type Entries = BTreeMap<String, Vec<u8>>;

impl Scratch {
    fn open_as(&self, original: Original) -> Book {
        Book::open_with(
            &self.book_path(),
            &self.data(),
            DEFAULT_LIMITS,
            original,
            |_| KEY,
        )
        .unwrap()
    }
}

fn differing(left: &Entries, right: &Entries) -> Vec<String> {
    left.keys()
        .chain(right.keys())
        .filter(|name| left.get(*name) != right.get(*name))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn assert_same(left: &Entries, right: &Entries, label: &str) {
    let differ = differing(left, right);
    assert!(differ.is_empty(), "{label}: entries differ {differ:?}");
}

struct Journey {
    points: Vec<(PointId, Entries)>,
}

impl Journey {
    fn new() -> Journey {
        Journey { points: Vec::new() }
    }

    fn save(&mut self, scratch: &Scratch, book: &Book, edit: impl FnOnce(&Book)) {
        let before = entries_of(&scratch.book_path());
        edit(book);
        let newest = book.history().unwrap()[0].id;
        self.points.push((newest, before));
    }

    fn snapshot(&mut self, scratch: &Scratch, book: &Book, name: &str) {
        let id = book.take_snapshot(name).unwrap();
        self.points.push((id, entries_of(&scratch.book_path())));
    }

    fn assert_every_point_restores(&self, scratch: &Scratch, book: &Book, label: &str) {
        for (ix, (id, expected)) in self.points.iter().enumerate().rev() {
            book.restore_point(*id, RevertTarget::WholeBook)
                .unwrap_or_else(|error| panic!("{label}: point {ix} {error:?}"));
            assert_same(
                &entries_of(&scratch.book_path()),
                expected,
                &format!("{label}: point {ix}"),
            );
        }
        for (ix, (id, expected)) in self.points.iter().enumerate() {
            book.restore_point(*id, RevertTarget::WholeBook)
                .unwrap_or_else(|error| panic!("{label}: point {ix} again {error:?}"));
            assert_same(
                &entries_of(&scratch.book_path()),
                expected,
                &format!("{label}: point {ix} again"),
            );
        }
    }
}

fn retitle_every_chapter(book: &Book, marker: &str) {
    let entries = editable_chapters(&book.read())
        .into_iter()
        .map(|chapter| NewEntry::deflate(chapter.name, &with_marker(&chapter.bytes, marker)))
        .collect();
    book.save_entries(entries).unwrap();
}

fn walk(scratch: &Scratch, book: &Book) -> Journey {
    let mut journey = Journey::new();
    journey.snapshot(scratch, book, "start");
    for (round, marker) in ["QQQONE", "QQQTWO", "QQQTHREE"].into_iter().enumerate() {
        journey.save(scratch, book, |book| edit_chapter(book, 0, marker));
        journey.save(scratch, book, |book| {
            edit_chapter(book, round % 2 + 1, marker)
        });
    }
    journey.save(scratch, book, |book| retitle_every_chapter(book, "QQQALL"));
    journey.snapshot(scratch, book, "after all");
    journey.save(scratch, book, |book| edit_chapter(book, 0, "QQQLAST"));
    journey
}

#[test]
fn every_point_restores_exactly_when_saves_keep_deltas_against_the_book() {
    let mut logs = Vec::new();
    for original in [Original::Copy, Original::FromHistory] {
        let scratch = Scratch::new("history-only-journey");
        scratch.place(&fixture(SMALL));
        let book = scratch.open_as(original);
        let journey = walk(&scratch, &book);
        logs.push(history_len(&scratch));
        journey.assert_every_point_restores(&scratch, &book, &format!("{original:?}"));
        drop(book);
        let reopened = scratch.open_as(original);
        journey.assert_every_point_restores(&scratch, &reopened, &format!("{original:?} reopened"));
    }
    assert!(
        logs[1] * 2 < logs[0],
        "deltas are not smaller than whole copies: {logs:?}"
    );
}

#[test]
fn a_save_whose_history_cannot_be_written_is_refused_and_the_book_is_left_alone() {
    for step in [
        Step::HistoryWriting,
        Step::HistoryWritten,
        Step::HistorySynced,
    ] {
        let scratch = Scratch::new("history-only-refused");
        let path = scratch.place(&fixture(SMALL));
        let book = scratch.open_as(Original::FromHistory);
        edit_first_chapter(&book, "QQQKEPT");
        let before = fs::read(&path).unwrap();
        let points = book.history().unwrap().len();
        fail_at(step);
        let target = first_document(&book.read());
        let entry = NewEntry::deflate(target.name.clone(), &with_marker(&target.bytes, "QQQNOT"));
        let error = book.save_entries(vec![entry]).unwrap_err();
        install(|_| Ok(()));
        assert!(matches!(error, Error::SaveFailed(_)), "{step:?} {error:?}");
        assert!(error.user_message().contains("history"), "{step:?}");
        assert_eq!(fs::read(&path).unwrap(), before, "{step:?}");
        assert_eq!(scratch.stray_temps(), 0, "{step:?}");
        assert_eq!(book.history().unwrap().len(), points, "{step:?}");
        edit_first_chapter(&book, "QQQRETRY");
        assert_eq!(book.history().unwrap().len(), points + 1, "{step:?}");
        let oldest = book.history().unwrap().pop().unwrap();
        book.restore_point(oldest.id, RevertTarget::WholeBook)
            .unwrap();
        assert_eq!(
            entries_of(&path),
            entries_of(&fixture(SMALL)),
            "{step:?}: the original is not reachable"
        );
    }
}

#[test]
fn pruning_keeps_every_kept_point_restoring_through_chains_that_end_at_the_book() {
    let scratch = Scratch::new("history-only-prune");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let journey = walk(&scratch, &book);
    let kept: Vec<(PointId, Entries)> = journey
        .points
        .iter()
        .filter(|(id, _)| [named_id(&book, "start"), named_id(&book, "after all")].contains(id))
        .cloned()
        .collect();
    let pruned = book.prune_history(later_than_now(), false).unwrap();
    assert!(pruned.points > 0);
    assert!(pruned.bytes_after < pruned.bytes_before);
    drop(book);
    let book = scratch.open_as(Original::FromHistory);
    Journey { points: kept }.assert_every_point_restores(&scratch, &book, "pruned");
}

fn other_copy(scratch: &Scratch, marker: &str) -> (Scratch, PathBuf) {
    let elsewhere = Scratch::new("history-only-elsewhere");
    fs::copy(scratch.book_path(), elsewhere.book_path()).unwrap();
    let book = elsewhere.open();
    edit_chapter(&book, 0, marker);
    edit_chapter(&book, 2, marker);
    drop(book);
    let incoming = scratch.0.join("books/incoming.epub");
    fs::copy(elsewhere.book_path(), &incoming).unwrap();
    (elsewhere, incoming)
}

#[test]
fn a_copy_put_in_place_by_replace_with_keeps_every_point_restoring() {
    let scratch = Scratch::new("history-only-swap");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let mut journey = walk(&scratch, &book);
    let (elsewhere, incoming) = other_copy(&scratch, "QQQSYNCED");
    let before = entries_of(&scratch.book_path());
    let points = book.history().unwrap().len();
    book.replace_with(&incoming).unwrap();
    assert!(!incoming.exists());
    assert_same(
        &entries_of(&scratch.book_path()),
        &entries_of(&elsewhere.book_path()),
        "the new copy",
    );
    let listed = book.history().unwrap();
    assert_eq!(listed.len(), points + 1);
    let swap = listed[0].id;
    assert!(book.history_changes(swap).unwrap().complete);
    journey.points.push((swap, before));
    edit_chapter(&book, 1, "QQQAFTER");
    journey.assert_every_point_restores(&scratch, &book, "swapped");
    drop(book);
    let book = scratch.open_as(Original::FromHistory);
    journey.assert_every_point_restores(&scratch, &book, "swapped and reopened");
}

#[test]
fn a_crash_between_keeping_the_outgoing_copy_and_the_swap_is_finished_by_the_next_call() {
    let scratch = Scratch::new("history-only-swap-crash");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let mut journey = walk(&scratch, &book);
    let points = book.history().unwrap().len();
    drop(book);
    let (elsewhere, incoming) = other_copy(&scratch, "QQQSYNCED");
    let before = entries_of(&scratch.book_path());
    let replace = || {
        crate::storage::replace_book(
            &scratch.data(),
            KEY,
            &scratch.book_path(),
            &incoming,
            Original::FromHistory,
        )
    };
    fail_at(Step::OutgoingKept);
    let failed = replace();
    install(|_| Ok(()));
    assert!(failed.is_err());
    assert_same(
        &entries_of(&scratch.book_path()),
        &before,
        "the book before the swap",
    );
    assert_eq!(
        scratch
            .open_as(Original::FromHistory)
            .history()
            .unwrap()
            .len(),
        points
    );
    let log = history_len(&scratch);
    replace().unwrap();
    assert_eq!(history_len(&scratch), log, "the outgoing copy is kept once");
    assert_same(
        &entries_of(&scratch.book_path()),
        &entries_of(&elsewhere.book_path()),
        "the new copy",
    );
    let book = scratch.open_as(Original::FromHistory);
    let listed = book.history().unwrap();
    assert_eq!(listed.len(), points + 1);
    assert!(book.history_changes(listed[0].id).unwrap().complete);
    journey.points.push((listed[0].id, before));
    journey.assert_every_point_restores(&scratch, &book, "swapped after the crash");
}

#[test]
fn an_outside_write_while_the_outgoing_copy_is_kept_stops_the_swap() {
    let scratch = Scratch::new("history-only-swap-outside");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    walk(&scratch, &book);
    let (_elsewhere, incoming) = other_copy(&scratch, "QQQSYNCED");
    let path = scratch.book_path();
    install(move |step| {
        if step == Step::OutgoingKept {
            let mut bytes = fs::read(&path)?;
            bytes.push(0);
            fs::write(&path, bytes)?;
        }
        Ok(())
    });
    let refused = book.replace_with(&incoming);
    install(|_| Ok(()));
    assert!(matches!(refused, Err(Error::ChangedOnDisk)));
    assert!(incoming.exists());
    assert_eq!(fs::read(scratch.book_path()).unwrap().last(), Some(&0));
}

#[test]
fn a_swap_keeps_the_original_backup_and_its_ledger_with_a_copy() {
    let scratch = Scratch::new("copy-swap-ledger");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::Copy);
    edit_chapter(&book, 1, "QQQFIRST");
    let (_elsewhere, incoming) = other_copy(&scratch, "QQQSYNCED");
    book.replace_with(&incoming).unwrap();
    drop(book);
    let book = scratch.open_as(Original::Copy);
    assert!(matches!(
        book.backup_status().unwrap(),
        BackupStatus::Valid { .. }
    ));
    book.revert(RevertTarget::WholeBook).unwrap();
    assert_same(
        &entries_of(&scratch.book_path()),
        &entries_of(&fixture(SMALL)),
        "the original",
    );
}

#[test]
fn a_copy_swapped_in_without_warning_fails_point_by_point_and_never_writes_wrong_text() {
    let scratch = Scratch::new("history-only-foreign");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let journey = walk(&scratch, &book);
    drop(book);
    let fits = || crate::storage::history_fits(&scratch.data(), KEY, &scratch.book_path()).unwrap();
    assert!(fits());
    let (_elsewhere, incoming) = other_copy(&scratch, "QQQFOREIGN");
    fs::rename(&incoming, scratch.book_path()).unwrap();
    assert!(!fits());
    let book = scratch.open_as(Original::FromHistory);
    let mut refused = 0;
    for (id, expected) in &journey.points {
        let before = entries_of(&scratch.book_path());
        match book.restore_point(*id, RevertTarget::WholeBook) {
            Ok(_) => {
                let now = entries_of(&scratch.book_path());
                for name in differing(&now, &before) {
                    assert_eq!(
                        now.get(&name),
                        expected.get(&name),
                        "{name} was restored to text it never had"
                    );
                }
            }
            Err(_) => {
                refused += 1;
                assert_same(
                    &entries_of(&scratch.book_path()),
                    &before,
                    "a refused restore",
                );
            }
        }
    }
    assert!(refused > 0);
}

#[test]
fn a_real_kill_at_every_step_of_a_history_only_save_leaves_a_restorable_book() {
    let source = fs::read(fixture(SMALL)).unwrap();
    let probe = Scratch::new("history-only-trace");
    fs::write(probe.book_path(), &source).unwrap();
    let book = probe.open_as(Original::FromHistory);
    edit_first_chapter(&book, "QQQFIRST");
    let after_first = fs::read(probe.book_path()).unwrap();
    let trace = recording();
    edit_first_chapter(&book, "QQQSECOND");
    install(|_| Ok(()));
    let after_second = fs::read(probe.book_path()).unwrap();
    let steps = trace.lock().unwrap().clone();
    drop(book);
    assert!(steps.contains(&Step::BookRenamed));
    for step in steps {
        let name = step_name(step);
        let scratch = Scratch::new("history-only-kill");
        fs::write(scratch.book_path(), &source).unwrap();
        let book = scratch.open_as(Original::FromHistory);
        edit_first_chapter(&book, "QQQFIRST");
        drop(book);
        let mut child = spawn_child_as(&scratch, &name, "QQQSECOND", "history");
        kill_when_at_sentinel(&scratch, &mut child, &name);
        let on_disk = fs::read(scratch.book_path()).unwrap();
        assert!(
            on_disk == after_first || on_disk == after_second,
            "{name}: the book is neither the old nor the new file"
        );
        let book = scratch.open_as(Original::FromHistory);
        assert_eq!(scratch.stray_temps(), 0, "{name}");
        let points = book.history().unwrap();
        let oldest = points.last().unwrap().id;
        assert_eq!(book.original_point().unwrap(), Some(oldest), "{name}");
        book.restore_point(oldest, RevertTarget::WholeBook)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(
            entries_of(&scratch.book_path()),
            entries_of(&fixture(SMALL)),
            "{name}: the original is not reachable"
        );
        if on_disk == after_second {
            let second = points[0].id;
            book.restore_point(second, RevertTarget::WholeBook).unwrap();
            assert_same(
                &entries_of(&scratch.book_path()),
                &entries_from(&after_first),
                &name,
            );
        }
    }
}

fn entries_from(bytes: &[u8]) -> Entries {
    let scratch = Scratch::new("history-only-entries");
    fs::write(scratch.book_path(), bytes).unwrap();
    entries_of(&scratch.book_path())
}

fn copies_in(scratch: &Scratch) -> usize {
    fs::read_dir(scratch.data().join(format!("books/{:032x}/backups", KEY.0)))
        .map(|dirs| {
            dirs.filter_map(Result::ok)
                .filter(|dir| dir.path().join("book.epub").is_file())
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn without_a_copy_put_back_the_original_restores_the_oldest_point() {
    let scratch = Scratch::new("history-only-original");
    let path = scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    assert!(matches!(book.backup_status().unwrap(), BackupStatus::None));
    assert_eq!(
        book.revert(RevertTarget::WholeBook)
            .unwrap()
            .entries_rewritten,
        0
    );
    walk(&scratch, &book);
    assert_eq!(copies_in(&scratch), 0);
    assert!(matches!(
        book.backup_status().unwrap(),
        BackupStatus::Valid { .. }
    ));
    assert!(!book.revert_list().unwrap().is_empty());
    book.revert(RevertTarget::WholeBook).unwrap();
    assert_same(
        &entries_of(&path),
        &entries_of(&fixture(SMALL)),
        "the original",
    );
    assert!(book.revert_list().unwrap().is_empty());
    edit_chapter(&book, 1, "QQQAGAIN");
    let chapter = editable_chapters(&book.read())[1].name.clone();
    book.revert(RevertTarget::Chapter(chapter)).unwrap();
    assert_same(
        &entries_of(&path),
        &entries_of(&fixture(SMALL)),
        "one chapter",
    );
    assert_eq!(copies_in(&scratch), 0);
}

#[test]
fn pruning_without_a_copy_keeps_the_oldest_point_and_folds_the_rest_into_it() {
    for original in [Original::Copy, Original::FromHistory] {
        let scratch = Scratch::new("history-only-prune-oldest");
        scratch.place(&fixture(SMALL));
        let book = scratch.open_as(original);
        for marker in ["QQQONE", "QQQTWO", "QQQTHREE", "QQQFOUR"] {
            edit_chapter(&book, 0, marker);
            edit_chapter(&book, 1, marker);
        }
        let pruned = book.prune_history(later_than_now(), false).unwrap();
        assert!(pruned.points > 0, "{original:?}");
        drop(book);
        let book = scratch.open_as(original);
        let oldest = book.history().unwrap().pop().unwrap();
        book.restore_point(oldest.id, RevertTarget::WholeBook)
            .unwrap();
        let restored = entries_of(&scratch.book_path());
        let reached = differing(&restored, &entries_of(&fixture(SMALL))).is_empty();
        assert_eq!(reached, original == Original::FromHistory, "{original:?}");
    }
}

#[test]
fn a_damaged_version_is_named_and_nothing_is_written() {
    let scratch = Scratch::new("history-only-damaged");
    let path = scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let target = editable_chapters(&book.read())[0].name.clone();
    edit_chapter(&book, 0, "QQQONE");
    drop(book);
    let log = scratch
        .data()
        .join(format!("books/{:032x}/history/log", KEY.0));
    let mut bytes = fs::read(&log).unwrap();
    assert_eq!(&bytes[..4], b"JSH1");
    bytes[20] ^= 0xff;
    fs::write(&log, bytes).unwrap();
    let before = fs::read(&path).unwrap();
    let book = scratch.open_as(Original::FromHistory);
    let error = book.revert(RevertTarget::WholeBook).unwrap_err();
    assert!(error.user_message().contains(target.as_str()), "{error:?}");
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(scratch.stray_temps(), 0);
}

#[test]
fn an_old_copy_is_released_only_when_the_oldest_point_rebuilds_it() {
    let scratch = Scratch::new("history-only-release");
    let path = scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::Copy);
    edit_chapter(&book, 0, "QQQONE");
    edit_chapter(&book, 1, "QQQTWO");
    drop(book);
    assert_eq!(copies_in(&scratch), 1);
    let book = scratch.open_as(Original::FromHistory);
    assert!(book.release_original_copy().unwrap() > 0);
    assert_eq!(copies_in(&scratch), 0);
    book.revert(RevertTarget::WholeBook).unwrap();
    assert_same(&entries_of(&path), &entries_of(&fixture(SMALL)), "released");

    let scratch = Scratch::new("history-only-keep-copy");
    scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::Copy);
    for marker in ["QQQONE", "QQQTWO", "QQQTHREE"] {
        edit_chapter(&book, 0, marker);
    }
    book.prune_history(later_than_now(), false).unwrap();
    drop(book);
    let released =
        crate::storage::release_original_copy(&scratch.data(), KEY, &scratch.book_path()).unwrap();
    assert_eq!(released, 0);
    assert_eq!(copies_in(&scratch), 1);
}

#[test]
fn a_whole_book_put_back_rebuilds_thousands_of_chapters_exactly() {
    let scratch = Scratch::new("history-only-thousands");
    let path = scratch.place(&fixture("large-h1-p"));
    let book = scratch.open_as(Original::FromHistory);
    let chapters = editable_chapters(&book.read()).len();
    assert!(chapters >= 6000);
    retitle_every_chapter(&book, "QQQALL");
    let report = book.revert(RevertTarget::WholeBook).unwrap();
    assert_eq!(report.entries_rewritten as usize, chapters);
    assert_same(
        &entries_of(&path),
        &entries_of(&fixture("large-h1-p")),
        "the original",
    );
}

#[test]
fn a_damaged_version_among_thousands_is_named_and_nothing_is_written() {
    let scratch = Scratch::new("history-only-thousands-damaged");
    let path = scratch.place(&fixture("large-h1-p"));
    let book = scratch.open_as(Original::FromHistory);
    retitle_every_chapter(&book, "QQQALL");
    drop(book);
    let log = scratch
        .data()
        .join(format!("books/{:032x}/history/log", KEY.0));
    let mut bytes = fs::read(&log).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::write(&log, bytes).unwrap();
    let before = fs::read(&path).unwrap();
    let book = scratch.open_as(Original::FromHistory);
    let error = book.revert(RevertTarget::WholeBook).unwrap_err();
    assert!(
        error
            .user_message()
            .ends_with("is damaged, so nothing was restored."),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(scratch.stray_temps(), 0);
}

fn record_frames(scratch: &Scratch) -> Vec<usize> {
    let bytes = fs::read(history_log(scratch)).unwrap();
    let mut at = 0;
    let mut records = Vec::new();
    while at + 13 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at + 5..at + 9].try_into().unwrap()) as usize;
        if bytes[at + 4] == 2 {
            records.push(at + 13);
        }
        at += 13 + len;
    }
    records
}

fn damage_record(scratch: &Scratch, which: usize) {
    let body = record_frames(scratch)[which];
    let mut bytes = fs::read(history_log(scratch)).unwrap();
    bytes[body] ^= 0xff;
    fs::write(history_log(scratch), bytes).unwrap();
}

fn assert_damage_reported(book: &Book, label: &str) {
    assert!(
        matches!(book.backup_status(), Ok(BackupStatus::HistoryDamaged)),
        "{label}"
    );
    assert!(
        matches!(book.original_point(), Err(Error::HistoryDamaged)),
        "{label}"
    );
    assert!(
        matches!(book.revert_list(), Err(Error::HistoryDamaged)),
        "{label}"
    );
    assert!(
        matches!(
            book.revert(RevertTarget::WholeBook),
            Err(Error::HistoryDamaged)
        ),
        "{label}"
    );
    let chapter = editable_chapters(&book.read())[0].name.clone();
    assert!(
        matches!(
            book.revert(RevertTarget::Chapter(chapter)),
            Err(Error::HistoryDamaged)
        ),
        "{label}"
    );
}

#[test]
fn a_damaged_point_is_reported_and_never_puts_back_a_later_point() {
    for (which, saves) in [(0, 3), (1, 3), (2, 3), (0, 1)] {
        let label = format!("point {which} of {saves}");
        let scratch = Scratch::new("history-only-lost-point");
        let path = scratch.place(&fixture(SMALL));
        let book = scratch.open_as(Original::FromHistory);
        for (round, marker) in ["QQQONE", "QQQTWO", "QQQTHREE"]
            .into_iter()
            .take(saves)
            .enumerate()
        {
            edit_chapter(&book, round % 2, marker);
        }
        let oldest = book.history().unwrap().pop().unwrap().id;
        assert_eq!(book.original_point().unwrap(), Some(oldest), "{label}");
        drop(book);
        damage_record(&scratch, which);
        let before = fs::read(&path).unwrap();
        let book = scratch.open_as(Original::FromHistory);
        assert_eq!(book.history().unwrap().len(), saves - 1, "{label}");
        assert_damage_reported(&book, &label);
        assert_eq!(fs::read(&path).unwrap(), before, "{label}");
        edit_chapter(&book, 1, "QQQAFTER");
        drop(book);
        assert_damage_reported(
            &scratch.open_as(Original::FromHistory),
            &format!("{label}, after another save"),
        );
    }
}

#[test]
fn a_damaged_record_of_a_save_that_never_landed_is_not_reported() {
    let scratch = Scratch::new("history-only-lost-unlanded");
    let path = scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    edit_chapter(&book, 0, "QQQONE");
    fail_at(Step::StampRechecked);
    let target = editable_chapters(&book.read()).swap_remove(1);
    let entry = NewEntry::deflate(target.name, &with_marker(&target.bytes, "QQQNEVER"));
    assert!(book.save_entries(vec![entry]).is_err());
    install(|_| Ok(()));
    edit_chapter(&book, 1, "QQQTWO");
    drop(book);
    assert_eq!(record_frames(&scratch).len(), 3);
    damage_record(&scratch, 1);
    let book = scratch.open_as(Original::FromHistory);
    assert!(book.original_point().unwrap().is_some());
    book.revert(RevertTarget::WholeBook).unwrap();
    assert_same(&entries_of(&path), &entries_of(&fixture(SMALL)), "put back");
}

#[test]
fn a_damaged_record_of_a_swap_before_any_save_is_reported() {
    let scratch = Scratch::new("history-only-lost-swap");
    let path = scratch.place(&fixture(SMALL));
    let book = scratch.open_as(Original::FromHistory);
    let (_elsewhere, incoming) = other_copy(&scratch, "QQQSYNCED");
    book.replace_with(&incoming).unwrap();
    assert!(book.original_point().unwrap().is_some());
    drop(book);
    damage_record(&scratch, 0);
    let before = fs::read(&path).unwrap();
    let book = scratch.open_as(Original::FromHistory);
    assert!(book.history().unwrap().is_empty());
    assert_damage_reported(&book, "swap");
    assert_eq!(fs::read(&path).unwrap(), before);
    edit_chapter(&book, 1, "QQQAFTER");
    drop(book);
    assert_damage_reported(
        &scratch.open_as(Original::FromHistory),
        "swap, after a save",
    );
}
