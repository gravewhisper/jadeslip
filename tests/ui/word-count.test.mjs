import test from 'node:test';
import assert from 'node:assert/strict';
import { READING_STRIDE, countWords, createReadingCount, readingBefore } from '../../app/ui/word-count.js';
import { cjkWeight } from '../../app/ui/pace.js';

test('words are runs between spaces of any kind', () => {
  assert.equal(countWords(''), 0);
  assert.equal(countWords('   '), 0);
  assert.equal(countWords('One'), 1);
  assert.equal(countWords('  Han Mo smiled.\n\nThe end '), 5);
  assert.equal(countWords('non breaking thin　ideographic'), 4);
  assert.equal(countWords("don't stop—now"), 2);
});

function index(pieces) {
  const count = createReadingCount();
  let position = 0;
  for (const piece of pieces) {
    if (piece === null) {
      count.gap();
      position += 1;
    } else {
      count.text(piece, position);
      position += piece.length;
    }
  }
  return count.done(position);
}

const near = (actual, expected) => assert.ok(Math.abs(actual - expected) < 1e-9, `${actual} is not ${expected}`);

test('reading units count latin words, and a gap ends a word but a piece boundary does not', () => {
  assert.equal(index(['one two  three ']).total, 3);
  assert.equal(index(['ab', 'cd']).total, 1);
  assert.equal(index(['ab', null, 'cd']).total, 2);
  assert.equal(index(['']).total, 0);
  assert.equal(index(['한국어 문장']).total, 2);
});

test('each han or kana character is one unit, cjk punctuation is none, and runs around them are words', () => {
  const chinese = cjkWeight(1, 0);
  const japanese = cjkWeight(9, 1);
  assert.ok(japanese < chinese);
  near(index(['漢。漢、漢']).total, 3 * chinese);
  near(index(['abc 漢字def']).total, 2 + 2 * chinese);
  near(index(['漢漢漢漢漢漢漢漢漢か']).total, 10 * japanese);
  near(index(['（漢）！「字」']).total, 2 * chinese);
});

test('units before a position follow the text exactly at every checkpoint and interpolate between them', () => {
  const words = 10 * READING_STRIDE + 7;
  const built = index(['w '.repeat(words)]);
  assert.equal(built.total, words);
  assert.equal(built.at.length, Math.ceil(words / READING_STRIDE) + 1);
  for (const k of [0, 1, 5, READING_STRIDE, 3 * READING_STRIDE + 11, words - 1]) {
    near(readingBefore(built, 2 * k), k);
  }
  near(readingBefore(built, 2 * words), words);
  near(readingBefore(built, 10 * words), words);
  assert.equal(readingBefore(index(['   w']), 1), 0);
});

test('units before a position in mixed text never fall and stay within one checkpoint of the true count', () => {
  const chinese = cjkWeight(1, 0);
  const text = `${'漢'.repeat(40)} ${'word '.repeat(40)}`;
  const built = index([text]);
  near(built.total, 40 * chinese + 40);
  const truth = (position) => Math.min(position, 40) * chinese + (position > 41 ? Math.ceil((position - 41) / 5) : 0);
  let last = -1;
  for (let position = 0; position <= text.length; position += 1) {
    const before = readingBefore(built, position);
    assert.ok(before >= last);
    assert.ok(Math.abs(before - truth(position)) < READING_STRIDE, `${position}`);
    last = before;
  }
  near(readingBefore(built, text.length), 40 * chinese + 40);
});
