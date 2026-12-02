import test from 'node:test';
import assert from 'node:assert/strict';
import { RULES_NOTE, afterUncover, coverView, detailsOf, savedText } from '../../app/ui/details-model.js';

const picked = { url: 'jadeslip-book://details/picked?v=1-1', width: 1200, height: 1800 };

test('a kept cover shows the book picture and offers removal', () => {
  const view = coverView({ hasCover: true, shownUrl: 'shown', picked: null, choice: 'keep' });
  assert.deepEqual(view, { url: 'shown', uncover: 'Remove cover', note: RULES_NOTE });
});

test('a cover the app cannot draw still says the book has one', () => {
  const view = coverView({ hasCover: true, shownUrl: null, picked: null, choice: 'keep' });
  assert.equal(view.url, null);
  assert.equal(view.uncover, 'Remove cover');
  assert.match(view.note, /cannot be shown/);
});

test('a book without a cover offers only a picture', () => {
  const view = coverView({ hasCover: false, shownUrl: null, picked: null, choice: 'keep' });
  assert.equal(view.url, null);
  assert.equal(view.uncover, null);
  assert.match(view.note, /no cover/);
});

test('a picked picture shows with its size until saved', () => {
  const view = coverView({ hasCover: false, shownUrl: null, picked, choice: 'picked' });
  assert.equal(view.url, picked.url);
  assert.equal(view.uncover, 'Remove cover');
  assert.match(view.note, /1,200 × 1,800 pixels/);
});

test('a removed cover shows nothing and can be kept again', () => {
  const view = coverView({ hasCover: true, shownUrl: 'shown', picked: null, choice: 'remove' });
  assert.deepEqual(view, { url: null, uncover: 'Keep the cover', note: 'The cover comes out of the book when you save.' });
});

test('remove toggles back, and dropping a pick on a coverless book returns to no change', () => {
  assert.equal(afterUncover('keep', true), 'remove');
  assert.equal(afterUncover('remove', true), 'keep');
  assert.equal(afterUncover('picked', true), 'remove');
  assert.equal(afterUncover('picked', false), 'keep');
});

test('the saved details carry each author with where it came from', () => {
  const rows = [{ name: 'B', from: 1 }, { name: 'New', from: null }, { name: 'A', from: 0 }];
  assert.deepEqual(detailsOf('T', rows, 'remove'), {
    title: 'T',
    creators: [{ name: 'B', from: 1 }, { name: 'New', from: null }, { name: 'A', from: 0 }],
    cover: { kind: 'remove' },
  });
});

test('a save that wrote nothing says so', () => {
  assert.equal(savedText({ wrote: true }), 'Book details saved.');
  assert.match(savedText({ wrote: false }), /Nothing changed/);
});
