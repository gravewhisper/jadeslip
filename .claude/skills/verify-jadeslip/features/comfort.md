# Text size, font and spacing

The `Aa` panel lets a reader tune the reading view: theme, text size, spacing presets, font, margins, full screen, and the book's spelling language. Theme and the Custom colours, page view and spelling marks on or off live in Preferences (Ctrl+,, or `#reader-more` then `#open-prefs`; `#shelf-prefs` on the shelf). Choices persist across launches in `prefs.json`.

## Sub-features

- `comfort-open` opens the panel with `#toggle-comfort` or Ctrl+Shift+A and closes it with Escape.
- `comfort-theme` picks Dark, Light, Sepia or Custom in Preferences > General (`#prefs-theme-dark`, `-light`, `-sepia`, `-custom`) and in the Aa text tab (`#comfort-theme-dark` and the rest). The palette has `Dark theme`, `Light theme`, `Sepia theme`, `Custom theme` and `Switch theme`. `#shelf-theme` on the shelf steps Dark, Light, Sepia, Custom and back, its label naming the next one.
- `comfort-custom` shows under the theme in General when Custom is on (`#prefs-custom`): background and text as a colour swatch (`#prefs-custom-bg`, `#prefs-custom-ink`) and a hex field (`#prefs-custom-bg-hex`, `#prefs-custom-ink-hex`), a preview with the ratio (`#prefs-custom-ratio`), and below 4.5:1 a warning (`#prefs-custom-warn-text`) with `#prefs-custom-adjust`. `#comfort-custom-edit` in Aa opens General.
- `comfort-size` changes text size by 1 px (`#font-smaller`, `#font-larger`, readout `#font-now` as `18px`). Ctrl +, Ctrl -, Ctrl 0 (back to 18) and Ctrl with the wheel do the same in Read and Edit and show `#size-readout` (`18 px`) for 0.9 s.
- `comfort-presets` sets size, line and paragraph spacing together: `#preset-compact` is 17 px, 1.50, 0.40 em and `#preset-comfortable` 18 px, 1.60, 0.60 em; a preset has class `on` while all three match.
- `comfort-columns` sets the column width and margins in the Layout tab (`#layout-<key>`, readouts `#layout-<key>-now`). A slider repaints while it moves and writes `prefs.json` on release. `#layout-reset` puts back width, margins, spacing, indent and font, not size or theme.
- `comfort-layout` switches between scroll and pages in Preferences > General (`#prefs-pages-scroll`, `#prefs-pages-auto`). The column and margins controls stay in the panel.
- `comfort-spelling` picks the book's language in the panel (`#comfort-tab-spelling`; `#spelling-language` is a row of buttons in `#spelling-languages`, such as Auto and English, not a select). Marks on or off are in Preferences > Spelling (`#prefs-spelling-on`, `#prefs-spelling-off`).

## How to get to it (user POV)

- Click the `Aa` button in the top bar (aria-label `Text size, font and spacing`), or press Ctrl+Shift+A while reading.
- Click the theme button on the library shelf; it shows the next theme's icon.

## Driving it with ctl.sh

Preconditions:

- Launched with `--book` on a real book, empty data folder (dark theme by default, body `rgb(20, 22, 27)`), doctor clean. Proven end to end on 2026-12-06. The handles come from `tests/e2e/tests/reader.rs` and `spelling.rs`.

- **Open.** Run `ctl.sh click '#toggle-comfort'`, then wait for `!document.getElementById('comfort').hidden`. Shoot `01-panel`.
- **Size, presets and layout.** Click `#font-larger` twice (`18px` to `20px`), then `#preset-compact` (`17px`, `--line-height: 1.50` on `.sheet`). Click `#comfort-tab-layout`, click the `#layout-width` track (the readout leaves `636 px`), then `#layout-reset` (back to `636 px`, size stays `17px`). `key Escape`, then `key = ctrl`, `key - ctrl`, `key 0 ctrl`, and `ctl.sh wheel '#scroller' up 2 ctrl` (two steps up).
- **Light theme.** Run `ctl.sh click '#reader-more'`, `ctl.sh click '#open-prefs'` (or `key , ctrl`), then `ctl.sh click '#prefs-theme-light'`. The body turns `rgb(244, 245, 243)` and `.app` gets `light`. Read back `getComputedStyle(document.body).backgroundColor` before and after. Shoot `02-light`.
- **Custom.** Click `#prefs-theme-custom`, click `#prefs-custom-bg-hex`, press Ctrl+A, type a colour and press Enter, then the same for `#prefs-custom-ink-hex`. Read back `getComputedStyle(document.body).getPropertyValue('--bg')` and `--read`. Shoot `03-custom`.
- **Page view.** Click `#prefs-pages-auto` and wait for `.app.paged`, then `#prefs-pages-scroll`. `key Escape` closes Preferences.
- **Shelf.** `key l ctrl`. `#shelf-theme`'s aria-label names the next theme ("Switch to Dark theme" after Custom); a click applies it.
- **Persisted.** Run `ctl.sh keep data/prefs.json`. It records the last theme chosen, `customBg` and `customInk` as lowercase `#rrggbb`, `fontPx`, `lineHeight` and `paraGap` (times 100), `width`, the margins, `font` and `pages`.

## Gotchas

- The window background colour is chosen at startup from `prefs.json`. Theme changes repaint the page, but only a relaunch on the same data shows the startup colour, and `launch.sh` always starts with empty data.
- Opening Preferences closes the Aa panel, and the dialog covers the page. Close it with Escape and click `#toggle-comfort` again for panel controls.
- On first launch with no books the app writes `prefs.json` with every default at once, so the file exists before any click.
- The swatch opens the GTK colour chooser, a separate window the control socket cannot drive. Type into the hex field instead.
- The panel has tabs (`#comfort-tab-text`, `-layout`, `-spelling`). Controls on a hidden tab fail `click` with "no visible element", so click the tab first.
- Full screen (`#toggle-fullscreen`, F11) changes the window on the headless output only. Check it with `ctl.sh state`, which reports `fullscreen`.
