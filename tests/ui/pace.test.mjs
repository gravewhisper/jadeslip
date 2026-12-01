import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CHINESE_CHARS_PER_MINUTE, DEFAULT_PACE, FASTEST_PACE, HALF_LIFE_MINUTES, JAPANESE_CHARS_PER_MINUTE, LONGEST_STEP_MS, NO_PACE,
  cjkWeight, observe, paceOf, paused, reading, timeLeftText,
} from '../../app/ui/pace.js';

const MINUTE_MS = 60 * 1000;

function readAt(pace, minutes, { start = reading(), stepMs = 20 * 1000, chapter = 'a', from = 0, at = 0 } = {}) {
  let state = start;
  let units = from;
  let now = at;
  state = observe(state, { at: now, chapter, units });
  for (let step = 0; step < (minutes * MINUTE_MS) / stepMs; step += 1) {
    now += stepMs;
    units += (pace * stepMs) / MINUTE_MS;
    state = observe(state, { at: now, chapter, units });
  }
  return { state, units, now };
}

test('with nothing seen the pace is the default', () => {
  assert.equal(paceOf(NO_PACE), DEFAULT_PACE);
  assert.equal(paceOf(reading().pace), DEFAULT_PACE);
});

test('a steady reader is learned within a few percent after an hour', () => {
  for (const pace of [140, 238, 420]) {
    const { state } = readAt(pace, 60);
    assert.ok(Math.abs(paceOf(state.pace) - pace) / pace < 0.03, `${pace} read as ${paceOf(state.pace)}`);
  }
});

test('the first half minute already moves the estimate toward the reader', () => {
  const { state } = readAt(400, 0.5);
  assert.ok(paceOf(state.pace) > DEFAULT_PACE);
});

test('idle gaps, jumps, steps back, long breaks and chapter changes teach nothing', () => {
  const { state, units, now } = readAt(300, 20);
  const learned = state.pace;
  const seen = (moreMs, moreUnits, chapter = 'a') => observe(state, { at: now + moreMs, chapter, units: units + moreUnits }).pace;
  assert.equal(seen(MINUTE_MS, 50), learned);
  assert.equal(seen(1000, (FASTEST_PACE / 60) * 2), learned);
  assert.equal(seen(10 * 1000, -40), learned);
  assert.equal(seen(LONGEST_STEP_MS + 1000, 300 * 11), learned);
  assert.equal(seen(10 * 1000, 50, 'b'), learned);
  assert.equal(observe(paused(state), { at: now + 10 * 1000, chapter: 'a', units: units + 50 }).pace, learned);
  assert.notEqual(seen(10 * 1000, 50), learned);
});

test('a reader who changes pace is followed, the old pace fading by half every half-life of reading', () => {
  const slow = readAt(200, 4 * HALF_LIFE_MINUTES);
  const fast = readAt(400, 4 * HALF_LIFE_MINUTES, { start: slow.state, from: slow.units + 1e6, at: slow.now + 1e9 });
  assert.ok(Math.abs(paceOf(fast.state.pace) - 400) / 400 < 0.08, `${paceOf(fast.state.pace)}`);
});

test('cjk characters weigh by the chinese rate unless kana make up a tenth', () => {
  assert.equal(cjkWeight(100, 0), DEFAULT_PACE / CHINESE_CHARS_PER_MINUTE);
  assert.equal(cjkWeight(91, 9), DEFAULT_PACE / CHINESE_CHARS_PER_MINUTE);
  assert.equal(cjkWeight(90, 10), DEFAULT_PACE / JAPANESE_CHARS_PER_MINUTE);
  assert.equal(cjkWeight(0, 0), DEFAULT_PACE / CHINESE_CHARS_PER_MINUTE);
});

test('the time left reads in minutes, then hours and minutes, and never says zero', () => {
  assert.equal(timeLeftText(0, 250), '1 min left in chapter');
  assert.equal(timeLeftText(2500, 250), '10 min left in chapter');
  assert.equal(timeLeftText(250 * 59.4, 250), '59 min left in chapter');
  assert.equal(timeLeftText(250 * 60, 250), '1 h left in chapter');
  assert.equal(timeLeftText(250 * 95, 250), '1 h 35 min left in chapter');
});
