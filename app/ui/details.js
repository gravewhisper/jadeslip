import { closeDetails, dropCover, openDetails, pickCover, saveDetails } from './ipc.js';
import { afterUncover, coverView, detailsOf } from './details-model.js';
import { lookOf } from './shelf-model.js';

const element = (id) => document.getElementById(id);
const readable = (failure) => String(failure?.message ?? failure);

function iconButton(name, label) {
  const button = document.createElement('button');
  button.className = 'btn line ibtn';
  button.setAttribute('aria-label', label);
  button.title = label;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('class', 'icon');
  svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  use.setAttribute('href', `#i-${name}`);
  svg.append(use);
  button.append(svg);
  return button;
}

export function createDetails({ whilePicking, showToast }) {
  const scrim = element('details-dialog');
  const nameField = element('details-name');
  const authors = element('details-authors');
  const errorLine = element('details-error');
  const saveButton = element('details-save');
  const pickButton = element('details-pick');
  const uncoverButton = element('details-uncover');
  let open = null;
  let busy = false;

  function showError(text) {
    errorLine.textContent = text;
    errorLine.hidden = text === '';
  }

  function rowsNow() {
    return [...authors.children].map((row) => ({
      name: row.querySelector('input').value,
      from: row.dataset.from === '' ? null : Number(row.dataset.from),
    }));
  }

  function paintRows() {
    const rows = [...authors.children];
    rows.forEach((row, at) => {
      row.querySelector('.authorup').hidden = at === 0;
      row.querySelector('input').setAttribute('aria-label', `Author ${at + 1}`);
    });
  }

  function authorRow(name, from) {
    const row = document.createElement('div');
    row.className = 'authorrow';
    row.dataset.from = from === null ? '' : String(from);
    const field = document.createElement('input');
    field.className = 'field';
    field.value = name;
    field.maxLength = 2000;
    const up = iconButton('chevron-up', 'Move this author up');
    up.classList.add('authorup');
    up.addEventListener('click', () => {
      if (row.previousElementSibling) authors.insertBefore(row, row.previousElementSibling);
      paintRows();
      up.focus();
    });
    const remove = iconButton('x', 'Remove this author');
    remove.addEventListener('click', () => {
      const next = row.nextElementSibling ?? row.previousElementSibling;
      row.remove();
      paintRows();
      (next?.querySelector('input') ?? element('details-add-author')).focus();
    });
    row.append(field, up, remove);
    return row;
  }

  function paintCover() {
    const view = coverView(open);
    const { look } = open;
    const holder = document.createElement('div');
    holder.className = `cover ${look.cls} ${look.art}`;
    holder.id = 'details-cover';
    const title = document.createElement('span');
    title.className = 'covertitle';
    title.textContent = nameField.value;
    holder.append(title);
    if (view.url !== null) {
      const img = document.createElement('img');
      img.alt = 'Cover';
      img.src = view.url;
      img.addEventListener('error', () => {
        img.remove();
        holder.classList.remove('has');
      });
      holder.classList.add('has');
      holder.append(img);
    }
    element('details-cover').replaceWith(holder);
    uncoverButton.hidden = view.uncover === null;
    uncoverButton.textContent = view.uncover ?? '';
    element('details-note').textContent = view.note;
  }

  function setBusy(on) {
    busy = on;
    for (const button of [saveButton, pickButton, uncoverButton, element('details-cancel')]) button.disabled = on;
  }

  async function start(key, onSaved, returnFocus, shownIx = () => null) {
    let view;
    try {
      view = await openDetails(key);
    } catch (failure) {
      showToast(readable(failure));
      return;
    }
    open = {
      look: lookOf(view.key),
      onSaved,
      shownIx,
      returnFocus,
      token: view.token,
      hasCover: view.hasCover,
      shownUrl: view.cover,
      picked: null,
      choice: 'keep',
    };
    nameField.value = view.title;
    authors.replaceChildren(...view.creators.map((name, at) => authorRow(name, at)));
    paintRows();
    showError('');
    setBusy(false);
    paintCover();
    scrim.hidden = false;
    nameField.focus();
  }

  function close() {
    if (!open) return;
    const { token, returnFocus } = open;
    open = null;
    scrim.hidden = true;
    void closeDetails(token).catch(() => {});
    returnFocus();
  }

  function cancel() {
    if (!busy) close();
  }

  function tookPicture(result) {
    if (!open || result.state !== 'picked') return;
    open.picked = result;
    open.choice = 'picked';
    showError('');
    paintCover();
  }

  async function pick() {
    if (!open || busy) return;
    const { token } = open;
    try {
      tookPicture(await whilePicking(() => pickCover(token)));
    } catch (failure) {
      if (open) showError(readable(failure));
    }
  }

  async function takeDrop() {
    if (!open || busy) return;
    try {
      tookPicture(await dropCover(open.token));
    } catch (failure) {
      if (open) showError(readable(failure));
    }
  }

  function uncover() {
    if (!open || busy) return;
    open.choice = afterUncover(open.choice, open.hasCover);
    if (open.choice !== 'picked') open.picked = null;
    paintCover();
  }

  async function save() {
    if (!open || busy) return;
    const asked = open;
    setBusy(true);
    showError('');
    let result;
    try {
      result = await saveDetails(asked.token, detailsOf(nameField.value, rowsNow(), asked.choice), asked.shownIx());
    } catch (failure) {
      setBusy(false);
      showError(readable(failure));
      return;
    }
    setBusy(false);
    open = null;
    scrim.hidden = true;
    try {
      await asked.onSaved(result);
    } finally {
      asked.returnFocus();
    }
  }

  nameField.addEventListener('input', () => {
    const title = element('details-cover').querySelector('.covertitle');
    if (title) title.textContent = nameField.value;
  });
  element('details-add-author').addEventListener('click', () => {
    const row = authorRow('', null);
    authors.append(row);
    paintRows();
    row.querySelector('input').focus();
  });
  pickButton.addEventListener('click', () => void pick());
  uncoverButton.addEventListener('click', uncover);
  saveButton.addEventListener('click', () => void save());
  element('details-cancel').addEventListener('click', cancel);

  return {
    open: start,
    isAsking: () => open !== null,
    cancel,
    takeDrop,
  };
}
