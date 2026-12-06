# Edit book details

The Edit book details dialog changes a book's title, its authors and its cover, and writes them into the EPUB as one save. The shelf record, the shelf thumbnail, the reader header and the window title follow at once. Removing the cover leaves the book with no cover in the EPUB.

## Sub-features

- `details-title` renames the book (`#details-name`).
- `details-authors` renames, reorders, adds and removes authors (`#details-authors .authorrow input`, `.authorup`, the row's Remove button, `#details-add-author`).
- `details-cover-set` picks a JPEG or PNG as the new cover (`#details-pick`, or a picture dropped on the open dialog).
- `details-cover-remove` takes the cover out (`#details-uncover`, which then reads Keep the cover; another click puts back Remove cover). The thumbnail `data/books/<key>/cover.jpg` goes and the OPF loses its `cover-image` and `meta name="cover"`.
- `details-refuse` shows a refused picture in `#details-error` and keeps the dialog.
- `details-save` writes the book (`#details-save`) and shows the toast "Book details saved.", or "Nothing changed, so the book was left as it was." when nothing changed. `#details-cancel` and Escape write nothing.

## How to get to it (user POV)

- Shelf, list view: select a book, then the Edit button in the panel (`#detail-edit`).
- Shelf, either view: the book menu (right click, `...`, Menu key or Shift+F10), then Edit book details (`#menu-details`).
- Reader: the More menu at the end of the header, then Edit book details (`#reader-details`).
- Reader: Ctrl+K, then "Edit book details".

## Driving it with ctl.sh

Preconditions:

- Proven end to end on 2026-12-06.
- For the shelf entry points, launch with no `--book` and drop a copy of a covered book, such as `fixtures/generated/cover-epub3.epub`, from the run's `books/`. For the reader entry points, launch with `--book` and click `#add-to-shelf` first if the shelf thumbnail is part of the proof.
- Make the pictures in the scratchpad: a PNG or JPEG cover, a text file named `.png`, and a PNG over the decode limit (`magick -size 6000x6000 xc:white -depth 16 PNG64:bomb.png` is 300 KB and decodes to 288 MB).

- **Open from the shelf.** `ctl.sh click '#view-list'`, click the row with `#shelf-rows .trow:first-child` (or `:last-child`) and wait for `#detail-title` to name the book, then `ctl.sh click '#detail-edit'`. Wait for the dialog shown and `#details-name` to hold that title. Shoot `01-dialog`. In the grid, `ctl.sh right-click 'text=<title>'` on the card, then `#menu-details`.
- **Open from the reader.** `ctl.sh key k ctrl`, `ctl.sh type 'Edit book details'`, `ctl.sh key Enter`. Or `ctl.sh click '#reader-more'`, then `ctl.sh click '#reader-details'`.
- **Title and authors.** Click `#details-name`, select all with `ctl.sh key a ctrl`, type the new title. The same for an author field. `ctl.sh click '#details-add-author'` adds an empty row with focus.
- **Pick a cover.** `ctl.sh save-answer /abs/cover.png`, then `ctl.sh click '#details-pick'`. The picker is the native dialog, so this uses the save-answer seam; say so. Wait for `#details-note` to start with "New cover,"; the full text is "New cover, 600 × 900 pixels. It goes into the book when you save."
- **Refused pictures.** The same with the text file and with the bomb. `#details-error` reads "A cover must be a JPEG or PNG picture." for the text file and "That picture is damaged or too large to read." for the bomb, the dialog stays open and the book file is unchanged.
- **Drop a cover.** With the dialog open, `ctl.sh drop /abs/cover.png` (any absolute path) and wait for the same note.
- **Save.** `ctl.sh click '#details-save'`, then wait for the toast. Read back `#detail-title`, `#detail-author`, `#detail-cover img` (its `naturalWidth`), `#crumb` and `document.title` in the reader, and `hyprctl clients -j` for the window title (read only).
- **Side effects.** `ctl.sh keep data/library.json` and the book copy. `data/books/<key>/cover.jpg` is the new thumbnail, gone after a remove. Check the copy with `ebook-meta` and `ebook-meta --get-cover`, and with EPUBCheck against the copy as dropped.
- **Revert.** In the reader, Ctrl+K, "Revert to backup", `#revert-whole`. The file is byte-equal to the dropped copy, and the shelf record, thumbnail and window title are back.

## Gotchas

- `#details-pick` opens the GTK file picker, which cannot be answered headless. Arm `save-answer` before each click; one answer is used once.
- The preview images are served at `jadeslip-book://details/current` and `/picked`. They are small JPEGs Jadeslip made, never the picked file.
- The panel's Edit button shows only in the list view. In the grid, use the book menu.
- Calibre's `--get-cover` renders the first page for a book with no cover, so after Remove it still writes a picture. Check the OPF for the cover instead.
- A book with no cover shows no `img` in `#details-cover`. Wait for the dialog to show and `#details-name` to be filled instead of waiting for the preview.
- `#details-cover` keeps the last preview while the dialog is hidden, so a wait for a loaded preview must also check that the dialog is shown.
- After Save or Cancel on the shelf, focus goes to the book's row or card, as after the remove dialog. In the reader, focus goes back to the text when the reader is in Edit mode.
- `ctl.sh type` returns before the page has the keys. Wait for the field's value before the next click.
- `text=<title>` in list view can match an `H3` outside the rows, so the click selects nothing and `#detail-edit` opens the book that was already selected. Check `#details-name` before editing; an edit to the wrong book saves without complaint.
