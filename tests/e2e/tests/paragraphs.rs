use jadeslip_core::{ChapterIx, DEFAULT_LIMITS, Extracted, Reader};
use jadeslip_e2e::{App, KEY_ESCAPE, MASK_CTRL, generated_book, scratch_dir};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const KEY_E: u32 = 0x65;
const KEY_F: u32 = 0x66;
const BREAKS: u64 = 0;
const SPACERS: u64 = 1;
const FEW_SPACERS: u64 = 2;
const LONG_BREAKS: u64 = 3;
const BOOK_SPACERS: u64 = 4;
const LINE_PX: f64 = 18.0 * 1.6;

const INSTALL: &str = r"(async()=>{
  window.__main = await import('/main.js');
  window.__map = await import('/textmap.js');
  const element = (id) => document.getElementById(id);
  const scroller = element('scroller');
  const shadow = () => element('book-host').shadowRoot;
  const body = () => shadow().querySelector('.ss-body');
  const pitch = () => parseFloat(getComputedStyle(element('book-host')).lineHeight);
  const nodeWith = (needle) => {
    const walker = document.createTreeWalker(body(), NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) if (node.data.includes(needle)) return node;
    return null;
  };
  const charBox = (node, offset) => {
    const range = document.createRange();
    range.setStart(node, offset);
    range.setEnd(node, offset + 1);
    return range.getClientRects()[0] ?? null;
  };
  const startOf = (needle) => {
    const node = nodeWith(needle);
    return node && charBox(node, node.data.indexOf(needle));
  };
  const endOf = (needle) => {
    const node = nodeWith(needle);
    return node && charBox(node, node.data.trimEnd().length - 1);
  };
  window.__gaps = (pairs) => pairs.map(([from, to]) => {
    const end = endOf(from);
    const start = startOf(to);
    return end && start ? Math.round(((start.top - end.top) / pitch()) * 100) / 100 : null;
  });
  window.__lefts = (needles) => needles.map((needle) => startOf(needle)?.left ?? null);
  window.__select = (needle) => {
    const node = nodeWith(needle);
    const at = node.data.indexOf(needle);
    document.getSelection().setBaseAndExtent(node, at, node, at + needle.length);
    return true;
  };
  window.__caretBefore = (needle) => {
    const node = nodeWith(needle);
    const at = node.data.indexOf(needle);
    document.getSelection().setBaseAndExtent(node, at, node, at);
    return true;
  };
  window.__hit = () => {
    const current = CSS.highlights.get('ss-search-current');
    const range = current?.size ? [...current.values()][0] : null;
    if (!range) return { matched: '', height: 0, inView: false };
    const box = range.getBoundingClientRect();
    const view = scroller.getBoundingClientRect();
    return { matched: range.toString(), height: box.height, inView: box.top >= view.top && box.bottom <= view.bottom };
  };
  window.__point = () => {
    const top = scroller.getBoundingClientRect().top;
    const point = window.__map.pointAtTop(body(), top);
    return point && { block: point.block, offset_u16: point.offset_u16, top: window.__map.topOfPoint(body(), point) };
  };
  window.__topOf = (point) => window.__map.topOfPoint(body(), point);
  window.__marks = () => [...document.querySelectorAll('#notes-list .note')].length;
  window.__box = (selector) => {
    const box = document.querySelector(selector).getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2, height: box.height };
  };
  window.__markJump = (quote) => {
    const jump = [...document.querySelectorAll('#notes-list .notejump')].find((node) => node.querySelector('.notetext').textContent === quote);
    if (!jump) return null;
    const box = jump.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  };
  window.__query = (text) => {
    const input = element('search-input');
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  };
  window.__row = (text) => {
    const list = element('search-results').getBoundingClientRect();
    const row = [...element('search-results').querySelectorAll('.result')].find((node) => {
      const box = node.getBoundingClientRect();
      const middle = box.top + box.height / 2;
      return !node.hidden && node.querySelector('.mark').textContent === text && middle > list.top && middle < list.bottom;
    });
    if (!row) return null;
    const box = row.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  };
  window.__state = () => ({
    mode: element('mode-edit').classList.contains('on') ? 'edit' : 'read',
    unsaved: !element('unsaved').hidden,
    where: element('where-title').textContent,
    room: scroller.scrollHeight - scroller.clientHeight,
  });
  window.__slide = (id, value) => {
    const input = element(id);
    input.value = value;
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new Event('change'));
    return true;
  };
  return true;
})()";

const BREAK_PAIRS: &str = r#"[["First paragraph.","Second paragraph."],["Second paragraph.","A single break"],["A single break","Third paragraph."],["Third paragraph.","Fourth paragraph"],["A paragraph of its own.","Its neighbour"]]"#;

fn settle(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn wait_until(app: &mut App, what: &str, mut test: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !test(app) {
        assert!(Instant::now() < deadline, "{what} never happened");
        settle(20);
    }
}

fn copy_of_book(label: &str) -> PathBuf {
    let dir = scratch_dir().join(label);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("book.epub");
    fs::copy(generated_book("paragraph-breaks"), &path).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    fs::set_permissions(&path, perms).unwrap();
    path
}

fn launch(label: &str) -> (App, PathBuf) {
    let book = copy_of_book(label);
    let mut app = App::launch(Some(&book), &[]);
    app.wait_first_text();
    app.assert_on_headless_output();
    app.js(INSTALL);
    (app, book)
}

fn go(app: &mut App, ix: u64, title: &str) {
    app.js(&format!("window.__main.goTo({ix}).then(()=>true)"));
    wait_until(app, title, |app| state(app)["where"] == json!(title));
    settle(100);
}

fn spacing(app: &mut App, hundredths: u32) {
    app.js(&format!("window.__slide('layout-paraGap',{hundredths})"));
    settle(50);
}

fn gaps(app: &mut App, pairs: &str) -> Vec<f64> {
    app.js(&format!("window.__gaps({pairs})"))
        .as_array()
        .unwrap()
        .iter()
        .map(|gap| {
            gap.as_f64()
                .unwrap_or_else(|| panic!("a gap could not be measured in {pairs}"))
        })
        .collect()
}

fn assert_lines(what: &str, got: &[f64], wanted: &[f64]) {
    assert_eq!(got.len(), wanted.len(), "{what}: {got:?}");
    for (got_one, wanted_one) in got.iter().zip(wanted) {
        assert!(
            (got_one - wanted_one).abs() <= 0.05,
            "{what}: got {got:?} lines, wanted {wanted:?}"
        );
    }
}

fn state(app: &mut App) -> Value {
    app.js("window.__state()")
}

fn wait_mode(app: &mut App, mode: &str) {
    wait_until(app, &format!("mode {mode}"), |app| {
        state(app)["mode"] == json!(mode)
    });
}

fn chapter_xhtml(book: &Path, ix: u32) -> String {
    let reader = Reader::open(File::open(book).unwrap(), DEFAULT_LIMITS).unwrap();
    match reader.extract(ChapterIx(ix)).unwrap() {
        Extracted::Document(bytes) => String::from_utf8(bytes).unwrap(),
        Extracted::Image { .. } => panic!("chapter {ix} is an image"),
    }
}

#[test]
#[ignore = "GUI: tests/e2e/run.sh paragraphs, headless output"]
fn runs_of_breaks_are_paragraphs_that_follow_the_spacing_and_the_indent() {
    let (mut app, _) = launch("breaks");
    go(&mut app, BREAKS, "Breaks");

    spacing(&mut app, 0);
    let at_zero = gaps(&mut app, BREAK_PAIRS);
    println!("spacing 0: {at_zero:?} lines");
    spacing(&mut app, 100);
    let at_one = gaps(&mut app, BREAK_PAIRS);
    println!("spacing 1.0: {at_one:?} lines");
    assert_lines("spacing 0", &at_zero, &[1.0, 1.0, 1.0, 1.0, 1.0]);
    let paragraph = 1.0 + 18.0 / LINE_PX;
    assert_lines(
        "spacing 1.0",
        &at_one,
        &[paragraph, 1.0, paragraph, paragraph, paragraph],
    );

    app.js("window.__slide('layout-indent',20)");
    settle(50);
    let lefts: Vec<f64> = app
        .js(r#"window.__lefts(["First paragraph.","Second paragraph.","Third paragraph.","Fourth paragraph","A single break"])"#)
        .as_array()
        .unwrap()
        .iter()
        .map(|left| left.as_f64().unwrap())
        .collect();
    println!("lefts with a 2 em indent: {lefts:?}");
    let line_start = lefts[4];
    for left in &lefts[..4] {
        assert!(
            (left - line_start - 36.0).abs() <= 1.0,
            "every paragraph takes the indent and the single break does not: {lefts:?}"
        );
    }
    app.close();
}

#[test]
#[ignore = "GUI: tests/e2e/run.sh paragraphs, headless output"]
fn a_chapter_padded_with_empty_paragraphs_hides_them_and_one_with_few_keeps_them() {
    let (mut app, _) = launch("spacers");
    spacing(&mut app, 0);
    go(&mut app, SPACERS, "Spacers");
    let padded = gaps(
        &mut app,
        r#"[["Spaced paragraph 1.","Spaced paragraph 2."],["Spaced paragraph 2.","Spaced paragraph 3."],["Spaced paragraph 3.","Spaced paragraph 4."],["Spaced paragraph 4.","Spaced paragraph 5."],["Spaced paragraph 5.","Spaced paragraph 6."]]"#,
    );
    println!("padded chapter at spacing 0: {padded:?} lines");
    assert_lines("padded chapter", &padded, &[1.0; 5]);

    go(&mut app, FEW_SPACERS, "Few spacers");
    let few = gaps(
        &mut app,
        r#"[["Plain paragraph 9.","Plain paragraph 10."],["Plain paragraph 10.","The last plain"]]"#,
    );
    println!("chapter with one empty paragraph at spacing 0: {few:?} lines");
    assert_lines("chapter with few empty paragraphs", &few, &[1.0, 2.0]);
    app.close();
}

#[test]
#[ignore = "GUI: tests/e2e/run.sh paragraphs, headless output"]
fn a_padded_chapter_whose_book_zeroes_paragraph_margins_takes_the_spacing_setting() {
    let (mut app, _) = launch("book-spacers");
    go(&mut app, BOOK_SPACERS, "Book spacers");
    let pairs = r#"[["Book paragraph 1.","Book paragraph 2."],["Book paragraph 2.","Book paragraph 3."],["Book paragraph 3.","Book paragraph 4."],["Book paragraph 4.","Book paragraph 5."],["Book paragraph 5.","Book paragraph 6."]]"#;
    spacing(&mut app, 0);
    let at_zero = gaps(&mut app, pairs);
    println!("book spacers at spacing 0: {at_zero:?} lines");
    spacing(&mut app, 100);
    let at_one = gaps(&mut app, pairs);
    println!("book spacers at spacing 1.0: {at_one:?} lines");
    assert_lines("book spacers at spacing 0", &at_zero, &[1.0; 5]);
    assert_lines(
        "book spacers at spacing 1.0",
        &at_one,
        &[1.0 + 18.0 / LINE_PX; 5],
    );
    app.close();
}

fn search(app: &mut App, query: &str) -> Value {
    go(app, FEW_SPACERS, "Few spacers");
    app.js(&format!("window.__query({})", json!(query)));
    let wanted = json!(query);
    let mut row = Value::Null;
    wait_until(app, &format!("a result row for {query}"), |app| {
        row = app.js(&format!("window.__row({wanted})"));
        !row.is_null()
    });
    app.click(row["x"].as_f64().unwrap(), row["y"].as_f64().unwrap());
    wait_until(app, &format!("the hit for {query}"), |app| {
        app.js("window.__hit()")["matched"] == wanted
    });
    settle(100);
    app.js("window.__hit()")
}

fn click(app: &mut App, selector: &str) {
    let spot = app.js(&format!("window.__box({})", json!(selector)));
    assert!(
        spot["height"].as_f64().unwrap() > 0.0,
        "{selector} is not on screen"
    );
    app.click(spot["x"].as_f64().unwrap(), spot["y"].as_f64().unwrap());
}

#[test]
#[ignore = "GUI: tests/e2e/run.sh paragraphs, headless output"]
fn search_hits_and_bookmarks_after_breaks_and_hidden_paragraphs_land_on_the_same_words() {
    let (mut app, book) = launch("words");
    let before = fs::read(&book).unwrap();
    app.key_with(KEY_F, MASK_CTRL);
    wait_until(&mut app, "the search pane", |app| {
        app.js("!document.getElementById('search-pane').hidden") == json!(true)
    });
    for query in [
        "Fourth paragraph",
        "neighbour",
        "Spaced paragraph 4",
        "Long paragraph 40",
    ] {
        let hit = search(&mut app, query);
        println!("{query}: {hit}");
        assert!(
            hit["height"].as_f64().unwrap() > 0.0 && hit["inView"] == json!(true),
            "{query} is shown: {hit}"
        );
    }
    app.key(KEY_ESCAPE);

    app.js("(()=>{document.getElementById('toggle-notes').click();return true})()");
    for (ix, title, words) in [
        (BREAKS, "Breaks", "Fourth paragraph"),
        (SPACERS, "Spacers", "Spaced paragraph 4"),
    ] {
        go(&mut app, ix, title);
        let marked = app.js("window.__marks()").as_u64().unwrap();
        app.js(&format!("window.__select({})", json!(words)));
        settle(100);
        click(&mut app, "#note-add");
        wait_until(&mut app, "the bookmark", |app| {
            app.js("window.__marks()").as_u64().unwrap() == marked + 1
        });
        go(&mut app, FEW_SPACERS, "Few spacers");
        let mut jump = Value::Null;
        wait_until(&mut app, &format!("a bookmark quoting {words}"), |app| {
            jump = app.js(&format!("window.__markJump({})", json!(words)));
            !jump.is_null()
        });
        app.click(jump["x"].as_f64().unwrap(), jump["y"].as_f64().unwrap());
        let wanted = json!(words);
        wait_until(&mut app, &format!("the bookmark on {words}"), |app| {
            app.js("window.__hit()")["matched"] == wanted
        });
        println!("bookmark on {words}: {}", app.js("window.__hit()"));
    }
    assert_eq!(
        fs::read(&book).unwrap(),
        before,
        "reading never changes the book"
    );
    app.close();
}

#[test]
#[ignore = "GUI: tests/e2e/run.sh paragraphs, headless output"]
fn editing_shows_the_breaks_as_written_keeps_the_text_steady_and_saves_only_the_typed_words() {
    let (mut app, book) = launch("edit");
    let original = chapter_xhtml(&book, 3);
    spacing(&mut app, 0);
    go(&mut app, LONG_BREAKS, "Long breaks");
    let room = state(&mut app)["room"].as_f64().unwrap();
    assert!(room > 600.0, "the long chapter scrolls: {room}");
    app.js(&format!(
        "(document.getElementById('scroller').scrollTop={},true)",
        (room / 2.0).round()
    ));
    settle(400);
    let pair = r#"[["Long paragraph 40.","Long paragraph 41."]]"#;
    assert_lines("reading", &gaps(&mut app, pair), &[1.0]);

    let read_point = app.js("window.__point()");
    app.key(KEY_E);
    wait_mode(&mut app, "edit");
    settle(200);
    let moved = app
        .js(&format!("window.__topOf({read_point})"))
        .as_f64()
        .unwrap()
        - read_point["top"].as_f64().unwrap();
    println!("entering edit moved the top line by {moved}px");
    assert!(
        moved.abs() <= 2.0,
        "entering edit keeps the top line in place: moved {moved}px"
    );
    assert_lines("editing", &gaps(&mut app, pair), &[2.0]);

    app.js("window.__caretBefore('Long paragraph 40.')");
    app.type_text("Moonlit ");
    wait_until(&mut app, "the unsaved mark", |app| {
        state(app)["unsaved"] == json!(true)
    });
    let edit_point = app.js("window.__point()");
    app.key(KEY_ESCAPE);
    wait_mode(&mut app, "read");
    wait_until(&mut app, "the save", |app| {
        state(app)["unsaved"] == json!(false)
    });
    settle(400);
    let moved = app
        .js(&format!("window.__topOf({edit_point})"))
        .as_f64()
        .unwrap()
        - edit_point["top"].as_f64().unwrap();
    println!("leaving edit moved the top line by {moved}px");
    assert!(
        moved.abs() <= 2.0,
        "leaving edit keeps the top line in place: moved {moved}px"
    );
    assert_lines("reading after the save", &gaps(&mut app, pair), &[1.0]);
    app.close();

    let saved = chapter_xhtml(&book, 3);
    assert_eq!(
        saved,
        original.replace("Long paragraph 40.", "Moonlit Long paragraph 40."),
        "the save holds the typed word and nothing else"
    );
}
