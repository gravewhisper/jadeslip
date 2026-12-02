import test from 'node:test';
import assert from 'node:assert/strict';
import { buildToc, visibleRows } from '../../app/ui/toc-model.js';
import {
  deleteAsk, deletedGroups, deletedText, noSelection, restoredText, selectedRows, selectedText, selectionNews, selectionStep,
} from '../../app/ui/chapters-model.js';

const entry = (label, ix, depth = 0, fragment = null) => ({
  label, ix, depth, fragment, number: ix === null ? null : ix + 1,
});

const book = () => buildToc({
  source: 'nav',
  linear: [0, 1, 2, 3, 4, 5],
  entries: [
    entry('Part', null),
    entry('One', 0, 1),
    entry('One part', 0, 2, 'part'),
    entry('Two', 1, 1),
    entry('Three', 2),
    entry('Four', 3),
    entry('Five', 4),
    entry('Six', 5),
  ],
});

function run(actions, toc = book(), shown = visibleRows(toc, new Set(), '')) {
  return actions.reduce((state, action) => selectionStep(state, action, toc, shown), noSelection());
}

const picked = (state) => [...state.picked].sort((a, b) => a - b);

test('a toggle adds and removes one row and moves the anchor there', () => {
  const state = run([{ type: 'toggle', entry: 4 }, { type: 'toggle', entry: 6 }, { type: 'toggle', entry: 4 }]);
  assert.deepEqual(picked(state), [6]);
  assert.equal(state.anchor, 4);
});

test('a group, a section and a missing row cannot be picked', () => {
  for (const at of [0, 2, 99]) assert.deepEqual(picked(run([{ type: 'toggle', entry: at }])), [], String(at));
});

test('a range runs from the anchor and skips rows that cannot be deleted', () => {
  const state = run([{ type: 'toggle', entry: 1 }, { type: 'range', entry: 5 }]);
  assert.deepEqual(picked(state), [1, 3, 4, 5]);
  assert.equal(state.anchor, 1);
});

test('a second range from the same anchor replaces the first and keeps earlier picks', () => {
  const state = run([
    { type: 'toggle', entry: 7 },
    { type: 'toggle', entry: 3 },
    { type: 'range', entry: 6 },
    { type: 'range', entry: 4 },
  ]);
  assert.deepEqual(picked(state), [3, 4, 7]);
});

test('a range works upward and from a plain click anchor', () => {
  assert.deepEqual(picked(run([{ type: 'anchor', entry: 6 }, { type: 'range', entry: 3 }])), [3, 4, 5, 6]);
});

test('a range with no anchor starts at the row it came from', () => {
  assert.deepEqual(picked(run([{ type: 'range', entry: 5, from: 4 }])), [4, 5]);
  assert.deepEqual(picked(run([{ type: 'range', entry: 5 }])), [5]);
});

test('a plain click anchor keeps the picks so a later range adds to them', () => {
  const state = run([{ type: 'toggle', entry: 1 }, { type: 'anchor', entry: 5 }, { type: 'range', entry: 7 }]);
  assert.deepEqual(picked(state), [1, 5, 6, 7]);
});

test('a range over a filtered list picks only the rows that show', () => {
  const toc = book();
  const shown = visibleRows(toc, new Set(), 'o');
  assert.deepEqual(shown.map((at) => toc.entries[at].label), ['One', 'One part', 'Two', 'Four']);
  const state = run([{ type: 'toggle', entry: 1 }, { type: 'range', entry: 5 }], toc, shown);
  assert.deepEqual(picked(state), [1, 3, 5]);
});

test('an anchor hidden by a filter starts a fresh range at the row', () => {
  const toc = book();
  const all = visibleRows(toc, new Set(), '');
  const filtered = visibleRows(toc, new Set(), 'f');
  let state = selectionStep(noSelection(), { type: 'toggle', entry: 4 }, toc, all);
  state = selectionStep(state, { type: 'range', entry: 6 }, toc, filtered);
  assert.deepEqual(picked(state), [4, 6]);
  assert.equal(state.anchor, 6);
});

test('clear empties everything', () => {
  const state = run([{ type: 'toggle', entry: 1 }, { type: 'range', entry: 7 }, { type: 'clear' }]);
  assert.deepEqual(picked(state), []);
  assert.equal(state.anchor, null);
});

test('the picked rows go out in reading order with their titles', () => {
  const toc = book();
  const state = run([{ type: 'toggle', entry: 6 }, { type: 'toggle', entry: 1 }, { type: 'toggle', entry: 4 }], toc);
  assert.deepEqual(selectedRows(toc, state), [
    { ix: 0, title: 'One' },
    { ix: 2, title: 'Three' },
    { ix: 4, title: 'Five' },
  ]);
  assert.deepEqual(selectedRows(null, state), []);
});

test('two rows that open the same chapter go out once', () => {
  const toc = buildToc({
    source: 'nav',
    linear: [0, 1],
    entries: [entry('One', 0), entry('One again', 0), entry('Two', 1)],
  });
  const shown = visibleRows(toc, new Set(), '');
  const state = run([{ type: 'toggle', entry: 0 }, { type: 'toggle', entry: 1 }], toc, shown);
  assert.deepEqual(selectedRows(toc, state).map((row) => row.ix), [0]);
});

test('the count, the news and the confirm read well for one and for many', () => {
  assert.equal(selectedText(1234), '1,234 selected');
  assert.equal(selectionNews(0, 0), null);
  assert.equal(selectionNews(0, 1), '1 chapter selected.');
  assert.equal(selectionNews(1, 3), '3 chapters selected.');
  assert.equal(selectionNews(3, 0), 'Selection cleared.');
  assert.deepEqual(deleteAsk([{ ix: 2, title: 'Three' }]).ok, 'Delete chapter');
  const many = deleteAsk([{ ix: 0, title: 'One' }, { ix: 2, title: 'Three' }]);
  assert.equal(many.title, 'Delete 2 chapters?');
  assert.equal(many.ok, 'Delete 2 chapters');
  assert.equal(deletedText([{ title: 'Three' }]), 'Deleted "Three".');
  assert.equal(deletedText(new Array(300).fill({ title: 'x' })), 'Deleted 300 chapters.');
  assert.equal(restoredText(1), 'Chapter restored.');
  assert.equal(restoredText(1200), '1,200 chapters restored.');
});

test('deleted rows group by batch in the order they come', () => {
  const rows = [
    { id: 3, batch: 3, title: 'a' },
    { id: 4, batch: 4, title: 'b' },
    { id: 5, batch: 4, title: 'c' },
    { id: 6, batch: 4, title: 'd' },
    { id: 9, title: 'e' },
  ];
  assert.deepEqual(deletedGroups(rows).map((group) => [group.batch, group.rows.map((row) => row.id)]), [
    [3, [3]],
    [4, [4, 5, 6]],
    [9, [9]],
  ]);
  assert.deepEqual(deletedGroups([]), []);
});
