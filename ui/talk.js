// When others hear the mic: always, or only while a key is up or down.

import { $, segments, set, setText } from './dom.js';
import { keyNames } from './known.js';
import { act, heard, invoke, onChange, redraw, screen, view } from './state.js';

const setTalk = (patch) => act(() => ({ type: 'setTalk', talk: { ...view.settings.talk, ...patch } }));

/** Whether the next key is the one to use. */
let waiting = false;
let hint = '';

function wait(on) {
  if (waiting === on) return;
  waiting = on;
  hint = '';
  // Or a shortcut would take the key away.
  invoke('pause_hotkeys', { paused: on });
  redraw();
}

const showWhen = segments($('talk-when'), async (when) => {
  await setTalk({ when });
  if (when === 'always' || view.settings.talk.key) return wait(false);
  wait(true);
  $('pick-key').focus();
});

/** The keys that can work without others. The rest have a job in every app. */
const GOOD = /^(Key[A-Z]|Digit\d|F\d+|Numpad(\d|Multiply|Add|Subtract|Decimal|Divide)|Mouse[345]|(Shift|Control|Alt)(Left|Right)|Tab|Pause|CapsLock|ScrollLock|Space|PageUp|PageDown|End|Home|Insert|Delete|Arrow\w+|Semicolon|Equal|Comma|Minus|Period|Slash|Backquote|BracketLeft|BracketRight|Backslash|Quote|IntlBackslash)$/;
function choose(key) {
  if (!GOOD.test(key)) {
    hint = 'Pick another key, because this one can’t be used alone.';
    return redraw();
  }
  wait(false);
  setTalk({ key });
}

const pick = $('pick-key');
pick.addEventListener('click', () => { if (!waiting) wait(true); });
pick.addEventListener('blur', () => wait(false));
pick.addEventListener('keydown', (event) => {
  if (!waiting) return;
  event.preventDefault();
  if (event.key === 'Escape') wait(false);
  else if (!event.repeat) choose(event.code);
});
// The buttons on the side of a mouse, which would also go back a page.
for (const kind of ['mousedown', 'mouseup', 'auxclick']) {
  document.addEventListener(kind, (event) => {
    if (![1, 3, 4].includes(event.button)) return;
    event.preventDefault();
    if (waiting && kind === 'mousedown') choose(`Mouse${event.button === 1 ? 3 : event.button + 1}`);
  });
}

/** What to do with the key, or nothing if the mic doesn't need one. */
export function howToTalk() {
  const { when, key } = view.settings.talk;
  if (when === 'always' || !key) return '';
  return `Hold ${keyNames(key)} to ${when === 'held' ? 'talk' : 'mute'}`;
}

onChange(() => {
  if (screen !== 'voice') return wait(false);
  const { when, key } = view.settings.talk;
  showWhen([['always', 'Always'], ['held', 'Push to talk'], ['unheld', 'Push to mute']], when);
  $('talk-key').hidden = when === 'always';
  setText(pick, waiting ? 'Press a key' : key ? keyNames(key) : 'Choose a key');
  set(pick, 'aria-label', `Change the key${key ? `, now ${keyNames(key)}` : ''}`);
  pick.classList.toggle('recording', waiting);
  setText($('talk-note'), hint || (when === 'always' ? 'Pick one of the others to open or close your mic with a key, in every app at once.'
    : waiting || !key ? 'Press a key or a button on the side of your mouse. Until then, others always hear you.'
      : `${howToTalk()}, in every app at once. Games still get the key too.`));
  showTalk();
});

/** Says whether the mic is open, all the time. */
export function showTalk() {
  if (screen !== 'voice') return;
  const isOpen = heard?.open !== false;
  $('talk-open').hidden = !howToTalk();
  setText($('talk-open'), isOpen ? 'Your mic is open' : 'Your mic is closed');
  $('talk-open').classList.toggle('on', isOpen);
}
