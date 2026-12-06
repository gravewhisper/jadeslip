# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Jadeslip is a Tauri 2 desktop EPUB reader with an in-place editor: press E to edit the chapter being read, Esc to save it back into the EPUB. It is built for very large web novels (6,000+ chapters) that open in about a quarter of a second.

## Commands

```sh
cargo run --release -p jadeslip-fixtures --bin gen-fixtures   # generate test books into fixtures/generated (once)
cargo run --release -p jadeslip [-- book.epub]                 # run the app
cargo test --workspace                                         # unit and integration tests
cargo test -p jadeslip-core <name_filter>                      # one core test
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --features jadeslip/e2e -- -D warnings   # the e2e build must stay clean too
python3 tests/check_no_comments.py
```

All verification goes through `scripts/verify.sh` (see the `verify` skill for details):

```sh
scripts/verify.sh quick                      # toolchain pin, fixtures, cargo test, both clippies, no-comments, attribution
scripts/verify.sh full                       # quick plus every GUI e2e suite, then leftover checks
scripts/verify.sh e2e reader edit            # named suites from tests/e2e/tests/*.rs
scripts/verify.sh e2e edit -- some_test      # one suite, filtered by test name
scripts/verify.sh mutate search [filter]     # tests/mutate_<name>.py mutation runner
scripts/verify.sh mutate search --changed    # only entries this branch touched
```

Logs land in `target/verify/<time>-<mode>/<step>.log`; read them before guessing at a failure. Exit 1 is a FAIL, exit 3 (BUSY) means another headless run held the lock and is not a pass.

- `quick` fails if local `rustc` differs from the toolchain pinned in `.github/workflows/ci.yml`. Moving Rust means changing that pin and fixing new clippy lints in the same commit.
- Tests that need real books read `fixtures/real/*.epub` (gitignored, owner-supplied). In a worktree, `verify.sh` copies them from the main checkout or from `SS_FIXTURES=<abs path>`.
- UI logic tests are `tests/ui/*.test.mjs`, run with `node --test` from the fixed list in `tests/e2e/tests/ui_node.rs`. A new test file runs only once it is added to that list, and `tests/mutants.py` reads the same list.
- `main` is not rustfmt-clean: format only the files you touch, never the whole crate.

## Architecture

Workspace members: `app` (Tauri shell, package `jadeslip`), `crates/core` (`jadeslip-core`), `crates/worker` (`jadeslip-worker`), `crates/fixtures` (`jadeslip-fixtures`), `tests/e2e` (`jadeslip-e2e`).

- **`crates/core`** does all book work and has no Tauri dependency, so everything touching a book is tested without a window. It reads only the EPUB's zip central directory and loads chapters on demand; books are never unpacked to disk. Key areas: `zip`, `package` (OPF/spine), `chapter`/`markup`/`sanitize` (tolerant scanner, hostile-book limits), `edit`/`canon` (splicing edits), `commit`/`backup`/`history` (atomic save, backups, append-only history log), `search`/`replace`/`clean`, `library`, `spell`. It also has a CLI (`jadeslip info|extract|clean-report`, via `app/src/cli.rs` and `crates/core/src/cli.rs`).
- **`crates/worker`** runs regex search (fancy-regex) in a separate memory-capped process so a runaway pattern can be killed. Core must not call fancy-regex in process.
- **`app/src`** is the Tauri shell: `commands.rs` and siblings expose `#[tauri::command]`s; `session.rs` holds the open book state; `schemes.rs` serves the UI (`UI_SCHEME`) and book resources (`BOOK_SCHEME`, async). `main.rs` has **two** `generate_handler!` lists, one for `cfg(not(feature = "e2e"))` and one for `cfg(feature = "e2e")`; a new command goes in both. The `e2e` feature adds a control socket (`e2e.rs`) that the GUI tests drive with real GDK events, plus `mark!` timing points.
- **`app/ui`** is plain HTML/CSS/ES modules with no bundler or build step. `ipc.js` wraps every `invoke`. Pure logic lives in `*-model.js` files (and `edit-machine.js`, `keys.js`, `pages.js` …) so node can test it; the matching non-model file wires it to the DOM.

### Edit and save model (see `docs/DESIGN.md`)

The chapter's source XHTML is the truth. An edit splices token-trimmed changes into only the blocks that changed (never a whole-tree diff), so fixing a typo changes only the typo. The UI serialises dirty blocks with `XMLSerializer`; core re-scans the spliced result and compares tokens and visible text against intent, widens to the whole block and retries once on mismatch, and writes nothing on a second mismatch. URLs are mapped through a pure, invertible `UrlMap` instead of extra DOM attributes. Saving writes a new file and swaps it in atomically; a no-change save leaves the file byte-identical. Reading positions, history, backups, bookmarks and the word list live in the data folder, never inside the EPUB.

Any change to `commit.rs`, `backup.rs`, `history.rs` or `history/prune.rs` must keep the TLA+ models passing: use the `verify-book-commit` and `verify-book-history` skills.

## House rules

- **No code comments anywhere**, including `///` doc comments, tests, scripts, CSS, HTML, shell and TOML. `tests/check_no_comments.py` enforces it in CI. Names and tests carry the meaning.
- Design decisions and their reasons go in `docs/DESIGN.md` (behaviour decisions are recorded there in detail; check it before changing behaviour).
- No AI attribution in commit messages. The attribution check greps for `co-authored-by`, `claude` and `generated with`, so don't mention the `.claude` folder or this file by name in a commit message either.
- Book content is never quoted in logs, tests, commits or reports. Committed tests use generated fixtures from `crates/fixtures`; real-book checks are ignored tests that print counts only.
- `fixtures/real` is read-only. Copy a book before any write.
- Test scratch folders outside `target` come from `jadeslip_fixtures::scratch`, never `temp_dir()` directly.
- Every EPUB is treated as hostile (decompression and XML-depth limits, path tricks rejected, scripts and remote resources blocked). `crates/fixtures` generates hostile books such as `attack.epub`.

## GUI tests

- GUI tests run only through `tests/e2e/run.sh` or `tests/e2e/headless.sh` (or `verify.sh e2e`), which put windows of class `jadeslip-test` on a hidden Hyprland output and always clean up. Never start the app or a GUI test any other way, never put a test window on the user's screen, never dispatch focus/workspace/cursor moves or run `hyprctl reload`. Read-only `hyprctl ... -j` queries are fine.
- E2E builds use `CARGO_TARGET_DIR=target/e2e` with `--features e2e`; suites are `#[ignore]` tests run with `--ignored --test-threads=1`.
- Mutation runners (`tests/mutate_*.py`) edit sources in place and restore them on exit. Run one alone in its checkout, stop it with Ctrl-C or SIGTERM, never SIGKILL.
- Timing, scroll and search tests can flake when the machine is loaded; compare against `main` before calling something a regression.
- To check a user-facing change by hand in the running app, use the `verify-jadeslip` skill.
