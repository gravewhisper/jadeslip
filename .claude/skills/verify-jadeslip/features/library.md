# Library shelf

With no book open, Jadeslip shows the library: a shelf of books the user has added, with covers, recent reading, filtering, sorting, and a detail panel. Adding a book keeps a managed copy in `data/library/<Title> - <8 hex>.epub` and a record in `data/library.json`. Opening a card opens that book in the reader.

## Sub-features

- `shelf-empty` shows the empty state (`#shelf-empty`) with Add and New actions (`#shelf-empty-add`, `#shelf-empty-new`).
- `shelf-add` adds a book by drag and drop on the shelf, by `#shelf-add` (native picker), or with `Add to shelf` (`#add-to-shelf`) from the reader, which reopens the shelf copy with the toast "Added to your shelf. Edits now go to Jadeslip's copy." Dropping a book that is already shelved opens `#dup-dialog`. A drop while a book is open opens the dropped book instead of adding it.
- `shelf-open` opens a book from its card (`#shelf-grid .card .cardgo`), or in list view from `#detail-go` once its row is selected (a single click on a `#shelf-rows .trow` only selects; a double click or Enter opens). The "Pick up where you left off" row (`#recent-cards .rcard`, `#hero-title`) lists books by last opened.
- `shelf-sort` sorts with `#shelf-sort`, then `#sort-<opened|title|author|progress|chapters|size>`; the choice and `#view-grid` / `#view-list` are saved in `prefs.json` (`shelfSort`, `shelfView`).
- `shelf-filter` filters by title or author (`#shelf-filter`). No match shows `#shelf-none`.
- `shelf-new` creates a new blank book (`#shelf-new`, `#newbook-name`, `#newbook-create`) straight into `data/library` and opens it in the reader. It counts under the Mine tab (`#shelf-tab-mine`).
- `shelf-remove` removes a book from the shelf via the book menu (right-click a card, its `.cardmore`, Menu or Shift+F10 in the grid; `#detail-more` in list view), then `#menu-remove` and `#remove-dialog`. `#remove-file` and `#remove-data` move files to the trash (`$XDG_DATA_HOME/Trash`, the run's `xdg/`), and `#remove-ok` then reads "Remove and move to trash". The removed book's place is kept in `data/books/<key>/shelf.json`.
- `shelf-failure` shows `#open-failure` in place of the text when a shelf book's file is missing, with `#failure-back`, `#failure-find` and `#failure-remove`.

## How to get to it (user POV)

- Start with no book (`launch.sh` with no `--book`), or click the library icon (`#go-library`, Ctrl+L) in the reader.
- Drag EPUB files onto the window, or use the Add button.
- From an open book, click `Add to shelf`.

## Driving it with ctl.sh

Preconditions:

- Launched with no `--book`, empty data folder, doctor clean. Proven end to end on 2026-12-06. The handles come from `tests/e2e/tests/library.rs`.

- **Empty shelf.** `ctl.sh eval "!document.getElementById('shelf-empty').hidden"` is `true`. Shoot `01-empty`.
- **Add by drop.** Copy books into the run first: `cp fixtures/generated/cover-epub3.epub fixtures/real/small_a.epub target/verify-app/current/books/`. Then run `ctl.sh drop` with both paths and wait for two `#shelf-grid .card`. Shoot `02-added`. Report that the drop used the e2e seam.
- **Duplicate.** Drop one of them again and wait for `#dup-dialog`; click `#dup-cancel`.
- **Filter and sort.** Click `#shelf-filter` and type part of a title (read the titles from the cards; `small_a`'s title is not its file name). One card stays. Type a word that matches nothing and wait for `#shelf-none`. Then click `#shelf-sort` and `#sort-title`; `#shelf-sort-label` reads `Title`.
- **Add from the reader.** Launch with `--book`, then run `ctl.sh click '#add-to-shelf'` and `ctl.sh click '#go-library'`. One card is shown.
- **Open from shelf.** Run `ctl.sh click '#shelf-grid .card .cardgo'`, or in list view click `#shelf-rows .trow:last-child` and then `#detail-go`. Wait for `#reader` shown, `#open-failure` hidden, and text in `#book-host`'s shadow root. The `ss-first-text` mark is set once at start-up, so it proves nothing here.
- **Remove.** In list view select a row, click `#detail-more`, `#menu-remove`, wait for `#remove-dialog`, click `#remove-file` and `#remove-ok`. The row goes, the EPUB is in `xdg/Trash/files/`, and `data/books/<key>/shelf.json` appears.
- **New book.** Click `#shelf-new`, click `#newbook-name`, type a name, click `#newbook-create`, and wait for `#reader`. `data/library` has the new file and `#shelf-tab-mine` counts 1.
- **Failure card.** As setup outside the app, delete the managed copy in `data/library/`. Click its card and wait for `#open-failure`; `#open-failure-text` names the missing path. `#failure-remove` takes it off the shelf.
- **Side effect.** `ctl.sh keep data/library.json`: one record per book under `books`, keyed by a 32-hex key, each `path` inside `data/library/`. `data/books/<key>/` holds `cover.jpg` once covers are filled, and later backups and history.

## Gotchas

- `#shelf-add` and `#shelf-open` open the GTK file picker, which cannot be answered headless. Use `drop`, or the `Add to shelf` path from the reader, and say which.
- Covers are filled in asynchronously (`fill_covers`). Wait for the card rather than its image.
- Adding always copies into `data/library`, so the shelf never points at the dropped file. Dropping a copy from the run's `books/` still keeps the run's inputs together.
- `text=<title>` can match an `H3` in the recent row or the detail panel before the list row, so it does not select a row. Select rows with `#shelf-rows .trow` and check `#detail-title` before acting on the panel.
- `#detail-more` and `#detail-edit` are in the list view's detail panel, hidden in the default grid view. Click `#view-list` first, or use the card's book menu.
- "Choose where to save" on `#newbook-create` opens no picker; the book goes into `data/library`.
