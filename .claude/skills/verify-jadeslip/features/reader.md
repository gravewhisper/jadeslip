# Read a book

A reader opens an EPUB and reads it. The book renders chapter by chapter in the centre pane with a contents rail on the left, moves between chapters with buttons and keys, and remembers the reading place for next time.

## Sub-features

- `read-open` opens the book given on the command line and shows its first text.
- `read-next-prev` moves chapters with `#next` and `#prev`, and with Right and Left.
- `read-contents` jumps to a chapter from the contents rail (`#toc-list`), filtered by `#filter`.
- `read-jump` jumps with the Ctrl+K palette (`#palette-input`): a number goes to that position, and a title or command name runs it. Alt+Left goes back to where the jump started.
- `read-views` toggles focus mode (`f`, Escape leaves), full screen (F11, or `#toggle-fullscreen` in the Aa Layout tab), the shortcuts sheet (F1 or `?`, `#keys-dialog`), and page view (Preferences > General, `#prefs-pages-auto`, where Right turns a page and `#page-where` reads `Page N of M`).
- `read-paragraphs` shows runs of two or more `<br>` as paragraphs in Read: each piece is wrapped in `.ss-para` and the run in a hidden `.ss-gap`, inside the book's shadow root. Edit takes the wrapping off and Read puts it back.
- `read-place` saves the reading place about 0.5 s after each settled move, and on close, leaving Edit and going to the library. A book opened with `--book` and not on the shelf keeps it in `data/books/<key>/shelf.json`; a shelf book keeps it in its `data/library.json` record. Both store `read_point` with `chapter_label`, `href` and `progress`.
- `read-time-left` shows "N min left in chapter" in the footer after `#pct` (`#time-left`), from the place at the top of the view or the first text of the page. Edit hides it. The learned pace lands in `data/pace.json`.

## How to get to it (user POV)

- Start the app with a book path (`launch.sh --book`).
- Open a book from the library shelf (see library.md).
- Use the Previous and Next buttons in the bottom bar, the arrow keys, the contents rail, or Ctrl+K.

## Driving it with ctl.sh

Preconditions:

- Launched with `--book fixtures/generated/large-h1-p.epub`, empty data folder, doctor clean. Its chapters are long enough that time left starts at 12 min and can fall. Proven end to end on 2026-12-06. The handles come from `tests/e2e/tests/reader.rs` and `navigation.rs`.

- **Opened.** `launch.sh` waits for the `ss-first-text` mark. `ctl.sh eval "document.getElementById('where-title').textContent"` names the start chapter (`Chapter 1: …` for `large-h1-p`; `Cover` for `tech_a` and `large-h1-div-br`). Shoot `01-opened`.
- **Next chapter by button.** Run `ctl.sh click '#next'`, then wait for `#where-title` to change. Shoot after.
- **Next chapter by key.** Run `ctl.sh key Right`. Same check.
- **Contents rail.** Click `#filter`, type part of a title such as `Chapter 5`, wait for `#toc-list .row` to exist, click `#toc-list .row`, and wait for `#where-title` to start with that title.
- **Palette jump and back.** `key k ctrl`, wait for `#palette`, `type '3'`, `key Enter`. `#where-title`'s `title` reads `Position 3 of 6,000`. `key Left alt` goes back.
- **Views.** `key f` and wait for `.app` to have `focus`, then `key Escape`. `key F11` and read `fullscreen` from `ctl.sh state`, then `key F11` again. `key F1` and wait for `#keys-dialog`, then click `#keys-close`. `key , ctrl`, click `#prefs-pages-auto`, `key Escape`, wait for `.app.paged`, then `key Right` and wait for `#page-where` to start with `Page 2` while `#where-title` stays the same.
- **Paragraphs.** Launch with `fixtures/generated/large-h1-div-br.epub`, click `#next` twice to reach Chapter 1, and count `.ss-para` and `.ss-gap` in `#book-host`'s shadow root (about 40 each). `key e` and wait for none, `key Escape` and wait for them back.
- **Place saved.** After a move, run `ctl.sh keep data/books`. The book's `shelf.json` has `read_point.chapter_label` equal to `#where-title`.
- **Time left.** Read `#time-left` with `eval` (`12 min left in chapter`), press `key PageDown` three times and wait for the number to drop. Press `e` and check `#time-left` is hidden, then `Escape` and check it is back. The Chinese book in `reader.rs` is built by `jadeslip_fixtures::books::long_han` into a scratch folder and has no file under `fixtures/`, so it cannot be launched from here.
- **Place restored on reopen.** Not drivable yet. Every launch starts with an empty data folder, so reopening on the same data needs a `--data` option in `launch.sh` first. Report this step as skipped, with that reason.

## Gotchas

- Book content lives in `#book-host`'s shadow root, so `document.querySelector` cannot see it. Use `book:` selectors.
- The contents rail and the book both contain chapter titles. `text=Introduction` matches the first visible one, which is in the rail.
- The place is written about 0.5 s after a move settles. `keep` it after a wait or a later step, not straight after the move.
- `data/pace.json` is written only for steady reading: steps faster than 1200 words a minute, slower than a third of the current pace, or over 10 min are dropped, and it is written at most once a minute. PageDown in quick succession teaches nothing.
- `#where-title` reads `Cover` on books whose first page is a cover image. `e` there shows the toast "This page has no text to edit."; move on with `#next`.
