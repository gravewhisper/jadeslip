import { cjkWeight } from './pace.js';

const QUIET_MS = 400;
export const READING_STRIDE = 32;

const isSpace = (code) => code <= 32 || code === 160 || (code >= 0x2000 && code <= 0x200b) || code === 0x3000;
const isHan = (code) => (code >= 0x4e00 && code <= 0x9fff) || (code >= 0x3400 && code <= 0x4dbf) || (code >= 0xf900 && code <= 0xfaff);
const isKana = (code) => (code >= 0x3040 && code <= 0x30ff) || (code >= 0x31f0 && code <= 0x31ff) || (code >= 0xff66 && code <= 0xff9f);
const isCjkMark = (code) => (code >= 0x3000 && code <= 0x303f) || (code >= 0xff01 && code <= 0xff0f) || (code >= 0xff1a && code <= 0xff20)
  || (code >= 0xff3b && code <= 0xff40) || (code >= 0xff5b && code <= 0xff65);

export function countWords(text) {
  let words = 0;
  let inWord = false;
  for (let at = 0; at < text.length; at += 1) {
    const space = isSpace(text.charCodeAt(at));
    if (!space && !inWord) words += 1;
    inWord = !space;
  }
  return words;
}

export function createReadingCount() {
  const at = [];
  const cjkAt = [];
  let units = 0;
  let han = 0;
  let kana = 0;
  let inWord = false;

  const begin = (position) => {
    if (units % READING_STRIDE === 0) {
      at.push(position);
      cjkAt.push(han + kana);
    }
    units += 1;
  };

  return {
    text(piece, position) {
      for (let offset = 0; offset < piece.length; offset += 1) {
        const code = piece.charCodeAt(offset);
        if (isSpace(code) || isCjkMark(code)) {
          inWord = false;
        } else if (isHan(code) || isKana(code)) {
          begin(position + offset);
          if (isHan(code)) han += 1;
          else kana += 1;
          inWord = false;
        } else if (!inWord) {
          begin(position + offset);
          inWord = true;
        }
      }
    },
    gap() {
      inWord = false;
    },
    done(length) {
      const weight = cjkWeight(han, kana);
      const worth = (count, cjk) => count - cjk + cjk * weight;
      const before = new Float64Array(at.length + 1);
      for (let k = 0; k < at.length; k += 1) before[k] = worth(k * READING_STRIDE, cjkAt[k]);
      before[at.length] = worth(units, han + kana);
      return { at: Uint32Array.from([...at, length]), before, total: before[at.length] };
    },
  };
}

export function readingBefore({ at, before }, position) {
  let low = 0;
  let high = at.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (at[middle] > position) high = middle;
    else low = middle + 1;
  }
  const k = low - 1;
  if (k < 0) return 0;
  if (k >= at.length - 1) return before[at.length - 1];
  const share = Math.min(1, (position - at[k]) / (at[k + 1] - at[k]));
  return before[k] + (before[k + 1] - before[k]) * share;
}

export function createWordCount(target) {
  let timer = null;

  function show(root) {
    clearTimeout(timer);
    timer = null;
    const words = countWords(root.textContent);
    target.textContent = `${words.toLocaleString('en-US')} ${words === 1 ? 'word' : 'words'}`;
  }

  return {
    show,
    later(root) {
      clearTimeout(timer);
      timer = setTimeout(() => show(root), QUIET_MS);
    },
    clear() {
      clearTimeout(timer);
      timer = null;
      target.textContent = '';
    },
  };
}
