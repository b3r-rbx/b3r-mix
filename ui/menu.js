// The lists that open next to a button. Only one is open at a time.

import { check, el, press, set, setText } from './dom.js';

let open = null;

/**
 * Makes `button` open a list. `build` gives its `title`, things that stay on top of it
 * (`head`), and `list`, a function for the rest: a `hint` and `groups` of `items`, each with
 * a `name`, whether it is `on` if it's a choice, and what happens to `pick` it. `side` is
 * where it opens.
 * Returns a function that opens it, too, with the name ready to be changed.
 */
export function opens(button, side, build) {
  set(button, 'aria-expanded', false);
  button.addEventListener('click', () => (open?.button === button ? closeMenu(true) : openMenu(button, side, build)));
  return () => {
    openMenu(button, side, build);
    open.node.querySelector('input')?.focus();
    open.node.querySelector('input')?.select();
  };
}

export function closeMenu(back = false) {
  if (!open) return;
  const { button, node } = open;
  open = null;
  node.remove();
  set(button, 'aria-expanded', false);
  if (back) button.focus();
}

function openMenu(button, side, build) {
  closeMenu();
  const { title, head = [], list } = build();
  const rest = el('div', { className: 'menu-list' });
  const node = el('div', { className: 'menu', popover: 'manual', role: 'group', 'aria-label': title }, ...head, rest);
  open = { button, side, node, rest, list };
  set(button, 'aria-expanded', true);
  // Next in line for the keyboard, although it's drawn above everything.
  button.after(node);
  node.showPopover();
  refreshMenu();
}

/** Shows what can be chosen now. The buttons have to be up to date by then. */
export function refreshMenu() {
  if (!open) return;
  const { button, node, rest, list } = open;
  if (!button.isConnected) return closeMenu();
  const { hint, problem = false, groups } = list();
  const shape = JSON.stringify([hint, groups.map(({ title, items }) => [title, items.map(({ name }) => name)])]);
  if (rest.dataset.shape !== shape) {
    const focused = rest.contains(document.activeElement) && document.activeElement.textContent;
    rest.dataset.shape = shape;
    rest.replaceChildren(
      ...(hint ? [el('p', { className: `hint ${problem ? 'problem' : ''}` }, hint)] : []),
      ...groups.filter(({ items }) => items.length).map(({ title, items }) => el('div', { className: 'menu-group' },
        ...(title ? [el('h3', {}, title)] : []),
        ...items.map(({ name, tone = '' }, n) => el('button', { className: tone, onclick: () => pick(title, n) }, el('span', {}, name), check())))),
    );
    if (focused) [...rest.querySelectorAll('button')].find((item) => item.textContent === focused)?.focus();
  }
  const items = groups.flatMap((group) => group.items);
  rest.querySelectorAll('button').forEach((item, n) => { if ('on' in items[n]) press(item, items[n].on); });
  place(button, node);
}

function pick(group, n) {
  const { items } = open.list().groups.find(({ title }) => title === group);
  closeMenu(true);
  items[n].pick();
}

const EDGE = 8;
function place(button, node) {
  const at = open.at = button.getBoundingClientRect();
  const { style } = node;
  const width = node.offsetWidth;
  let left = at.left, top = at.bottom + 6, room = innerHeight - top - EDGE;
  if (open.side === 'above') {
    // Lined up with the panel that the button is in.
    const panel = button.closest('.outs').getBoundingClientRect();
    left = panel.left + EDGE;
    room = Math.min(380, at.top - 2 * EDGE);
    style.width = `${panel.width - 2 * EDGE}px`;
  } else if (open.side === 'beside') {
    [left, top, room] = [at.right + EDGE, at.top + EDGE, Math.min(at.height, innerHeight - at.top) - 2 * EDGE];
  }
  style.maxHeight = `${Math.max(160, room)}px`;
  if (open.side === 'above') top = at.top - EDGE - node.offsetHeight;
  style.left = `${Math.max(EDGE, Math.min(left, innerWidth - width - EDGE))}px`;
  style.top = `${Math.max(EDGE, Math.min(top, innerHeight - EDGE - node.offsetHeight))}px`;
}

/** The field on top of a list that changes a name. */
export function nameField(value, longest, rename) {
  return el('input', {
    type: 'text', value, maxLength: longest, spellcheck: false, 'aria-label': 'Name',
    oninput: (event) => rename(event.target.value),
    onkeydown: (event) => {
      if (event.key !== 'Enter') return;
      // Or it would also press the button, which has the focus then.
      event.preventDefault();
      closeMenu(true);
    },
  });
}

addEventListener('resize', () => closeMenu());
// The button can scroll away from its list. This also hears, a bit late, of scrolling that
// brought the button here.
document.addEventListener('scroll', () => {
  if (!open) return;
  const { left, top } = open.button.getBoundingClientRect();
  if (left !== open.at.left || top !== open.at.top) closeMenu();
}, true);
document.addEventListener('pointerdown', ({ target }) => { if (open && !open.node.contains(target) && !open.button.contains(target)) closeMenu(); });
document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape' || !open) return;
  event.preventDefault();
  closeMenu(true);
});
