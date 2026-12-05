use super::*;
use crate::DEFAULT_LIMITS;
use crate::common::fixture;
use image::{GenericImageView, RgbImage};
use jadeslip_fixtures::png;
use jadeslip_fixtures::zip::{DEFLATE, STORED, ZipWriter};
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Manifest<'a> {
    id: &'a str,
    href: &'a str,
    media_type: &'a str,
    properties: &'a str,
}

const fn item<'a>(id: &'a str, href: &'a str, media_type: &'a str) -> Manifest<'a> {
    Manifest {
        id,
        href,
        media_type,
        properties: "",
    }
}

const fn marked<'a>(id: &'a str, href: &'a str, media_type: &'a str) -> Manifest<'a> {
    Manifest {
        id,
        href,
        media_type,
        properties: "nav cover-image",
    }
}

fn book(items: &[Manifest], meta_cover: Option<&str>, files: &[(&str, Vec<u8>)]) -> Reader {
    book_in("3.0", items, meta_cover, files)
}

fn book_in(
    version: &str,
    items: &[Manifest],
    meta_cover: Option<&str>,
    files: &[(&str, Vec<u8>)],
) -> Reader {
    let mut all = vec![item("c0", "c0.xhtml", XHTML)];
    all.extend_from_slice(items);
    let mut files = files.to_vec();
    files.push(("c0.xhtml", page("<p>x</p>")));
    epub(
        "content.opf",
        &package(version, meta_cover, &all, &["c0"], None),
        &files,
    )
}

const XHTML: &str = "application/xhtml+xml";

fn package(
    version: &str,
    meta_cover: Option<&str>,
    items: &[Manifest],
    spine: &[&str],
    guide_cover: Option<&str>,
) -> String {
    let manifest: String = items
        .iter()
        .map(|item| {
            format!(
                "<item id=\"{}\" href=\"{}\" media-type=\"{}\" properties=\"{}\"/>",
                item.id, item.href, item.media_type, item.properties
            )
        })
        .collect();
    let spine: String = spine
        .iter()
        .map(|id| format!("<itemref idref=\"{id}\"/>"))
        .collect();
    let meta = meta_cover.map_or(String::new(), |content| {
        format!("<meta name=\"cover\" content=\"{content}\"/>")
    });
    let guide = guide_cover.map_or(String::new(), |href| {
        format!("<guide><reference type=\"cover\" title=\"Cover\" href=\"{href}\"/></guide>")
    });
    format!(
        "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"{version}\"><metadata><dc:title xmlns:dc=\"http://purl.org/dc/elements/1.1/\">Cover</dc:title>{meta}</metadata><manifest>{manifest}</manifest><spine>{spine}</spine>{guide}</package>"
    )
}

fn page(body: &str) -> Vec<u8> {
    format!("<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><head><title>t</title></head><body>{body}</body></html>").into_bytes()
}

fn epub(opf_name: &str, opf: &str, files: &[(impl AsRef<str>, Vec<u8>)]) -> Reader {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path: PathBuf =
        jadeslip_fixtures::scratch::scratch(&format!("cover-{n}")).join("book.epub");
    let container = format!(
        "<?xml version=\"1.0\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"{opf_name}\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>"
    );
    let mut zip = ZipWriter::new(File::create(&path).unwrap());
    zip.add(b"mimetype", b"application/epub+zip", STORED)
        .unwrap();
    zip.add(b"META-INF/container.xml", container.as_bytes(), DEFLATE)
        .unwrap();
    zip.add(opf_name.as_bytes(), opf.as_bytes(), DEFLATE)
        .unwrap();
    for (name, bytes) in files {
        zip.add(name.as_ref().as_bytes(), bytes, DEFLATE).unwrap();
    }
    zip.finish().unwrap();
    Reader::open(File::open(&path).unwrap(), DEFAULT_LIMITS).unwrap()
}

struct Folder<'a> {
    version: &'a str,
    meta_cover: Option<&'a str>,
    items: &'a [Manifest<'a>],
    spine: &'a [&'a str],
    guide_cover: Option<&'a str>,
    files: &'a [(&'a str, Vec<u8>)],
}

impl Folder<'_> {
    fn open(&self) -> Reader {
        let files: Vec<(String, Vec<u8>)> = self
            .files
            .iter()
            .map(|(name, bytes)| (format!("OEBPS/{name}"), bytes.clone()))
            .collect();
        epub(
            "OEBPS/content.opf",
            &package(
                self.version,
                self.meta_cover,
                self.items,
                self.spine,
                self.guide_cover,
            ),
            &files,
        )
    }
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&picture)
        .unwrap();
    out
}

fn cover_entry(reader: &Reader) -> Option<String> {
    reader
        .summary()
        .cover
        .as_ref()
        .map(|cover| cover.entry.as_str().to_owned())
}

fn thumbnail_size(reader: &Reader) -> Option<(u32, u32)> {
    let bytes = reader.cover_thumbnail()?;
    let picture = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).unwrap();
    Some(picture.dimensions())
}

#[test]
fn the_epub3_cover_image_property_wins() {
    let reader = book(
        &[
            item("cover", "cover.jpg", "image/jpeg"),
            marked("art", "art.png", "image/png"),
        ],
        Some("cover"),
        &[
            ("cover.jpg", jpeg(100, 150)),
            ("art.png", png::cover(1, 600, 900)),
        ],
    );
    assert_eq!(cover_entry(&reader).as_deref(), Some("art.png"));
    assert_eq!(thumbnail_size(&reader), Some((400, 600)));
}

#[test]
fn the_epub2_meta_names_the_cover() {
    let reader = book(
        &[
            item("plate", "plate.jpg", "image/jpeg"),
            item("front", "front.jpg", "image/jpeg"),
        ],
        Some("front"),
        &[("plate.jpg", jpeg(80, 80)), ("front.jpg", jpeg(1200, 1600))],
    );
    assert_eq!(cover_entry(&reader).as_deref(), Some("front.jpg"));
    assert_eq!(thumbnail_size(&reader), Some((400, 533)));
}

#[test]
fn an_image_named_cover_is_the_last_resort() {
    let reader = book_in(
        "2.0",
        &[
            item("plate", "images/plate.jpg", "image/jpeg"),
            item("pic", "images/Cover-Front.JPG", "image/jpeg"),
        ],
        None,
        &[
            ("images/plate.jpg", jpeg(80, 80)),
            ("images/Cover-Front.JPG", jpeg(300, 200)),
        ],
    );
    assert_eq!(
        cover_entry(&reader).as_deref(),
        Some("images/Cover-Front.JPG")
    );
    assert_eq!(thumbnail_size(&reader), Some((300, 200)), "never enlarged");
}

const PLATE: Manifest = item("plate", "Images/plate.jpg", "image/jpeg");
const FRONT: Manifest = item("img_978", "Images/978.jpg", "image/jpeg");

fn pictures() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("Images/plate.jpg", jpeg(80, 80)),
        ("Images/978.jpg", jpeg(600, 900)),
    ]
}

fn chapter_one(files: &mut Vec<(&str, Vec<u8>)>) -> Manifest<'static> {
    files.push(("Text/one.xhtml", page("<h1>One</h1><p>It began.</p>")));
    item("one", "Text/one.xhtml", XHTML)
}

#[test]
fn an_epub2_meta_may_name_the_cover_by_its_path() {
    for content in ["Images/978.jpg", "./Images/978.jpg", "Images/97%38.jpg"] {
        let mut files = pictures();
        let one = chapter_one(&mut files);
        let reader = Folder {
            version: "2.0",
            meta_cover: Some(content),
            items: &[one, PLATE, FRONT],
            spine: &["one"],
            guide_cover: None,
            files: &files,
        }
        .open();
        assert_eq!(
            cover_entry(&reader).as_deref(),
            Some("OEBPS/Images/978.jpg"),
            "{content}"
        );
        assert_eq!(thumbnail_size(&reader), Some((400, 600)), "{content}");
    }

    let mut files = vec![("Images/front page.jpg", jpeg(300, 450))];
    let one = chapter_one(&mut files);
    let spaced = Folder {
        version: "2.0",
        meta_cover: Some("Images/front page.jpg"),
        items: &[one, item("pic", "Images/front%20page.jpg", "image/jpeg")],
        spine: &["one"],
        guide_cover: None,
        files: &files,
    }
    .open();
    assert_eq!(
        cover_entry(&spaced).as_deref(),
        Some("OEBPS/Images/front page.jpg")
    );
}

#[test]
fn a_meta_path_to_no_usable_picture_names_no_cover() {
    for content in ["Images/gone.jpg", "Text/one.xhtml", "../Images/978.jpg"] {
        let mut files = pictures();
        let one = chapter_one(&mut files);
        let reader = Folder {
            version: "2.0",
            meta_cover: Some(content),
            items: &[one, PLATE, FRONT],
            spine: &["one"],
            guide_cover: None,
            files: &files,
        }
        .open();
        assert_eq!(cover_entry(&reader), None, "{content}");
    }
}

#[test]
fn the_guides_cover_page_gives_its_one_picture() {
    for body in [
        "<div><img src=\"../Images/978.jpg\" alt=\"Cover\"/></div>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 600 900\"><image width=\"600\" height=\"900\" xlink:href=\"../Images/978.jpg\"/></svg>",
        "<p><img src=\"../Images/978.jpg\"/></p><p><img src=\"../Images/978.jpg\"/></p>",
    ] {
        let mut files = pictures();
        let one = chapter_one(&mut files);
        files.push(("Text/front.xhtml", page(body)));
        let reader = Folder {
            version: "2.0",
            meta_cover: None,
            items: &[one, item("front", "Text/front.xhtml", XHTML), PLATE, FRONT],
            spine: &["one", "front"],
            guide_cover: Some("Text/front.xhtml#top"),
            files: &files,
        }
        .open();
        assert_eq!(
            cover_entry(&reader).as_deref(),
            Some("OEBPS/Images/978.jpg"),
            "{body}"
        );
    }
}

#[test]
fn the_first_page_may_be_the_cover_page() {
    let mut files = pictures();
    let one = chapter_one(&mut files);
    files.push(("start.xhtml", page("<img src=\"Images/978.jpg\"/>")));
    let reader = Folder {
        version: "2.0",
        meta_cover: None,
        items: &[item("start", "start.xhtml", XHTML), one, PLATE, FRONT],
        spine: &["start", "one"],
        guide_cover: None,
        files: &files,
    }
    .open();
    assert_eq!(
        cover_entry(&reader).as_deref(),
        Some("OEBPS/Images/978.jpg")
    );
}

#[test]
fn a_page_with_words_or_several_pictures_is_not_a_cover_page() {
    for body in [
        "<img src=\"Images/plate.jpg\"/><p>Published by Plate House</p>",
        "<img src=\"Images/978.jpg\"/><img src=\"Images/plate.jpg\"/>",
        "<img src=\"Images/missing.jpg\"/>",
        "<img src=\"Images/978.jpg\"/><video src=\"clip.mp4\"/>",
    ] {
        let mut files = pictures();
        let one = chapter_one(&mut files);
        files.push(("start.xhtml", page(body)));
        let reader = Folder {
            version: "2.0",
            meta_cover: None,
            items: &[item("start", "start.xhtml", XHTML), one, PLATE, FRONT],
            spine: &["start", "one"],
            guide_cover: Some("start.xhtml"),
            files: &files,
        }
        .open();
        assert_eq!(cover_entry(&reader), None, "{body}");
    }

    let mut files = pictures();
    let one = chapter_one(&mut files);
    files.push(("start.xhtml", page("<img src=\"Images/art.gif\"/>")));
    files.push(("Images/art.gif", b"GIF89a not really".to_vec()));
    let gif = Folder {
        version: "2.0",
        meta_cover: None,
        items: &[
            item("start", "start.xhtml", XHTML),
            one,
            item("art", "Images/art.gif", "image/gif"),
        ],
        spine: &["start", "one"],
        guide_cover: None,
        files: &files,
    }
    .open();
    assert_eq!(cover_entry(&gif), None);
}

#[test]
fn the_meta_path_comes_before_the_cover_page_and_the_page_before_a_name() {
    let mut files = pictures();
    let one = chapter_one(&mut files);
    files.push(("start.xhtml", page("<img src=\"Images/plate.jpg\"/>")));
    files.push(("Images/cover-old.jpg", jpeg(90, 90)));
    let items = [
        item("start", "start.xhtml", XHTML),
        one,
        item("old", "Images/cover-old.jpg", "image/jpeg"),
        PLATE,
        FRONT,
    ];
    let open = |meta_cover| {
        Folder {
            version: "2.0",
            meta_cover,
            items: &items,
            spine: &["start", "one"],
            guide_cover: Some("start.xhtml"),
            files: &files,
        }
        .open()
    };
    assert_eq!(
        cover_entry(&open(Some("Images/978.jpg"))).as_deref(),
        Some("OEBPS/Images/978.jpg")
    );
    assert_eq!(
        cover_entry(&open(None)).as_deref(),
        Some("OEBPS/Images/plate.jpg")
    );
}

#[test]
fn an_epub3_book_reads_no_meta_path_or_cover_page() {
    let mut files = pictures();
    let one = chapter_one(&mut files);
    files.push(("start.xhtml", page("<img src=\"Images/978.jpg\"/>")));
    let items = [item("start", "start.xhtml", XHTML), one, PLATE, FRONT];
    let unmarked = Folder {
        version: "3.0",
        meta_cover: Some("Images/978.jpg"),
        items: &items,
        spine: &["start", "one"],
        guide_cover: Some("start.xhtml"),
        files: &files,
    }
    .open();
    assert_eq!(cover_entry(&unmarked), None);

    let marked_items = [
        item("start", "start.xhtml", XHTML),
        items[1],
        marked("plate", "Images/plate.jpg", "image/jpeg"),
        FRONT,
    ];
    let marked = Folder {
        version: "3.0",
        meta_cover: Some("Images/978.jpg"),
        items: &marked_items,
        spine: &["start", "one"],
        guide_cover: Some("start.xhtml"),
        files: &files,
    }
    .open();
    assert_eq!(
        cover_entry(&marked).as_deref(),
        Some("OEBPS/Images/plate.jpg")
    );
}

#[test]
fn an_epub3_book_names_its_cover_or_has_none() {
    let reader = book(
        &[item("cover-pic", "images/cover.jpg", "image/jpeg")],
        None,
        &[("images/cover.jpg", jpeg(300, 200))],
    );
    assert_eq!(cover_entry(&reader), None);
    assert_eq!(reader.cover_thumbnail(), None);
}

#[test]
fn a_book_without_any_cover_has_none() {
    let reader = book(
        &[item("plate", "plate.png", "image/png")],
        None,
        &[("plate.png", png::cover(2, 100, 100))],
    );
    assert_eq!(cover_entry(&reader), None);
    assert_eq!(reader.cover_thumbnail(), None);
}

#[test]
fn a_broken_reference_falls_through_to_the_next_rule() {
    let missing_entry = book(
        &[
            marked("art", "art.png", "image/png"),
            item("front", "front.jpg", "image/jpeg"),
        ],
        Some("front"),
        &[("front.jpg", jpeg(200, 300))],
    );
    assert_eq!(cover_entry(&missing_entry).as_deref(), Some("front.jpg"));
    assert_eq!(thumbnail_size(&missing_entry), Some((200, 300)));

    let missing_item = book_in(
        "2.0",
        &[item("cover-pic", "pic.png", "image/png")],
        Some("nothing-here"),
        &[("pic.png", png::cover(3, 120, 180))],
    );
    assert_eq!(cover_entry(&missing_item).as_deref(), Some("pic.png"));
    assert_eq!(thumbnail_size(&missing_item), Some((120, 180)));

    let nothing_left = book(
        &[marked("art", "art.png", "image/png")],
        Some("nothing-here"),
        &[],
    );
    assert_eq!(cover_entry(&nothing_left), None);
    assert_eq!(nothing_left.cover_thumbnail(), None);
}

#[test]
fn svg_gif_and_webp_covers_count_as_none() {
    for (href, media_type) in [
        ("cover.svg", "image/svg+xml"),
        ("cover.gif", "image/gif"),
        ("cover.webp", "image/webp"),
    ] {
        let reader = book(
            &[marked("cover", href, media_type)],
            Some("cover"),
            &[(href, b"GIF89a not really".to_vec())],
        );
        assert_eq!(cover_entry(&reader), None, "{media_type}");
        assert_eq!(reader.cover_thumbnail(), None, "{media_type}");
    }
}

#[test]
fn a_header_claiming_a_huge_picture_is_refused() {
    let reader = book(
        &[marked("art", "art.png", "image/png")],
        None,
        &[("art.png", png::claiming(50_000, 50_000))],
    );
    assert_eq!(cover_entry(&reader).as_deref(), Some("art.png"));
    assert_eq!(reader.cover_thumbnail(), None);
    let wide = |width| {
        book(
            &[marked("art", "art.png", "image/png")],
            None,
            &[("art.png", png::cover(6, width, 20))],
        )
    };
    assert!(
        wide(6000).cover_thumbnail().is_some(),
        "the control decodes"
    );
    assert_eq!(wide(6001).cover_thumbnail(), None);
}

#[test]
fn a_cover_entry_over_the_cap_is_refused() {
    let padded = |extra: u64| {
        let mut bytes = png::cover(4, 60, 90);
        bytes.resize(bytes.len() + extra as usize, 0);
        bytes
    };
    let under = book(
        &[marked("art", "art.png", "image/png")],
        None,
        &[("art.png", padded(MAX_COVER_BYTES - (1 << 20)))],
    );
    assert_eq!(
        thumbnail_size(&under),
        Some((60, 90)),
        "the control decodes"
    );
    let over = book(
        &[marked("art", "art.png", "image/png")],
        None,
        &[("art.png", padded(MAX_COVER_BYTES))],
    );
    assert_eq!(cover_entry(&over).as_deref(), Some("art.png"));
    assert_eq!(over.cover_thumbnail(), None);
}

#[test]
fn a_cover_is_read_by_its_bytes_not_its_label() {
    let png_as_jpeg = book(
        &[
            item("image_0", "cover.png", "image/png"),
            marked("cover-img", "image.jpg", "image/jpeg"),
        ],
        Some("cover-img"),
        &[
            ("cover.png", png::cover(5, 600, 800)),
            ("image.jpg", png::cover(5, 600, 800)),
        ],
    );
    assert_eq!(cover_entry(&png_as_jpeg).as_deref(), Some("image.jpg"));
    assert_eq!(thumbnail_size(&png_as_jpeg), Some((400, 533)));

    let jpeg_as_png = book(
        &[marked("art", "art.png", "image/png")],
        None,
        &[("art.png", jpeg(120, 180))],
    );
    assert_eq!(thumbnail_size(&jpeg_as_png), Some((120, 180)));
}

#[test]
fn corrupt_bytes_give_none() {
    let mut truncated = jpeg(400, 600);
    truncated.truncate(200);
    let mut gif = b"GIF89a".to_vec();
    gif.resize(64, 0);
    for bytes in [b"not a picture at all".to_vec(), truncated, gif] {
        let reader = book(
            &[marked("art", "art.jpg", "image/jpeg")],
            None,
            &[("art.jpg", bytes)],
        );
        assert_eq!(reader.cover_thumbnail(), None);
    }
}

#[test]
fn the_generated_cover_books_are_found_by_their_own_rule() {
    for (name, entry) in [
        ("cover-epub3", "OEBPS/Images/art.png"),
        ("cover-epub2", "OEBPS/Images/front.png"),
    ] {
        let reader = Reader::open(File::open(fixture(name)).unwrap(), DEFAULT_LIMITS).unwrap();
        assert_eq!(cover_entry(&reader).as_deref(), Some(entry), "{name}");
        let (width, height) = thumbnail_size(&reader).unwrap();
        assert!(width <= 400 && height <= 600 && width > 0, "{name}");
    }
    let plain = Reader::open(File::open(fixture("toc-nav-only")).unwrap(), DEFAULT_LIMITS).unwrap();
    assert_eq!(plain.cover_thumbnail(), None);
}

#[test]
#[ignore = "real books, counts only: cargo test --release -p jadeslip-core --lib real_book_covers -- --ignored --nocapture"]
fn real_book_covers_are_found_and_shrunk() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/real");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    paths.retain(|path| {
        path.extension()
            .is_some_and(|extension| extension == "epub")
    });
    let (mut found, mut shrunk, mut slowest) = (0, 0, 0.0f64);
    for path in &paths {
        let reader = Reader::open(File::open(path).unwrap(), DEFAULT_LIMITS).unwrap();
        found += usize::from(reader.summary().cover.is_some());
        let started = std::time::Instant::now();
        if let Some(size) = thumbnail_size(&reader) {
            assert!(size.0 <= 400 && size.1 <= 600);
            shrunk += 1;
        }
        slowest = slowest.max(started.elapsed().as_secs_f64() * 1e3);
    }
    println!(
        "real books {}, covers found {found}, thumbnails {shrunk}, slowest {slowest:.0} ms",
        paths.len()
    );
}

fn refusal(bytes: Vec<u8>) -> String {
    match ValidatedImage::check(bytes) {
        Ok(image) => panic!("accepted {image:?}"),
        Err(error) => error.user_message(),
    }
}

#[test]
fn a_picked_cover_must_be_a_jpeg_or_png() {
    let mut gif = b"GIF89a".to_vec();
    gif.resize(64, 0);
    let mut webp = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
    webp.resize(64, 0);
    for bytes in [
        Vec::new(),
        b"not a picture at all".to_vec(),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        gif,
        webp,
        b"PK\x03\x04 an epub".to_vec(),
    ] {
        assert!(refusal(bytes).contains("JPEG or PNG"));
    }
}

#[test]
fn a_picked_cover_over_the_caps_is_refused() {
    let mut padded = png::cover(4, 60, 90);
    padded.resize(MAX_COVER_BYTES as usize + 1, 0);
    assert!(refusal(padded).contains("16 MB"));
    assert!(refusal(png::claiming(50_000, 50_000)).contains("6000"));
    assert!(refusal(png::cover(6, 6001, 20)).contains("6000"));
    assert!(
        ValidatedImage::check(png::cover(6, 6000, 20)).is_ok(),
        "the control passes"
    );
    let mut truncated = jpeg(400, 600);
    truncated.truncate(200);
    assert!(refusal(truncated).contains("damaged"));
}

#[test]
fn a_picked_cover_reads_from_a_file_only_up_to_the_cap() {
    let dir = jadeslip_fixtures::scratch::scratch("picked-cover");
    let small = dir.join("small.png");
    std::fs::write(&small, png::cover(7, 30, 40)).unwrap();
    assert_eq!(ValidatedImage::read(&small).unwrap().size(), (30, 40));
    let large = dir.join("large.png");
    let mut padded = png::cover(7, 30, 40);
    padded.resize(MAX_COVER_BYTES as usize + 4096, 0);
    std::fs::write(&large, padded).unwrap();
    assert!(
        ValidatedImage::read(&large)
            .unwrap_err()
            .user_message()
            .contains("16 MB")
    );
    assert!(ValidatedImage::read(&dir.join("absent.png")).is_err());
    assert!(
        ValidatedImage::read(&dir)
            .unwrap_err()
            .user_message()
            .contains("not a picture file")
    );
}

#[cfg(unix)]
#[test]
fn a_picked_pipe_is_refused_without_waiting_for_a_writer() {
    let dir = jadeslip_fixtures::scratch::scratch("picked-pipe");
    let pipe = dir.join("cover.png");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(ValidatedImage::read(&pipe).map(|image| image.size()));
    });
    let answer = receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("reading a pipe must not wait for a writer");
    assert!(
        answer
            .unwrap_err()
            .user_message()
            .contains("not a picture file")
    );
}

#[test]
fn a_picked_cover_converts_to_the_books_cover_format() {
    let picked = ValidatedImage::check(png::cover(8, 120, 180)).unwrap();
    assert_eq!(picked.format(), CoverFormat::Png);
    assert_eq!(
        picked.encoded_as(CoverFormat::Png).unwrap(),
        png::cover(8, 120, 180)
    );
    let as_jpeg = picked.encoded_as(CoverFormat::Jpeg).unwrap();
    assert_eq!(image::guess_format(&as_jpeg).unwrap(), ImageFormat::Jpeg);
    assert_eq!(
        image::load_from_memory(&as_jpeg).unwrap().dimensions(),
        (120, 180)
    );

    let photo = ValidatedImage::check(jpeg(90, 60)).unwrap();
    let as_png = photo.encoded_as(CoverFormat::Png).unwrap();
    assert_eq!(image::guess_format(&as_png).unwrap(), ImageFormat::Png);
    assert_eq!(
        image::load_from_memory(&as_png).unwrap().dimensions(),
        (90, 60)
    );

    let preview = image::load_from_memory(photo.preview()).unwrap();
    assert_eq!(preview.dimensions(), (90, 60));
    let big = ValidatedImage::check(jpeg(1200, 1800)).unwrap();
    assert_eq!(
        image::load_from_memory(big.preview()).unwrap().dimensions(),
        (400, 600)
    );
}

#[test]
fn a_transparent_png_turns_white_not_black_as_a_jpeg() {
    let clear = image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 0, 0]));
    let mut bytes = Vec::new();
    clear
        .write_with_encoder(PngEncoder::new(&mut bytes))
        .unwrap();
    let as_jpeg = ValidatedImage::check(bytes)
        .unwrap()
        .encoded_as(CoverFormat::Jpeg)
        .unwrap();
    let pixel = image::load_from_memory(&as_jpeg)
        .unwrap()
        .to_rgb8()
        .get_pixel(5, 5)
        .0;
    assert!(pixel.iter().all(|channel| *channel > 240), "{pixel:?}");
}
