use super::*;
use crate::zip::ZipIndex;
use crate::{Book, DEFAULT_LIMITS, RevertTarget};
use image::{DynamicImage, ImageFormat, RgbImage, RgbaImage};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Scratch {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/details-tests")
            .join(format!(
                "{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(dir.join("data")).unwrap();
        Scratch(dir)
    }

    fn book(&self) -> PathBuf {
        self.0.join("book.epub")
    }

    fn open(&self) -> Book {
        Book::open_by_fingerprint(&self.book(), &self.0.join("data"), DEFAULT_LIMITS).unwrap()
    }

    fn write(&self, opf_name: &str, opf: &str, files: &[(&str, &[u8])]) -> Book {
        use jadeslip_fixtures::zip::{DEFLATE, STORED, ZipWriter};
        let container = format!(
            "<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"{opf_name}\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>"
        );
        let mut zip = ZipWriter::new(File::create(self.book()).unwrap());
        zip.add(b"mimetype", b"application/epub+zip", STORED)
            .unwrap();
        zip.add(b"META-INF/container.xml", container.as_bytes(), DEFLATE)
            .unwrap();
        zip.add(opf_name.as_bytes(), opf.as_bytes(), DEFLATE)
            .unwrap();
        for (name, bytes) in files {
            zip.add(name.as_bytes(), bytes, DEFLATE).unwrap();
        }
        zip.finish().unwrap();
        self.open()
    }

    fn place(&self, source: &Path) -> Book {
        fs::copy(source, self.book()).unwrap();
        let mut perms = fs::metadata(self.book()).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(self.book(), perms).unwrap();
        self.open()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Mem(Vec<u8>);

impl ReadAt for Mem {
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
        let at = offset as usize;
        buf.copy_from_slice(&self.0[at..at + buf.len()]);
        Ok(())
    }

    fn len(&self) -> std::io::Result<u64> {
        Ok(self.0.len() as u64)
    }
}

fn entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mem = Mem(fs::read(path).unwrap());
    let index = ZipIndex::parse(&mem, &DEFAULT_LIMITS).unwrap();
    index
        .entries()
        .iter()
        .map(|entry| {
            (
                entry.name.as_str().to_owned(),
                index.read_entry(&mem, entry, &DEFAULT_LIMITS).unwrap(),
            )
        })
        .collect()
}

fn text_of(path: &Path, name: &str) -> String {
    String::from_utf8(entries(path).remove(name).unwrap()).unwrap()
}

struct Listing {
    unlisted: BTreeSet<String>,
    missing: BTreeSet<String>,
    covers: usize,
}

fn listing(path: &Path) -> Listing {
    let files = entries(path);
    let container = String::from_utf8(files["META-INF/container.xml"].clone()).unwrap();
    let container = roxmltree::Document::parse(&container).unwrap();
    let opf_name = container
        .descendants()
        .find(|node| node.has_tag_name("rootfile"))
        .and_then(|node| node.attribute("full-path"))
        .unwrap()
        .to_owned();
    let opf_text = String::from_utf8(files[&opf_name].clone()).unwrap();
    let opf_text = opf_text.strip_prefix('\u{FEFF}').unwrap_or(&opf_text);
    let opf = roxmltree::Document::parse_with_options(
        opf_text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .unwrap();
    let owner = EntryName::parse(&opf_name).unwrap();
    let mut listed = BTreeSet::new();
    let mut covers = 0;
    for item in opf.descendants().filter(|node| node.has_tag_name("item")) {
        let href = item.attribute("href").unwrap();
        if href.contains("://") {
            continue;
        }
        if item.attribute("properties").is_some_and(|value| {
            value
                .split_ascii_whitespace()
                .any(|token| token == "cover-image")
        }) {
            covers += 1;
        }
        if let Ok(Some(name)) = resolve_href(&owner, href) {
            listed.insert(name.as_str().to_owned());
        }
    }
    let present: BTreeSet<String> = files
        .keys()
        .filter(|name| {
            name.as_str() != "mimetype" && !name.starts_with("META-INF/") && **name != opf_name
        })
        .cloned()
        .collect();
    Listing {
        unlisted: present.difference(&listed).cloned().collect(),
        missing: listed.difference(&present).cloned().collect(),
        covers,
    }
}

fn problems(path: &Path) -> BTreeSet<String> {
    let output = std::process::Command::new("python3")
        .arg("-I")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/epub_structure.py"))
        .arg(path)
        .output()
        .unwrap();
    let shape: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    shape["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

fn assert_clean(path: &Path) {
    let found = listing(path);
    assert_eq!(
        found.unlisted,
        BTreeSet::new(),
        "files without a manifest item"
    );
    assert_eq!(
        found.missing,
        BTreeSet::new(),
        "manifest items without a file"
    );
    assert!(found.covers <= 1, "more than one cover-image item");
    assert_eq!(problems(path), BTreeSet::new());
}

fn picture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let picture = if format == ImageFormat::Png {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(width, height, |x, _| {
            image::Rgba([x as u8, 90, 40, 128])
        }))
    } else {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([x as u8, y as u8, 200])
        }))
    };
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn validated(width: u32, height: u32, format: ImageFormat) -> ValidatedImage {
    ValidatedImage::check(picture(width, height, format)).unwrap()
}

fn size_of(bytes: &[u8]) -> (u32, u32, ImageFormat) {
    let format = image::guess_format(bytes).unwrap();
    let picture = image::load_from_memory(bytes).unwrap();
    (picture.width(), picture.height(), format)
}

fn keep(at: u32, name: &str) -> Creator {
    Creator {
        name: name.to_owned(),
        from: Some(at),
    }
}

fn added(name: &str) -> Creator {
    Creator {
        name: name.to_owned(),
        from: None,
    }
}

fn details(title: &str, creators: Vec<Creator>, cover: CoverChange) -> BookDetails {
    BookDetails {
        title: title.to_owned(),
        creators,
        cover,
    }
}

const CHAPTER: &[u8] = b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body><p>a</p></body></html>";

fn nav(entries: &[(&str, &str)], landmarks: &[(&str, &str, &str)]) -> Vec<u8> {
    let toc: String = entries
        .iter()
        .map(|(href, label)| format!("<li><a href=\"{href}\">{label}</a></li>"))
        .collect();
    let marks: String = landmarks
        .iter()
        .map(|(kind, href, label)| {
            format!("<li><a epub:type=\"{kind}\" href=\"{href}\">{label}</a></li>")
        })
        .collect();
    let landmarks = if marks.is_empty() {
        String::new()
    } else {
        format!("<nav epub:type=\"landmarks\"><ol>{marks}</ol></nav>")
    };
    format!(
        "<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>n</title></head><body><nav epub:type=\"toc\"><ol>{toc}</ol></nav>{landmarks}</body></html>"
    )
    .into_bytes()
}

fn ncx(head: &str, points: &[(&str, &str)]) -> Vec<u8> {
    let points: String = points
        .iter()
        .enumerate()
        .map(|(at, (src, label))| {
            format!(
                "<navPoint id=\"p{at}\" playOrder=\"{}\"><navLabel><text>{label}</text></navLabel><content src=\"{src}\"/></navPoint>",
                at + 1
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"u\"/></head>{head}<navMap>{points}</navMap></ncx>"
    )
    .into_bytes()
}

fn package(
    version: &str,
    metadata: &[&str],
    manifest: &[&str],
    spine: &[&str],
    tail: &[&str],
) -> String {
    let mut lines = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_owned(),
        format!(
            "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"{version}\" unique-identifier=\"uid\">"
        ),
        "<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:opf=\"http://www.idpf.org/2007/opf\">"
            .to_owned(),
    ];
    lines.extend(metadata.iter().map(|line| (*line).to_owned()));
    lines.push("</metadata>".to_owned());
    lines.push("<manifest>".to_owned());
    lines.extend(manifest.iter().map(|line| (*line).to_owned()));
    lines.push("</manifest>".to_owned());
    lines.push("<spine toc=\"ncx\">".to_owned());
    lines.extend(spine.iter().map(|line| (*line).to_owned()));
    lines.push("</spine>".to_owned());
    lines.extend(tail.iter().map(|line| (*line).to_owned()));
    lines.push("</package>".to_owned());
    lines.join("\n")
}

const NAV_ITEM: &str =
    "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>";
const NCX_ITEM: &str =
    "<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>";
const C1_ITEM: &str = "<item id=\"c1\" href=\"c1.xhtml\" media-type=\"application/xhtml+xml\"/>";
const C2_ITEM: &str = "<item id=\"c2\" href=\"c2.xhtml\" media-type=\"application/xhtml+xml\"/>";
const C1_ROW: &str = "<itemref idref=\"c1\"/>";
const C2_ROW: &str = "<itemref idref=\"c2\"/>";

fn rich_metadata() -> Vec<&'static str> {
    vec![
        "<dc:identifier id=\"uid\">urn:uuid:1</dc:identifier>",
        "<dc:title id=\"t\">Old Title</dc:title>",
        "<meta refines=\"#t\" property=\"file-as\">Title, Old</meta>",
        "<meta refines=\"#t\" property=\"title-type\">main</meta>",
        "<dc:creator id=\"cr1\">Ann Author</dc:creator>",
        "<meta refines=\"#cr1\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
        "<meta refines=\"#cr1\" property=\"file-as\">Author, Ann</meta>",
        "<meta refines=\"#cr1\" property=\"alternate-script\" xml:lang=\"ja\">An</meta>",
        "<dc:contributor id=\"k\">Ed Itor</dc:contributor>",
        "<meta refines=\"#k\" property=\"role\" scheme=\"marc:relators\">edt</meta>",
        "<dc:language>en</dc:language>",
        "<meta name=\"calibre:title_sort\" content=\"Old Title\"/>",
        "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>",
    ]
}

#[test]
fn renaming_the_title_and_an_author_drops_only_what_would_lie() {
    let scratch = Scratch::new("rename");
    let opf = package(
        "3.0",
        &rich_metadata(),
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>Old Title</text></docTitle>\n<docAuthor><text>Ann Author</text></docAuthor>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let before = entries(&scratch.book());
    assert_eq!(
        book.read().details().unwrap(),
        CurrentDetails {
            title: "Old Title".to_owned(),
            creators: vec!["Ann Author".to_owned()],
            cover: false,
        }
    );
    book.edit_details(&details(
        "  New & <Title>  ",
        vec![keep(0, "Bea \"Writer\"")],
        CoverChange::Keep,
    ))
    .unwrap();
    let expected = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:1</dc:identifier>",
            "<dc:title id=\"t\">New &amp; &lt;Title&gt;</dc:title>",
            "<meta refines=\"#t\" property=\"title-type\">main</meta>",
            "<dc:creator id=\"cr1\">Bea &quot;Writer&quot;</dc:creator>",
            "<meta refines=\"#cr1\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<dc:contributor id=\"k\">Ed Itor</dc:contributor>",
            "<meta refines=\"#k\" property=\"role\" scheme=\"marc:relators\">edt</meta>",
            "<dc:language>en</dc:language>",
            "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    let after = entries(&scratch.book());
    assert_eq!(
        String::from_utf8(after["toc.ncx"].clone()).unwrap(),
        String::from_utf8(ncx(
            "<docTitle><text>New &amp; &lt;Title&gt;</text></docTitle>\n<docAuthor><text>Bea &quot;Writer&quot;</text></docAuthor>",
            &[("c1.xhtml", "One")],
        ))
        .unwrap()
    );
    for (name, bytes) in &before {
        if name != "content.opf" && name != "toc.ncx" {
            assert_eq!(&after[name], bytes, "{name} changed");
        }
    }
    let reader = book.read();
    assert_eq!(reader.summary().title, "New & <Title>");
    assert_eq!(reader.summary().authors, vec!["Bea \"Writer\"".to_owned()]);
    assert_eq!(
        reader.details().unwrap().creators,
        vec!["Bea \"Writer\"".to_owned()]
    );
    assert_clean(&scratch.book());
}

#[test]
fn the_same_details_write_nothing() {
    let scratch = Scratch::new("same");
    let opf = package(
        "3.0",
        &rich_metadata(),
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>Elsewhere</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let before = fs::read(scratch.book()).unwrap();
    let report = book
        .edit_details(&details(
            "Old   Title",
            vec![keep(0, " Ann Author ")],
            CoverChange::Keep,
        ))
        .unwrap();
    assert_eq!(report.bytes_written, 0);
    assert_eq!(fs::read(scratch.book()).unwrap(), before);
}

#[test]
fn reordering_adding_and_removing_authors_keeps_refinements_true() {
    let scratch = Scratch::new("reorder");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:2</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator id=\"a1\">One</dc:creator>",
            "<meta refines=\"#a1\" property=\"display-seq\">1</meta>",
            "<meta refines=\"#a1\" property=\"file-as\">One, A</meta>",
            "<dc:creator id=\"ill\">Drawer</dc:creator>",
            "<meta refines=\"#ill\" property=\"role\" scheme=\"marc:relators\">ill</meta>",
            "<dc:creator id=\"a2\">Two</dc:creator>",
            "<meta refines=\"#a2\" property=\"display-seq\">2</meta>",
            "<meta refines=\"#a2\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<meta id=\"a2alt\" refines=\"#a2\" property=\"alternate-script\">Zwei</meta>",
            "<meta refines=\"#a2alt\" property=\"file-as\">Zwei</meta>",
            "<dc:creator id=\"a3\">Three</dc:creator>",
            "<meta refines=\"#a3\" property=\"file-as\">Three, C</meta>",
            "<dc:language>en</dc:language>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>\n<docAuthor><text>One</text></docAuthor>\n<docAuthor><text>Two</text></docAuthor>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    assert_eq!(
        book.read().details().unwrap().creators,
        vec!["One".to_owned(), "Two".to_owned(), "Three".to_owned()]
    );
    book.edit_details(&details(
        "T",
        vec![keep(2, "Three"), keep(0, "Uno"), added("New")],
        CoverChange::Keep,
    ))
    .unwrap();
    let expected = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:2</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator id=\"a3\">Three</dc:creator>",
            "<dc:creator id=\"ill\">Drawer</dc:creator>",
            "<meta refines=\"#ill\" property=\"role\" scheme=\"marc:relators\">ill</meta>",
            "<dc:creator id=\"a1\">Uno</dc:creator>",
            "<dc:creator>New</dc:creator>",
            "<meta refines=\"#a3\" property=\"file-as\">Three, C</meta>",
            "<dc:language>en</dc:language>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    assert_eq!(
        text_of(&scratch.book(), "toc.ncx"),
        String::from_utf8(ncx(
            "<docTitle><text>T</text></docTitle>\n<docAuthor><text>Three</text></docAuthor>\n<docAuthor><text>Uno</text></docAuthor>\n<docAuthor><text>New</text></docAuthor>",
            &[("c1.xhtml", "One")],
        ))
        .unwrap()
    );
    assert_eq!(
        book.read().details().unwrap().creators,
        vec!["Three".to_owned(), "Uno".to_owned(), "New".to_owned()]
    );
    book.edit_details(&details("T", vec![], CoverChange::Keep))
        .unwrap();
    let opf = text_of(&scratch.book(), "content.opf");
    assert!(
        !opf.contains("#a3"),
        "a refinement of a removed author stayed"
    );
    assert!(opf.contains("<dc:creator id=\"ill\">Drawer</dc:creator>"));
    assert!(!text_of(&scratch.book(), "toc.ncx").contains("docAuthor"));
    assert_eq!(
        book.read().details().unwrap().creators,
        Vec::<String>::new()
    );
    assert_clean(&scratch.book());
}

#[test]
fn a_new_author_carries_a_role_when_the_authors_kept_carry_one() {
    let scratch = Scratch::new("roles");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator id=\"creator1\">One</dc:creator>",
            "<meta refines=\"#creator1\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<dc:creator>Two</dc:creator>",
            "<dc:language>en</dc:language>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    book.edit_details(&details(
        "T",
        vec![
            added("Zero"),
            keep(0, "One"),
            keep(1, "Two"),
            added("Three"),
        ],
        CoverChange::Keep,
    ))
    .unwrap();
    let expected = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator id=\"creator2\">Zero</dc:creator>",
            "<meta refines=\"#creator2\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<meta refines=\"#creator1\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<dc:creator id=\"creator1\">One</dc:creator>",
            "<dc:creator>Two</dc:creator>",
            "<dc:creator id=\"creator3\">Three</dc:creator>",
            "<meta refines=\"#creator3\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<dc:language>en</dc:language>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    assert_eq!(
        book.read().details().unwrap().creators,
        vec![
            "Zero".to_owned(),
            "One".to_owned(),
            "Two".to_owned(),
            "Three".to_owned()
        ]
    );
    book.edit_details(&details(
        "T",
        vec![keep(2, "Two"), added("Four")],
        CoverChange::Keep,
    ))
    .unwrap();
    let opf = text_of(&scratch.book(), "content.opf");
    assert!(opf.contains("<dc:creator>Four</dc:creator>"), "{opf}");
    assert!(!opf.contains("property=\"role\""), "{opf}");
    assert_clean(&scratch.book());
}

#[test]
fn an_epub2_author_keeps_its_role_and_drops_a_stale_sort_name() {
    let scratch = Scratch::new("epub2");
    let opf = package(
        "2.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:3</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator opf:file-as=\"One, A\" opf:role=\"aut\">A One</dc:creator>",
            "<dc:creator opf:role=\"ill\">Drawer</dc:creator>",
            "<dc:language>en</dc:language>",
        ],
        &[NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    book.edit_details(&details(
        "T",
        vec![keep(0, "B One"), added("C Two")],
        CoverChange::Keep,
    ))
    .unwrap();
    let expected = package(
        "2.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:3</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator opf:role=\"aut\">B One</dc:creator>",
            "<dc:creator opf:role=\"aut\">C Two</dc:creator>",
            "<dc:creator opf:role=\"ill\">Drawer</dc:creator>",
            "<dc:language>en</dc:language>",
        ],
        &[NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    assert_eq!(
        text_of(&scratch.book(), "toc.ncx"),
        String::from_utf8(ncx(
            "<docTitle><text>T</text></docTitle>",
            &[("c1.xhtml", "One")]
        ))
        .unwrap()
    );
    assert_clean(&scratch.book());
}

#[test]
fn the_summary_names_every_author_the_details_dialog_edits_in_order() {
    let scratch = Scratch::new("summary-authors");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator id=\"a1\">First Fixture</dc:creator>",
            "<meta refines=\"#a1\" property=\"role\" scheme=\"marc:relators\">aut</meta>",
            "<dc:creator id=\"a2\">Drawing Fixture</dc:creator>",
            "<meta refines=\"#a2\" property=\"role\" scheme=\"marc:relators\">ill</meta>",
            "<dc:creator>  Second\n Fixture </dc:creator>",
            "<dc:creator opf:role=\"edt\">Editing Fixture</dc:creator>",
            "<dc:creator opf:role=\"AUT\">Third Fixture</dc:creator>",
            "<dc:contributor>Helping Fixture</dc:contributor>",
            "<dc:language>en</dc:language>",
        ],
        &[NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let names = |list: &[&str]| {
        list.iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    let before = names(&["First Fixture", "Second Fixture", "Third Fixture"]);
    assert_eq!(book.read().summary().authors, before);
    assert_eq!(book.read().details().unwrap().creators, before);
    book.edit_details(&details(
        "T",
        vec![
            keep(2, "Third Fixture"),
            keep(0, "First Fixture"),
            added("Fourth Fixture"),
        ],
        CoverChange::Keep,
    ))
    .unwrap();
    let after = names(&["Third Fixture", "First Fixture", "Fourth Fixture"]);
    assert_eq!(book.read().summary().authors, after);
    assert_eq!(scratch.open().read().summary().authors, after);
}

#[test]
fn a_new_cover_replaces_the_old_picture_in_place_in_its_own_format() {
    let scratch = Scratch::new("in-place");
    let book = scratch.place(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated/cover-epub3.epub"),
    );
    let before = entries(&scratch.book());
    book.edit_details(&details(
        "Cover Epub3",
        vec![keep(0, "Jadeslip Fixtures")],
        CoverChange::Set(validated(30, 40, ImageFormat::Jpeg)),
    ))
    .unwrap();
    let after = entries(&scratch.book());
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    for (name, bytes) in &before {
        if name != "OEBPS/Images/art.png" && name != "OEBPS/content.opf" {
            assert_eq!(&after[name], bytes, "{name} changed");
        }
    }
    let modified = "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>";
    assert_eq!(
        String::from_utf8(after["OEBPS/content.opf"].clone()).unwrap(),
        String::from_utf8(before["OEBPS/content.opf"].clone())
            .unwrap()
            .replace(
                modified,
                &format!("{modified}\n<meta name=\"cover\" content=\"art\"/>")
            )
    );
    assert_eq!(
        size_of(&after["OEBPS/Images/art.png"]),
        (30, 40, ImageFormat::Png)
    );
    let reader = book.read();
    assert_eq!(
        reader
            .summary()
            .cover
            .as_ref()
            .map(|cover| cover.entry.as_str()),
        Some("OEBPS/Images/art.png")
    );
    assert!(reader.cover_thumbnail().is_some());
    assert_clean(&scratch.book());
}

#[test]
fn a_cover_on_a_coverless_book_is_declared_for_both_reader_generations() {
    for (version, properties) in [("3.0", " properties=\"cover-image\""), ("2.0", "")] {
        let scratch = Scratch::new("fresh");
        let metadata = [
            "<dc:identifier id=\"uid\">urn:uuid:4</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta name=\"x\" content=\"y\"/>",
        ];
        let manifest: Vec<&str> = if version == "3.0" {
            vec![NAV_ITEM, NCX_ITEM, C1_ITEM]
        } else {
            vec![NCX_ITEM, C1_ITEM]
        };
        let opf = package(version, &metadata, &manifest, &[C1_ROW], &[]);
        let mut files: Vec<(&str, Vec<u8>)> = vec![
            (
                "OEBPS/toc.ncx",
                ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("OEBPS/c1.xhtml", CHAPTER.to_vec()),
        ];
        if version == "3.0" {
            files.push(("OEBPS/nav.xhtml", nav(&[("c1.xhtml", "One")], &[])));
            files.push(("OEBPS/cover.png", b"not listed and not mine".to_vec()));
        }
        let files: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, bytes)| (*name, bytes.as_slice()))
            .collect();
        let book = scratch.write("OEBPS/content.opf", &opf, &files);
        let (name, id) = if version == "3.0" {
            ("cover-2", "cover-image-2")
        } else {
            ("cover", "cover-image")
        };
        book.edit_details(&details(
            "T",
            vec![],
            CoverChange::Set(validated(20, 30, ImageFormat::Png)),
        ))
        .unwrap();
        let mut manifest_after = manifest.clone();
        let item =
            format!("<item id=\"{id}\" href=\"{name}.png\" media-type=\"image/png\"{properties}/>");
        manifest_after.push(&item);
        let meta = format!("<meta name=\"cover\" content=\"{id}\"/>");
        let expected = package(
            version,
            &[metadata[0], metadata[1], metadata[2], metadata[3], &meta],
            &manifest_after,
            &[C1_ROW],
            &[],
        );
        assert_eq!(
            text_of(&scratch.book(), "OEBPS/content.opf"),
            expected,
            "{version}"
        );
        let files = entries(&scratch.book());
        assert_eq!(
            size_of(&files[&format!("OEBPS/{name}.png")]),
            (20, 30, ImageFormat::Png)
        );
        let reader = book.read();
        assert!(reader.summary().cover.is_some(), "{version}");
        assert!(reader.details().unwrap().cover, "{version}");
        if version == "2.0" {
            assert_clean(&scratch.book());
        }
    }
}

#[test]
fn a_cover_named_only_by_the_old_meta_gains_the_epub3_property() {
    let scratch = Scratch::new("meta-only");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta name=\"cover\" content=\"pic\"/>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"pic\" href=\"pic.jpg\" media-type=\"image/jpeg\" />",
            "<item id=\"other\" href=\"other.png\" media-type=\"image/png\" properties=\"cover-image\"/>",
            C1_ITEM,
        ],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("pic.jpg", &picture(5, 5, ImageFormat::Jpeg)),
            ("other.png", &picture(6, 6, ImageFormat::Png)),
            ("c1.xhtml", CHAPTER),
        ],
    );
    assert_eq!(
        book.read()
            .summary()
            .cover
            .as_ref()
            .map(|cover| cover.entry.as_str()),
        Some("other.png")
    );
    book.edit_details(&details(
        "T",
        vec![],
        CoverChange::Set(validated(8, 9, ImageFormat::Jpeg)),
    ))
    .unwrap();
    let expected = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta name=\"cover\" content=\"other\"/>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"pic\" href=\"pic.jpg\" media-type=\"image/jpeg\" />",
            "<item id=\"other\" href=\"other.png\" media-type=\"image/png\" properties=\"cover-image\"/>",
            C1_ITEM,
        ],
        &[C1_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    assert_eq!(
        size_of(&entries(&scratch.book())["other.png"]),
        (8, 9, ImageFormat::Png)
    );

    let scratch = Scratch::new("meta-only-2");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:5</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<meta name=\"cover\" content=\"pic\"/>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"pic\" href=\"pic.jpg\" media-type=\"image/jpeg\" />",
            C1_ITEM,
        ],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("pic.jpg", &picture(5, 5, ImageFormat::Jpeg)),
            ("c1.xhtml", CHAPTER),
        ],
    );
    book.edit_details(&details(
        "T",
        vec![],
        CoverChange::Set(validated(8, 9, ImageFormat::Png)),
    ))
    .unwrap();
    assert!(text_of(&scratch.book(), "content.opf").contains(
        "<item id=\"pic\" href=\"pic.jpg\" media-type=\"image/jpeg\" properties=\"cover-image\" />"
    ));
    assert_eq!(
        size_of(&entries(&scratch.book())["pic.jpg"]),
        (8, 9, ImageFormat::Jpeg)
    );
    assert_clean(&scratch.book());
}

fn cover_page_book(scratch: &Scratch, shared: bool) -> Book {
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:6</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta name=\"cover\" content=\"cov\"/>",
            "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"cov\" href=\"images/cover.jpg\" media-type=\"image/jpeg\" properties=\"cover-image\"/>",
            "<item id=\"cp\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>",
            C1_ITEM,
            C2_ITEM,
        ],
        &["<itemref idref=\"cp\" linear=\"no\"/>", C1_ROW, C2_ROW],
        &[
            "<guide>",
            "<reference type=\"cover\" title=\"Cover\" href=\"cover.xhtml\"/>",
            "</guide>",
        ],
    );
    let info: &[u8] = if shared {
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>t</title></head><body><p>About</p><img src=\"images/cover.jpg\" alt=\"\"/></body></html>"
    } else {
        CHAPTER
    };
    scratch.write(
        "content.opf",
        &opf,
        &[
            (
                "nav.xhtml",
                &nav(
                    &[("cover.xhtml", "Cover"), ("c1.xhtml", "One"), ("c2.xhtml", "Two")],
                    &[("cover", "cover.xhtml", "Cover"), ("bodymatter", "c1.xhtml", "Start")],
                ),
            ),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("cover.xhtml", "Cover"), ("c1.xhtml", "One"), ("c2.xhtml", "Two")],
                ),
            ),
            ("images/cover.jpg", &picture(10, 15, ImageFormat::Jpeg)),
            (
                "cover.xhtml",
                b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Cover</title></head><body>\n<div class=\"c\"><img src=\"images/cover.jpg\" alt=\"Cover\"/></div>\n</body></html>",
            ),
            ("c1.xhtml", info),
            ("c2.xhtml", CHAPTER),
        ],
    )
}

#[test]
fn removing_a_cover_drops_the_picture_its_page_and_every_pointer() {
    let scratch = Scratch::new("remove");
    let book = cover_page_book(&scratch, false);
    assert_clean(&scratch.book());
    book.edit_details(&details("T", vec![], CoverChange::Remove))
        .unwrap();
    let files = entries(&scratch.book());
    assert!(!files.contains_key("images/cover.jpg"));
    assert!(!files.contains_key("cover.xhtml"));
    let expected = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:6</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM, C2_ITEM],
        &[C1_ROW, C2_ROW],
        &[],
    );
    assert_eq!(text_of(&scratch.book(), "content.opf"), expected);
    let nav_text = text_of(&scratch.book(), "nav.xhtml");
    assert!(!nav_text.contains("cover.xhtml"), "{nav_text}");
    assert!(nav_text.contains("bodymatter"));
    assert!(!text_of(&scratch.book(), "toc.ncx").contains("cover.xhtml"));
    let reader = book.read();
    assert_eq!(reader.summary().cover, None);
    assert!(!reader.details().unwrap().cover);
    assert_clean(&scratch.book());
}

#[test]
fn removing_a_cover_keeps_a_picture_another_page_shows() {
    let scratch = Scratch::new("shared");
    let book = cover_page_book(&scratch, true);
    book.edit_details(&details("T", vec![], CoverChange::Remove))
        .unwrap();
    let files = entries(&scratch.book());
    assert!(files.contains_key("images/cover.jpg"));
    assert!(!files.contains_key("cover.xhtml"));
    let opf = text_of(&scratch.book(), "content.opf");
    assert!(opf.contains("<item id=\"cov\" href=\"images/cover.jpg\" media-type=\"image/jpeg\"/>"));
    assert!(!opf.contains("name=\"cover\""));
    assert!(!opf.contains("<guide>"));
    assert_eq!(book.read().summary().cover, None);
    assert_clean(&scratch.book());
}

#[test]
fn removing_an_epub2_cover_cuts_its_svg_page_and_keeps_other_guide_entries() {
    let scratch = Scratch::new("svg");
    let opf = package(
        "2.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:7</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta name=\"cover\" content=\"cover\"/>",
        ],
        &[
            NCX_ITEM,
            "<item id=\"cover\" href=\"Images/cover.jpeg\" media-type=\"image/jpeg\"/>",
            "<item id=\"titlepage\" href=\"Text/titlepage.xhtml\" media-type=\"application/xhtml+xml\"/>",
            "<item id=\"c1\" href=\"Text/c1.xhtml\" media-type=\"application/xhtml+xml\"/>",
            "<item id=\"c2\" href=\"Text/c2.xhtml\" media-type=\"application/xhtml+xml\"/>",
        ],
        &["<itemref idref=\"titlepage\"/>", C1_ROW, C2_ROW],
        &[
            "<guide>",
            "<reference type=\"cover\" title=\"Cover\" href=\"Text/titlepage.xhtml\"/>",
            "<reference type=\"toc\" title=\"Contents\" href=\"Text/c1.xhtml\"/>",
            "</guide>",
        ],
    );
    let book = scratch.write(
        "OEBPS/content.opf",
        &opf,
        &[
            (
                "OEBPS/toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("Text/titlepage.xhtml", "Cover"), ("Text/c1.xhtml", "One"), ("Text/c2.xhtml", "Two")],
                ),
            ),
            ("OEBPS/Images/cover.jpeg", &picture(12, 18, ImageFormat::Jpeg)),
            (
                "OEBPS/Text/titlepage.xhtml",
                b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Cover</title></head><body><div><svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\" viewBox=\"0 0 12 18\"><image width=\"12\" height=\"18\" xlink:href=\"../Images/cover.jpeg\"/></svg></div></body></html>",
            ),
            ("OEBPS/Text/c1.xhtml", CHAPTER),
            ("OEBPS/Text/c2.xhtml", CHAPTER),
        ],
    );
    assert!(book.read().summary().cover.is_some());
    book.edit_details(&details("T", vec![], CoverChange::Remove))
        .unwrap();
    let expected = package(
        "2.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:7</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
        ],
        &[
            NCX_ITEM,
            "<item id=\"c1\" href=\"Text/c1.xhtml\" media-type=\"application/xhtml+xml\"/>",
            "<item id=\"c2\" href=\"Text/c2.xhtml\" media-type=\"application/xhtml+xml\"/>",
        ],
        &[C1_ROW, C2_ROW],
        &[
            "<guide>",
            "<reference type=\"toc\" title=\"Contents\" href=\"Text/c1.xhtml\"/>",
            "</guide>",
        ],
    );
    assert_eq!(text_of(&scratch.book(), "OEBPS/content.opf"), expected);
    let ncx_text = text_of(&scratch.book(), "OEBPS/toc.ncx");
    let points: Vec<&str> = ncx_text
        .split("<navPoint ")
        .skip(1)
        .map(|point| point.split('>').next().unwrap())
        .collect();
    assert_eq!(
        points,
        ["id=\"p1\" playOrder=\"1\"", "id=\"p2\" playOrder=\"2\""]
    );
    assert_eq!(book.read().summary().cover, None);
    assert_clean(&scratch.book());
}

#[test]
fn set_then_remove_returns_the_package_byte_equal_and_revert_leaves_no_orphans() {
    let scratch = Scratch::new("round");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:8</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:language>en</dc:language>",
            "<meta property=\"dcterms:modified\">2026-01-01T00:00:00Z</meta>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let original = entries(&scratch.book());
    let set = || {
        details(
            "T",
            vec![],
            CoverChange::Set(validated(16, 24, ImageFormat::Jpeg)),
        )
    };
    book.edit_details(&set()).unwrap();
    assert!(entries(&scratch.book()).contains_key("cover.jpg"));
    assert_clean(&scratch.book());
    book.revert(RevertTarget::WholeBook).unwrap();
    assert_eq!(entries(&scratch.book()), original);
    assert_clean(&scratch.book());
    book.edit_details(&set()).unwrap();
    assert_clean(&scratch.book());
    book.edit_details(&details("T", vec![], CoverChange::Remove))
        .unwrap();
    assert_eq!(entries(&scratch.book()), original);
    assert_eq!(book.read().summary().cover, None);
}

#[test]
fn hostile_details_stay_text() {
    let scratch = Scratch::new("hostile");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:9</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator>A</dc:creator>",
            "<dc:language>en</dc:language>",
        ],
        &[NAV_ITEM, NCX_ITEM, C1_ITEM],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let title = "</dc:title><dc:title>x]]>&amp;'\"\u{7}";
    let creators = ["<script>alert(1)</script>", "&lt;b&gt;", "a\u{0}b"];
    book.edit_details(&details(
        title,
        vec![keep(0, creators[0]), added(creators[1]), added(creators[2])],
        CoverChange::Keep,
    ))
    .unwrap();
    let got = book.read().details().unwrap();
    assert_eq!(got.title, clean_title(title));
    assert_eq!(
        got.creators,
        creators
            .iter()
            .map(|name| clean_title(name))
            .collect::<Vec<_>>()
    );
    let opf = text_of(&scratch.book(), "content.opf");
    assert_eq!(opf.matches("<dc:title").count(), 1);
    assert!(!opf.contains("<script"));
    assert_clean(&scratch.book());
}

#[test]
fn unusable_details_are_refused_and_change_nothing() {
    let scratch = Scratch::new("refuse");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:10</dc:identifier>",
            "<dc:title>T</dc:title>",
            "<dc:creator>A</dc:creator>",
            "<dc:language>en</dc:language>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"g\" href=\"g.gif\" media-type=\"image/gif\" properties=\"cover-image\"/>",
            C1_ITEM,
        ],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("g.gif", b"GIF89a"),
            ("c1.xhtml", CHAPTER),
        ],
    );
    let before = fs::read(scratch.book()).unwrap();
    let many: Vec<Creator> = (0..=MAX_CREATORS)
        .map(|at| added(&format!("n{at}")))
        .collect();
    let attempts = vec![
        (
            details(" \u{7} ", vec![keep(0, "A")], CoverChange::Keep),
            "needs a title",
        ),
        (
            details("T", vec![keep(0, "A"), added("  ")], CoverChange::Keep),
            "needs a name",
        ),
        (
            details("T", vec![keep(1, "A")], CoverChange::Keep),
            "changed while",
        ),
        (
            details("T", vec![keep(0, "A"), keep(0, "B")], CoverChange::Keep),
            "changed while",
        ),
        (details("T", many, CoverChange::Keep), "at most 100"),
        (
            details(
                "T",
                vec![keep(0, "A")],
                CoverChange::Set(validated(4, 4, ImageFormat::Png)),
            ),
            "cannot replace",
        ),
    ];
    for (attempt, why) in attempts {
        let error = book.edit_details(&attempt).unwrap_err();
        assert!(error.user_message().contains(why), "{error}");
        assert_eq!(fs::read(scratch.book()).unwrap(), before);
    }
    book.edit_details(&details("T", vec![keep(0, "A")], CoverChange::Remove))
        .unwrap();
    assert!(!entries(&scratch.book()).contains_key("g.gif"));
    assert!(!text_of(&scratch.book(), "content.opf").contains("g.gif"));
    assert_clean(&scratch.book());
}

#[test]
fn two_cover_items_become_one_when_a_cover_is_set() {
    let scratch = Scratch::new("two");
    let opf = package(
        "3.0",
        &[
            "<dc:identifier id=\"uid\">urn:uuid:11</dc:identifier>",
            "<dc:title>T</dc:title>",
        ],
        &[
            NAV_ITEM,
            NCX_ITEM,
            "<item id=\"p1\" href=\"p1.png\" media-type=\"image/png\" properties=\"cover-image\"/>",
            "<item id=\"p2\" href=\"p2.png\" media-type=\"image/png\" properties=\"cover-image\"/>",
            C1_ITEM,
        ],
        &[C1_ROW],
        &[],
    );
    let book = scratch.write(
        "content.opf",
        &opf,
        &[
            ("nav.xhtml", &nav(&[("c1.xhtml", "One")], &[])),
            (
                "toc.ncx",
                &ncx(
                    "<docTitle><text>T</text></docTitle>",
                    &[("c1.xhtml", "One")],
                ),
            ),
            ("p1.png", &picture(3, 3, ImageFormat::Png)),
            ("p2.png", &picture(3, 3, ImageFormat::Png)),
            ("c1.xhtml", CHAPTER),
        ],
    );
    book.edit_details(&details(
        "T",
        vec![],
        CoverChange::Set(validated(7, 7, ImageFormat::Png)),
    ))
    .unwrap();
    let opf = text_of(&scratch.book(), "content.opf");
    assert!(opf.contains("<item id=\"p2\" href=\"p2.png\" media-type=\"image/png\"/>"));
    assert!(opf.contains("<meta name=\"cover\" content=\"p1\"/>"));
    assert_clean(&scratch.book());
}

#[test]
fn a_cover_only_page_is_told_apart_from_a_page_with_words() {
    let covers = HashSet::from([EntryName::parse("i/c.jpg").unwrap()]);
    let name = EntryName::parse("t/p.xhtml").unwrap();
    let only = |body: &str| {
        let source = format!(
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>Cover</title></head><body>{body}</body></html>"
        );
        is_cover_only(&source, &name, &covers, &DEFAULT_LIMITS)
    };
    assert!(only("<div><img src=\"../i/c.jpg\" alt=\"x\"/></div>"));
    assert!(only("<p> </p><img src=\"../i/c.jpg\"/>"));
    assert!(!only("<p>Words</p><img src=\"../i/c.jpg\"/>"));
    assert!(!only(
        "<img src=\"../i/c.jpg\"/><img src=\"../i/other.jpg\"/>"
    ));
    assert!(!only("<video src=\"../i/c.jpg\"/>"));
    assert!(!only(""));
    assert!(!only("<![CDATA[x]]><img src=\"../i/c.jpg\"/>"));
}

fn proof_books(root: &Path) -> Vec<PathBuf> {
    let mut books: Vec<PathBuf> = fs::read_dir(root.join("fixtures/real"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    books.retain(|path| {
        path.extension()
            .is_some_and(|extension| extension == "epub")
            && !path.to_string_lossy().contains("xz")
    });
    books.sort();
    books.push(root.join("fixtures/generated/cover-epub2.epub"));
    books.push(root.join("fixtures/generated/cover-epub3.epub"));
    books
}

struct Stage {
    unlisted: BTreeSet<String>,
    missing: BTreeSet<String>,
    problems: BTreeSet<String>,
}

fn stage(book: &Path, kept: &Path, start: &Stage) -> (usize, bool) {
    fs::copy(book, kept).unwrap();
    let found = listing(kept);
    let new_unlisted = found.unlisted.difference(&start.unlisted).count();
    let new_missing = found.missing.difference(&start.missing).count();
    let new_problems = problems(kept).difference(&start.problems).count();
    assert_eq!(
        new_unlisted + new_missing + new_problems,
        0,
        "{}",
        kept.display()
    );
    assert!(found.covers <= 1);
    let reader = crate::Reader::open(File::open(kept).unwrap(), DEFAULT_LIMITS).unwrap();
    (entries(kept).len(), reader.summary().cover.is_some())
}

#[test]
#[ignore = "real books, counts only: cargo test --release -p jadeslip-core --lib real_books_take -- --ignored --nocapture"]
fn real_books_take_new_details_revert_and_take_them_again_without_orphans() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = root.join("target/details-proof");
    let _ = fs::remove_dir_all(&out);
    for source in proof_books(&root) {
        let stem = source.file_stem().unwrap().to_string_lossy().into_owned();
        let label = stem.rsplit('-').next().unwrap().to_owned();
        let dir = out.join(&label);
        fs::create_dir_all(dir.join("data")).unwrap();
        let path = dir.join("book.epub");
        fs::copy(&source, &path).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&path, perms).unwrap();
        fs::copy(&path, dir.join("0-before.epub")).unwrap();
        let first = listing(&path);
        let start = Stage {
            unlisted: first.unlisted,
            missing: first.missing,
            problems: problems(&path),
        };
        let before_entries = entries(&path).len();
        let book = Book::open_by_fingerprint(&path, &dir.join("data"), DEFAULT_LIMITS).unwrap();
        let had = book.read().details().unwrap();
        let ours = |first: bool| {
            vec![
                Creator {
                    name: "Edited Author".to_owned(),
                    from: first.then_some(0),
                },
                Creator {
                    name: "Second Author".to_owned(),
                    from: None,
                },
            ]
        };
        let set = |width| {
            details(
                "Edited Title",
                ours(!had.creators.is_empty()),
                CoverChange::Set(validated(width, width * 3 / 2, ImageFormat::Png)),
            )
        };
        book.edit_details(&set(600)).unwrap();
        let shown = book.read().details().unwrap();
        assert_eq!(shown.title, "Edited Title");
        assert_eq!(shown.creators, ["Edited Author", "Second Author"]);
        let (set_entries, set_cover) = stage(&path, &dir.join("1-set.epub"), &start);
        let mut kept = ours(true);
        kept[1].from = Some(1);
        book.edit_details(&details("Edited Title", kept, CoverChange::Remove))
            .unwrap();
        let (removed_entries, removed_cover) = stage(&path, &dir.join("2-removed.epub"), &start);
        book.revert(RevertTarget::WholeBook).unwrap();
        stage(&path, &dir.join("3-reverted.epub"), &start);
        let reverted_equal = entries(&path) == entries(&dir.join("0-before.epub"));
        assert!(reverted_equal);
        book.edit_details(&set(500)).unwrap();
        let (again_entries, again_cover) = stage(&path, &dir.join("4-again.epub"), &start);
        assert!(set_cover && !removed_cover && again_cover);
        println!(
            "{label}: entries {before_entries} -> set {set_entries} -> removed {removed_entries} -> reverted equal {reverted_equal} -> again {again_entries}; authors before {}, new orphans 0, new problems 0",
            had.creators.len()
        );
    }
}
