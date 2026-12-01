import { paceGet, paceSet } from './ipc.js';
import { observe, paceOf, paused, reading, timeLeftText } from './pace.js';
import { readingAt, readingIndex } from './textmap.js';

const KEPT_CHAPTERS = 64;
const WRITE_EVERY_MS = 60 * 1000;

export function createTimeLeft({ label, bodyOf, chapterNow }) {
  const indexes = new Map();
  let state = reading();
  let editing = false;
  let writtenAt = -Infinity;
  let lastPoint = null;

  const keyOf = (chapter) => `${chapter.ix}:${chapter.rev.crc32}:${chapter.rev.inflated_len}`;

  function indexOf(chapter) {
    const key = keyOf(chapter);
    const kept = indexes.get(key);
    if (kept) {
      indexes.delete(key);
      indexes.set(key, kept);
      return kept;
    }
    const body = bodyOf();
    if (!body) return null;
    const index = readingIndex(body);
    indexes.set(key, index);
    if (indexes.size > KEPT_CHAPTERS) indexes.delete(indexes.keys().next().value);
    return index;
  }

  function hide() {
    label.hidden = true;
    label.textContent = '';
  }

  function remember(before) {
    const now = performance.now();
    if (state.pace === before || now - writtenAt < WRITE_EVERY_MS) return;
    writtenAt = now;
    paceSet(state.pace).catch(() => {});
  }

  function placed(point) {
    lastPoint = point;
    const chapter = chapterNow();
    const index = chapter && !editing ? indexOf(chapter) : null;
    const before = index ? readingAt(index, point) : null;
    if (before === null || index.total === 0) {
      hide();
      return;
    }
    const pace = state.pace;
    state = observe(state, { at: performance.now(), chapter: keyOf(chapter), units: before });
    remember(pace);
    label.textContent = timeLeftText(index.total - before, paceOf(state.pace));
    label.hidden = false;
  }

  return {
    load() {
      return paceGet().then((saved) => {
        state = { ...state, pace: saved };
      }).catch(() => {});
    },
    placed,
    setEditing(on) {
      editing = on;
      state = paused(state);
      if (on) hide();
      else placed(lastPoint);
    },
    cleared() {
      state = paused(state);
      lastPoint = null;
      hide();
    },
  };
}
