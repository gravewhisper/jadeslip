use super::*;
use crate::package::resolve_href;
use jadeslip_fixtures::zip::{DEFLATE, STORED, ZipWriter};

const CROSS_CHAPTERS: usize = 14;
const CROSS_UNLISTED: [usize; 2] = [6, 11];
const CROSS_ID: &str = "urn:uuid:0b6f0a4e-7e1c-4c39-9a51-8d1f2f9d0c11";

fn cross_chapter(at: usize) -> String {
    let next = at % CROSS_CHAPTERS + 1;
    let back = if at == 1 { CROSS_CHAPTERS } else { at - 1 };
    let jump = (at * 5) % CROSS_CHAPTERS + 1;
    let section = if at == 9 {
        "<h2 id=\"sec\">A section</h2><p>More words.</p>"
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"en\" xml:lang=\"en\">\n<head>\n<title>Chapter {at}</title>\n</head>\n<body>\n<h1 id=\"top\">Chapter {at}</h1>\n<p>Words for chapter {at}. <a href=\"c{next:02}.xhtml\">next</a> and <a id=\"back{at}\" href=\"c{back:02}.xhtml#top\">back</a> and <a href=\"c{jump:02}.xhtml\">jump</a>.</p>\n{section}</body>\n</html>\n"
    )
}

fn nav_item(at: usize, kids: &str) -> String {
    format!("<li><a href=\"text/c{at:02}.xhtml\">Chapter {at}</a>{kids}</li>")
}

fn cross_nav() -> String {
    let one = nav_item(
        1,
        &format!(
            "<ol>{}{}</ol>",
            nav_item(2, ""),
            nav_item(3, &format!("<ol>{}</ol>", nav_item(4, "")))
        ),
    );
    let two = format!(
        "<li><span>Part Two</span><ol>{}{}</ol></li>",
        nav_item(7, ""),
        nav_item(8, "")
    );
    let nine = nav_item(
        9,
        "<ol><li><a href=\"text/c09.xhtml#sec\">A section</a></li></ol>",
    );
    let thirteen = nav_item(13, &format!("<ol>{}</ol>", nav_item(14, "")));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"en\" xml:lang=\"en\">\n<head>\n<title>Contents</title>\n</head>\n<body>\n<nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n<ol>\n{one}\n{}\n{two}\n{nine}\n{}\n{}\n{thirteen}\n</ol>\n</nav>\n<nav epub:type=\"landmarks\" hidden=\"\">\n<ol>\n<li><a epub:type=\"bodymatter\" href=\"text/c01.xhtml\">Start</a></li>\n<li><a epub:type=\"chapter\" href=\"text/c05.xhtml\">Middle</a></li>\n</ol>\n</nav>\n</body>\n</html>\n",
        nav_item(5, ""),
        nav_item(10, ""),
        nav_item(12, "")
    )
}

fn nav_point(order: &mut u32, at: usize, src: &str, label: &str, kids: &str) -> String {
    *order += 1;
    format!(
        "<navPoint id=\"p{order}\" playOrder=\"{order}\"><navLabel><text>{label}</text></navLabel><content src=\"{src}\"/>{kids}</navPoint>",
        order = *order,
        src = if src.is_empty() {
            format!("text/c{at:02}.xhtml")
        } else {
            src.to_owned()
        }
    )
}

fn cross_ncx() -> String {
    let mut order = 0;
    let mut points = String::new();
    let plain = |order: &mut u32, at: usize| nav_point(order, at, "", &format!("Chapter {at}"), "");
    let one_head = {
        order += 1;
        order
    };
    let two = plain(&mut order, 2);
    let three_head = {
        order += 1;
        order
    };
    let four = plain(&mut order, 4);
    let three = format!(
        "<navPoint id=\"p{three_head}\" playOrder=\"{three_head}\"><navLabel><text>Chapter 3</text></navLabel><content src=\"text/c03.xhtml\"/>{four}</navPoint>"
    );
    points.push_str(&format!(
        "<navPoint id=\"p{one_head}\" playOrder=\"{one_head}\"><navLabel><text>Chapter 1</text></navLabel><content src=\"text/c01.xhtml\"/>{two}{three}</navPoint>"
    ));
    points.push_str(&plain(&mut order, 5));
    let seven_head = {
        order += 1;
        order
    };
    let eight = plain(&mut order, 8);
    points.push_str(&format!(
        "<navPoint id=\"p{seven_head}\" playOrder=\"{seven_head}\"><navLabel><text>Part Two</text></navLabel><content src=\"text/c07.xhtml\"/>{eight}</navPoint>"
    ));
    let nine_head = {
        order += 1;
        order
    };
    let section = nav_point(&mut order, 9, "text/c09.xhtml#sec", "A section", "");
    points.push_str(&format!(
        "<navPoint id=\"p{nine_head}\" playOrder=\"{nine_head}\"><navLabel><text>Chapter 9</text></navLabel><content src=\"text/c09.xhtml\"/>{section}</navPoint>"
    ));
    points.push_str(&plain(&mut order, 10));
    points.push_str(&plain(&mut order, 12));
    let thirteen_head = {
        order += 1;
        order
    };
    let fourteen = plain(&mut order, 14);
    points.push_str(&format!(
        "<navPoint id=\"p{thirteen_head}\" playOrder=\"{thirteen_head}\"><navLabel><text>Chapter 13</text></navLabel><content src=\"text/c13.xhtml\"/>{fourteen}</navPoint>"
    ));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\">\n<head>\n<meta name=\"dtb:uid\" content=\"{CROSS_ID}\"/>\n<meta name=\"dtb:depth\" content=\"3\"/>\n<meta name=\"dtb:totalPageCount\" content=\"0\"/>\n<meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n</head>\n<docTitle><text>Cross Links</text></docTitle>\n<navMap>\n{points}\n</navMap>\n</ncx>\n"
    )
}

pub(super) fn cross_book(path: &Path) {
    let mut items = String::new();
    let mut rows = String::from("\n    <itemref idref=\"nav\"/>");
    for at in 1..=CROSS_CHAPTERS {
        items.push_str(&format!(
            "\n    <item id=\"c{at:02}\" href=\"text/c{at:02}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        ));
        rows.push_str(&format!("\n    <itemref idref=\"c{at:02}\"/>"));
    }
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"uid\">\n  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n    <dc:identifier id=\"uid\">{CROSS_ID}</dc:identifier>\n    <dc:title>Cross Links</dc:title>\n    <dc:language>en</dc:language>\n    <meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>\n  </metadata>\n  <manifest>\n    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n    <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>{items}\n  </manifest>\n  <spine toc=\"ncx\">{rows}\n  </spine>\n</package>\n"
    );
    let container = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n<rootfiles>\n<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n</rootfiles>\n</container>\n";
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    zip.add(b"mimetype", b"application/epub+zip", STORED)
        .unwrap();
    zip.add(b"META-INF/container.xml", container.as_bytes(), DEFLATE)
        .unwrap();
    zip.add(b"OEBPS/content.opf", opf.as_bytes(), DEFLATE)
        .unwrap();
    zip.add(b"OEBPS/nav.xhtml", cross_nav().as_bytes(), DEFLATE)
        .unwrap();
    zip.add(b"OEBPS/toc.ncx", cross_ncx().as_bytes(), DEFLATE)
        .unwrap();
    for at in 1..=CROSS_CHAPTERS {
        zip.add(
            format!("OEBPS/text/c{at:02}.xhtml").as_bytes(),
            cross_chapter(at).as_bytes(),
            DEFLATE,
        )
        .unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn the_cross_link_fixture_is_clean_with_nesting_and_unlisted_rows() {
    let scratch = Scratch::new("cross-fixture");
    cross_book(&scratch.book());
    let shape = structure(&scratch.book());
    assert_eq!(strings(&shape["problems"]), BTreeSet::new(), "{shape}");
    assert_eq!(shape["dangling_links"], 0);
    assert_eq!(shape["nav_ordered"], Value::Bool(true));
    assert_eq!(shape["ncx_ordered"], Value::Bool(true));
    let book = scratch.open();
    let reader = book.read();
    assert_eq!(reader.rows().len(), CROSS_CHAPTERS + 1);
    let toc = toc_shape(&reader).unwrap();
    assert!(toc.depths.iter().any(|&depth| depth >= 2));
    let listed: BTreeSet<u32> = toc.rows.iter().flatten().copied().collect();
    for unlisted in CROSS_UNLISTED {
        assert!(!listed.contains(&(unlisted as u32)));
    }
}

fn toc_links(reader: &Reader) -> Vec<BTreeMap<(String, String), u32>> {
    reader
        .toc_docs()
        .unwrap()
        .into_iter()
        .flatten()
        .map(|(name, doc)| {
            let mut found = BTreeMap::new();
            for entry in &doc.entries {
                let Some(href) = &entry.href else { continue };
                let (path, fragment) = href.split_once('#').unwrap_or((href, ""));
                let file = resolve_href(&name, path)
                    .ok()
                    .flatten()
                    .map_or_else(String::new, |file| file.as_str().to_owned());
                *found
                    .entry((format!("{file}#{fragment}"), entry.label.clone()))
                    .or_default() += 1;
            }
            found
        })
        .collect()
}

fn entries_of(bytes: &[u8]) -> BTreeMap<EntryName, Vec<u8>> {
    let index = ZipIndex::parse(&Mem(bytes), &DEFAULT_LIMITS).unwrap();
    index
        .entries()
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                index
                    .read_entry(&Mem(bytes), entry, &DEFAULT_LIMITS)
                    .unwrap(),
            )
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Pick {
    Run,
    Scattered,
    Family,
    WithContents,
    Unlisted,
}

fn pick_batch(reader: &Reader, rng: &mut Rng, pick: Pick) -> Vec<ChapterIx> {
    let rows = reader.rows();
    let chapters: Vec<u32> = (0..rows.len() as u32)
        .filter(|&at| !rows[at as usize].is_nav)
        .collect();
    let most = chapters.len().saturating_sub(1).max(1);
    let size = 1 + rng.below(most.min(6));
    let shape = toc_shape(reader);
    let listed: BTreeSet<u32> = shape
        .iter()
        .flat_map(|shape| shape.rows.iter().flatten().copied())
        .collect();
    let mut picked: BTreeSet<u32> = BTreeSet::new();
    match pick {
        Pick::Run => {
            let start = rng.below(chapters.len() + 1 - size.min(chapters.len()));
            picked.extend(chapters.iter().skip(start).take(size));
        }
        Pick::Scattered => {
            for _ in 0..size {
                picked.insert(chapters[rng.below(chapters.len())]);
            }
        }
        Pick::Family => {
            let parents: Vec<usize> = shape
                .iter()
                .flat_map(|shape| {
                    (0..shape.rows.len()).filter(|&at| {
                        shape
                            .depths
                            .get(at + 1)
                            .is_some_and(|&next| next > shape.depths[at])
                    })
                })
                .collect();
            if let (Some(shape), false) = (&shape, parents.is_empty()) {
                let at = parents[rng.below(parents.len())];
                let mut end = at + 1;
                while end < shape.depths.len() && shape.depths[end] > shape.depths[at] {
                    end += 1;
                }
                let keep_parent = rng.below(3) == 0;
                for (offset, row) in shape.rows[at..end].iter().enumerate() {
                    if offset == 0 && keep_parent {
                        continue;
                    }
                    if offset != 0 && rng.below(3) == 0 {
                        continue;
                    }
                    picked.extend(row.iter().copied());
                }
            }
            if picked.is_empty() {
                picked.insert(chapters[rng.below(chapters.len())]);
            }
        }
        Pick::WithContents => {
            picked.insert(chapters[rng.below(chapters.len())]);
            picked.extend((0..rows.len() as u32).filter(|&at| rows[at as usize].is_nav));
        }
        Pick::Unlisted => {
            let unlisted: Vec<u32> = chapters
                .iter()
                .copied()
                .filter(|at| !listed.contains(at))
                .collect();
            if !unlisted.is_empty() {
                picked.insert(unlisted[rng.below(unlisted.len())]);
            }
            picked.insert(chapters[rng.below(chapters.len())]);
        }
    }
    picked.into_iter().map(ChapterIx).collect()
}

struct Checked {
    problems: BTreeSet<String>,
    dangling: u64,
    nav_ordered: Option<bool>,
    ncx_ordered: Option<bool>,
}

fn checked(path: &Path) -> Checked {
    let shape = structure(path);
    Checked {
        problems: strings(&shape["problems"]),
        dangling: shape["dangling_links"].as_u64().unwrap_or(0),
        nav_ordered: shape["nav_ordered"].as_bool(),
        ncx_ordered: shape["ncx_ordered"].as_bool(),
    }
}

fn assert_consistent(scratch: &Scratch, book: &Book, baseline: &Checked, context: &str) {
    let now = checked(&scratch.book());
    let fresh: Vec<_> = now.problems.difference(&baseline.problems).collect();
    assert!(fresh.is_empty(), "{context}: validator found {fresh:?}");
    assert!(
        now.dangling <= baseline.dangling,
        "{context}: dangling links {} > {}",
        now.dangling,
        baseline.dangling
    );
    if baseline.nav_ordered == Some(true) {
        assert_eq!(now.nav_ordered, Some(true), "{context}: nav order");
    }
    if baseline.ncx_ordered == Some(true) {
        assert_eq!(now.ncx_ordered, Some(true), "{context}: ncx order");
    }
    let listed = live_deleted(book);
    let ids: BTreeSet<DeletedId> = listed.iter().map(|chapter| chapter.id).collect();
    assert_eq!(
        ids.len(),
        listed.len(),
        "{context}: a deleted id is listed twice"
    );
    assert!(
        listed.iter().all(|chapter| chapter.batch <= chapter.id),
        "{context}: a batch id after its chapter"
    );
}

struct BatchTally {
    cases: u32,
    refused: BTreeMap<String, u32>,
    exact: u32,
    partial_rounds: u32,
    singles: u32,
    batches: u32,
}

fn batch_rounds(source: &Path, label: &str, rounds: u32, seed: u64, tally: &mut BatchTally) {
    let scratch = Scratch::new("batch-prop");
    let book = scratch.place(source);
    let baseline = checked(&scratch.book());
    let mut rng = Rng(seed);
    let picks = [
        Pick::Run,
        Pick::Scattered,
        Pick::Family,
        Pick::WithContents,
        Pick::Unlisted,
    ];
    for round in 0..rounds {
        let pick = picks[rng.below(picks.len())];
        let reader = book.read();
        let selection = pick_batch(&reader, &mut rng, pick);
        let context = format!("{label} seed {seed:x} round {round} {pick:?} {selection:?}");
        let before = fs::read(scratch.book()).unwrap();
        let before_order = order(&reader);
        let before_links = toc_links(&reader);
        let before_names: BTreeSet<EntryName> = reader.entry_names();
        let has_contents = selection
            .iter()
            .any(|ix| reader.rows()[ix.0 as usize].is_nav);
        drop(reader);
        tally.cases += 1;
        let outcome = book.manage(
            ChapterOp::DeleteMany {
                chapters: selection.clone(),
            },
            None,
        );
        let managed = match outcome {
            Ok(managed) => managed,
            Err(error) => {
                let reason = error.user_message();
                assert_eq!(
                    fs::read(scratch.book()).unwrap(),
                    before,
                    "{context}: a refused batch changed the file"
                );
                if has_contents {
                    assert!(reason.contains("table of contents"), "{context}: {reason}");
                }
                *tally.refused.entry(reason).or_default() += 1;
                continue;
            }
        };
        assert!(!has_contents, "{context}: the contents page was deleted");
        let after = book.read();
        let picked: BTreeSet<usize> = selection.iter().map(|ix| ix.0 as usize).collect();
        let expected: Vec<_> = before_order
            .iter()
            .enumerate()
            .filter(|(at, _)| !picked.contains(at))
            .map(|(_, row)| row.clone())
            .collect();
        assert_eq!(order(&after), expected, "{context}: read order");
        assert_consistent(&scratch, &book, &baseline, &format!("{context} delete"));
        let Some(batch) = managed.deleted else {
            continue;
        };
        let members: Vec<DeletedChapter> = live_deleted(&book)
            .into_iter()
            .filter(|chapter| chapter.batch == batch)
            .collect();
        assert!(
            !members.is_empty() && members.len() <= picked.len(),
            "{context}: members"
        );
        let mut ids: Vec<DeletedId> = members.iter().map(|chapter| chapter.id).collect();
        assert_eq!(
            batch, ids[0],
            "{context}: the batch id is its first chapter"
        );
        let names_now = after.entry_names();
        let gone: Vec<&EntryName> = before_names.difference(&names_now).collect();
        assert_eq!(
            gone.len(),
            members.len(),
            "{context}: one record per removed file"
        );
        drop(after);
        let all_restorable = members.len() == picked.len();
        let strategy = rng.below(3);
        let mut restored = 0;
        if strategy > 0 {
            tally.partial_rounds += 1;
            let singles = if strategy == 1 {
                ids.len()
            } else {
                rng.below(ids.len())
            };
            for _ in 0..singles {
                let id = ids.remove(rng.below(ids.len()));
                book.manage(ChapterOp::UndoDelete { deleted: id }, None)
                    .unwrap_or_else(|error| {
                        panic!("{context}: restore one: {}", error.user_message())
                    });
                tally.singles += 1;
                restored += 1;
                let left: BTreeSet<DeletedId> = live_deleted(&book)
                    .into_iter()
                    .filter(|chapter| chapter.batch == batch)
                    .map(|chapter| chapter.id)
                    .collect();
                assert_eq!(
                    left,
                    ids.iter().copied().collect::<BTreeSet<_>>(),
                    "{context}: the deleted list after restoring one"
                );
                assert_consistent(
                    &scratch,
                    &book,
                    &baseline,
                    &format!("{context} restore one"),
                );
            }
        }
        if !ids.is_empty() {
            book.manage(ChapterOp::UndoBatch { batch }, None)
                .unwrap_or_else(|error| {
                    panic!("{context}: restore batch: {}", error.user_message())
                });
            tally.batches += 1;
            restored += ids.len();
            assert_consistent(
                &scratch,
                &book,
                &baseline,
                &format!("{context} restore batch"),
            );
        }
        assert_eq!(restored, members.len());
        assert!(
            !live_deleted(&book)
                .iter()
                .any(|chapter| chapter.batch == batch),
            "{context}: the batch is still listed"
        );
        let now = fs::read(scratch.book()).unwrap();
        let reader = book.read();
        assert_eq!(reader.entry_names(), before_names, "{context}: files");
        if !all_restorable {
            continue;
        }
        assert_eq!(
            order(&reader),
            before_order,
            "{context}: order after restore"
        );
        if strategy == 0 {
            tally.exact += 1;
            let (old, new) = (entries_of(&before), entries_of(&now));
            for (name, bytes) in &old {
                assert_eq!(
                    new.get(name),
                    Some(bytes),
                    "{context}: {} is byte-equal after an undo of the batch",
                    name.as_str()
                );
            }
        } else {
            assert_eq!(toc_links(&reader), before_links, "{context}: contents rows");
            let package = package_files(&reader);
            let skip: BTreeSet<&EntryName> = [
                Some(&package.opf),
                package.nav.as_ref(),
                package.ncx.as_ref(),
            ]
            .into_iter()
            .flatten()
            .collect();
            let (old, new) = (entries_of(&before), entries_of(&now));
            for (name, bytes) in old.iter().filter(|(name, _)| !skip.contains(name)) {
                assert_eq!(
                    new.get(name),
                    Some(bytes),
                    "{context}: {} is byte-equal after restoring one by one",
                    name.as_str()
                );
            }
        }
    }
}

#[test]
fn random_batches_delete_and_come_back_one_by_one_or_together() {
    let scratch = Scratch::new("cross-source");
    cross_book(&scratch.book());
    let mut tally = BatchTally {
        cases: 0,
        refused: BTreeMap::new(),
        exact: 0,
        partial_rounds: 0,
        singles: 0,
        batches: 0,
    };
    let sources: Vec<(String, PathBuf)> = std::iter::once(("cross".to_owned(), scratch.book()))
        .chain(
            [
                "toc-nav-only",
                "toc-ncx-only",
                "toc-nested-nav",
                "toc-nested-ncx",
                "toc-none",
                "images-mixed",
                "toc-hostile",
                "malformed-spine-ref",
            ]
            .iter()
            .map(|&name| (name.to_owned(), fixture(name))),
        )
        .collect();
    for (label, path) in &sources {
        for seed in [7u64, 0x0bad_cafe, 0x5151_aaaa] {
            let rounds = if label == "cross" { 24 } else { 8 };
            batch_rounds(path, label, rounds, seed, &mut tally);
        }
    }
    println!(
        "batch cases {} exact {} partial {} singles {} batches {} refused {:?}",
        tally.cases, tally.exact, tally.partial_rounds, tally.singles, tally.batches, tally.refused
    );
    assert!(tally.exact > 20 && tally.partial_rounds > 40 && tally.singles > 60);
}

fn record_files(data: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![data.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .parent()
                .is_some_and(|parent| parent.ends_with("deleted"))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn one_batch_writes_one_record_and_restore_one_rewrites_it() {
    let scratch = Scratch::new("batch-record");
    cross_book(&scratch.book());
    let book = scratch.open();
    let chosen: Vec<ChapterIx> = [2, 3, 5, 9, 12].into_iter().map(ChapterIx).collect();
    let managed = book
        .manage(ChapterOp::DeleteMany { chapters: chosen }, None)
        .unwrap();
    let batch = managed.deleted.unwrap();
    let files = record_files(&scratch.data());
    assert_eq!(files.len(), 1, "one record file for the batch");
    assert!(files[0].ends_with(format!("{}.json", batch.0)));
    let stored: Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    let stored_batches: Vec<u64> = stored["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["chapter"]["batch"].as_u64().unwrap())
        .collect();
    assert_eq!(
        stored_batches,
        vec![batch.0; 5],
        "each stored chapter records its batch"
    );
    let listed = live_deleted(&book);
    assert_eq!(listed.len(), 5);
    assert!(listed.iter().all(|chapter| chapter.batch == batch));
    assert_eq!(
        listed
            .iter()
            .map(|chapter| chapter.id.0)
            .collect::<Vec<_>>(),
        (batch.0..batch.0 + 5).collect::<Vec<_>>()
    );
    let titles: Vec<&str> = listed
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Chapter 2",
            "Chapter 3",
            "Chapter 5",
            "Chapter 9",
            "Chapter 12"
        ]
    );
    book.manage(
        ChapterOp::UndoDelete {
            deleted: listed[2].id,
        },
        None,
    )
    .unwrap();
    assert_eq!(record_files(&scratch.data()).len(), 1);
    let left = live_deleted(&book);
    assert_eq!(left.len(), 4);
    assert!(!left.iter().any(|chapter| chapter.id == listed[2].id));
    let second = book
        .manage(
            ChapterOp::Delete {
                chapter: ChapterIx(1),
            },
            None,
        )
        .unwrap()
        .deleted
        .unwrap();
    assert!(second.0 > listed[4].id.0, "a new batch never reuses an id");
    assert_eq!(record_files(&scratch.data()).len(), 2);
    book.manage(ChapterOp::UndoBatch { batch }, None).unwrap();
    assert_eq!(live_deleted(&book).len(), 1);
    assert_eq!(record_files(&scratch.data()).len(), 1);
}

fn v2_record(stored: &Value) -> Value {
    let member = &stored["chapters"][0];
    let mut chapter = member["chapter"].clone();
    chapter.as_object_mut().unwrap().remove("batch");
    serde_json::json!({
        "version": 2,
        "chapter": chapter,
        "entry": member["entry"],
        "bytes": member["bytes"],
        "crc32": member["crc32"],
        "item_id": member["item_id"],
        "item_text": member["item_text"],
        "row_text": member["row_text"],
        "spine_at": member["spine_at"],
        "prev_idref": member["prev_idref"],
        "restore": stored["restore"],
        "toc": member["toc"],
        "linking": stored["linking"],
    })
}

#[test]
fn a_record_saved_before_batches_still_lists_and_restores_byte_equal() {
    let scratch = Scratch::new("v2-record");
    let book = scratch.place(&fixture("toc-nested-nav"));
    let before = fs::read(scratch.book()).unwrap();
    let managed = book
        .manage(
            ChapterOp::Delete {
                chapter: ChapterIx(2),
            },
            None,
        )
        .unwrap();
    let id = managed.deleted.unwrap();
    let files = record_files(&scratch.data());
    let stored: Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    fs::write(&files[0], serde_json::to_vec(&v2_record(&stored)).unwrap()).unwrap();
    let book = scratch.open();
    let listed = live_deleted(&book);
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id, listed[0].batch), (id, id));
    book.manage(ChapterOp::UndoDelete { deleted: id }, None)
        .unwrap();
    let (old, new) = (
        entries_of(&before),
        entries_of(&fs::read(scratch.book()).unwrap()),
    );
    assert_eq!(old, new);
    assert!(record_files(&scratch.data()).is_empty());
}

#[test]
fn a_record_numbered_by_the_0_2_1_release_never_lands_on_a_batch() {
    let scratch = Scratch::new("v021-numbering");
    let book = scratch.place(&fixture("toc-ncx-only"));
    let before = fs::read(scratch.book()).unwrap();
    let batch = book
        .manage(
            ChapterOp::DeleteMany {
                chapters: vec![ChapterIx(1), ChapterIx(2)],
            },
            None,
        )
        .unwrap()
        .deleted
        .unwrap();
    let batch_file = record_files(&scratch.data()).pop().unwrap();
    book.manage(
        ChapterOp::Delete {
            chapter: ChapterIx(0),
        },
        None,
    )
    .unwrap();
    let single_file = record_files(&scratch.data())
        .into_iter()
        .find(|path| *path != batch_file)
        .unwrap();
    let stored: Value = serde_json::from_slice(&fs::read(&single_file).unwrap()).unwrap();
    let mut old = v2_record(&stored);
    old["chapter"]["id"] = 1.into();
    fs::remove_file(&single_file).unwrap();
    fs::write(
        single_file.with_file_name("1.json"),
        serde_json::to_vec(&old).unwrap(),
    )
    .unwrap();
    let book = scratch.open();
    let listed = live_deleted(&book);
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert_eq!(listed.iter().filter(|row| row.batch == batch).count(), 2);
    book.manage(
        ChapterOp::UndoDelete {
            deleted: DeletedId(1),
        },
        None,
    )
    .unwrap();
    book.manage(ChapterOp::UndoBatch { batch }, None).unwrap();
    assert_eq!(
        entries_of(&before),
        entries_of(&fs::read(scratch.book()).unwrap())
    );
    assert!(record_files(&scratch.data()).is_empty());
}

#[test]
fn batch_refusals_leave_the_book_alone() {
    let scratch = Scratch::new("batch-refuse");
    cross_book(&scratch.book());
    let book = scratch.open();
    let before = fs::read(scratch.book()).unwrap();
    let every: Vec<ChapterIx> = (1..=CROSS_CHAPTERS as u32).map(ChapterIx).collect();
    let cases = [
        (vec![ChapterIx(0), ChapterIx(3)], "table of contents"),
        (every, "cannot all be deleted"),
        (Vec::new(), "Pick at least one"),
        (vec![ChapterIx(3), ChapterIx(99)], "not in this book"),
    ];
    for (chapters, why) in cases {
        let error = book
            .manage(ChapterOp::DeleteMany { chapters }, None)
            .unwrap_err();
        assert!(
            error.user_message().contains(why),
            "{}",
            error.user_message()
        );
        assert_eq!(fs::read(scratch.book()).unwrap(), before);
    }
    let repeated = vec![ChapterIx(4), ChapterIx(4), ChapterIx(4)];
    book.manage(ChapterOp::DeleteMany { chapters: repeated }, None)
        .unwrap();
    assert_eq!(book.read().rows().len(), CROSS_CHAPTERS);
}

#[test]
fn a_batch_unwraps_links_into_it_and_restores_them_in_any_order() {
    let made = link_book("batch-links", 6);
    let (two, three, four) = (made.base(2), made.base(3), made.base(4));
    let kept_body =
        format!("<p><a href=\"{two}\">to two</a> <a id=\"t3\" href=\"{three}#x\">to three</a></p>");
    let two_body = format!("<p><a href=\"{three}\">two to three</a></p>");
    let three_body = format!("<p><a href=\"{four}\">three to four</a></p>");
    made.set_body(0, &kept_body);
    made.set_body(2, &two_body);
    made.set_body(3, &three_body);
    let before = fs::read(made.scratch.book()).unwrap();
    let rows = vec![made.row_of(2), made.row_of(3)];
    let batch = made
        .book
        .manage(
            ChapterOp::DeleteMany {
                chapters: rows.clone(),
            },
            None,
        )
        .unwrap()
        .deleted
        .unwrap();
    assert_eq!(
        made.body(0),
        "<p>to two <span id=\"t3\">to three</span></p>"
    );
    assert_eq!(made.dangling(), 0);
    assert!(strings(&structure(&made.scratch.book())["problems"]).is_empty());
    made.book
        .manage(ChapterOp::UndoBatch { batch }, None)
        .unwrap();
    let after = fs::read(made.scratch.book()).unwrap();
    assert_eq!(
        entries_of(&before),
        entries_of(&after),
        "undo of the batch is byte-equal"
    );

    let first = made
        .book
        .manage(ChapterOp::DeleteMany { chapters: rows }, None)
        .unwrap()
        .deleted
        .unwrap();
    let members: Vec<DeletedId> = live_deleted(&made.book)
        .iter()
        .map(|chapter| chapter.id)
        .collect();
    assert_eq!(members.len(), 2);
    assert_eq!(first, members[0]);
    made.book
        .manage(
            ChapterOp::UndoDelete {
                deleted: members[0],
            },
            None,
        )
        .unwrap();
    assert_eq!(
        made.body(0),
        format!("<p><a href=\"{two}\">to two</a> <span id=\"t3\">to three</span></p>")
    );
    assert_eq!(made.body(2), "<p>two to three</p>");
    assert_eq!(made.dangling(), 0);
    made.book
        .manage(
            ChapterOp::UndoDelete {
                deleted: members[1],
            },
            None,
        )
        .unwrap();
    assert_eq!(made.body(0), kept_body);
    assert_eq!(made.body(2), two_body);
    assert_eq!(made.body(3), three_body);
    assert_eq!(made.dangling(), 0);
    let now = entries_of(&fs::read(made.scratch.book()).unwrap());
    let old = entries_of(&before);
    for name in &made.names {
        assert_eq!(now.get(name), old.get(name), "{}", name.as_str());
    }

    let rows = vec![made.row_of(2), made.row_of(3)];
    made.book
        .manage(ChapterOp::DeleteMany { chapters: rows }, None)
        .unwrap();
    let members: Vec<DeletedId> = live_deleted(&made.book)
        .iter()
        .map(|chapter| chapter.id)
        .collect();
    made.book
        .manage(
            ChapterOp::UndoDelete {
                deleted: members[1],
            },
            None,
        )
        .unwrap();
    assert_eq!(
        made.body(0),
        format!("<p>to two <a id=\"t3\" href=\"{three}#x\">to three</a></p>")
    );
    assert_eq!(made.body(3), three_body);
    made.set_body(0, "<p>edited since</p>");
    let last = made
        .book
        .manage(
            ChapterOp::UndoDelete {
                deleted: members[0],
            },
            None,
        )
        .unwrap();
    assert_eq!(made.body(0), "<p>edited since</p>");
    assert_eq!(made.body(2), two_body, "two links to three again");
    assert_eq!(last.report.warnings.len(), 1, "{:?}", last.report.warnings);
    assert_eq!(made.dangling(), 0);
}

#[test]
#[ignore = "writes EPUBCheck inputs: SS_EPUBCHECK_DIR=<dir> cargo test --release -p jadeslip-core epubcheck_inputs -- --ignored"]
fn epubcheck_inputs_for_a_batch_delete() {
    let Some(dir) = std::env::var_os("SS_EPUBCHECK_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).unwrap();
    let scratch = Scratch::new("epubcheck");
    cross_book(&scratch.book());
    fs::copy(scratch.book(), dir.join("cross-before.epub")).unwrap();
    let book = scratch.open();
    let chosen: Vec<ChapterIx> = [1, 2, 4, 5, 7, 9, 11, 13]
        .into_iter()
        .map(ChapterIx)
        .collect();
    book.manage(ChapterOp::DeleteMany { chapters: chosen }, None)
        .unwrap();
    fs::copy(scratch.book(), dir.join("cross-after.epub")).unwrap();
    restore_some(&book);
    fs::copy(scratch.book(), dir.join("cross-partial.epub")).unwrap();
    drop(book);
    if let Some(real) = std::env::var_os("SS_EPUBCHECK_REAL") {
        let scratch = Scratch::new("epubcheck-real");
        let book = scratch.place(Path::new(&real));
        fs::copy(scratch.book(), dir.join("real-before.epub")).unwrap();
        let rows = book.read().rows().len() as u32;
        let mut chosen: Vec<ChapterIx> = (rows / 4..rows / 4 + 12).map(ChapterIx).collect();
        chosen.extend((rows / 2..rows).step_by(7).take(20).map(ChapterIx));
        let managed = book
            .manage(ChapterOp::DeleteMany { chapters: chosen }, None)
            .unwrap();
        println!(
            "real: rewritten {} warnings {}",
            managed.report.entries_rewritten,
            managed.report.warnings.len()
        );
        fs::copy(scratch.book(), dir.join("real-after.epub")).unwrap();
        restore_some(&book);
        fs::copy(scratch.book(), dir.join("real-partial.epub")).unwrap();
    }
}

fn play_orders(scratch: &Scratch, book: &Book) -> Vec<u32> {
    let bytes = fs::read(scratch.book()).unwrap();
    let ncx = String::from_utf8(entry_bytes(&bytes, book.read().ncx_name().unwrap())).unwrap();
    ncx.split("playOrder=\"")
        .skip(1)
        .map(|tail| tail.split('"').next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn a_delete_closes_the_play_order_and_undo_opens_it_again() {
    let scratch = Scratch::new("play-delete");
    let book = scratch.place(&fixture("toc-ncx-only"));
    let original = fs::read(scratch.book()).unwrap();
    let count = play_orders(&scratch, &book).len() as u32;
    assert_eq!(
        play_orders(&scratch, &book),
        (1..=count).collect::<Vec<u32>>()
    );
    let one = book
        .manage(
            ChapterOp::Delete {
                chapter: ChapterIx(0),
            },
            None,
        )
        .unwrap();
    assert_eq!(
        play_orders(&scratch, &book),
        (1..count).collect::<Vec<u32>>()
    );
    book.manage(
        ChapterOp::UndoDelete {
            deleted: one.deleted.unwrap(),
        },
        None,
    )
    .unwrap();
    assert_eq!(
        entries_of(&fs::read(scratch.book()).unwrap()),
        entries_of(&original)
    );
    let many = book
        .manage(
            ChapterOp::DeleteMany {
                chapters: vec![ChapterIx(0), ChapterIx(2)],
            },
            None,
        )
        .unwrap();
    assert_eq!(
        play_orders(&scratch, &book),
        (1..count - 1).collect::<Vec<u32>>()
    );
    book.manage(
        ChapterOp::UndoBatch {
            batch: many.deleted.unwrap(),
        },
        None,
    )
    .unwrap();
    assert_eq!(
        entries_of(&fs::read(scratch.book()).unwrap()),
        entries_of(&original)
    );
}

fn restore_some(book: &Book) {
    let listed = live_deleted(book);
    for at in [1, 4] {
        book.manage(
            ChapterOp::UndoDelete {
                deleted: listed[at].id,
            },
            None,
        )
        .unwrap();
    }
    assert_eq!(live_deleted(book).len(), listed.len() - 2);
}
