import sys

from mutants import ROOT, chosen, lib_tests, not_run, run, test_file

PLAN = "crates/core/src/manage/plan.rs"
TOC_EDIT = "crates/core/src/manage/toc_edit.rs"
MANAGE = "crates/core/src/manage.rs"
COMMIT = "crates/core/src/commit.rs"
BACKUP = "crates/core/src/backup.rs"
CHECK = "crates/core/src/manage/check.rs"
CHAPTERS = "app/ui/chapters.js"
MAIN = "app/ui/main.js"
TOC = "app/ui/toc.js"
MODEL = "app/ui/chapters-model.js"
KEYS = "app/ui/keys.js"
SESSION = "app/src/session.rs"
CORE = "core"
APP = "chapters"
ATTACK = "attack"
NODE = "node"
SELECTION_TESTS = "tests/ui/selection-model.test.mjs"
KEY_TESTS = "tests/ui/keys.test.mjs"

MUTATIONS = [
    ("a failing plan is written anyway", COMMIT, "check_plan(&head, &package, &plan, &self.limits)?;", "let _ = check_plan(&head, &package, &plan, &self.limits);", CORE, "manage::tests::a_failing_plan"),
    ("the identity alias is never written", BACKUP, "if new == root || path.exists() {", "if true {", CORE, "manage::tests::a_later_launch"),
    ("commit skips the alias", COMMIT, "        if reader.summary().fingerprint != head.summary().fingerprint {\n            record_alias(", "        if false {\n            record_alias(", CORE, "manage::tests::a_real_kill"),
    ("the place forgets the identity", SESSION, ".save_resume_point(BookKey::of(&book.identity()), writing, resume)", ".save_resume_point(BookKey::of(&reader.summary().fingerprint), writing, resume)", APP, "a_saved_place"),
    ("titles are not escaped", MANAGE, "'<' => out.push_str(\"&lt;\"),", "'<' => out.push('<'),", CORE, "manage::tests::hostile_titles"),
    ("an emptied nested list stays", TOC_EDIT, "edits.cut(with_ws(&toc.source, nested));", "let _ = nested;", CORE, "manage::tests::delete_cuts"),
    ("playOrder is never renumbered", PLAN, "if orders_tracked && !play_orders_ok(&after) {", "if false {", CORE, "manage::tests::play_order_follows"),
    ("guide references stay after a delete", PLAN, "opf_edits.cut(with_ws(source, guide.span));", "let _ = guide;", CORE, "manage::tests::a_guide_keeps"),
    ("landmarks stay after a delete", PLAN, "self.cut_other_links(doc, &gone_files, &mut edits);", "let _ = doc;", CORE, "manage::tests::delete_cuts"),
    ("a new file can reuse a deleted name", PLAN, ".chain(&self.reserved_names)", ".chain(&Vec::new())", CORE, "manage::tests::a_new_id"),
    ("undo drops the saved package edits", PLAN, "Some(apply_inverse(text, &saved.edits))", "None", CORE, "manage::tests::delete_then_undo"),
    ("a group's chapters stay behind", PLAN, "let seed = doc.subtree_rows(at);", "let seed: Vec<u32> = doc.rows[at as usize].into_iter().collect();", CORE, "manage::tests::moving_a_group"),
    ("a section row can be moved", PLAN, "                if let Some(row) = doc.rows[at as usize]\n                    && doc.first_entry_of(row) != Some(at)\n                {", "                if let Some(row) = doc.rows[at as usize]\n                    && false && doc.first_entry_of(row) != Some(at)\n                {", CORE, "manage::tests::a_section_row"),
    ("a whole-book revert keeps deleted records", COMMIT, "let _ = slot.clear_deleted();", "", CORE, "manage::tests::a_whole_book_revert_clears"),
    ("the rail skips the unsaved prompt", CHAPTERS, "return requestWhole(async () => {\n      running = true;", "return (async (run) => run())(async () => {\n      running = true;", APP, "a_book_is_made"),
    ("the rail is not reloaded after an op", MAIN, "  search.bookChanged();\n  await toc.load();", "  search.bookChanged();", APP, "a_book_is_made"),
    ("a new chapter opens in Read", MAIN, "  enterPoint = writingPoint(host.shadowRoot);\n  requestEnter();", "", APP, "a_book_is_made"),
    ("a deleted row parses its title", CHAPTERS, "title.textContent = text;", "title.innerHTML = text;", ATTACK, "hostile_titles"),
    ("a drag commits nothing", TOC, "if (commit && ended?.started && ended.spot) chapters.move(ended.entry, ended.spot);", "", APP, "a_book_is_made"),
    ("the search pane keeps stale results", MAIN, "  search.bookChanged();\n", "", APP, "the_search_pane"),
    ("a delete leaves gaps in playOrder", PLAN, "            list.extend(play_order_fix(doc.toc, &list));\n", "", CORE, "manage::tests::batch::a_delete_closes"),
    ("a batch may take the contents page", PLAN, "if cut.iter().any(|&row| self.rows[row as usize].is_nav) {", "if cut.len() == 1 && cut.iter().any(|&row| self.rows[row as usize].is_nav) {", CORE, "manage::tests::batch::batch_refusals"),
    ("a batch may take every chapter", PLAN, ".any(|(at, other)| !cutting.contains(&(at as u32)) && !other.is_nav);", ".any(|(at, other)| (cut.len() > 1 || !cutting.contains(&(at as u32))) && !other.is_nav);", CORE, "manage::tests::batch::batch_refusals"),
    ("restoring one puts the whole batch back", PLAN, "members.len() == record.chapters.len() && record.rows as usize == record.chapters.len();", "record.rows as usize == record.chapters.len();", CORE, "manage::tests::batch::one_batch"),
    ("an exact undo forgets rows cut without a file", PLAN, "members.len() == record.chapters.len() && record.rows as usize == record.chapters.len();", "members.len() == record.chapters.len();", CORE, "manage::tests::random_sequences_keep_every_generated_shape_valid"),
    ("a restored member skips past deleted neighbours", PLAN, "Some(&earlier) if steps < record.chapters.len() => {", "Some(&earlier) if false => {", CORE, "manage::tests::batch::random_batches"),
    ("batch members share one id", COMMIT, "member.chapter.id = DeletedId(highest + 1 + at as u64);", "member.chapter.id = DeletedId(highest + 1);", CORE, "manage::tests::batch::one_batch"),
    ("a member forgets its batch", COMMIT, "member.chapter.batch = record.batch;", "member.chapter.batch = member.chapter.id;", CORE, "manage::tests::batch::one_batch"),
    ("restoring one drops the rest of the batch", COMMIT, "let _ = slot.write_deleted(&left);", "let _ = slot.remove_deleted(left.batch);", CORE, "manage::tests::batch::one_batch"),
    ("a partial restore forgets the links of the rest", COMMIT, "if partial && now != before {", "if false && now != before {", CORE, "manage::tests::batch::a_batch_unwraps"),
    ("a restored chapter keeps links to chapters still deleted", COMMIT, "for (name, bytes) in &mut plan.added {", "for (name, bytes) in plan.added.iter_mut().take(0) {", CORE, "manage::tests::batch::a_batch_unwraps"),
    ("a v2 record no longer loads", PLAN, "struct SingleRecord {\n", "struct SingleRecord {\n    never: u8,\n", CORE, "manage::tests::batch::a_record_saved_before"),
    ("a section row can be picked", MODEL, "const pickable = (toc, at) => rowActions(toc, at).delete;", "const pickable = (toc, at) => Boolean(toc.entries[at]);", NODE, SELECTION_TESTS),
    ("a Shift range forgets its anchor", MODEL, "const kept = state.anchor !== null && shown.includes(state.anchor);", "const kept = false;", NODE, SELECTION_TESTS),
    ("two batches show as one", MODEL, "if (last && last.batch === batch) last.rows.push(row);", "if (last) last.rows.push(row);", NODE, SELECTION_TESTS),
    ("the confirm names one chapter for many", MODEL, "  if (rows.length === 1) {\n    return {\n      title: `Delete", "  if (rows.length >= 1) {\n    return {\n      title: `Delete", NODE, SELECTION_TESTS),
    ("Escape on a row keeps the selection", KEYS, "  if (layers.selecting && key.onRow) return 'clearSelection';\n", "", NODE, KEY_TESTS),
    ("Delete on a row deletes in Read", KEYS, "if (key.key === 'Delete') return look === 'edit' ? 'deleteSelected' : null;", "if (key.key === 'Delete') return 'deleteSelected';", NODE, KEY_TESTS),
    ("a Ctrl or Shift click opens the chapter", TOC, "    if (event.ctrlKey || event.metaKey || event.shiftKey) {\n      select(", "    if (false) {\n      select(", APP, "picked_chapters"),
    ("a batch leaves one chapter at a time", CHAPTERS, "const op = one ? { kind: 'delete', chapter: asked[0].ix } : { kind: 'deleteMany', chapters: asked.map((row) => row.ix) };", "const op = { kind: 'delete', chapter: asked[0].ix };", APP, "picked_chapters"),
    ("Restore all brings back one", CHAPTERS, "return runOp({ kind: 'undoBatch', batch }, async (result) => {", "return runOp({ kind: 'undoDelete', deleted: batch }, async (result) => {", APP, "picked_chapters"),
    ("the undo bar brings back one of a batch", CHAPTERS, "const undo = () => void (one ? restoreDeleted(result.deleted) : restoreBatch(result.deleted, asked.length));", "const undo = () => void restoreDeleted(result.deleted);", APP, "keys_pick_rows"),
    ("picks outlive a reload", TOC, "    toc = buildToc(view);\n    forgetSelection();\n", "    toc = buildToc(view);\n", APP, "picked_chapters"),
    ("the filter arrow stays in the filter", TOC, "      moveFocus(shown.includes(currentEntry) && !query ? currentEntry : shown[0], false, null);\n", "", APP, "keys_pick_rows"),
]


def build_app():
    return run("CARGO_TARGET_DIR=target/e2e nice cargo build --release -p jadeslip --features e2e")


def paths(mutation):
    _, file, _, _, suite, test = mutation
    if suite == NODE:
        return [file, test]
    return [file, *(lib_tests("core", test) if suite == CORE else [test_file("e2e", suite)])]


def check(suite, test):
    if suite == CORE:
        return run(f"timeout -k 5 600 nice cargo test --release -p jadeslip-core --lib {test} -- --include-ignored")
    if suite == NODE:
        return run(["timeout", "-k", "5", "120", "node", "--test", test])
    ok, output = build_app()
    if not ok:
        return None, output
    return run(f"timeout -k 5 300 tests/e2e/headless.sh cargo test --release -p jadeslip-e2e --test {suite} -- --ignored --test-threads=1 {test}")


def main():
    picked = chosen(MUTATIONS, paths)
    survived = []
    tried = 0
    current = {}

    def restore():
        for path, source in current.items():
            path.write_text(source)
        current.clear()

    try:
        for name, file, old, new, suite, test in picked:
            tried += 1
            path = ROOT / file
            source = path.read_text()
            if source.count(old) != 1:
                print(f"STALE {name}: the source text occurs {source.count(old)} times", flush=True)
                survived.append(name)
                continue
            current[path] = source
            path.write_text(source.replace(old, new))
            try:
                passed, output = check(suite, test)
            finally:
                restore()
            reason = "does not build" if passed is None else not_run(output)
            if reason:
                print(f"BROKEN {name}: {reason}\n{output[-600:]}", flush=True)
                survived.append(name)
            elif passed:
                print(f"SURVIVED {name}", flush=True)
                survived.append(name)
            else:
                print(f"caught {name}", flush=True)
    finally:
        restore()
        build_app()
        if any(row[4] not in (CORE, NODE) for row in MUTATIONS):
            run("nice cargo build --release -p jadeslip -p jadeslip-worker")
    print(f"{tried - len(survived)} of {tried} caught", flush=True)
    sys.exit(1 if survived else 0)


if __name__ == "__main__":
    main()
