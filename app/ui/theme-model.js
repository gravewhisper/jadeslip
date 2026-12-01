export const THEMES = [
  { value: 'dark', label: 'Dark', icon: '#i-moon' },
  { value: 'light', label: 'Light', icon: '#i-sun' },
  { value: 'sepia', label: 'Sepia', icon: '#i-book-open' },
  { value: 'custom', label: 'Custom', icon: '#i-sparkles' },
];

export const nextTheme = (theme) => THEMES[(THEMES.findIndex((entry) => entry.value === theme) + 1) % THEMES.length];

export const hexColour = (text) => {
  const digits = text.trim().replace(/^#/, '');
  return /^[0-9a-fA-F]{6}$/.test(digits) ? `#${digits.toLowerCase()}` : null;
};

export const MIN_TEXT_CONTRAST = 4.5;

export const ratioText = (ratio) => `${(Math.floor(ratio * 10) / 10).toFixed(1)}:1`;

export const lowText = (ratio) => `Text is hard to read on this background (${ratioText(ratio)}; aim for 4.5:1)`;
