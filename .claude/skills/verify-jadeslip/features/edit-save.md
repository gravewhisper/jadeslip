# Edit and save

A writer switches the open book into Edit mode, changes the text in place, and leaves Edit. Leaving Edit, or pressing Ctrl+S, writes the change back into the EPUB file on disk. The book's original bytes are kept as a backup in the data folder, so Revert can restore them.

## Sub-features

- `edit-enter` enters Edit with `#mode-edit`, the `e` key, a double-click on the text, or the palette, and leaves it with `#mode-read` or Escape. A page with no text (a cover image) refuses with the toast "This page has no text to edit."
- `edit-type` inserts typed text at the caret and marks the chapter dirty: `#unsaved` shows and `#save-label` changes from `Saved` to `Save`. After 2 s idle a draft lands in `data/books/<key>/drafts/<id>.json`.
- `edit-format` bolds or italicises a selection with `#tool-bold` / `#tool-italic` or Ctrl+B / Ctrl+I. A selection brings the toolbar beside it (`#toolbar` gets class `near`).
- `edit-save` saves with `#save` or Ctrl+S, which stay in Edit, or by leaving Edit. The EPUB file changes on disk, the first save stores the original under `data/books/<key>/backups/<hash>/book.epub` with `ledger.json`, and the toast reads "Saved. Your original is backed up."
- `edit-noop` enters and leaves Edit without typing and the file stays byte-identical.
- `edit-undo` undoes and redoes with `#tool-undo` and `#tool-redo`, or Ctrl+Z and Ctrl+Shift+Z.
- `edit-history` lists the save points (`#reader-more`, then `#reader-history`; rows are `#history-list .history-row`).
- `edit-revert` opens `#revert-dialog` from `#tool-revert` or the palette's "Revert to backup"; `#revert-whole` puts back the book's bytes from before the first save, and `#revert-chapter` only the open chapter.
- `edit-fix-offer` shows `#fix-offer` after a save that changed one word that also occurs elsewhere in the book.

## How to get to it (user POV)

- Click `Edit` in the top-right Mode switch (`#mode-edit`), or press `e` while reading.
- Save with the `Save` button (`#save`), Ctrl+S, or by pressing Escape to go back to Read.

## Driving it with ctl.sh

Preconditions:

- Launched with `--book fixtures/generated/large-h1-p.epub`, so the copy in `books/` is the file being written. Move to a text chapter first; this run used Chapter 5 (spine index 4). Proven end to end on 2026-12-06. The handles come from `tests/e2e/tests/edit.rs`.
- `J=target/e2e/release/jadeslip`, the binary `launch.sh` builds. Its CLI is the same as the release build's, and `target/release` may be stale.

- **Before bytes.** Run `sha256sum target/verify-app/current/books/*.epub > target/verify-app/current/evidence/before.sha256`.
- **Enter Edit.** Run `ctl.sh key e`, then `ctl.sh wait "document.getElementById('mode-edit').classList.contains('on')"`. Shoot `01-edit`.
- **No-op.** Click `#mode-read` and wait for it to be `.on`. `sha256sum -c` against `before.sha256` passes.
- **Double-click.** Bring the paragraph into view (see Gotchas), then `ctl.sh dblclick 'book:p'` and wait for `#mode-edit` to be `.on`.
- **Place the caret.** Run `ctl.sh click 'book:p'`. This is a real click into the first visible paragraph.
- **Type.** Run `ctl.sh type 'Zq'`, then wait for `#unsaved` to be shown. Shoot `02-dirty`.
- **Ctrl+S.** `ctl.sh key s ctrl`, then wait for `#unsaved` hidden with `#mode-edit` still `.on`. `$J extract <copy> <ix>` contains `Zq` (`$J info <copy>` prints `index\tchapter\thref`), and `data/books/*/backups/*/` holds `book.epub` and `ledger.json`.
- **Undo and redo.** Type more, wait for `#unsaved`, click `#tool-undo` and wait for it hidden, `#tool-redo` and wait for it shown. `key z ctrl` and `key z ctrl shift` do the same.
- **Bold.** `key Left shift` three times, wait for `#toolbar` class `near`, click `#tool-bold`, and wait for a `b` or `strong` in the shadow root.
- **Save by leaving.** Run `ctl.sh key Escape`, then wait for `mode-read` to be `.on` and `#unsaved` to be hidden. `$J extract` shows the text and the `<b>`.
- **History.** Click `#reader-more`, then `#reader-history`, and wait for two or more `#history-list .history-row`. Click `#history-close`.
- **Revert.** Click `#mode-edit`, `#tool-revert`, wait for `#revert-dialog`, click `#revert-whole`. After the dialog hides and a short wait, `sha256sum -c before.sha256` passes.

## Gotchas

- Edit mode is a contenteditable in the shadow root. Keys go to whatever has focus, so click into the book text first or the typed characters drive reader shortcuts.
- Escape in Edit saves. The save itself runs asynchronously, so wait for `#unsaved` to hide before you read the file.
- `fixtures/real` must never be the file being written. `launch.sh` always opens a copy, so pass the original path and let it copy.
- `#fix-offer` appears after a save that changed one word found elsewhere in the book, and `#draft-offer` after a crash left a draft. Either can cover the page; `click` names what covers the target.
- `book:p` is the chapter's first paragraph. After moving or scrolling it can sit above the window, and `click` refuses it. `ctl.sh wheel '#scroller' up 15` brings the chapter top back; Home does not.
- `#tool-undo`, `#tool-redo`, `#tool-revert` and `#unsaved` live in the edit tools, which are hidden in Read.
- Clicking the current contents row opens the chapter in Read, which leaves Edit.
