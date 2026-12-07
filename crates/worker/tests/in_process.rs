#[path = "../../core/tests/common/mod.rs"]
mod common;

use common::{fixture, scratch, tiny_book};
use jadeslip_core::{
    Book, BookKey, CancelToken, Case, DEFAULT_LIMITS, Error, Extracted, FancyEngine, Hit,
    InProcessEngine, Query, Reader, RegexRunner, ReplacePreview, ReplaceRequest, SearchEnd,
    SearchEvent, SearchOptions, SearchScope,
};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const RUNAWAY: &str = r"^(\w+\s?)*$\1";

fn generous() -> SearchOptions {
    SearchOptions {
        max_hits: u32::MAX,
        chapter_deadline: Duration::from_secs(60),
        book_deadline: Duration::MAX,
        ..SearchOptions::default()
    }
}

fn workers(base: SearchOptions) -> SearchOptions {
    SearchOptions {
        regex: Some(RegexRunner::Workers(PathBuf::from(env!(
            "CARGO_BIN_EXE_jadeslip-worker"
        )))),
        ..base
    }
}

fn in_process(base: SearchOptions) -> SearchOptions {
    SearchOptions {
        regex: Some(RegexRunner::InProcess(InProcessEngine::new::<FancyEngine>())),
        ..base
    }
}

fn regex(pattern: &str, case: Case) -> Query {
    Query::Regex {
        pattern: pattern.to_owned(),
        case,
    }
}

fn real_books() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/real");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default();
    paths.retain(|path| path.extension().is_some_and(|ext| ext == "epub"));
    paths.sort();
    paths
}

fn compared_books() -> Vec<PathBuf> {
    let mut books = vec![fixture("toc-ncx-only")];
    books.extend(real_books());
    books
}

fn name_of(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}

fn open_copy(source: &Path, label: &str) -> (Book, PathBuf) {
    let dir = scratch(&format!("in-process-{label}"));
    let copy = dir.join("book.epub");
    fs::write(&copy, fs::read(source).unwrap()).unwrap();
    let book = Book::open(&copy, &dir.join("data"), BookKey(11), DEFAULT_LIMITS).unwrap();
    (book, copy)
}

fn tiny(label: &str, chapters: &[&str]) -> Book {
    let dir = scratch(&format!("in-process-{label}"));
    let path = dir.join("book.epub");
    tiny_book(&path, chapters);
    Book::open(&path, &dir.join("data"), BookKey(12), DEFAULT_LIMITS).unwrap()
}

fn search(
    book: &Book,
    query: &Query,
    options: &SearchOptions,
) -> (BTreeMap<u32, Vec<Hit>>, SearchEnd) {
    let mut found: BTreeMap<u32, Vec<Hit>> = BTreeMap::new();
    let end = book.search(
        query,
        SearchScope::Whole,
        options,
        &CancelToken::default(),
        &mut |event| {
            if let SearchEvent::Hits { chapter, hits, .. } = event {
                found.entry(chapter.0).or_default().extend(hits);
            }
        },
    );
    (found, end)
}

fn preview(
    book: &Book,
    request: &ReplaceRequest,
    options: &SearchOptions,
) -> Result<ReplacePreview, Error> {
    book.preview_replace(
        request,
        SearchScope::Whole,
        100,
        options,
        &CancelToken::default(),
        &mut |_| {},
    )
}

fn replace(pattern: &str, replacement: &str) -> ReplaceRequest {
    ReplaceRequest::new(regex(pattern, Case::Sensitive), replacement.to_owned())
}

fn documents(path: &Path) -> Vec<(String, Vec<u8>)> {
    let reader = Reader::open(File::open(path).unwrap(), DEFAULT_LIMITS).unwrap();
    reader
        .rows()
        .iter()
        .filter_map(|row| match reader.extract(row.ix) {
            Ok(Extracted::Document(bytes)) => Some((row.href.as_ref()?.as_str().to_owned(), bytes)),
            _ => None,
        })
        .collect()
}

fn runaway_chapter() -> String {
    format!("<p>{}!</p>", "hello world ".repeat(30))
}

#[test]
fn in_process_regex_search_finds_the_same_hits_as_the_worker_on_real_books() {
    let queries = [
        regex("(?<=[a-z])the", Case::Sensitive),
        regex("the(?=[a-z])", Case::Sensitive),
        regex(r"\b(\w+) \1\b", Case::Sensitive),
        regex(r"(?<![a-z])she(?![a-z])", Case::Insensitive),
    ];
    for path in compared_books() {
        let name = name_of(&path);
        let (book, _) = open_copy(&path, &format!("search-{name}"));
        for query in &queries {
            let (expected, worker_end) = search(&book, query, &workers(generous()));
            let (found, end) = search(&book, query, &in_process(generous()));
            assert_eq!(worker_end, SearchEnd::Done, "{name} {query:?}");
            assert_eq!(end, SearchEnd::Done, "{name} {query:?}");
            assert!(!expected.is_empty(), "{name} {query:?} finds nothing");
            assert_eq!(found, expected, "{name} {query:?}");
        }
    }
}

#[test]
fn a_runaway_pattern_ends_too_slow_in_process_long_before_the_deadline() {
    let runaway = runaway_chapter();
    let book = tiny("runaway", &[&runaway, "<p>hello there</p>"]);
    let options = SearchOptions {
        chapter_deadline: Duration::from_secs(3),
        book_deadline: Duration::from_secs(60),
        ..SearchOptions::default()
    };
    let started = Instant::now();
    let (_, end) = search(
        &book,
        &regex(RUNAWAY, Case::Sensitive),
        &in_process(options.clone()),
    );
    let took = started.elapsed();
    assert_eq!(end, SearchEnd::TooSlow { limited: 1 });
    assert!(took < Duration::from_secs(2), "took {took:?}");
    let (_, worker_end) = search(&book, &regex(RUNAWAY, Case::Sensitive), &workers(options));
    assert_eq!(worker_end, end);
}

#[test]
fn cancelling_an_in_process_search_returns_promptly_while_chapters_are_still_running() {
    let runaway = runaway_chapter();
    let mut chapters = vec!["<p>hello world</p>"];
    chapters.extend(std::iter::repeat_n(runaway.as_str(), 40));
    let book = Arc::new(tiny("cancel", &chapters));
    let (fired, seen_event) = mpsc::channel();
    let token = CancelToken::default();
    let search_token = token.clone();
    let searching = {
        let book = book.clone();
        std::thread::spawn(move || {
            let options = in_process(SearchOptions {
                threads: 2,
                ..generous()
            });
            let mut fired = Some(fired);
            let end = book.search(
                &regex(&format!("{RUNAWAY}|world"), Case::Sensitive),
                SearchScope::Whole,
                &options,
                &search_token,
                &mut |event| {
                    if matches!(event, SearchEvent::Progress { .. })
                        && let Some(fired) = fired.take()
                    {
                        let _ = fired.send(());
                    }
                },
            );
            (end, Instant::now())
        })
    };
    seen_event.recv().expect("the search makes progress");
    let cancelled_at = Instant::now();
    token.cancel();
    let (end, returned_at) = searching.join().unwrap();
    assert_eq!(end, SearchEnd::Cancelled);
    let latency = returned_at - cancelled_at;
    assert!(latency < Duration::from_millis(100), "took {latency:?}");
}

#[test]
fn a_bad_pattern_gives_the_same_message_in_process_as_through_the_worker() {
    let book = tiny("bad-pattern", &["<p>aa</p>"]);
    let query = regex("(a", Case::Sensitive);
    let (_, expected) = search(&book, &query, &workers(generous()));
    let (_, end) = search(&book, &query, &in_process(generous()));
    assert!(matches!(&expected, SearchEnd::BadPattern(message) if !message.is_empty()));
    assert_eq!(end, expected);
}

#[test]
fn a_bad_template_gives_the_same_message_in_process_as_through_the_worker() {
    let book = tiny("bad-template", &["<p>aa</p>", "<p>ab</p>"]);
    for template in ["$9", "${nope}"] {
        let request = replace("(a)", template);
        let expected = preview(&book, &request, &workers(generous()))
            .err()
            .unwrap();
        let failure = preview(&book, &request, &in_process(generous()))
            .err()
            .unwrap();
        assert!(expected.user_message().contains("group"), "{expected}");
        assert_eq!(failure.user_message(), expected.user_message());
    }
}

#[test]
fn in_process_regex_replace_previews_and_applies_the_same_as_the_worker() {
    let requests = [
        replace(r"\b(\w+) \1\b", "$1"),
        replace(r"(?<=[a-z])(the)(?=[a-z])", "[${1}]"),
    ];
    for source in compared_books() {
        let name = name_of(&source);
        for (ix, request) in requests.iter().enumerate() {
            let (by_worker, worker_copy) = open_copy(&source, &format!("apply-worker-{name}-{ix}"));
            let (by_thread, thread_copy) = open_copy(&source, &format!("apply-thread-{name}-{ix}"));
            let worker_options = workers(generous());
            let thread_options = in_process(generous());
            let expected = preview(&by_worker, request, &worker_options).unwrap();
            let shown = preview(&by_thread, request, &thread_options).unwrap();
            assert!(expected.changes > 0, "{name} {request:?} changes nothing");
            assert_eq!(expected.limited, 0, "{name} {request:?}");
            assert_eq!(
                (shown.matches, shown.changes, shown.chapters, shown.skipped),
                (
                    expected.matches,
                    expected.changes,
                    expected.chapters,
                    expected.skipped
                ),
                "{name} {request:?}"
            );
            assert_eq!(
                (shown.spanning, shown.same, shown.limited, shown.unreadable),
                (
                    expected.spanning,
                    expected.same,
                    expected.limited,
                    expected.unreadable
                ),
                "{name} {request:?}"
            );
            assert_eq!(shown.touched, expected.touched, "{name} {request:?}");
            let cancel = CancelToken::default();
            let applied_by_worker = by_worker
                .apply_replace(
                    &expected,
                    &[],
                    &worker_options,
                    None,
                    &cancel,
                    &mut |_, _| {},
                )
                .unwrap();
            let applied = by_thread
                .apply_replace(&shown, &[], &thread_options, None, &cancel, &mut |_, _| {})
                .unwrap();
            assert_eq!(
                applied.changes, applied_by_worker.changes,
                "{name} {request:?}"
            );
            let before = documents(&source);
            let after = documents(&thread_copy);
            assert_ne!(after, before, "{name} {request:?} wrote nothing");
            assert_eq!(after, documents(&worker_copy), "{name} {request:?}");
        }
    }
}
