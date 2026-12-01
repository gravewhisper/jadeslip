import test from 'node:test';
import assert from 'node:assert/strict';
import { THEMES, hexColour, lowText, nextTheme, ratioText } from '../../app/ui/theme-model.js';

test('the four themes run in order and the switch comes back to dark', () => {
  assert.deepEqual(THEMES.map((theme) => theme.value), ['dark', 'light', 'sepia', 'custom']);
  assert.deepEqual(['dark', 'light', 'sepia', 'custom'].map((theme) => nextTheme(theme).value), ['light', 'sepia', 'custom', 'dark']);
  assert.equal(nextTheme('system').value, 'dark');
});

test('a colour is six hex digits with or without the hash and is kept in lower case', () => {
  assert.equal(hexColour('#1B2430'), '#1b2430');
  assert.equal(hexColour(' 1b2430 '), '#1b2430');
  for (const bad of ['', '#', '#12345', '#1234567', 'red', '#12345g', '##123456', '#fff']) assert.equal(hexColour(bad), null, bad);
});

test('the ratio is cut, never rounded up, so a failing pair never reads 4.5:1', () => {
  assert.equal(ratioText(4.49), '4.4:1');
  assert.equal(ratioText(4.5), '4.5:1');
  assert.equal(ratioText(1.43), '1.4:1');
  assert.equal(ratioText(21), '21.0:1');
  assert.equal(lowText(1.43), 'Text is hard to read on this background (1.4:1; aim for 4.5:1)');
});
