// Parts that every screen is built from.

export const $ = (id) => document.getElementById(id);

/** Makes an element. Text is always set as text, because names come from devices and apps. */
export function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name.startsWith('on')) node.addEventListener(name.slice(2), value);
    else if (name in node) node[name] = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}

/** Changes an attribute, but only if it is different. */
export function set(node, name, value) {
  if (node.getAttribute(name) !== String(value)) node.setAttribute(name, value);
}
export const setText = (node, text) => { if (node.textContent !== text) node.textContent = text; };
export const press = (button, on) => set(button, 'aria-pressed', !!on);

export function icon(shape, size = 22, width = 1.7) {
  const make = (tag, attributes) => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    Object.entries(attributes).forEach(([name, value]) => node.setAttribute(name, value));
    return node;
  };
  const svg = make('svg', { width: size, height: size, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': width, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true' });
  svg.append(make('path', { d: shape }));
  return svg;
}
export const redrawIcon = (svg, shape) => set(svg.firstChild, 'd', shape);

const CHEVRON = 'M6 9.5l6 6 6-6';
const CHECK = 'M5 12.5l4.5 4.5L19 7.5';
export const CROSS = 'M5 5l14 14M19 5L5 19';
export const PLUS = 'M12 5v14M5 12h14';
export const WARNING = 'M12 4 2.8 20h18.4zM12 10v4.5M12 17.3h.01';
export const chevron = (size) => icon(CHEVRON, size, 2.4);
export const check = () => icon(CHECK, 16, 2.6);

/**
 * Fills a box with a part for each item, and keeps the parts of items that stay.
 * `make` gets the item and returns `{ node, show }`, and `show` gets the item each time.
 */
export function keyed(box, make, keyOf = (item) => item.key) {
  let parts = new Map();
  const show = (items) => {
    const next = new Map(items.map((item) => [keyOf(item), parts.get(keyOf(item)) ?? make(item)]));
    for (const [key, { node }] of parts) if (!next.has(key)) node.remove();
    let after = null;
    for (const { node } of [...next.values()].reverse()) {
      if (node.parentNode !== box || node.nextSibling !== after) box.insertBefore(node, after);
      after = node;
    }
    parts = next;
    items.forEach((item) => next.get(keyOf(item)).show?.(item));
  };
  return { box, show, all: () => [...parts.values()] };
}

/** Buttons next to each other, one of which is on. */
export function segments(box, pick) {
  const buttons = keyed(box, ({ key }) => {
    const node = el('button', { onclick: () => pick(key) });
    return { node, show: ({ name, on }) => { setText(node, name); press(node, on); } };
  });
  return (options, chosen) => buttons.show(options.map(([key, name]) => ({ key, name, on: key === chosen })));
}

/** A line with a switch at its end. */
export function toggle(words, onclick, props = {}) {
  const node = el('button', { className: 'toggle', onclick, ...props }, words, el('span', { className: 'switch' }));
  return { node, show: (on) => press(node, on) };
}

/** Shows a level from 0 to 1, from the bottom up or from left to right. */
export function meter(upright = false, className = '') {
  const bar = el('i');
  const node = el('div', { className: `meter ${upright ? 'upright' : ''} ${className}` }, bar);
  let last;
  return {
    node,
    show: (level) => {
      const hidden = `${(100 - 100 * Math.min(1, Math.max(0, level))).toFixed(1)}%`;
      if (hidden === last) return;
      last = hidden;
      bar.style.clipPath = upright ? `inset(${hidden} 0 0 0)` : `inset(0 ${hidden} 0 0)`;
    },
  };
}

/** `onmove` gets every new value, and returns something to wait for. */
export function slider({ min = 0, max = 100, step = 1, label = '', className = 'slider', onmove }) {
  const input = el('input', { type: 'range', min, max, step, 'aria-label': label });
  const node = el('div', { className }, input);
  const draw = () => node.style.setProperty('--at', (input.value - min) / (max - min));
  let moves = 0;
  input.addEventListener('input', async () => {
    draw();
    moves += 1;
    try {
      await onmove(Number(input.value));
    } finally {
      moves -= 1;
    }
  });
  return {
    node,
    input,
    // The answer to an earlier move must not pull the handle back.
    set: (value) => {
      if (moves || input.matches(':active')) return;
      input.value = value;
      draw();
    },
  };
}
