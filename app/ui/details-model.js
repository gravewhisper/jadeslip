const count = (value) => value.toLocaleString('en-US');

export const RULES_NOTE = 'A JPEG or PNG, up to 16 MB and 6,000 pixels a side. You can also drop one here.';

export function coverView({ hasCover, shownUrl, picked, choice }) {
  if (choice === 'picked') {
    return {
      url: picked.url,
      uncover: 'Remove cover',
      note: `New cover, ${count(picked.width)} × ${count(picked.height)} pixels. It goes into the book when you save.`,
    };
  }
  if (choice === 'remove') {
    return { url: null, uncover: 'Keep the cover', note: 'The cover comes out of the book when you save.' };
  }
  if (!hasCover) return { url: null, uncover: null, note: `This book has no cover. ${RULES_NOTE}` };
  return {
    url: shownUrl,
    uncover: 'Remove cover',
    note: shownUrl === null ? `This book's cover cannot be shown here. ${RULES_NOTE}` : RULES_NOTE,
  };
}

export function afterUncover(choice, hasCover) {
  if (choice === 'remove') return 'keep';
  if (choice === 'picked' && !hasCover) return 'keep';
  return 'remove';
}

export function detailsOf(title, rows, choice) {
  return {
    title,
    creators: rows.map((row) => ({ name: row.name, from: row.from })),
    cover: { kind: choice },
  };
}

export function savedText(result) {
  return result.wrote ? 'Book details saved.' : 'Nothing changed, so the book was left as it was.';
}
