function subtreeEnd(toc, at) {
  const { depth } = toc.entries[at];
  let end = at + 1;
  while (end < toc.entries.length && toc.entries[end].depth > depth) end += 1;
  return end;
}

export const isInside = (toc, moved, target) => target >= moved && target < subtreeEnd(toc, moved);

function isSection(toc, at) {
  const { ix } = toc.entries[at];
  return ix !== null && toc.index.first.get(ix) !== at;
}

export function rowActions(toc, at) {
  const entry = toc.entries[at];
  if (!entry) return { move: false, rename: false, delete: false };
  const section = isSection(toc, at);
  const hasChapters = entry.ix !== null || (entry.isParent && entry.first !== null);
  return {
    move: !section && hasChapters,
    rename: true,
    delete: entry.ix !== null && !section,
  };
}

export const rowRef = (toc, at) => (toc.source === 'headings' ? { chapter: toc.entries[at].ix } : { entry: at });

function previousSibling(toc, at) {
  const { depth, parent } = toc.entries[at];
  for (let probe = at - 1; probe >= 0; probe -= 1) {
    const entry = toc.entries[probe];
    if (entry.depth < depth) return null;
    if (entry.depth === depth && entry.parent === parent) return probe;
  }
  return null;
}

function nextSibling(toc, at) {
  const end = subtreeEnd(toc, at);
  const next = toc.entries[end];
  return next && next.parent === toc.entries[at].parent ? end : null;
}

export function stepSpot(toc, at, direction) {
  const { parent } = toc.entries[at];
  if (direction < 0) {
    const previous = previousSibling(toc, at);
    if (previous !== null) return { row: rowRef(toc, previous), after: false };
    return parent === null ? null : { row: rowRef(toc, parent), after: false };
  }
  const next = nextSibling(toc, at);
  if (next !== null) return { row: rowRef(toc, next), after: true };
  return parent === null ? null : { row: rowRef(toc, parent), after: true };
}

export function dropSpot(toc, shown, row, lower, moved) {
  const target = shown[row];
  if (target === undefined || isInside(toc, moved, target)) return null;
  const below = shown[row + 1];
  if (lower && below !== undefined && toc.entries[below].parent === target) {
    return isInside(toc, moved, below) ? null : { row: rowRef(toc, below), after: false };
  }
  return { row: rowRef(toc, target), after: lower };
}

export const noSelection = () => ({ picked: new Set(), anchor: null, base: new Set() });

const pickable = (toc, at) => rowActions(toc, at).delete;

function pickRange(toc, shown, state, entry, from) {
  const to = shown.indexOf(entry);
  if (to < 0) return state;
  const kept = state.anchor !== null && shown.includes(state.anchor);
  const base = kept ? state.base : new Set(state.picked);
  const found = shown.indexOf(kept ? state.anchor : from ?? entry);
  const start = found < 0 ? to : found;
  const picked = new Set(base);
  for (let row = Math.min(start, to); row <= Math.max(start, to); row += 1) {
    if (pickable(toc, shown[row])) picked.add(shown[row]);
  }
  return { picked, anchor: shown[start], base };
}

export function selectionStep(state, action, toc, shown) {
  if (action.type === 'clear') return noSelection();
  if (!toc || !toc.entries[action.entry]) return state;
  if (action.type === 'anchor') return { picked: state.picked, anchor: action.entry, base: new Set(state.picked) };
  if (action.type === 'range') return pickRange(toc, shown, state, action.entry, action.from);
  if (action.type !== 'toggle' || !pickable(toc, action.entry)) return state;
  const picked = new Set(state.picked);
  if (picked.has(action.entry)) picked.delete(action.entry);
  else picked.add(action.entry);
  return { picked, anchor: action.entry, base: new Set(picked) };
}

export function selectedRows(toc, state) {
  if (!toc) return [];
  return [...state.picked]
    .filter((at) => pickable(toc, at))
    .map((at) => ({ ix: toc.entries[at].ix, title: toc.entries[at].label }))
    .sort((a, b) => a.ix - b.ix);
}

const chaptersText = (count) => `${count.toLocaleString('en-US')} ${count === 1 ? 'chapter' : 'chapters'}`;

export const selectedText = (count) => `${count.toLocaleString('en-US')} selected`;

export function selectionNews(before, after) {
  if (before === after) return null;
  if (after === 0) return 'Selection cleared.';
  return `${chaptersText(after)} selected.`;
}

export function deleteAsk(rows) {
  if (rows.length === 1) {
    return {
      title: `Delete "${rows[0].title}"?`,
      text: 'The chapter leaves the book and its table of contents. You can restore it from Deleted chapters.',
      ok: 'Delete chapter',
    };
  }
  return {
    title: `Delete ${chaptersText(rows.length)}?`,
    text: 'They leave the book and its table of contents in one step. Undo brings them all back, and Deleted chapters can restore them one at a time or together.',
    ok: `Delete ${chaptersText(rows.length)}`,
  };
}

export function deletedGroups(rows) {
  const groups = [];
  for (const row of rows) {
    const batch = row.batch ?? row.id;
    const last = groups[groups.length - 1];
    if (last && last.batch === batch) last.rows.push(row);
    else groups.push({ batch, rows: [row] });
  }
  return groups;
}

export const restoredText = (count) => (count === 1 ? 'Chapter restored.' : `${chaptersText(count)} restored.`);

export const deletedText = (rows) => (rows.length === 1 ? `Deleted "${rows[0].title}".` : `Deleted ${chaptersText(rows.length)}.`);
