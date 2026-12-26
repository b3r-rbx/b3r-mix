// What b3r Mix does while its window is closed, and how you know then if others hear you.

import { $, el, segments, setText, toggle } from './dom.js';
import { act, invoke, onChange, screen, view } from './state.js';

const setBackground = (patch) => act(() => ({ type: 'setBackground', background: { ...view.settings.background, ...patch(view.settings.background) } }));
const setSign = (patch) => act(() => ({ type: 'setSign', sign: { ...view.settings.sign, ...patch(view.settings.sign) } }));

/** A line with a name, a note below it and a switch. */
function choice(name, note, onclick) {
  const words = el('span', {}, el('span', { className: 'strong' }, name), note);
  return toggle(words, onclick, { ariaLabel: name });
}
const note = (text = '') => el('span', { className: 'note' }, text);

const startNote = note();
const stay = choice('Keep running when I close the window', note('Others keep hearing you. You find b3r Mix next to the clock, and quit it there.'),
  () => setBackground((now) => ({ stay: !now.stay })));
const start = choice('Start with Windows', startNote, () => setBackground((now) => ({ start: !now.start })));
$('background').append(stay.node, start.node);

const sign = choice('Show when I’m muted', note('A small sign on top of your game. Some games in full screen hide it.'), () => setSign((now) => ({ on: !now.on })));
const sound = choice('Play a sound for the hotkey', note('Only you hear it, when you mute your mic and when you open it again.'), () => setSign((now) => ({ sound: !now.sound })));
$('sign').prepend(sign.node);
$('sign').append(sound.node);
const showCorners = segments($('corners'), (corner) => setSign(() => ({ corner })));
const CORNERS = [['topLeft', 'Top left'], ['topRight', 'Top right'], ['bottomLeft', 'Bottom left'], ['bottomRight', 'Bottom right']];

onChange(() => {
  if (screen !== 'settings') return;
  const { background, sign: now } = view.settings;
  stay.show(background.stay);
  start.show(background.start);
  setText(startNote, background.start && view.startBlocked
    ? 'You turned this off in Windows. Turn b3r Mix on there, under Settings > Apps > Startup.'
    : 'It opens next to the clock, without the window.');
  startNote.classList.toggle('warn', background.start && view.startBlocked);
  sign.show(now.on);
  sound.show(now.sound);
  $('corner').hidden = !now.on;
  showCorners(CORNERS, now.corner);
});

// The question for the first time that somebody closes the window

const closing = $('closing');
let withWindows = true;
const also = toggle(el('span', {}, 'Also start it with Windows'), () => {
  withWindows = !withWindows;
  also.show(withWindows);
});
$('closing-start').append(also.node);

window.__TAURI__.event.listen('closing', () => {
  also.show(withWindows);
  if (!closing.open) closing.showModal();
});

/** Remembers the answer, which can be changed in the settings. */
async function answer(stays) {
  await act({ type: 'setBackground', background: { stay: stays, start: stays && withWindows } });
  closing.close();
  await invoke('answer_closing', { answer: stays ? 'stay' : 'quit' });
}
$('keep-running').addEventListener('click', () => answer(true));
$('quit').addEventListener('click', () => answer(false));
// The Escape key.
closing.addEventListener('cancel', () => invoke('answer_closing', { answer: 'cancel' }));
