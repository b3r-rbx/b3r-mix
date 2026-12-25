// The settings that people don't need every day.

import { addCables, adding, allReady, cabled, names, problem as cableProblem, trouble } from './cables.js';
import { useSwitches } from './controls.js';
import { $, CROSS, el, icon, keyed, set, setText } from './dom.js';
import { keyNames } from './known.js';
import { act, channels, invoke, nameOfChannel, onChange, redraw, screen, view } from './state.js';
import { openSetup } from './setup.js';

const showUses = useSwitches($('uses'), false);

// Hotkeys

const idOf = (job) => JSON.stringify([job.does, job.channel ?? job.id ?? null]);

/** What a shortcut does, or nothing if that isn't possible now. */
function labelOf({ does, channel, id }) {
  if (does === 'mic') return view.settings.mics.backup && 'Switch between main and backup mic';
  if (does === 'mute') {
    const known = channels().find((c) => c.id === channel);
    return known && `Mute ${nameOfChannel(known)}`;
  }
  if (does === 'voice') {
    const profile = view.settings.profiles.find((p) => p.id === id);
    return profile && `Use the voice profile ${profile.name || 'No name'}`;
  }
  const preset = view.settings.presets.find((p) => p.id === id);
  return preset && `Switch to ${preset.name || 'No name'}`;
}

/** The one that waits for new keys, and what to say about them. */
let recording = null;
let hint = '';
/** A shortcut that has no keys yet. */
let fresh = null;
let choosing = false;

const isRecording = (job) => !!recording && idOf(recording) === idOf(job);

function record(job) {
  recording = job;
  hint = '';
  invoke('pause_hotkeys', { paused: true });
  redraw();
}

function stopRecording() {
  recording = fresh = null;
  invoke('pause_hotkeys', { paused: false });
  redraw();
}

function press(job, event) {
  if (!isRecording(job) || event.key === 'Tab') return;
  event.preventDefault();
  if (event.repeat || ['Control', 'Alt', 'AltGraph', 'Shift', 'Meta'].includes(event.key)) return;
  const modifiers = [[event.ctrlKey, 'Ctrl'], [event.altKey, 'Alt'], [event.shiftKey, 'Shift'], [event.metaKey, 'Super']]
    .filter(([held]) => held).map(([, name]) => name);
  if (!modifiers.length) {
    if (event.key === 'Escape') return stopRecording();
    if (!/^(F\d+|Numpad\w+|Pause|ScrollLock|Insert)$/.test(event.code)) {
      hint = 'Add Ctrl, Alt or Shift, so it doesn’t get in the way when you type.';
      return redraw();
    }
  }
  setHotkey(job, [...modifiers, event.code].join('+'));
}

function setHotkey(job, keys) {
  recording = fresh = null;
  // This also makes all shortcuts work again.
  return act({ type: 'setHotkey', job, keys });
}

const hotkeys = keyed($('hotkeys'), (hotkey) => {
  const label = el('span', { className: 'strong' }), warning = el('span', { className: 'note warn' });
  const keys = el('button', {
    className: 'keys',
    onclick: () => { if (!isRecording(hotkey)) record(hotkey); },
    onkeydown: (event) => press(hotkey, event),
    onblur: () => { if (isRecording(hotkey)) stopRecording(); },
  });
  const remove = el('button', { className: 'square', title: 'Remove', onclick: () => setHotkey(hotkey, '') }, icon(CROSS, 16, 2.2));
  return {
    node: el('div', { className: 'hotkey' }, el('span', { className: 'names' }, label, warning), keys, remove),
    keys,
    show: (now) => {
      const name = labelOf(now), waits = isRecording(now);
      setText(label, name);
      setText(warning, waits ? hint : problemWith(now));
      setText(keys, waits ? 'Press keys' : keyNames(now.keys));
      keys.classList.toggle('recording', waits);
      set(keys, 'aria-label', `Change shortcut for ${name}${now.keys ? `, now ${keyNames(now.keys)}` : ''}`);
      set(remove, 'aria-label', `Remove the hotkey ${name}`);
      remove.hidden = !now.keys;
    },
  };
}, idOf);

const shown = () => [...view.settings.hotkeys, ...(fresh ? [{ ...fresh, keys: '' }] : [])].filter(labelOf);

function problemWith(hotkey) {
  const twin = shown().find((other) => other.keys === hotkey.keys && idOf(other) !== idOf(hotkey));
  if (twin) return `“${labelOf(twin)}” uses these keys too.`;
  return view.takenHotkeys.some((job) => idOf(job) === idOf(hotkey)) ? 'Another app uses these keys. Pick different ones.' : '';
}

/** Everything that has no shortcut yet. */
const jobs = () => [
  ...channels().map(({ id }) => ({ does: 'mute', channel: id })), { does: 'mic' },
  ...view.settings.presets.map(({ id }) => ({ does: 'preset', id })),
  ...view.settings.profiles.map(({ id }) => ({ does: 'voice', id })),
].filter((job) => labelOf(job) && !view.settings.hotkeys.some((hotkey) => idOf(hotkey) === idOf(job)));

const jobList = keyed($('job-list'), (job) => ({
  node: el('button', { onclick: () => {
    choosing = false;
    fresh = job;
    record(job);
    hotkeys.all().at(-1).keys.focus();
  } }, labelOf(job)),
}), (job) => idOf(job) + labelOf(job));
$('add-hotkey').addEventListener('click', () => { choosing = true; redraw(); });
$('no-hotkey').addEventListener('click', () => { choosing = false; redraw(); });

// The rest

$('fix-cables').addEventListener('click', () => (view.cables.steam ? addCables() : openSetup(2)));
$('run-setup').addEventListener('click', () => openSetup(0));

$('licences').addEventListener('click', () => invoke('show_licences'));
$('ask').addEventListener('click', () => invoke('get_help'));

let report = null;
$('save-report').addEventListener('click', async () => {
  try {
    report = { text: `Saved on your desktop as “${await invoke('save_report')}”.`, tone: 'good' };
  } catch (error) {
    report = { text: String(error), tone: 'warn' };
  }
  redraw();
});

function drawCables() {
  const wrong = trouble();
  setText($('cable-text'), !cabled().length ? 'None, because you turned off all three uses above.'
    : adding ? 'Adding the cables. Windows may ask for your permission.'
      : wrong ? wrong.why : allReady() || !view.cables ? names() : `${names()}. You chose other devices for the ones that are missing.`);
  setText($('cable-problem'), cableProblem);
  $('fix-cables').hidden = !wrong;
  $('fix-cables').disabled = adding;
  setText($('fix-cables'), wrong?.steam === false ? 'Show me how' : wrong?.button ?? '');
}

onChange(() => {
  if (screen !== 'settings') {
    // The next time can be about another problem.
    report = null;
    return;
  }
  showUses();
  hotkeys.show(shown());
  const left = jobs();
  if (choosing) jobList.show(left);
  $('jobs').hidden = !choosing;
  $('add-hotkey').hidden = choosing || !left.length;
  drawCables();
  $('save-report').hidden = report?.tone === 'good';
  setText($('report-text'), report?.text ?? '');
  set($('report-text'), 'data-tone', report?.tone ?? '');
});
