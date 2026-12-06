# Search

A reader searches the open book for text or a regex. Results stream into the right-hand pane with a running count, choosing a result scrolls the book to that hit and highlights it, and a search the user actually used is remembered under the search field.

## Sub-features

- `search-open` opens the pane from the toolbar button, Ctrl+F, the `#tab-search` panel tab and the palette's "Search this book". Escape closes it.
- `search-plain` finds plain text case-insensitively and reports `N matches.` once every chapter is scanned.
- `search-open-result` moves the reading place to the hit and highlights it as the current match. F3 and Shift+F3 (or Enter and Shift+Enter in the field) step to the next and previous match.
- `search-recent` records a search that was used in `data/searches.json` under `recent`.
- `search-regex` runs a regex search in the worker process. `#search-regex` toggles it, shown by its class `on`.
- `search-saved` saves a search by name: `#search-save` opens `#search-save-form`, the name goes in `#search-save-name` (filled from the query), and Enter or `#search-save-ok` saves it. It then shows as a chip (`#search-chips .chiprun`), in the list `#search-memory` (names in `.ssname`) that the `#search-saved` button toggles, and as a palette command "Search: <name>".

## How to get to it (user POV)

- Click the magnifier button in the top bar (aria-label `Search`, `#toggle-search`).
- Press Ctrl+F while reading.
- Open the `Saved and recent searches` list (`#search-saved`) to rerun an earlier search, or run it from its chip or the palette.

## Driving it with ctl.sh

Preconditions:

- Launched with `--book fixtures/real/tech_a.epub`, empty data folder, doctor clean. The window is 1256 px wide with the contents panel on, so Ctrl+F opens the docked pane, not the find bar. Proven end to end on 2026-12-06.

- **Toolbar entry.** Run `ctl.sh click '#toggle-search'`, then `ctl.sh wait "document.activeElement.id === 'search-input'"`. The pane opens with focus in the search field.
- **Keyboard entry.** With the pane closed (`ctl.sh key Escape`), run `ctl.sh key f ctrl`. The same wait passes.
- **Plain query.** Run `ctl.sh type 'duplication'`, then `ctl.sh wait "document.getElementById('search-action').textContent === 'Rerun'" 60`. `#search-count` reads `57 matches.` and `#search-scanned` reads `21 of 21 chapters searched`. Shoot `02-results`.
- **Open a result.** Run `ctl.sh click '#search-results .result:not([hidden])'`, then `ctl.sh wait "CSS.highlights.get('ss-search-current')?.size > 0"`. `[...CSS.highlights.get('ss-search-current').values()].map(r => r.toString())` is `["Duplication"]`, `#where-title` changes from `Cover` to the chapter holding the first match, and the footer reads `Match 1 of 57.` Shoot `03-result-opened`.
- **Step.** Run `ctl.sh key F3`, then wait for `#search-count` to read `Match 2 of 57.`; `key F3 shift` goes back to `Match 1 of 57.`
- **Recent search stored.** Run `ctl.sh keep data/searches.json`. It holds `{"recent":[{"matchCase":false,"regex":false,"text":"duplication"}],"saved":[],"version":1}`.
- **Regex.** Click `#search-regex` and wait for its class `on`. Click `#search-input`, `key a ctrl`, type `duplicati[o]n`, and wait for `Rerun` and the field's value. `#search-count` reads `57 matches.` and `#search-message` stays hidden.
- **Save.** Click `#search-save`, wait for `#search-save-form`, `key a ctrl`, type a name, `key Enter`. Wait for a `#search-chips .chiprun` with that name. Click `#search-saved` and read the `#search-memory .ssname` texts. `searches.json` gains `{"matchCase":false,"name":"<name>","regex":true,"text":"duplicati[o]n"}` under `saved`.
- **Rerun from the palette.** With the pane closed, `key k ctrl`, type the name, `key Enter`. The pane opens with the saved query and `#search-regex` on.
- **Proof.** `evidence/02-results.png`, `evidence/03-result-opened.png`, `evidence/searches.json`, and the journal lines for click, type, wait and eval.

## Gotchas

- `#search-status` stays visible after the scan ends, showing `N of N chapters searched`. The done signal is `#search-action` reading `Rerun`, not the status line being hidden.
- Typing alone does not write `searches.json` while the pane stays open. A finished search is recorded when it is used (a result clicked, a step to a hit), and also when the pane closes, the book changes, or Rerun is clicked. Check the file after opening a result.
- Results are virtualised rows. Use `.result:not([hidden])` and only click rows inside the list's visible box. `click` refuses rows that are covered or outside the window.
- Regex search runs in `target/e2e/release/jadeslip-worker`. If it reports that it could not start, the worker was not built (launch without `--no-build`).
- Escape closes the innermost layer first. With the `#search-memory` list open, the first Escape closes the list and the second closes the pane. Wait for `#search-pane` to be hidden rather than counting presses.
