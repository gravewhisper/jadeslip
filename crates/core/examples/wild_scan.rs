use jadeslip_core::{ChapterKind, Extracted, Limits, Reader};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const USAGE: &str =
    "usage: cargo run --release -p jadeslip-core --example wild_scan -- <out.tsv> <folder>...";

const KNOWN: &str = "a abbr acronym address area article aside audio b base basefont bdi bdo big blink blockquote body br button canvas caption center cite code col colgroup data datalist dd del details dfn dialog dir div dl dt em embed fieldset figcaption figure font footer form frame frameset h1 h2 h3 h4 h5 h6 head header hgroup hr html i iframe image img input ins kbd label legend li link listing main map mark marquee menu meta meter nav nobr noframes noscript object ol optgroup option output p param picture plaintext pre progress q rb rp rt rtc ruby s samp script search section select slot small source spacer span strike strong style sub summary sup table tbody td template textarea tfoot th thead time title tr track tt u ul var video wbr xmp \
svg altglyph animate animatemotion animatetransform circle clippath color-profile cursor defs desc ellipse feblend fecolormatrix fecomponenttransfer fecomposite feconvolvematrix fediffuselighting fedisplacementmap fedistantlight fedropshadow feflood fefunca fefuncb fefuncg fefuncr fegaussianblur feimage femerge femergenode femorphology feoffset fepointlight fespecularlighting fespotlight fetile feturbulence filter font-face foreignobject g glyph hkern line lineargradient marker mask metadata missing-glyph mpath path pattern polygon polyline radialgradient rect set stop switch symbol text textpath tref tspan use view vkern \
math annotation annotation-xml maction maligngroup malignmark menclose merror mfenced mfrac mglyph mi mlabeledtr mlongdiv mmultiscripts mn mo mover mpadded mphantom mprescripts mroot mrow ms mscarries mscarry msgroup msline mspace msqrt msrow mstack mstyle msub msubsup msup mtable mtd mtext mtr munder munderover none semantics case default trigger";

const HIDDEN: &[&str] = &[
    "script", "style", "template", "noscript", "title", "iframe", "object", "applet", "noframes",
    "form", "select", "textarea", "datalist", "dialog", "button", "video", "audio", "canvas",
    "marquee", "map", "svg", "math",
];

const COLUMNS: &str = "file\tsource\tstatus\tmessage\topen_ms\ttotal_ms\tchapters\trender_failed\tfirst_failure\trepaired\tfirst_warning\tempty\ttoc_source\ttoc_entries\ttoc_unresolved\tstart\tfffd\tbad_utf8_chapters\tunknown_tags\tfirst_unknown_tag\tlow_text_chapters\tfirst_low_text\tflags";

static ENTITY: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new("&#?[A-Za-z0-9]{1,10};").expect("a valid pattern"));

thread_local! {
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

#[derive(Default)]
struct Row {
    file: String,
    source: String,
    status: &'static str,
    message: String,
    open_ms: u128,
    total_ms: u128,
    chapters: usize,
    render_failed: usize,
    first_failure: String,
    repaired: usize,
    first_warning: String,
    empty: usize,
    toc_source: String,
    toc_entries: usize,
    toc_unresolved: usize,
    start: String,
    fffd: usize,
    bad_utf8: usize,
    unknown_tags: usize,
    first_unknown: String,
    low_text: usize,
    first_low_text: String,
}

impl Row {
    fn flags(&self) -> Vec<&'static str> {
        let checks = [
            ("refused", self.status == "refused"),
            ("panic", self.status == "panic"),
            ("render_failed", self.render_failed > 0),
            ("repaired", self.repaired > 0),
            ("empty_chapters", self.empty > 0),
            (
                "no_toc",
                self.toc_source == "HeadingsPending" || self.toc_source.starts_with("error"),
            ),
            (
                "toc_dead_links",
                self.toc_entries > 0 && self.toc_unresolved == self.toc_entries,
            ),
            ("start_failed", self.start.starts_with("error")),
            ("fffd", self.fffd > 0),
            ("bad_utf8", self.bad_utf8 > 0),
            ("unknown_tags", self.unknown_tags > 0),
            ("low_text", self.low_text > 0),
        ];
        checks
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(name, _)| name)
            .collect()
    }

    fn tsv(&self) -> String {
        [
            self.file.clone(),
            self.source.clone(),
            self.status.to_owned(),
            clean(&self.message),
            self.open_ms.to_string(),
            self.total_ms.to_string(),
            self.chapters.to_string(),
            self.render_failed.to_string(),
            clean(&self.first_failure),
            self.repaired.to_string(),
            clean(&self.first_warning),
            self.empty.to_string(),
            self.toc_source.clone(),
            self.toc_entries.to_string(),
            self.toc_unresolved.to_string(),
            clean(&self.start),
            self.fffd.to_string(),
            self.bad_utf8.to_string(),
            self.unknown_tags.to_string(),
            clean(&self.first_unknown),
            self.low_text.to_string(),
            clean(&self.first_low_text),
            self.flags().join(","),
        ]
        .join("\t")
    }
}

fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect()
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

fn find_ci(text: &str, from: usize, needle: &str) -> Option<usize> {
    let lower = text.get(from..)?.to_ascii_lowercase();
    lower.find(needle).map(|at| at + from)
}

fn crude_text(raw: &str) -> (String, Vec<String>) {
    let known: Vec<&str> = KNOWN.split_whitespace().collect();
    let mut at = find_ci(raw, 0, "<body").unwrap_or(0);
    let mut text = String::new();
    let mut unknown = Vec::new();
    while let Some(lt) = raw[at..].find('<').map(|i| i + at) {
        text.push_str(&raw[at..lt]);
        let rest = &raw[lt..];
        let skip_to = |end: &str| {
            raw[lt + 1..]
                .find(end)
                .map_or(raw.len(), |i| lt + 1 + i + end.len())
        };
        if rest.starts_with("<!--") {
            at = skip_to("-->");
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            at = skip_to(">");
            continue;
        }
        let closing = rest.starts_with("</");
        let name: String = rest[if closing { 2 } else { 1 }..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
            .collect();
        let lower = name.to_ascii_lowercase();
        let local = lower.rsplit(':').next().expect("a last part");
        let prefixed = lower.contains(':') && !local.is_empty() && !lower.starts_with(':');
        let tag_like = |&end: &usize| {
            name.chars().next().is_some_and(char::is_alphabetic) && !rest[1..end].contains('<')
        };
        let Some(end) = rest.find('>').filter(tag_like) else {
            text.push('<');
            at = lt + 1;
            continue;
        };
        let self_closed = rest[..end].ends_with('/');
        if !closing && !self_closed && HIDDEN.contains(&local) {
            let end = format!("</{lower}");
            at = find_ci(raw, lt + 1, &end).map_or(raw.len(), |i| i + end.len());
            continue;
        }
        if prefixed || known.contains(&lower.as_str()) {
            at = lt + end + 1;
            continue;
        }
        if !closing {
            unknown.push(rest[..end + 1].to_owned());
        }
        text.push('<');
        at = lt + 1;
    }
    text.push_str(&raw[at..]);
    (ENTITY.replace_all(&text, "").into_owned(), unknown)
}

fn scan(path: &Path, row: &mut Row) {
    let started = Instant::now();
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            row.status = "refused";
            row.message = error.to_string();
            return;
        }
    };
    let reader = match Reader::open(file, Limits::default()) {
        Ok(reader) => reader,
        Err(error) => {
            row.status = "refused";
            row.message = error.user_message();
            row.open_ms = started.elapsed().as_millis();
            return;
        }
    };
    row.status = "opened";
    row.open_ms = started.elapsed().as_millis();
    match reader.toc() {
        Ok(toc) => {
            row.toc_source = format!("{:?}", toc.source);
            row.toc_entries = toc.entries.len();
            row.toc_unresolved = toc.entries.iter().filter(|e| e.target.is_none()).count();
        }
        Err(error) => row.toc_source = format!("error: {}", error.user_message()),
    }
    row.start = match reader.start_chapter() {
        Ok(ix) => ix.0.to_string(),
        Err(error) => format!("error: {}", error.user_message()),
    };
    for chapter in reader.rows().iter().filter(|r| !r.is_nav) {
        row.chapters += 1;
        let href = chapter.href.as_ref().map_or("?", |h| h.as_str()).to_owned();
        match reader.render(chapter.ix) {
            Ok(rendered) => {
                if let Some(warning) = rendered.warnings.first() {
                    row.repaired += 1;
                    if row.first_warning.is_empty() {
                        row.first_warning = format!("{href}: {warning}");
                    }
                }
                if rendered.kind == ChapterKind::Empty {
                    row.empty += 1;
                }
            }
            Err(error) => {
                row.render_failed += 1;
                if row.first_failure.is_empty() {
                    row.first_failure = format!("{href}: {}", error.user_message());
                }
                continue;
            }
        }
        let bytes = match reader.extract(chapter.ix) {
            Ok(Extracted::Document(bytes)) => bytes,
            Ok(Extracted::Image { .. }) => continue,
            Err(error) => {
                row.render_failed += 1;
                if row.first_failure.is_empty() {
                    row.first_failure = format!("{href}: extract: {}", error.user_message());
                }
                continue;
            }
        };
        let utf16 = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
        if !utf16 && std::str::from_utf8(&bytes).is_err() {
            row.bad_utf8 += 1;
        }
        let shown = match reader.visible_text(chapter.ix) {
            Ok(text) => text.as_str().to_owned(),
            Err(error) => {
                row.render_failed += 1;
                if row.first_failure.is_empty() {
                    row.first_failure = format!("{href}: text: {}", error.user_message());
                }
                continue;
            }
        };
        row.fffd += shown.matches('\u{fffd}').count();
        let (crude, unknown) = crude_text(&String::from_utf8_lossy(&bytes));
        if row.first_unknown.is_empty()
            && let Some(tag) = unknown.first()
        {
            row.first_unknown = format!("{href}: {tag}");
        }
        row.unknown_tags += unknown.len();
        let (ours, theirs) = (letters(&shown), letters(&crude));
        if ours * 100 < theirs * 97 && theirs - ours >= 10 {
            row.low_text += 1;
            if row.first_low_text.is_empty() {
                row.first_low_text = format!("{href}: {ours} of {theirs} letters");
            }
        }
    }
    row.total_ms = started.elapsed().as_millis();
}

fn epubs(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            epubs(&path, out)?;
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("epub"))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn source_of(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).expect("a path under its root");
    let mut parts = rel.components();
    match (parts.next(), parts.next()) {
        (Some(first), Some(_)) => first.as_os_str().to_string_lossy().into_owned(),
        _ => root
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    }
}

fn summary<'a>(rows: &'a [Row]) -> String {
    let mut classes: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    for row in rows {
        for flag in row.flags() {
            classes.entry(flag).or_default().push(row);
        }
    }
    let mut ranked: Vec<_> = classes.into_iter().collect();
    ranked.sort_by_key(|(_, hit)| std::cmp::Reverse(hit.len()));
    let mut out = format!(
        "{} books scanned\n\nclass\tbooks\tby source\texamples\n",
        rows.len()
    );
    for (flag, hit) in &ranked {
        let mut sources: BTreeMap<&str, usize> = BTreeMap::new();
        for row in hit {
            *sources.entry(&row.source).or_default() += 1;
        }
        let by_source: Vec<String> = sources.iter().map(|(s, n)| format!("{s}={n}")).collect();
        let examples: Vec<&str> = hit.iter().take(2).map(|row| row.file.as_str()).collect();
        out += &format!(
            "{flag}\t{}\t{}\t{}\n",
            hit.len(),
            by_source.join(" "),
            examples.join(" ")
        );
    }
    let after_href = |text: &'a str| text.split_once(": ").map_or("", |(_, m)| m);
    for name in ["refused", "panic", "render_failed", "repaired"] {
        let mut counts: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for row in rows {
            let message = match name {
                "render_failed" => after_href(&row.first_failure),
                "repaired" => after_href(&row.first_warning),
                _ if row.status == name => &row.message,
                _ => "",
            };
            if !message.is_empty() {
                let short: String = clean(message).chars().take(120).collect();
                counts.entry(short).or_default().push(&row.file);
            }
        }
        let mut top: Vec<_> = counts.into_iter().collect();
        top.sort_by_key(|(_, files)| std::cmp::Reverse(files.len()));
        out += &format!("\n{name} messages\n");
        for (message, files) in top.iter().take(12) {
            out += &format!("{}\t{message}\t{}\n", files.len(), files[0]);
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let mut books = Vec::new();
    for folder in &args[1..] {
        let root = PathBuf::from(folder);
        let mut found = Vec::new();
        if let Err(error) = epubs(&root, &mut found) {
            eprintln!("could not read {folder}: {error}");
            std::process::exit(1);
        }
        books.extend(
            found
                .into_iter()
                .map(|path| (source_of(&root, &path), path)),
        );
    }
    books.sort();
    panic::set_hook(Box::new(|info| {
        PANIC.with(|p| *p.borrow_mut() = info.to_string())
    }));
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some((source, path)) = books.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut row = Row {
                        file: path.display().to_string(),
                        source: source.clone(),
                        ..Row::default()
                    };
                    if panic::catch_unwind(AssertUnwindSafe(|| scan(path, &mut row))).is_err() {
                        row.status = "panic";
                        row.message = PANIC.with(|p| p.borrow().clone());
                    }
                    eprintln!("{}\t{}", row.status, row.file);
                    done.lock().unwrap().push(row);
                }
            });
        }
    });
    let mut rows = done.into_inner().unwrap();
    rows.sort_by(|a, b| a.file.cmp(&b.file));
    let mut tsv = format!("{COLUMNS}\n");
    for row in &rows {
        tsv += &row.tsv();
        tsv.push('\n');
    }
    let report = summary(&rows);
    let written = fs::write(&args[0], tsv)
        .and_then(|()| fs::write(format!("{}.summary.txt", args[0]), &report));
    if let Err(error) = written {
        eprintln!("could not write {}: {error}", args[0]);
        std::process::exit(1);
    }
    if let Err(error) = std::io::stdout().write_all(report.as_bytes()) {
        eprintln!("could not print the summary: {error}");
        std::process::exit(1);
    }
}
