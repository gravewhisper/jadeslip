use crate::{DEFAULT_LIMITS, Reader};
use jadeslip_fixtures::png;
use jadeslip_fixtures::zip::{DEFLATE, STORED, ZipWriter};
use std::fs::File;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

const COVER: &str = "<div><img src=\"cover.png\" alt=\"\"/></div>";

#[derive(Clone, Copy)]
struct Page<'a> {
    href: &'a str,
    body: &'a str,
    linear: bool,
    properties: &'a str,
}

const fn page<'a>(href: &'a str, body: &'a str) -> Page<'a> {
    Page {
        href,
        body,
        linear: true,
        properties: "",
    }
}

const fn aside<'a>(href: &'a str, body: &'a str) -> Page<'a> {
    Page {
        href,
        body,
        linear: false,
        properties: "",
    }
}

const fn contents(href: &str) -> Page<'_> {
    Page {
        href,
        body: "",
        linear: true,
        properties: "nav",
    }
}

#[derive(Clone, Copy)]
struct Shape<'a> {
    version: &'a str,
    spine: &'a [Page<'a>],
    guide_cover: Option<&'a str>,
    cover_image: bool,
    toc: &'a str,
}

fn xhtml(body: &str) -> Vec<u8> {
    format!("<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>t</title></head><body>{body}</body></html>").into_bytes()
}

impl Shape<'_> {
    fn open(&self) -> Reader {
        let nav = format!("<nav epub:type=\"toc\"><ol>{}</ol></nav>", self.toc);
        let mut manifest = String::new();
        let mut spine = String::new();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for (at, page) in self.spine.iter().enumerate() {
            manifest.push_str(&format!(
                "<item id=\"p{at}\" href=\"{}\" media-type=\"application/xhtml+xml\" properties=\"{}\"/>",
                page.href, page.properties
            ));
            let linear = if page.linear { "" } else { " linear=\"no\"" };
            spine.push_str(&format!("<itemref idref=\"p{at}\"{linear}/>"));
            let body = if page.properties.contains("nav") {
                nav.as_str()
            } else {
                page.body
            };
            files.push((format!("OEBPS/{}", page.href), xhtml(body)));
        }
        if !self
            .spine
            .iter()
            .any(|page| page.properties.contains("nav"))
        {
            manifest.push_str(
                "<item id=\"toc\" href=\"toc.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>",
            );
            files.push(("OEBPS/toc.xhtml".to_owned(), xhtml(&nav)));
        }
        let picture = if self.cover_image { "cover-image" } else { "" };
        manifest.push_str(&format!(
            "<item id=\"art\" href=\"cover.png\" media-type=\"image/png\" properties=\"{picture}\"/>"
        ));
        files.push(("OEBPS/cover.png".to_owned(), png::cover(1, 60, 90)));
        let guide = self.guide_cover.map_or(String::new(), |href| {
            format!("<guide><reference type=\"cover\" title=\"Cover\" href=\"{href}\"/></guide>")
        });
        let opf = format!(
            "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"{}\"><metadata><dc:title xmlns:dc=\"http://purl.org/dc/elements/1.1/\">Landing</dc:title></metadata><manifest>{manifest}</manifest><spine>{spine}</spine>{guide}</package>",
            self.version
        );
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = jadeslip_fixtures::scratch::scratch(&format!("landing-{n}")).join("book.epub");
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.add(b"mimetype", b"application/epub+zip", STORED)
            .unwrap();
        zip.add(
            b"META-INF/container.xml",
            b"<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>",
            DEFLATE,
        )
        .unwrap();
        zip.add(b"OEBPS/content.opf", opf.as_bytes(), DEFLATE)
            .unwrap();
        for (name, bytes) in &files {
            zip.add(name.as_bytes(), bytes, DEFLATE).unwrap();
        }
        zip.finish().unwrap();
        Reader::open(File::open(&path).unwrap(), DEFAULT_LIMITS).unwrap()
    }

    fn lands_on(&self) -> String {
        let reader = self.open();
        let start = reader.start_chapter().unwrap();
        reader.rows()[start.0 as usize]
            .href
            .as_ref()
            .unwrap()
            .as_str()
            .to_owned()
    }
}

fn turn(reader: &Reader, from: &str, forward: bool) -> Option<String> {
    let href = |ix: crate::ChapterIx| {
        reader.rows()[ix.0 as usize]
            .href
            .as_ref()
            .unwrap()
            .as_str()
            .to_owned()
    };
    let at = reader
        .rows()
        .iter()
        .find(|row| row.href.as_ref().is_some_and(|name| name.as_str() == from))
        .unwrap()
        .ix;
    reader.neighbour(at, forward).map(href)
}

const CHAPTERS_TOC: &str =
    "<li><a href=\"ch1.xhtml\">Chapter 1</a></li><li><a href=\"ch2.xhtml\">Chapter 2</a></li>";

const CH1: Page = page("ch1.xhtml", "<h1>Chapter 1</h1><p>It begins.</p>");
const CH2: Page = page("ch2.xhtml", "<h1>Chapter 2</h1><p>It goes on.</p>");

#[test]
fn a_cover_page_the_guide_names_opens_first_even_outside_the_reading_order() {
    let shape = Shape {
        version: "2.0",
        spine: &[
            aside("cover.xhtml", COVER),
            page("title.xhtml", "<h1>The Book</h1>"),
            CH1,
            CH2,
        ],
        guide_cover: Some("cover.xhtml#start"),
        cover_image: false,
        toc: CHAPTERS_TOC,
    };
    assert_eq!(shape.lands_on(), "OEBPS/cover.xhtml");
    let epub3 = Shape {
        version: "3.0",
        ..shape
    };
    assert_eq!(epub3.lands_on(), "OEBPS/cover.xhtml");
}

#[test]
fn a_cover_page_in_the_reading_order_opens_first_before_the_first_contents_entry() {
    let shape = Shape {
        version: "2.0",
        spine: &[
            page("Cover.xhtml", COVER),
            page("Information.xhtml", "<h1>Information</h1><p>Source.</p>"),
            CH1,
        ],
        guide_cover: Some("Cover.xhtml"),
        cover_image: false,
        toc: "<li><a href=\"Information.xhtml\">Information</a></li><li><a href=\"ch1.xhtml\">Chapter 1</a></li>",
    };
    assert_eq!(shape.lands_on(), "OEBPS/Cover.xhtml");
}

#[test]
fn an_epub3_title_page_marked_by_calibre_opens_first_even_outside_the_reading_order() {
    let shape = Shape {
        version: "3.0",
        spine: &[
            Page {
                properties: "calibre:title-page",
                ..aside("titlepage.xhtml", COVER)
            },
            CH1,
            CH2,
        ],
        guide_cover: None,
        cover_image: true,
        toc: CHAPTERS_TOC,
    };
    assert_eq!(shape.lands_on(), "OEBPS/titlepage.xhtml");
}

#[test]
fn a_cover_outside_the_reading_order_that_no_one_names_gives_way_to_the_next_page() {
    let talisman = Shape {
        version: "3.0",
        spine: &[
            aside("cover.xhtml", COVER),
            page(
                "intro.xhtml",
                "<h1>Talisman Emperor</h1><p>Source: a web page.</p><img src=\"cover.png\" alt=\"\"/>",
            ),
            contents("nav.xhtml"),
            page("volume_1.xhtml", "<h1>Volume 1</h1>"),
            page("chapter_1.xhtml", "<h1>Chapter 1</h1><p>Dusk fell.</p>"),
            page("chapter_2.xhtml", "<h1>Chapter 2</h1><p>Departure.</p>"),
        ],
        guide_cover: None,
        cover_image: true,
        toc: "<li><a href=\"volume_1.xhtml\">Volume 1</a><ol><li><a href=\"chapter_1.xhtml\">Chapter 1</a></li><li><a href=\"chapter_2.xhtml\">Chapter 2</a></li></ol></li>",
    };
    assert_eq!(talisman.lands_on(), "OEBPS/intro.xhtml");
    let named_elsewhere = Shape {
        version: "2.0",
        spine: &[
            aside("notes.xhtml", "<p>Notes.</p>"),
            aside("cover.xhtml", COVER),
            CH1,
            CH2,
        ],
        guide_cover: Some("cover.xhtml"),
        cover_image: false,
        toc: CHAPTERS_TOC,
    };
    assert_eq!(named_elsewhere.lands_on(), "OEBPS/ch1.xhtml");
}

#[test]
fn pages_outside_the_reading_order_open_only_when_nothing_else_is_there() {
    let shape = Shape {
        version: "3.0",
        spine: &[
            aside("notes.xhtml", "<p>Notes.</p>"),
            aside("map.xhtml", "<p>A map.</p>"),
        ],
        guide_cover: None,
        cover_image: false,
        toc: "<li><a href=\"map.xhtml\">Map</a></li>",
    };
    assert_eq!(shape.lands_on(), "OEBPS/notes.xhtml");
}

#[test]
fn a_contents_page_first_in_the_reading_order_opens_first() {
    let shape = Shape {
        version: "3.0",
        spine: &[
            contents("contents.xhtml"),
            page("body.xhtml", "<br/>"),
            page("body1.xhtml", "<h1>New Life</h1><p>Max.</p>"),
            page("body2.xhtml", "<h1>Sister</h1><p>Yu'er.</p>"),
        ],
        guide_cover: None,
        cover_image: false,
        toc: "<li><a href=\"body.xhtml\">The Lust System</a><ol><li><a href=\"body1.xhtml\">1_New_Life</a></li><li><a href=\"body2.xhtml\">2_Sister</a></li></ol></li>",
    };
    assert_eq!(shape.lands_on(), "OEBPS/contents.xhtml");
}

#[test]
fn an_empty_part_page_first_is_passed_over_for_the_next_page() {
    let shape = Shape {
        version: "3.0",
        spine: &[page("part.xhtml", "<p><br/></p>"), CH1, CH2],
        guide_cover: None,
        cover_image: false,
        toc: "<li><a href=\"part.xhtml\">Part One</a><ol><li><a href=\"ch1.xhtml\">Chapter 1</a></li><li><a href=\"ch2.xhtml\">Chapter 2</a></li></ol></li>",
    };
    assert_eq!(shape.lands_on(), "OEBPS/ch1.xhtml");
}

#[test]
fn a_book_with_no_cover_opens_on_its_first_page_even_before_the_contents_begin() {
    let front_matter = Shape {
        version: "3.0",
        spine: &[page("copyright.xhtml", "<p>Copyright 2026.</p>"), CH1, CH2],
        guide_cover: None,
        cover_image: false,
        toc: CHAPTERS_TOC,
    };
    assert_eq!(front_matter.lands_on(), "OEBPS/copyright.xhtml");
    let chapters_only = Shape {
        spine: &[CH1, CH2],
        ..front_matter
    };
    assert_eq!(chapters_only.lands_on(), "OEBPS/ch1.xhtml");
}

#[test]
fn turning_back_from_the_first_page_reaches_a_named_cover_outside_the_reading_order() {
    let dune = Shape {
        version: "2.0",
        spine: &[
            aside("cover.xhtml", COVER),
            page("title.xhtml", "<h1>Dune</h1>"),
            CH1,
            CH2,
        ],
        guide_cover: Some("cover.xhtml"),
        cover_image: false,
        toc: CHAPTERS_TOC,
    };
    let calibre = Shape {
        version: "3.0",
        spine: &[
            Page {
                properties: "calibre:title-page",
                ..aside("cover.xhtml", COVER)
            },
            page("title.xhtml", "<h1>Dune</h1>"),
            CH1,
            CH2,
        ],
        guide_cover: None,
        cover_image: true,
        ..dune
    };
    for shape in [dune, calibre] {
        let reader = shape.open();
        assert_eq!(
            turn(&reader, "OEBPS/title.xhtml", false).as_deref(),
            Some("OEBPS/cover.xhtml")
        );
        assert_eq!(
            turn(&reader, "OEBPS/cover.xhtml", true).as_deref(),
            Some("OEBPS/title.xhtml")
        );
        assert_eq!(turn(&reader, "OEBPS/cover.xhtml", false), None);
    }
}

#[test]
fn a_named_cover_outside_the_reading_order_is_not_counted_or_called_a_chapter() {
    let shape = Shape {
        version: "2.0",
        spine: &[aside("cover.xhtml", COVER), CH1, CH2],
        guide_cover: Some("cover.xhtml"),
        cover_image: false,
        toc: CHAPTERS_TOC,
    };
    let reader = shape.open();
    let cover = reader.start_chapter().unwrap();
    assert_eq!(reader.summary().linear_chapters, 2);
    let resume = reader.resume_point(cover, None).unwrap();
    assert_eq!(resume.chapter_label, "Cover");
    assert_eq!(resume.ordinal, None);
    assert!(resume.progress < 0.5, "{}", resume.progress);
    let next = turn(&reader, "OEBPS/cover.xhtml", true).unwrap();
    let first = reader
        .rows()
        .iter()
        .find(|row| row.href.as_ref().is_some_and(|name| name.as_str() == next))
        .unwrap();
    assert_eq!(first.linear_ordinal, Some(1));
    let in_order = Shape {
        spine: &[page("cover.xhtml", COVER), CH1, CH2],
        ..shape
    }
    .open();
    let cover = in_order.start_chapter().unwrap();
    assert_eq!(
        in_order.resume_point(cover, None).unwrap().chapter_label,
        "Cover"
    );
}

#[test]
fn pages_outside_the_reading_order_that_no_one_names_are_not_turned_to() {
    let reader = Shape {
        version: "2.0",
        spine: &[
            aside("notes.xhtml", "<p>Notes.</p>"),
            aside("cover.xhtml", COVER),
            CH1,
            aside("map.xhtml", "<p>A map.</p>"),
            CH2,
        ],
        guide_cover: Some("cover.xhtml"),
        cover_image: false,
        toc: CHAPTERS_TOC,
    }
    .open();
    assert_eq!(turn(&reader, "OEBPS/ch1.xhtml", false), None);
    assert_eq!(
        turn(&reader, "OEBPS/ch1.xhtml", true).as_deref(),
        Some("OEBPS/ch2.xhtml")
    );
    assert_eq!(
        turn(&reader, "OEBPS/ch2.xhtml", false).as_deref(),
        Some("OEBPS/ch1.xhtml")
    );
    assert_eq!(reader.summary().linear_chapters, 2);
}

#[test]
fn turning_onto_an_empty_part_page_shows_it() {
    let reader = Shape {
        version: "3.0",
        spine: &[
            contents("contents.xhtml"),
            page("body.xhtml", "<br/>"),
            page("body1.xhtml", "<h1>New Life</h1><p>Max.</p>"),
            page("body2.xhtml", "<h1>Sister</h1><p>Yu'er.</p>"),
        ],
        guide_cover: None,
        cover_image: false,
        toc: "<li><a href=\"body.xhtml\">The Lust System</a><ol><li><a href=\"body1.xhtml\">1_New_Life</a></li><li><a href=\"body2.xhtml\">2_Sister</a></li></ol></li>",
    }
    .open();
    assert_eq!(
        turn(&reader, "OEBPS/contents.xhtml", true).as_deref(),
        Some("OEBPS/body.xhtml")
    );
    assert_eq!(
        turn(&reader, "OEBPS/body1.xhtml", false).as_deref(),
        Some("OEBPS/body.xhtml")
    );
    assert_eq!(
        turn(&reader, "OEBPS/body.xhtml", true).as_deref(),
        Some("OEBPS/body1.xhtml")
    );
}
