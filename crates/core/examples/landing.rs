use jadeslip_core::{ChapterIx, ChapterKind, Limits, Reader};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

const USAGE: &str =
    "usage: cargo run --release -p jadeslip-core --example landing -- <book.epub or folder>...";

fn books(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_owned()];
    }
    let mut found: Vec<PathBuf> = fs::read_dir(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
        })
        .collect();
    found.sort();
    found
}

fn landing(path: &Path) -> String {
    let reader = match File::open(path)
        .map_err(|error| error.to_string())
        .and_then(|file| {
            Reader::open(file, Limits::default()).map_err(|error| error.user_message())
        }) {
        Ok(reader) => reader,
        Err(message) => return format!("-\t-\t-\t-\t-\t-\trefused: {message}"),
    };
    let ix = match reader.start_chapter() {
        Ok(ix) => ix,
        Err(error) => return format!("-\t-\t-\t-\t-\t-\terror: {}", error.user_message()),
    };
    let row = &reader.rows()[ix.0 as usize];
    let kind = match reader.render(ix).map(|rendered| rendered.kind) {
        Ok(ChapterKind::Text) => "text",
        Ok(ChapterKind::ImagePage) => "image",
        Ok(ChapterKind::Empty) => "empty",
        Err(_) => "unrenderable",
    };
    let order: Vec<ChapterIx> = reader.reading_order().map(|row| row.ix).collect();
    let first_href = order
        .first()
        .and_then(|first| reader.rows()[first.0 as usize].href.as_ref())
        .map_or("-", |href| href.as_str());
    format!(
        "{}\t{}\t{}\t{kind}\t{}\t{}\t{first_href}",
        ix.0 + 1,
        reader.rows().len(),
        row.href.as_ref().map_or("?", |href| href.as_str()),
        if row.is_nav {
            "contents page"
        } else if order.contains(&ix) {
            "in the reading order"
        } else {
            "outside the reading order"
        },
        order.len()
    )
}

fn main() {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    println!("book\titem\titems\tentry\tkind\trow\tturns\tfirst turned to");
    for book in paths.iter().flat_map(|path| books(path)) {
        let name = book.file_name().map_or_else(
            || book.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        println!("{name}\t{}", landing(&book));
    }
}
