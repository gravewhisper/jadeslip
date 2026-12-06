# Pick and delete chapters

A writer picks several chapters in the contents panel and deletes them with one question, one save and one undo. The picked rows show a count with Delete and Clear. Each deleted chapter then shows in Deleted chapters under its batch, where it can come back alone or with the rest of the batch.

## Sub-features

- `pick-mouse` picks rows with Ctrl-click (toggle) and Shift-click (range from the last clicked row). Picking never opens the chapter.
- `pick-keys` moves through rows with ↓ and ↑ from the filter field, Home and End, toggles with Space or Ctrl+Space, extends with Shift+↓ and Shift+↑, and clears with Escape.
- `pick-count` shows `N selected` in `#selbar`, sets `aria-selected` on the `role=option` rows of the `role=listbox` list, and says the change in `#toc-live`.
- `delete-many` asks "Delete N chapters?" and deletes them in one save from `#sel-delete` or the Delete key (Edit only), or from the palette's "Delete the selected chapters" (Read and Edit).
- `deleted-list` lists each chapter of a batch under "N chapters deleted together", with Restore on each line and Restore all on the head line.
- `undo-batch` brings the whole batch back from the undo bar, byte for byte when nothing changed since. The bar hides itself after 10 s.
- `chapter-edit` adds, renames and moves chapters in Edit: `#add-chapter` adds "Untitled chapter" after the open one and opens it in Edit; F2 or the row's `#rail-rename-open` renames it in `#rail-rename`, Enter saves; Alt+↑ and Alt+↓, `#rail-up` and `#rail-down`, or the palette move it, and the OPF spine changes.

## How to get to it (user POV)

- Open a book, then in the Contents tab Ctrl-click or Shift-click rows. The count appears above the list.
- Or click the filter field and press ↓ to reach the rows, then Space and Shift+↓.
- In Edit, press Delete or click Delete by the count. In Read, open the palette and run "Delete the selected chapters".
- After a delete, the undo bar offers Undo. Deleted chapters under the list opens the list of deleted chapters.

## Driving it with ctl.sh

Preconditions:

- Launched with `--book fixtures/real/serial_a.epub`, where entry 0 is a volume row and every row after it is a chapter. In `tech_a.epub` most rows are headings inside a chapter, which cannot be picked. Proven end to end on 2026-12-02 and again on 2026-12-06. The handles come from `tests/e2e/tests/chapters.rs`.

- **Edit.** Run `ctl.sh key e` and wait for `#mode-edit` to have `on`.
- **Mouse picks.** Run `ctl.sh click '#toc-list .row[data-entry="2"]' ctrl`, then wait for `#selbar` to show before the next click, because the bar pushes the list down. Then `click '#toc-list .row[data-entry="4"]' shift` and `click '#toc-list .row[data-entry="7"]' ctrl`. Wait for `#sel-count` to read `4 selected`.
- **Delete.** Click `#sel-delete`, wait for `#chapter-dialog` to show, read `#chapter-dialog-title`, click `#chapter-dialog-ok`, and wait for `#undo-bar`.
- **Deleted list.** Click `#deleted-open`. Lines are `#deleted-rows > div`. The batch head has class `deleted-batch` and members have `deleted-row member`. Click a member's button to restore it alone, or `text=Restore all N` for the rest.
- **Keys.** Click `#filter`, wait for `document.activeElement.id === 'filter'`, then `key Down`, `key Space`, `key Down shift`. Press `key Delete` in Edit.
- **Palette.** Click `#open-palette`, `type 'Delete the selected'`, `key Enter`.
- **Add, rename, move.** In Edit, click `#add-chapter` and wait for `#count` to go up by one. With Edit still on, `key F2`, wait for `#rail-rename`, `key a ctrl`, type the title, `key Enter`, and wait for a row with that text. `key Up alt` moves it; compare the OPF's `itemref` lines before and after.
- **Side effect.** `data/books/<key>/backups/<hash>/deleted/<batch>.json` holds one record per delete, whatever its size. Its `chapters` list has one member per deleted chapter, each with `chapter.batch` equal to the top-level `batch`, and `restore` is non-empty. Batches are numbered from 2^32 (`4294967296.json`). Restoring one member rewrites the record without it and empties `restore`; the file goes when the last member is restored.

## Gotchas

- Only chapter rows can be picked. Heading rows inside a chapter ignore Ctrl and Shift clicks.
- The count bar appears above the list on the first pick and moves every row down by one row height. Wait for it before clicking the next row, or the click lands one row higher than intended.
- WebKit queues mouse and key events apart, so a key can arrive before an earlier click. Wait for the click's effect, such as focus in the filter, before sending keys.
- With focus on a row, Escape clears the picks before it does anything else, so in Edit the first Escape does not leave Edit. With focus in the filter field, Escape clears the filter instead.
- The confirm dialog focuses Cancel, so Enter there cancels. Click `#chapter-dialog-ok` to confirm.
- The toast keeps its last text after it hides. Wait for `!toast.hidden` together with the text, or a wait passes on the previous toast.
- Restore from Deleted chapters opens the restored chapter in Read, as single restore always did. Click `#mode-edit` before using the Delete key again.
- F2 renames only in Edit, and clicking the current row opens the chapter in Read. Check `#mode-edit` is `.on` before `key F2` or `#add-chapter`.
- An action started while a restore or delete is still saving does nothing. Wait for the toast to show (`!toast.hidden`) and `#count` to settle before the next one.
- A delete that saves nothing with the toast "This book is read-only" means the opened copy is read-only. `launch.sh` makes the copy writable, so this only happens with a book opened some other way.
