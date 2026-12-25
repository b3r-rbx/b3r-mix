// Controls that are on more than one screen.

import { el, icon, segments, setText, toggle } from './dom.js';
import { ICONS } from './known.js';
import { MIC, YOU, act, cell, channels, nameOfChannel, onChange, setCell, setDuck, view } from './state.js';

for (const box of document.querySelectorAll('[data-mics]')) {
  const show = segments(box.querySelector('.segments'), (mic) => act({ type: 'useMic', mic }));
  onChange(() => {
    box.hidden = !view.settings.mics.backup;
    show([['main', 'Main mic'], ['backup', 'Backup mic']], view.settings.source);
  });
}

/** A switch to hear your own voice. */
export function hearMyself(words) {
  const { node, show } = toggle(words, () => setCell(MIC, YOU, ({ on }) => ({ on: !on })), { ariaLabel: 'Hear myself' });
  onChange(() => show(cell(MIC, YOU).on));
  return node;
}

/** A switch that lowers other sounds while you talk, named after what it lowers. */
export function lowerSound(words) {
  const { node, show } = toggle(words, () => setDuck(({ on }) => ({ on: !on })));
  onChange(() => {
    const lowered = channels().filter(({ id }) => view.settings.duck.channels.includes(id)).map(nameOfChannel);
    const what = lowered.length !== 1 ? 'other sound' : lowered[0] === 'Music' ? 'music' : lowered[0];
    setText(words, `Lower ${what} when I talk`);
    show(view.settings.duck.on);
  });
  return node;
}

/** What people use b3r Mix for, by the output that it takes. */
export const USES = [
  { slot: 'voice', icon: ICONS.chat, name: 'Talking with friends', note: 'Discord, Roblox and other voice chats get your voice, plus any sound you want to share.', who: 'Voice chats and games' },
  { slot: 'stream', icon: ICONS.video, name: 'Streaming', note: 'OBS and other streaming apps get a mix of their own, so viewers hear only what you choose.', who: 'Streaming apps' },
  { slot: 'replay', icon: ICONS.replay, name: 'Saving clips and replays', note: 'NVIDIA and other clip recorders get your voice on its own, so no sound is recorded twice.', who: 'Clip recorders' },
];

/** The switches for them, with or without a picture. */
export function useSwitches(box, picture) {
  const switches = USES.map(({ slot, icon: shape, name, note }) => {
    const words = el('span', { className: 'use' }, ...(picture ? [icon(shape, 28, 1.6)] : []), el('span', {}, el('span', { className: 'strong' }, name), el('span', { className: 'note' }, note)));
    const { node, show } = toggle(words, () => act(() => ({ type: 'setUse', slot, on: !view.settings.uses[slot] })), { ariaLabel: name });
    box.append(node);
    return () => show(view.settings.uses[slot]);
  });
  return () => switches.forEach((show) => show());
}
