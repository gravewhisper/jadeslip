import { backupStatus, manageChapters, newBook } from './ipc.js';
import {
  deleteAsk, deletedGroups, deletedText, restoredText, rowActions, rowRef, stepSpot,
} from './chapters-model.js';

const element = (id) => document.getElementById(id);

export function createChapters({ undoBar, tocData, beginRename, requestWhole, refocus, shownIx, showToast, bookReshaped, landOn, refreshPosition, leaveEdit, showNewBook }) {
  const confirmScrim = element('chapter-dialog');
  const deletedScrim = element('deleted-dialog');
  const newBookScrim = element('newbook-dialog');
  const deletedRows = element('deleted-rows');
  const deletedOpen = element('deleted-open');
  const newBookError = element('newbook-error');
  let pendingDelete = null;
  let askedFrom = null;
  let running = false;

  function runOp(op, finish) {
    if (running) return Promise.resolve();
    return requestWhole(async () => {
      running = true;
      try {
        const result = await manageChapters(op, shownIx());
        await bookReshaped(result);
        return {
          kind: 'done',
          after: async () => {
            await finish(result);
            if (result.warnings.length > 0) showToast(result.warnings.join(' '));
          },
        };
      } catch (failure) {
        showToast(String(failure?.message ?? failure));
        return { kind: 'failed' };
      } finally {
        running = false;
      }
    });
  }

  const keepShown = () => refreshPosition();

  async function refreshDeleted() {
    let rows = [];
    try {
      const status = await backupStatus();
      rows = status.state === 'valid' ? status.deleted : [];
    } catch {
      rows = [];
    }
    deletedOpen.hidden = rows.length === 0;
    deletedOpen.textContent = `Deleted chapters (${rows.length.toLocaleString('en-US')})`;
    deletedRows.replaceChildren(...deletedGroups(rows).flatMap((group) => {
      const together = group.rows.length > 1;
      const lines = group.rows.map((row) => deletedLine(row.title, together, 'Restore', () => restoreDeleted(row.id)));
      if (!together) return lines;
      const count = group.rows.length.toLocaleString('en-US');
      const head = deletedLine(`${count} chapters deleted together`, false, `Restore all ${count}`, () => restoreBatch(group.batch, group.rows.length));
      head.className = 'deleted-batch';
      return [head, ...lines];
    }));
    return rows;
  }

  function deletedLine(text, member, action, run) {
    const line = document.createElement('div');
    line.className = member ? 'deleted-row member' : 'deleted-row';
    const title = document.createElement('span');
    title.textContent = text;
    const restore = document.createElement('button');
    restore.className = 'btn line small';
    restore.textContent = action;
    restore.addEventListener('click', () => {
      deletedScrim.hidden = true;
      void run();
    });
    line.append(title, restore);
    return line;
  }

  function restoreDeleted(id) {
    undoBar.hide();
    return runOp({ kind: 'undoDelete', deleted: id }, async (result) => {
      showToast(restoredText(1));
      if (result.landing !== null) await landOn(result.landing, false);
    });
  }

  function restoreBatch(batch, count) {
    undoBar.hide();
    return runOp({ kind: 'undoBatch', batch }, async (result) => {
      showToast(restoredText(count));
      if (result.landing !== null) await landOn(result.landing, false);
    });
  }

  function addAfterShown() {
    const shown = shownIx();
    return runOp({ kind: 'add', after: shown, title: 'Untitled chapter' }, async (result) => {
      if (result.landing !== null) await landOn(result.landing, true);
    });
  }

  function backFromAsk() {
    const row = askedFrom;
    askedFrom = null;
    if (row?.isConnected && !row.hidden) row.focus({ preventScroll: true });
    else refocus();
  }

  function askDelete(rows) {
    pendingDelete = rows;
    askedFrom = document.activeElement?.closest?.('#toc-list .row') ?? null;
    const ask = deleteAsk(rows);
    element('chapter-dialog-title').textContent = ask.title;
    element('chapter-dialog-text').textContent = ask.text;
    element('chapter-dialog-ok').textContent = ask.ok;
    confirmScrim.hidden = false;
    element('chapter-dialog-cancel').focus();
  }

  function confirmDelete() {
    const asked = pendingDelete;
    pendingDelete = null;
    askedFrom = null;
    confirmScrim.hidden = true;
    if (!asked) return;
    const one = asked.length === 1;
    const wasShown = asked.some((row) => row.ix === shownIx());
    const op = one ? { kind: 'delete', chapter: asked[0].ix } : { kind: 'deleteMany', chapters: asked.map((row) => row.ix) };
    void runOp(op, async (result) => {
      const undo = () => void (one ? restoreDeleted(result.deleted) : restoreBatch(result.deleted, asked.length));
      if (result.deleted !== null) undoBar.show(deletedText(asked), undo);
      else showToast(one ? 'Chapter deleted. Reverting the whole book brings it back.' : 'Chapters deleted. Reverting the whole book brings them back.');
      if (wasShown && result.landing !== null) await landOn(result.landing, false);
      else await keepShown();
    });
  }

  function closeNewBook() {
    newBookScrim.hidden = true;
    newBookError.hidden = true;
    refocus();
  }

  function openNewBook() {
    newBookError.hidden = true;
    newBookScrim.hidden = false;
    element('newbook-name').focus();
  }

  function metaOfForm() {
    return {
      title: element('newbook-name').value,
      author: element('newbook-author').value,
      language: element('newbook-language').value,
      firstChapter: element('newbook-first').value,
    };
  }

  function showNewBookFailure(failure) {
    newBookError.textContent = String(failure?.message ?? failure);
    newBookError.hidden = false;
    newBookScrim.hidden = false;
  }

  function createBook() {
    const meta = metaOfForm();
    newBookError.hidden = true;
    newBookScrim.hidden = true;
    return requestWhole(async () => {
      let view;
      try {
        await leaveEdit();
        view = await newBook(meta);
      } catch (failure) {
        showNewBookFailure(failure);
        return { kind: 'failed' };
      }
      await showNewBook(view);
      return {
        kind: 'done',
        after: async () => {
          if (shownIx() !== null) await landOn(shownIx(), true);
        },
      };
    });
  }

  element('add-chapter').addEventListener('click', addAfterShown);
  element('chapter-dialog-cancel').addEventListener('click', () => {
    pendingDelete = null;
    confirmScrim.hidden = true;
    backFromAsk();
  });
  element('chapter-dialog-ok').addEventListener('click', confirmDelete);
  deletedOpen.addEventListener('click', async () => {
    await refreshDeleted();
    deletedScrim.hidden = false;
    element('deleted-close').focus();
  });
  element('deleted-close').addEventListener('click', () => {
    deletedScrim.hidden = true;
    refocus();
  });
  element('newbook-cancel').addEventListener('click', closeNewBook);
  element('newbook-create').addEventListener('click', createBook);

  return {
    refreshDeleted,
    beginRename,
    addAfterShown,
    openNewBook,
    isAsking: () => !confirmScrim.hidden || !deletedScrim.hidden || !newBookScrim.hidden,
    cancelAsking() {
      pendingDelete = null;
      confirmScrim.hidden = true;
      deletedScrim.hidden = true;
      newBookScrim.hidden = true;
      backFromAsk();
    },
    async openDeleted() {
      const rows = await refreshDeleted();
      if (rows.length === 0) {
        showToast('No deleted chapters can be restored.');
        return;
      }
      deletedScrim.hidden = false;
      element('deleted-close').focus();
    },
    removeShown() {
      const toc = tocData();
      const shown = shownIx();
      if (shown === null) return;
      const at = toc?.index.chosen.get(shown);
      askDelete([{ ix: shown, title: at === undefined ? 'This chapter' : toc.entries[at].label }]);
    },
    remove(at) {
      const toc = tocData();
      if (!toc || !rowActions(toc, at).delete) return;
      askDelete([{ ix: toc.entries[at].ix, title: toc.entries[at].label }]);
    },
    removeMany(rows) {
      if (rows.length === 0) {
        showToast('No chapters are selected. Ctrl-click or Shift-click rows in the contents, or use Space and Shift with the arrows.');
        return;
      }
      askDelete(rows);
    },
    rename(at, title) {
      const toc = tocData();
      if (!toc || title.trim() === toc.entries[at].label) {
        refocus();
        return Promise.resolve();
      }
      return runOp({ kind: 'rename', row: rowRef(toc, at), title }, keepShown);
    },
    move(at, to) {
      const toc = tocData();
      if (!toc) return Promise.resolve();
      return runOp({ kind: 'move', row: rowRef(toc, at), to }, keepShown);
    },
    step(at, direction) {
      const toc = tocData();
      if (!toc || !rowActions(toc, at).move) return Promise.resolve();
      const to = stepSpot(toc, at, direction);
      if (!to) {
        showToast(direction < 0 ? 'This is the first place it can go.' : 'This is the last place it can go.');
        return Promise.resolve();
      }
      return runOp({ kind: 'move', row: rowRef(toc, at), to }, keepShown);
    },
  };
}
