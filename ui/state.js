// What b3r Mix does right now, and how the screens change that.

const { invoke } = window.__TAURI__.core;
export { invoke };

/** Everything b3r Mix told last, apart from the levels. */
export let view;
/** How loud everything is at the moment. */
export let heard;
/** The names of the programs on this PC. */
export let installed = [];
/** The screen that is open: mixer, voice, apps, settings or setup. */
export let screen = 'mixer';

const drawers = [];
/** Calls `draw` after every change. */
export const onChange = (draw) => { drawers.push(draw); };
export const redraw = () => drawers.forEach((draw) => draw());

export function show(next) {
  // Two of them can overtake each other on their way here.
  if (next.number < view?.number) return;
  view = next;
  redraw();
}

export function go(to) {
  screen = to;
  redraw();
}

export const hear = (levels) => { heard = levels; };

export async function findPrograms() {
  installed = await invoke('installed');
  redraw();
}

/** Runs a command that answers with everything that is different then. */
export const run = async (command, args) => show(await invoke(command, args));

let done = Promise.resolve();
/**
 * Changes a setting. Two quick ones wait for each other, so that a function can work out the
 * second from what the first one did.
 */
export function act(action) {
  const change = () => run('act', { action: typeof action === 'function' ? action() : action });
  const next = done.then(change);
  done = next.catch(() => {});
  return next;
}

export const MIC = 0;
export const [YOU, STREAM, FRIENDS, REPLAY] = [0, 1, 2, 3];

/** In the order that b3r Mix counts them. `use` is what turns them on and off. */
export const OUTPUTS = [
  { slot: 'headphones', name: 'You', full: 'your headphones' },
  { slot: 'stream', name: 'Stream', full: 'your stream', use: 'stream', cable: 'b3r Mix Stream', who: 'Stream app' },
  { slot: 'voice', name: 'Friends', full: 'voice chat', use: 'voice', cable: 'b3r Mix Voice', who: 'Voice chat' },
  { slot: 'replay', name: 'Replay mic', full: 'your replays', use: 'replay', cable: 'b3r Mix Replay', who: 'Your voice only' },
];

/** Whether somebody needs this output at all. */
export const isUsed = ({ use }) => !use || view.settings.uses[use];
/** The numbers of the mixes on the screen. The replay mic isn't one of its own. */
export const mixes = () => [YOU, STREAM, FRIENDS].filter((o) => isUsed(OUTPUTS[o]));

export const micInUse = () => view.settings.mics[view.settings.source];
export const effects = () => view.settings.effects[view.settings.source];

/** The mic and all channels, the way the mixer shows them. */
export const channels = () => [{ id: MIC, name: 'Mic', from: micInUse() ? { kind: 'recording', ...micInUse() } : { kind: 'none' } }, ...view.settings.channels];
export const nameOfChannel = ({ name }) => name || 'No name';
export const isMuted = (id) => view.settings.muted.includes(id);
export const cell = (channel, output) => view.settings.live[channel][output];

/** `patch` makes the changes from what is set by then. */
export const setCell = (channel, output, patch) => act(() => {
  const now = cell(channel, output);
  return { type: 'setCell', channel, output, cell: { ...now, ...patch(now) } };
});

/** Changes the effects of the mic in use. */
export const setEffects = (patch) => act(() => ({ type: 'setEffects', mic: view.settings.source, effects: { ...effects(), ...patch(effects()) } }));
export const setEffect = (id, patch) => setEffects((now) => ({ [id]: { ...now[id], ...patch(now[id]) } }));

export const setDuck = (patch) => act(() => ({ type: 'setDuck', duck: { ...view.settings.duck, ...patch(view.settings.duck) } }));

/** The meters go over the loudest 60 dB, which is how loudness is heard. */
export const decibels = (peak) => 20 * Math.log10(Math.max(peak, 1e-6));
export const onMeter = (peak) => Math.min(1, Math.max(0, decibels(peak) / 60 + 1));

const FALL = 0.045;
/** Makes a level fall slowly, so that people can follow it. */
export function falling() {
  let level = 0;
  return (peak) => (level = Math.max(onMeter(peak), level - FALL, 0));
}
