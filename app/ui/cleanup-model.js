import { applyBatch, emptyResults, filterTo } from './search-model.js';
import { canChange, exclusionsOf as choiceExclusions, isChapterOut, isHitOut } from './replace-model.js';

const count = (value) => value.toLocaleString('en-US');
const plural = (value, one, many) => `${count(value)} ${value === 1 ? one : many}`;

export const INTRO = 'Removes junk paragraphs, fixes chapter titles and restores hidden words. The rest of the story text is left alone, and the one save can be undone.';

const TITLES = 'titles';
const WORDS = 'words';
const paragraphs = (value) => plural(value, 'paragraph', 'paragraphs');
const titles = (value) => plural(value, 'chapter title', 'chapter titles');
const words = (value) => plural(value, 'hidden word', 'hidden words');

const joined = (parts) => parts.join(' and ');

const STARTS_OFF = new Set(['notes']);

export function countingState(specs, previewId) {
  return {
    phase: 'counting',
    rules: specs.map(({ rule, label, detail }) => ({ rule, label, detail, matches: 0, chapters: 0, on: !STARTS_OFF.has(rule) })),
    done: 0,
    total: 0,
    previewId,
    results: emptyResults('running'),
    message: '',
  };
}

function phaseAtEnd(end, preview) {
  if (end.kind === 'cancelled') return 'stopped';
  if (end.kind === 'done' && preview) return 'ready';
  return 'failed';
}

export function takeBatch(state, batch) {
  applyBatch(state.results, batch);
  state.done = batch.done;
  state.total = batch.total;
  if (!batch.end) return state;
  const { preview } = state.results;
  state.phase = phaseAtEnd(batch.end, preview);
  state.message = batch.end.message ?? '';
  if (state.phase === 'ready') {
    const tallies = new Map(preview.rules.map((tally) => [tally.rule, tally]));
    for (const entry of state.rules) {
      entry.matches = tallies.get(entry.rule)?.matches ?? 0;
      entry.chapters = tallies.get(entry.rule)?.chapters ?? 0;
    }
  }
  return state;
}

export function failState(state, failure) {
  state.phase = 'failed';
  state.message = String(failure?.message ?? failure);
  return state;
}

export function toggleRule(state, rule) {
  const entry = state.rules.find((found) => found.rule === rule);
  if (entry) entry.on = !entry.on;
  return state;
}

export const onRules = (state) => state.rules.filter((entry) => entry.on);

const isOn = (state, row) => state.rules.some((entry) => entry.on && entry.rule === row.hit.rule);

export function exclusionsOf(state, choices) {
  const rules = state.rules.filter((entry) => !entry.on).map(({ rule }) => ({ kind: 'rule', rule }));
  return [...rules, ...choiceExclusions(choices)];
}

const allShown = (state) => state.results.rows.length >= (state.results.preview?.matches ?? 0);

const KINDS = { [TITLES]: 'titles', [WORDS]: 'words' };
const kindOf = (rule) => KINDS[rule] ?? 'paragraphs';

function tallied(entries) {
  const sums = { paragraphs: 0, titles: 0, words: 0 };
  for (const [rule, value] of entries) sums[kindOf(rule)] += value;
  return sums;
}

export function remaining(state, choices) {
  const shown = state.results.rows.filter((row) => isOn(state, row) && canChange(row.hit));
  const isOut = (row) => isChapterOut(choices, row) || isHitOut(choices, row);
  if (allShown(state)) {
    const kept = shown.filter((row) => !isOut(row));
    return { ...tallied(kept.map((row) => [row.hit.rule, 1])), chapters: new Set(kept.map((row) => row.chapter.ix)).size };
  }
  const on = onRules(state);
  const dropped = shown.filter(isOut).map((row) => [row.hit.rule, -1]);
  const chapters = on.reduce((most, entry) => Math.max(most, entry.chapters), 0);
  return { ...tallied([...on.map((entry) => [entry.rule, entry.matches]), ...dropped]), chapters };
}

export function viewOf(state) {
  const view = emptyResults(state.results.phase);
  view.rows = state.results.rows.filter((row) => isOn(state, row));
  for (const row of view.rows) {
    const rows = view.byChapter.get(row.chapter.ix) ?? [];
    rows.push(row);
    view.byChapter.set(row.chapter.ix, rows);
  }
  return Object.assign(filterTo(view, view.range), {
    done: state.results.done,
    total: state.results.total,
    unreadable: state.results.unreadable,
    preview: state.results.preview,
  });
}

export function ticksIn(choices, rows) {
  const open = rows.filter((row) => canChange(row.hit));
  return { ticked: open.filter((row) => !isHitOut(choices, row)).length, total: open.length };
}

export const allTicked = ({ ticked, total }) => ticked === total;

export const ticksText = ({ ticked, total }) => (total === 0 ? 'Nothing to change' : `${count(ticked)} of ${plural(total, 'change', 'changes')}`);

export const changesOf = (left) => left.paragraphs + left.titles + left.words;

export const canClean = (state, left) => state.phase === 'ready' && changesOf(left) > 0;

export const noteFor = (state, hit) => (hit.same
  ? 'Hidden word with more than one reading, so it is left as it is.'
  : state.rules.find((entry) => entry.rule === hit.rule)?.label ?? '');

export function ruleCountText(state, entry) {
  if (state.phase === 'counting') return 'Counting…';
  if (state.phase !== 'ready') return '';
  if (entry.matches === 0) return 'None found';
  if (entry.rule === TITLES) return titles(entry.matches);
  const found = entry.rule === WORDS ? words(entry.matches) : paragraphs(entry.matches);
  return `${found} in ${plural(entry.chapters, 'chapter', 'chapters')}`;
}

export function statusText(state) {
  if (state.phase === 'counting') {
    return state.total === 0 ? 'Opening the book.' : `${count(state.done)} of ${plural(state.total, 'chapter', 'chapters')} checked`;
  }
  if (state.phase === 'stopped') return 'Stopped before every chapter was checked. Nothing was changed.';
  if (state.phase === 'failed') return state.message || 'The book could not be checked. Nothing was changed.';
  const unreadable = state.results.unreadable;
  if (unreadable > 0) return `${plural(unreadable, 'chapter', 'chapters')} could not be read, so ${unreadable === 1 ? 'it is' : 'they are'} left alone.`;
  return '';
}

const inChapters = (value) => plural(value, 'chapter', 'chapters');

const fixesIn = ({ titles: named = 0, words: shown = 0 }) => [
  ...(named > 0 ? [titles(named)] : []),
  ...(shown > 0 ? [words(shown)] : []),
];

export function summaryText(left) {
  if (changesOf(left) === 0) return 'Nothing to change.';
  const fixes = fixesIn(left);
  if (fixes.length === 0) return `${paragraphs(left.paragraphs)} will be removed from ${inChapters(left.chapters)}.`;
  if (left.paragraphs === 0) return `${joined(fixes)} will be fixed.`;
  if (fixes.length === 1) return `${paragraphs(left.paragraphs)} will be removed and ${fixes[0]} fixed, in ${inChapters(left.chapters)}.`;
  return `${paragraphs(left.paragraphs)} will be removed, and ${joined(fixes)} fixed, in ${inChapters(left.chapters)}.`;
}

export const headerText = (state) => onRules(state).map((entry) => entry.label).join(', ');

export function previewFooter(state, shown) {
  const on = onRules(state).filter((entry) => entry.matches > 0);
  const [one, many] = on.some((entry) => entry.rule in KINDS) ? ['change', 'changes'] : ['paragraph', 'paragraphs'];
  const total = on.reduce((sum, entry) => sum + entry.matches, 0) + (onRules(state).some((entry) => entry.rule === WORDS) ? state.results.preview?.same ?? 0 : 0);
  if (total > shown) return `Showing ${count(shown)} of ${plural(total, one, many)}. Only shown rows can be unticked.`;
  return `${plural(shown, one, many)}.`;
}

export function removingText(left) {
  const fixes = fixesIn(left);
  if (fixes.length === 0) return `Removing ${paragraphs(left.paragraphs)}`;
  if (left.paragraphs === 0) return `Fixing ${joined(fixes)}`;
  return `Removing ${paragraphs(left.paragraphs)} and fixing ${joined(fixes)}`;
}

export function doneText(end) {
  const fixes = fixesIn(end);
  const removed = end.changes - (end.words ?? 0);
  if (fixes.length === 0) return `Removed ${paragraphs(removed)} from ${inChapters(end.chapters)}.`;
  if (removed === 0) return `Fixed ${joined(fixes)}.`;
  return `Removed ${paragraphs(removed)} and fixed ${joined(fixes)}, in ${inChapters(end.chapters)}.`;
}

export const STALE = 'The book was saved after the count, so nothing was removed. Open Clean up book again.';

export const failedText = (end) => (end.reason === 'stale' ? STALE : end.message);

export const NEWER_SAVE = 'The book was saved again after the clean-up, so it cannot be undone here. Open History and snapshots to go back further.';
export const UNDONE = 'Clean-up undone.';
export const ALREADY = 'The book already matches how it was before the clean-up.';
