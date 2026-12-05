const BLOCKS = new Set([
  'address', 'article', 'aside', 'blockquote', 'dd', 'div', 'dl', 'dt', 'figcaption', 'figure', 'footer', 'h1', 'h2', 'h3',
  'h4', 'h5', 'h6', 'header', 'hr', 'li', 'main', 'nav', 'ol', 'p', 'pre', 'section', 'table', 'ul',
]);
const MEDIA = 'img, image, svg, video, audio, hr';
const shapes = new WeakMap();
const blank = (node) => node.nodeType === Node.TEXT_NODE && !/\S/.test(node.data);
const isBreak = (node) => node.localName === 'br';
const holdsBlock = (node) => BLOCKS.has(node.localName) || [...(node.children ?? [])].some(holdsBlock);

function wrap(className, nodes, wrappers) {
  const span = document.createElement('span');
  span.className = className;
  span.append(...nodes);
  wrappers.push(span);
  return span;
}

function splitBreaks(parent, wrappers) {
  const nodes = [...parent.childNodes];
  const parts = [];
  let piece = [];
  for (let at = 0; at < nodes.length;) {
    let end = at;
    let breaks = 0;
    for (let probe = at; probe < nodes.length && (isBreak(nodes[probe]) || blank(nodes[probe])); probe += 1) {
      if (isBreak(nodes[probe])) {
        breaks += 1;
        end = probe + 1;
      }
    }
    if (breaks >= 2) {
      parts.push(piece, nodes.slice(at, end));
      piece = [];
      at = end;
    } else {
      piece.push(nodes[at]);
      at += 1;
    }
  }
  if (parts.length === 0) return;
  parts.push(piece);
  parent.replaceChildren(...parts.flatMap((part, index) => {
    if (index % 2 === 1) return [wrap('ss-gap', part, wrappers)];
    if (part.every(blank) || part.some(holdsBlock)) return part;
    return [wrap('ss-para', part, wrappers)];
  }));
}

function keepingSelection(root, move) {
  const selection = document.getSelection();
  const [range] = selection.rangeCount > 0 ? selection.getComposedRanges({ shadowRoots: [root.getRootNode()] }) : [];
  move();
  if (range && root.contains(range.startContainer) && root.contains(range.endContainer)) {
    selection.setBaseAndExtent(range.startContainer, range.startOffset, range.endContainer, range.endOffset);
  }
}

export function shapeParagraphs(root) {
  if (shapes.has(root)) return;
  const wrappers = [];
  const parents = new Set([...root.querySelectorAll('br')].map((node) => node.parentElement));
  keepingSelection(root, () => { for (const parent of parents) splitBreaks(parent, wrappers); });
  const paragraphs = [...root.querySelectorAll('p')];
  const empty = paragraphs.filter((node) => !/\S/.test(node.textContent) && !node.querySelector(MEDIA));
  const spacers = empty.length * 5 > paragraphs.length ? empty.map((node) => [node, node.getAttribute('class')]) : [];
  for (const [node] of spacers) node.classList.add('ss-spacer');
  shapes.set(root, { wrappers, spacers });
}

export function unshapeParagraphs(root) {
  const shape = shapes.get(root);
  if (!shape) return;
  shapes.delete(root);
  keepingSelection(root, () => { for (const wrapper of shape.wrappers) wrapper.replaceWith(...wrapper.childNodes); });
  for (const [node, before] of shape.spacers) {
    if (before === null) node.removeAttribute('class');
    else node.setAttribute('class', before);
  }
}
