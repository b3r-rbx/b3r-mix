const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const CHANNELS = [
  { name: 'Mic', color: '#ff9a5c', icon: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3' },
  { name: 'Game', color: '#5fd6d0', source: 'Your game', icon: 'M7 7h10a4 4 0 0 1 4 4.5l-.6 4a2.4 2.4 0 0 1-4.4 1L14.5 14h-5L8 16.5a2.4 2.4 0 0 1-4.4-1l-.6-4A4 4 0 0 1 7 7zM8.5 9.3v2.8M7.1 10.7h2.8M15.5 10h.01M17 11.5h.01' },
  { name: 'Discord', color: '#aab6ff', source: 'Your friends', icon: 'M4 5h16v11h-9l-5 4v-4H4zM8.5 10.5h.01M12 10.5h.01M15.5 10.5h.01' },
  { name: 'Music', color: '#ffd166', source: 'Music player', icon: 'M9 17.5V6l10-2v11.5M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM19 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z' },
  { name: 'Browser', color: '#f3a6da', source: 'Your browser', icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3.5 12h17M12 3c2.4 2.5 3.6 5.5 3.6 9s-1.2 6.5-3.6 9c-2.4-2.5-3.6-5.5-3.6-9s1.2-6.5 3.6-9z' },
];
const [MIC, , DISCORD, MUSIC] = CHANNELS.keys();

const MIXES = [
  { slot: 'headphones', name: 'Your headphones', short: 'Headphones', who: 'what you hear' },
  { slot: 'stream', name: 'Stream', short: 'Stream', who: 'what viewers hear' },
  { slot: 'voice', name: 'Voice chat', short: 'Voice chat', who: 'what friends hear' },
];

// Both in the order the engine reports them. The last output has no column, because it's
// always your voice as friends hear it, and nothing else.
const OUTPUTS = [
  { slot: 'headphones', name: 'Your headphones', hint: 'Where you listen' },
  { slot: 'stream', name: 'Stream mix', hint: 'Goes to OBS' },
  { slot: 'voice', name: 'Voice chat mix', hint: 'Goes to Discord and Roblox as your mic' },
  { slot: 'replay', name: 'Voice for replays', hint: 'Goes to NVIDIA as your mic' },
];
const [HEADPHONES, STREAM, VOICE, REPLAY] = OUTPUTS.keys();
const INPUTS = [
  { slot: 'voicemod', name: 'Voicemod', hint: "Voicemod's virtual microphone", mic: true },
  { slot: 'backup', name: 'Backup mic', hint: 'Your real microphone', mic: true },
  { slot: 'game', name: 'Game', hint: 'One game, or everything else that plays' },
  { slot: 'discord', name: 'Discord', hint: 'The Discord app' },
  { slot: 'music', name: 'Music', hint: 'Your music app' },
  { slot: 'browser', name: 'Browser', hint: 'Chrome, Edge, Firefox and others' },
];
/** The input that feeds each channel. The mic has two. */
const inputOf = (channel, view) => (channel === MIC ? (view.settings.source === 'backup' ? 1 : 0) : channel + 1);

const PRESETS = [['gaming', 'Gaming'], ['streaming', 'Streaming'], ['brb', 'Be Right Back']];
const SOURCES = [['voicemod', 'Voicemod'], ['backup', 'Backup mic']];
const HOTKEYS = [['mic', 'Mute mic'], ['discord', 'Mute Discord'], ['backup', 'Switch to backup mic']];

const CLEANERS = [
  { id: 'noise', name: 'Noise removal', note: 'Takes out steady sounds such as fans and keyboards.', sliders: [
    { key: 'strength', label: 'Strength', min: 0, max: 100, unit: '%' },
  ] },
  { id: 'gate', name: 'Gate', note: 'Keeps your mic silent until you are loud enough.', sliders: [
    { key: 'thresholdDb', label: 'Opens at', min: -70, max: -10, unit: ' dB' },
    { key: 'releaseMs', label: 'Closes over', min: 50, max: 1000, step: 50, unit: ' ms' },
  ] },
  { id: 'eq', name: 'EQ', note: 'Changes how deep and how bright you sound.', sliders: [
    { key: 'lowCutHz', label: 'Remove rumble below', min: 0, max: 200, step: 10, unit: ' Hz', off: 'Off' },
    { key: 'bassDb', label: 'Bass', min: -12, max: 12, unit: ' dB', signed: true },
    { key: 'middleDb', label: 'Middle', min: -12, max: 12, unit: ' dB', signed: true },
    { key: 'trebleDb', label: 'Treble', min: -12, max: 12, unit: ' dB', signed: true },
  ] },
  { id: 'comp', name: 'Compressor', note: 'Evens out loud and quiet speech.', sliders: [
    { key: 'amount', label: 'Evenness', min: 0, max: 100, unit: '%' },
    { key: 'boostDb', label: 'Volume boost', min: 0, max: 18, unit: ' dB' },
  ] },
];

const $ = (id) => document.getElementById(id);

/** Makes an element. Text is always set as text, because names come from devices and apps. */
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name.startsWith('on')) node.addEventListener(name.slice(2), value);
    else if (name in node) node[name] = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}

function icon(path, size, width) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const attributes = { width: size, height: size, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': width, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true' };
  for (const [name, value] of Object.entries(attributes)) svg.setAttribute(name, value);
  const shape = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  shape.setAttribute('d', path);
  svg.append(shape);
  return svg;
}

const press = (button, on) => button.setAttribute('aria-pressed', on);
const setText = (node, text) => { if (node.textContent !== text) node.textContent = text; };

function meter() {
  const bar = el('i');
  return { node: el('div', { className: 'meter' }, bar), show: (value) => { bar.style.transform = `scaleX(${value.toFixed(3)})`; } };
}

function slider({ min = 0, max = 100, step = 1, label, oninput }) {
  const input = el('input', { type: 'range', min, max, step });
  const node = el('div', { className: 'slider' }, input);
  const draw = () => node.style.setProperty('--at', (input.value - min) / (max - min));
  input.setAttribute('aria-label', label);
  input.addEventListener('input', () => { draw(); oninput(Number(input.value)); });
  return {
    node,
    // The answer to an earlier move must not pull the handle back mid-drag.
    set: (value) => { if (!input.matches(':active')) { input.value = value; draw(); } },
  };
}

let view;
const silence = () => ({ inputs: INPUTS.map(() => 0), channels: CHANNELS.map(() => 0), outputs: OUTPUTS.map(() => 0) });
let heard = silence();
const clippedUntil = OUTPUTS.map(() => 0);

let done = Promise.resolve();
/** Changes something. Only one at a time, so that a function finds what the last one did. */
function act(action) {
  const change = async () => render(await invoke('act', { action: typeof action === 'function' ? action() : action }));
  const next = done.then(change);
  done = next.catch(() => {});
  return next;
}

// The mixer

function setCell(channel, output, patch) {
  const cell = view.settings.live.mix[channel][output];
  return { type: 'setCell', channel, output, cell: { ...cell, ...patch(cell) } };
}

const heads = MIXES.map((mix, o) => {
  const who = el('span', { className: 'who' });
  const level = meter();
  level.node.setAttribute('role', 'img');
  const title = el('div', {}, el('h2', {}, mix.name), who);
  if (o !== HEADPHONES) {
    const test = el('button', { title: 'Record a few seconds and hear them', onclick: () => startTrial(o, test) }, 'Test');
    test.setAttribute('aria-label', `Test ${mix.name}`);
    title.append(test);
  }
  const node = el('div', { className: 'head' }, title, level.node);
  $('heads').append(node);
  return { node, who, level };
});

const rows = CHANNELS.map((channel, c) => {
  const source = el('span', { className: 'source' });
  const level = meter();
  const mute = el('button', { className: 'mute', onclick: () => act({ type: 'toggleMute', channel: c }) });
  const lead = el('div', { className: 'lead' }, icon(channel.icon, 34, 1.9), el('div', {}, el('h3', {}, channel.name), source, level.node), mute);
  const cells = MIXES.map((mix, o) => {
    const change = (patch) => act(() => setCell(c, o, patch));
    const word = el('span');
    const number = el('span', { className: 'number' });
    const cellLevel = meter();
    const toggle = el('button', { onclick: () => change(({ on }) => ({ on: !on })) },
      icon('M12 3v9M6.5 6.8a8 8 0 1 0 11 0', 22, 2.4), el('span', { className: 'mixname' }, mix.short), word);
    toggle.setAttribute('aria-label', `${channel.name} to ${mix.name}`);
    const volume = slider({
      label: `${channel.name} volume in ${mix.name}`,
      oninput: (vol) => { number.textContent = vol; change(() => ({ vol })); },
    });
    const node = el('div', { className: 'cell' }, el('div', { className: 'cell-top' }, toggle, number), volume.node, cellLevel.node);
    return { node, word, number, toggle, volume, level: cellLevel };
  });
  const node = el('div', { className: 'row' }, lead, ...cells.map((cell) => cell.node));
  node.style.setProperty('--color', channel.color);
  $('mixer').append(node);
  return { source, level, mute, cells };
});

function renderMixer() {
  const { live, muted } = view.settings;
  rows.forEach((row, c) => {
    setText(row.source, sourceText(c));
    setText(row.mute, muted[c] ? 'Muted' : 'Mute');
    row.mute.setAttribute('aria-label', `${muted[c] ? 'Unmute' : 'Mute'} ${CHANNELS[c].name} everywhere`);
    press(row.mute, muted[c]);
    row.cells.forEach((cell, o) => {
      const { on, vol } = live.mix[c][o];
      const lit = on && !muted[c];
      cell.node.classList.toggle('on', on);
      cell.node.classList.toggle('lit', lit);
      press(cell.toggle, on);
      setText(cell.word, cellWord(c, o, on, lit));
      setText(cell.number, String(vol));
      cell.volume.set(vol);
    });
  });
}

function cellWord(c, o, on, lit) {
  if (!on) return 'Off';
  if (!lit) return 'Muted';
  if (c === MIC && o === HEADPHONES) return 'On, you hear yourself';
  if (c === DISCORD && o === VOICE) return 'On, friends hear an echo';
  return 'On';
}

/** Says which app isn't open, if the input is one. */
const whatIsClosed = ({ kind, exe }) => (kind === 'app' ? `${appName(exe)} isn't open` : kind === 'browsers' ? 'No browser is open' : undefined);

function sourceText(c) {
  const i = inputOf(c, view);
  const input = view.settings.devices.inputs[i];
  const { state } = view.status.inputs[i];
  if (c === MIC && view.voicemodLost) return 'Not running';
  if (state === 'off') return 'Not set up yet';
  if (state === 'missing') return whatIsClosed(input) ?? 'Not connected';
  if (state === 'failed') return 'Not working';
  if (c === MUSIC && heard.ducked) return 'Lowered now';
  if (c === MIC) return i === 1 ? 'Your real mic' : 'From Voicemod';
  return CHANNELS[c].source;
}

function renderHeads() {
  const now = performance.now();
  heads.forEach((head, o) => {
    const { state } = view.status.outputs[o];
    const clip = clippedUntil[o] > now;
    const unheard = { off: 'Not set up yet', missing: 'Not connected', failed: 'Not working' }[state];
    head.node.classList.toggle('clip', clip);
    head.node.classList.toggle('unheard', !clip && !!unheard);
    setText(head.who, clip ? 'Too loud' : unheard ?? MIXES[o].who);
    head.level.node.setAttribute('aria-label', `${MIXES[o].name} level${clip ? ', too loud' : ''}`);
  });
}

// Presets and the mic

function segments(box, options, pick) {
  const buttons = options.map(([id, label]) => [id, el('button', { onclick: () => pick(id) }, label)]);
  box.append(...buttons.map(([, button]) => button));
  return (current) => buttons.forEach(([id, button]) => press(button, id === current));
}

const showPreset = segments($('presets'), PRESETS, (id) => act({ type: 'pickPreset', id }));
const showSource = segments($('sources'), SOURCES, (source) => act({ type: 'setSource', source }));
$('undo').addEventListener('click', () => act({ type: 'undoChanges' }));
$('save').addEventListener('click', () => act({ type: 'savePreset' }));
$('use-backup').addEventListener('click', () => act({ type: 'setSource', source: 'backup' }));
$('hear').addEventListener('click', () => act(() => setCell(MIC, HEADPHONES, ({ on }) => ({ on: !on }))));

const cleanup = () => view.settings.live.clean[view.settings.source];
const setCleaner = (id, patch) => act(() => {
  const current = cleanup();
  return { type: 'setCleanup', source: view.settings.source, cleanup: { ...current, [id]: { ...current[id], ...patch(current[id]) } } };
});

const cleaners = CLEANERS.map((cleaner) => {
  const button = el('button', {
    title: 'Right-click to adjust',
    onclick: () => setCleaner(cleaner.id, ({ on }) => ({ on: !on })),
    oncontextmenu: () => openTuner(cleaner, button),
  }, cleaner.name);
  $('cleaners').append(button);
  return button;
});

function renderMic() {
  const { source, live } = view.settings;
  const backup = source === 'backup';
  showSource(source);
  $('mic-lost').hidden = !view.voicemodLost;
  // Set only when needed, because screen readers announce every change.
  if (view.voicemodLost) setText($('mic-lost-text'), 'Voicemod stopped, so nobody can hear you.');
  press($('hear'), live.mix[MIC][HEADPHONES].on);
  setText($('clean-note'), `${backup ? 'Helps your real mic sound clearer' : 'Best left off, it can cut into Voicemod effects'}. Right-click one to adjust it.`);
  CLEANERS.forEach(({ id }, n) => press(cleaners[n], cleanup()[id].on));
}

// The small window with a cleaner's settings

let tuning;
function openTuner(cleaner, button) {
  setText($('tuner-title'), cleaner.name);
  const sliders = cleaner.sliders.map(({ key, label, unit, signed, off, ...range }) => {
    const number = el('span', { className: 'number' });
    const show = (value) => setText(number, !value && off ? off : `${signed && value > 0 ? '+' : ''}${value}${unit}`.replace('-', '−'));
    const control = slider({ ...range, label, oninput: (value) => { show(value); setCleaner(cleaner.id, () => ({ [key]: value })); } });
    const node = el('div', {}, el('div', { className: 'line baseline' }, el('span', { className: 'strong' }, label), number), control.node);
    return { node, set: (settings) => { control.set(settings[key]); show(settings[key]); } };
  });
  $('tuner-sliders').replaceChildren(...sliders.map((s) => s.node));
  tuning = { cleaner, sliders };
  renderTuner();

  const tuner = $('tuner');
  tuner.showPopover();
  const at = button.getBoundingClientRect();
  const size = tuner.getBoundingClientRect();
  const above = at.top - size.height - 10;
  tuner.style.left = `${Math.max(12, Math.min(at.left, innerWidth - size.width - 12))}px`;
  tuner.style.top = `${above > 12 ? above : Math.min(at.bottom + 10, innerHeight - size.height - 12)}px`;
  tuner.querySelector('input').focus({ focusVisible: false });
}
$('tuner').addEventListener('toggle', (event) => { if (event.newState === 'closed') tuning = null; });

function renderTuner() {
  if (!tuning) return;
  const { cleaner, sliders } = tuning;
  sliders.forEach((s) => s.set(cleanup()[cleaner.id]));
  const whose = view.settings.source === 'backup' ? 'your backup mic' : 'Voicemod';
  let note = `${cleaner.note} These settings are for ${whose}.`;
  if (cleaner.id === 'gate') {
    const db = Math.round(decibels(heard.inputs[inputOf(MIC, view)]));
    note += db > -70 ? ` Your mic is at −${Math.abs(Math.min(db, 0))} dB now.` : ' Your mic is silent now.';
  }
  setText($('tuner-note'), note);
}

// Testing a mix

const TRIALS = {
  stream: {
    title: 'Test your stream',
    recording: 'Talk now, with a game or music on. This records 5 seconds of what viewers get.',
    playing: 'This is what viewers hear.',
    good: 'That worked, and the volume is good.',
    quiet: 'It works, but it’s very quiet. Turn up the blocks under Stream.',
    silent: 'Nothing came through. Turn on a block under Stream and make some sound.',
    loud: 'It works, but some parts are too loud. Turn down the loudest blocks under Stream.',
  },
  voice: {
    title: 'Test your voice chat',
    recording: 'Talk now. This records 5 seconds of what your friends get.',
    playing: 'This is what your friends hear.',
    good: 'That worked, and the volume is good.',
    quiet: 'It works, but you’re very quiet. Turn up Mic under Voice chat.',
    silent: 'Nothing came through. Check that Mic is on under Voice chat, and that your mic isn’t muted.',
    loud: 'It works, but you’re too loud at times. Turn down Mic under Voice chat.',
  },
};
const trialLevel = meter();
trialLevel.node.id = 'trial-progress';
$('trial-progress').replaceWith(trialLevel.node);
let testing = null;

async function startTrial(o, button) {
  testing = { slot: MIXES[o].slot };
  setText($('trial-title'), TRIALS[testing.slot].title);
  heard.trial = null;
  renderTrial();
  $('trial').showPopover();
  const at = button.getBoundingClientRect();
  const size = $('trial').getBoundingClientRect();
  $('trial').style.left = `${Math.max(12, Math.min(at.left, innerWidth - size.width - 12))}px`;
  $('trial').style.top = `${at.bottom + 10}px`;
  await recordTrial();
}

async function recordTrial() {
  try {
    await invoke('try_out', { mix: testing.slot });
  } catch (error) {
    testing.failed = String(error);
    renderTrial();
  }
}

$('trial-button').addEventListener('click', () => {
  if (!trialEnded()) return $('trial').hidePopover();
  delete testing.failed;
  heard.trial = null;
  renderTrial();
  recordTrial();
});
$('trial').addEventListener('toggle', (event) => {
  if (event.newState !== 'closed') return;
  testing = null;
  invoke('stop_trial');
});

const trialEnded = () => !!testing.failed || ['finished', 'failed'].includes(heard.trial?.state);

function renderTrial() {
  if (!testing) return;
  const texts = TRIALS[testing.slot];
  const { state = 'recording', done = 0, verdict, reason } = heard.trial?.mix === testing.slot ? heard.trial : {};
  const ended = trialEnded();
  const unheard = state === 'playing' && view.status.outputs[HEADPHONES].state !== 'running';
  setText($('trial-text'), testing.failed ?? (state === 'finished' ? texts[verdict]
    : state === 'failed' ? reason
      : unheard ? 'To hear it, choose your headphones in Sound setup.' : texts[state]));
  $('trial').classList.toggle('playing', state === 'playing');
  trialLevel.node.hidden = ended;
  trialLevel.show(done);
  setText($('trial-button'), ended ? 'Test again' : 'Stop');
}

// Lowering the music

const setDuck = (patch) => act(() => ({ type: 'setDuck', duck: { ...view.settings.duck, ...patch(view.settings.duck) } }));
$('duck').addEventListener('click', () => setDuck(({ on }) => ({ on: !on })));
const duckSlider = slider({
  label: 'Lower music to, percent of its normal volume',
  oninput: (to) => { showDuck({ ...view.settings.duck, to }); setDuck(() => ({ to })); },
});
$('duck-slider').replaceWith(Object.assign(duckSlider.node, { className: 'slider music' }));

function showDuck({ on, to }) {
  setText($('duck-number'), `${to}%`);
  const top = 14, low = on ? 84 - 70 * to / 100 : top;
  $('duck-path').setAttribute('d', `M0 84V${top}H104C114 ${top} 112 ${low} 122 ${low}H244C258 ${low} 262 ${top} 276 ${top}H360V84z`);
}

// Hotkeys

let recording = null;
let hotkeyHint = '';
const hotkeys = HOTKEYS.map(([id, label]) => {
  const button = el('button', {
    onclick: () => { if (recording !== id) startRecording(id); },
    onkeydown: (event) => recordKey(id, event),
    onblur: () => { if (recording === id) stopRecording(); },
  });
  $('hotkeys').append(el('div', { className: 'line' }, el('span', { className: 'strong' }, label), button));
  return button;
});

function startRecording(id) {
  recording = id;
  hotkeyHint = 'Press the new keys, Backspace for none, or Esc to keep the old ones.';
  invoke('pause_hotkeys', { paused: true });
  renderHotkeys();
}

function stopRecording() {
  recording = null;
  hotkeyHint = '';
  invoke('pause_hotkeys', { paused: false });
  renderHotkeys();
}

function recordKey(id, event) {
  if (recording !== id || event.key === 'Tab') return;
  event.preventDefault();
  if (event.repeat || ['Control', 'Alt', 'AltGraph', 'Shift', 'Meta'].includes(event.key)) return;
  const modifiers = [[event.ctrlKey, 'Ctrl'], [event.altKey, 'Alt'], [event.shiftKey, 'Shift'], [event.metaKey, 'Super']]
    .filter(([held]) => held).map(([, name]) => name);
  if (!modifiers.length) {
    if (event.key === 'Escape') return stopRecording();
    if (event.key === 'Backspace') return finishRecording(id, '');
    if (!/^(F\d+|Numpad\w+|Pause|ScrollLock|Insert)$/.test(event.code)) {
      hotkeyHint = "Add Ctrl, Alt or Shift, so it doesn't get in the way when you type.";
      return renderHotkeys();
    }
  }
  finishRecording(id, [...modifiers, event.code].join('+'));
}

function finishRecording(id, keys) {
  recording = null;
  hotkeyHint = '';
  // This also makes all shortcuts work again.
  act({ type: 'setHotkey', id, keys });
}

const keyNames = (keys) => keys.split('+')
  .map((key) => key.replace(/^(Key|Digit)/, '').replace(/^Super$/, 'Win').replace(/^Numpad(?=.)/, 'Num '))
  .join(' + ') || 'None';

function renderHotkeys() {
  HOTKEYS.forEach(([id, label], n) => {
    const keys = keyNames(view.settings.hotkeys[id]);
    const button = hotkeys[n];
    button.classList.toggle('recording', recording === id);
    button.classList.toggle('taken', recording !== id && view.takenHotkeys.includes(id));
    setText(button, recording === id ? 'Press keys' : keys);
    button.setAttribute('aria-label', `Change shortcut for ${label}, now ${keys}`);
  });
  const [taken] = view.takenHotkeys;
  setText($('hotkey-note'), hotkeyHint || (taken
    ? `${keyNames(view.settings.hotkeys[taken])} doesn't work, probably because another app uses it. Pick different keys.`
    : "Click a shortcut, then press the new keys. They also work while you're in a game."));
}

// What's wrong outside of b3r Mix, or new

const quoted = (name) => `“${name}”`;
/** Windows shows a cable's name twice, with a number in between. Once is enough. */
const short = (name) => (/^b3r Mix/.test(name) ? name.replace(/ \(.*/, '') : name);
const PROGRAMS = { voicemod: 'Voicemod', discord: 'Discord', roblox: 'Roblox', obs: 'OBS', nvidia: 'NVIDIA' };

/** Who hears what twice. `now` is false if the app isn't listening at the moment. */
function echoText({ program, channel, now }) {
  if (program === 'nvidia') return `Your voice ${now ? 'is' : 'would be'} in your NVIDIA replays twice, because Hear myself is on.`;
  return `${program === 'discord' ? 'Your friends' : 'Other Roblox players'} ${now ? 'hear' : 'would hear'} themselves, because ${CHANNELS[channel].name} is on under Voice chat.`;
}
const stopEcho = ({ channel, output }) => act(() => setCell(channel, output, () => ({ on: false })));

const wrongMic = {
  voicemod: (device) => `Voicemod listens to ${device}. Choose your real mic there.`,
  discord: (device) => `Discord uses ${device} as your mic, so friends don’t hear your Voice chat mix.`,
  roblox: (device) => `Roblox uses ${device} as your mic, so players don’t hear your Voice chat mix.`,
  obs: (device) => `OBS records ${device} instead of “b3r Mix Stream”.`,
  nvidia: (device) => `NVIDIA records ${device} instead of “b3r Mix Replay”.`,
};

/** Asks to update the cables, and then shows the app where that gives something to choose. */
const cableNotice = (why, program) => ({
  text: cableProblem || (addingCables ? 'Updating the cables. Windows may ask for your permission.' : why),
  button: 'Update the cables',
  fix: async () => { if (await addCables()) openGuide(program); },
});

/** Every kind of notice, with the button that helps. */
const NOTICES = {
  echo: (echo) => ({ text: echoText(echo), button: 'Turn it off', fix: () => stopEcho(echo) }),
  speakers: ({ device }) => ({
    text: fixProblem || `Windows plays new apps on ${quoted(short(device))}, where you can’t hear them.`, button: 'Use your headphones', fix: () => fixDefault(true),
  }),
  mic: ({ device }) => ({
    text: fixProblem || `Windows gives apps ${quoted(short(device))} as the mic, and nobody can hear you there.`, button: 'Use your own mic', fix: () => fixDefault(false),
  }),
  app: ({ program, uses }) => ({
    text: uses.state === 'both' ? `OBS also records ${quoted(short(uses.device))}, so viewers hear everything twice.` : wrongMic[program](quoted(short(uses.device))),
    button: 'Show me how', fix: () => openGuide(program),
  }),
  noReplay: () => cableNotice('There’s a new cable for NVIDIA. With it, sounds for your friends are in your replays only once.', 'nvidia'),
  outdated: () => cableNotice('Your cables need an update, so that other apps show clear names for them.', 'discord'),
  ready: ({ version }) => ({ text: `b3r Mix ${version} is ready. Your sound stops for a few seconds while it installs.`, button: 'Update now', fix: updateNow, wait: 'Later' }),
  badKey: () => ({ text: 'The key for updates doesn’t work any more, so b3r Mix can’t find new versions.', button: 'Show me how', fix: openUpdates, wait: 'Later' }),
  noKey: () => ({ text: 'b3r Mix can find its updates by itself. It needs a key from your GitHub once.', button: 'Show me how', fix: openUpdates }),
};

/** Whether news about updates can wait until b3r Mix starts the next time. */
let later = false;

/** What to tell next. What makes others hear the wrong thing goes first. */
function nextNotice() {
  const { notice, update, settings } = view;
  const all = [
    notice,
    CABLE_UPDATES[cables?.state] && usesCables(STREAM, VOICE) && { kind: cables.state, key: `cables ${cables.state}` },
    ['ready', 'badKey'].includes(update.state) && !later && { kind: update.state, ...update },
    update.state === 'noKey' && { kind: 'noKey', key: 'updates' },
  ];
  return all.find((one) => one && !settings.ignored.includes(one.key));
}

const WARNING = 'M12 4 2.8 20h18.4zM12 10v4.5M12 17.3h.01';
const NEWS = 'M12 4v10.5M7.5 10.5 12 15l4.5-4.5M5 19.5h14';
let notice;
function renderNotice() {
  notice = nextNotice();
  // The red one is more important.
  $('notice').hidden = !notice || view.voicemodLost;
  if (!notice) return;
  const { text, button, wait = 'Ignore' } = NOTICES[notice.kind](notice);
  setText($('notice-text'), text);
  setText($('notice-fix'), button);
  setText($('notice-ignore'), wait);
  $('notice-fix').disabled = addingCables;
  $('notice').querySelector('path').setAttribute('d', ['noReplay', 'ready', 'noKey'].includes(notice.kind) ? NEWS : WARNING);
}
$('notice').prepend(icon(WARNING, 22, 2.2));
$('notice-fix').addEventListener('click', () => NOTICES[notice.kind](notice).fix());
$('notice-ignore').addEventListener('click', () => {
  if (notice.key) return act({ type: 'ignoreWarning', key: notice.key });
  later = true;
  renderNotice();
});

/** Why Windows kept its default device, if it did. */
let fixProblem = '';
async function fixDefault(playback) {
  fixProblem = '';
  try {
    render(await invoke('fix_default', { playback }));
  } catch (error) {
    fixProblem = String(error);
    renderNotice();
  }
}

// Setup guide

let guide = null;
let guideTimer;
const APPS = [
  {
    id: 'voicemod', where: 'In Voicemod’s settings',
    rows: ({ mic, headphones }) => [['Microphone', mic], ['Headphones', headphones]],
    tip: 'Keep “Hear myself” off there, because b3r Mix has its own.',
  },
  {
    id: 'discord', where: 'User Settings > Voice & Video',
    rows: ({ voice, headphones }) => [['Input device', voice], ['Output device', headphones]],
    tip: 'If it cuts into your changed voice, turn off Noise Suppression there.',
  },
  {
    id: 'roblox', where: 'In a game, press Esc, then Settings',
    rows: ({ voice }) => [['Input device', voice]],
    tip: 'Some games don’t have voice chat, and then there is nothing to choose.',
  },
  {
    id: 'obs', where: 'Sources > + > Audio Input Capture',
    rows: ({ stream }) => [['Device', stream]],
    tip: 'In Settings > Audio, set Desktop Audio and Mic/Auxiliary Audio to Disabled. The stream mix has all of that already.',
  },
  {
    id: 'nvidia', name: 'NVIDIA replays', where: 'Press Alt+Z, then Settings > Audio',
    rows: ({ replay }) => [['Microphone', replay]],
    tip: 'NVIDIA already records everything you hear: your game, friends and music. This mic adds only your voice, so keep Hear myself off. If your voice is missing in a replay, press Ctrl+Alt+M, which turns NVIDIA’s mic on and off.',
  },
];
const USES = {
  closed: () => ['', 'Not open'],
  nothing: (id) => ['', id === 'nvidia' ? 'Not recording now' : id === 'obs' ? 'Open, but it records no sound now' : 'Open, but it uses no mic now'],
  right: () => ['good', 'Set up right'],
  wrong: (_, device) => ['problem', `Uses ${quoted(short(device))}`],
  both: (_, device) => ['problem', `Also records ${quoted(short(device))}, so viewers hear everything twice`],
};

function guideCard(name, where, tip) {
  const state = el('span', { className: 'state' });
  const rows = el('dl');
  const problem = el('div', { className: 'problem' });
  const node = el('section', { className: 'step' },
    el('div', { className: 'line' }, el('h3', {}, name), state), el('p', { className: 'note' }, where), rows, problem);
  if (tip) node.append(el('p', { className: 'note' }, tip));
  return {
    node,
    show: ([tone, text], list, problems) => {
      state.dataset.tone = tone;
      setText(state, text);
      const shape = JSON.stringify([list, problems.map((p) => p.text)]);
      if (node.dataset.shape === shape) return;
      node.dataset.shape = shape;
      rows.replaceChildren(...list.flatMap(([label, value]) => [el('dt', {}, label), value ? el('dd', {}, short(value)) : el('dd', { className: 'missing' }, 'Not set up yet')]));
      problem.replaceChildren(...problems.map((p) => el('div', { className: 'line' }, el('span', {}, p.text), el('button', { onclick: p.fix }, p.button))));
    },
  };
}

const windowsCard = guideCard('Windows', 'Settings > System > Sound', 'Apps that don’t let you choose a device use these.');
const appCards = APPS.map(({ id, name = PROGRAMS[id], where, tip }) => {
  const card = guideCard(name, where, tip);
  card.node.id = `guide-${id}`;
  return card;
});
$('guide-body').append(windowsCard.node, ...appCards.map((card) => card.node));

async function openGuide(program) {
  $('setup').close();
  $('guide').showModal();
  await lookAtApps();
  clearInterval(guideTimer);
  guideTimer = setInterval(lookAtApps, 2000);
  const card = program && $(`guide-${program}`);
  if (card) {
    card.scrollIntoView({ block: 'center' });
    card.classList.add('here');
  }
}
$('open-guide').addEventListener('click', () => openGuide());
$('close-guide').addEventListener('click', () => $('guide').close());
$('guide').addEventListener('close', () => {
  clearInterval(guideTimer);
  document.querySelector('.step.here')?.classList.remove('here');
});

async function lookAtApps() {
  try {
    guide = await invoke('guide');
    renderGuide();
  } catch (error) {
    console.error('Could not look at the other apps:', error);
  }
}

function renderGuide() {
  if (!guide || !$('guide').open) return;
  const { names, speakers, mic, apps, echoes } = guide;
  const wrong = [['speakers', speakers, true], ['mic', mic, false]].filter(([, usual]) => usual?.better);
  windowsCard.show(
    wrong.length ? ['problem', 'Uses something else'] : ['good', 'Set up right'],
    [['Output', names.headphones], ['Input', names.mic]],
    wrong.map(([side, usual, playback]) => ({
      text: fixProblem || `${playback ? 'Output' : 'Input'} is ${quoted(short(usual.device))} now.`,
      button: playback ? 'Use your headphones' : 'Use your own mic',
      fix: async () => { await fixDefault(playback); lookAtApps(); },
    })),
  );
  APPS.forEach(({ id, rows }, n) => {
    const { uses } = apps.find(({ program }) => program === id);
    const own = echoes.filter(({ program }) => program === id);
    appCards[n].show(USES[uses.state](id, uses.device), rows(names), own.map((echo) => ({
      text: echoText(echo), button: 'Turn it off', fix: async () => { await stopEcho(echo); lookAtApps(); },
    })));
  });
}

// Updates

let updateBusy = false;
let updateProblem = '';

function openUpdates() {
  $('updates').showModal();
  updateProblem = '';
  renderUpdates();
}
$('open-updates').addEventListener('click', openUpdates);
$('close-updates').addEventListener('click', () => $('updates').close());
$('open-key-page').addEventListener('click', () => invoke('open_key_page'));

/** Runs a command that has to do with updates, and says so if it doesn't work. */
async function runUpdate(command, args) {
  updateBusy = true;
  updateProblem = '';
  renderUpdates();
  try {
    const next = await invoke(command, args);
    if (next) render(next);
  } catch (error) {
    updateProblem = String(error);
  } finally {
    updateBusy = false;
    renderUpdates();
  }
}

const updateNow = async () => {
  await runUpdate('update_now');
  // It worked if b3r Mix is gone by now.
  if (updateProblem && !$('updates').open) $('updates').showModal();
};
$('update-now').addEventListener('click', updateNow);
$('look-now').addEventListener('click', () => runUpdate('look_for_update'));
$('forget-key').addEventListener('click', () => runUpdate('forget_key'));
$('key-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  await runUpdate('use_key', { pasted: $('key').value });
  if (!updateProblem) $('key').value = '';
});

function renderUpdates() {
  const { version, update } = view;
  const { state, reason } = update;
  const ready = state === 'ready';
  setText($('open-updates'), ready ? `Update to ${update.version}` : `Version ${version}`);
  $('open-updates').classList.toggle('ready', ready);
  if (!$('updates').open) return;

  const hasKey = !['noKey', 'badKey'].includes(state);
  setText($('updates-text'), {
    noKey: `You have version ${version}. With a key from your GitHub, b3r Mix finds new versions by itself.`,
    badKey: `You have version ${version}. ${reason}`,
    waiting: `You have version ${version}. b3r Mix is looking for a newer one.`,
    newest: `You have the newest version, ${version}.`,
    ready: `Version ${update.version} is ready. Your sound stops for a few seconds while it installs.`,
    failed: `You have version ${version}. ${reason}`,
  }[state]);
  $('key-steps').hidden = hasKey;
  $('has-key').hidden = !hasKey;
  $('update-now').hidden = !ready;
  setText($('look-now'), updateBusy && !ready ? 'Looking' : 'Look now');
  setText($('use-key'), updateBusy ? 'Trying the key' : 'Use this key');
  setText($('updates-problem'), updateProblem);
  for (const button of $('updates').querySelectorAll('button:not(#close-updates, #open-key-page)')) button.disabled = updateBusy;
}

// Sound setup

let devices = { recording: [], playback: [], apps: [] };
let refresh;

const appName = (exe) => {
  const name = exe.replace(/\.exe$/i, '');
  return name.charAt(0).toUpperCase() + name.slice(1);
};

function choice({ name, hint, onpick }) {
  const select = el('select', { id: `choose-${name.replace(/\W/g, '-')}`, onchange: () => onpick(JSON.parse(select.value)) });
  const level = meter();
  const text = el('span', { className: 'note' });
  const node = el('div', { className: 'choice' },
    el('label', { htmlFor: select.id }, name, el('span', { className: 'note' }, hint)), select,
    el('div', { className: 'state' }, level.node, text));
  return { node, select, level, text };
}

const inputChoices = INPUTS.map(({ slot, name, hint }) =>
  choice({ name, hint, onpick: (input) => act({ type: 'setInput', slot, input }) }));
const outputChoices = OUTPUTS.map(({ slot, name, hint }) =>
  choice({ name, hint, onpick: (device) => act({ type: 'setOutput', slot, device }) }));

// b3r Mix's own cables

let cables;
let addingCables = false;
let cableProblem = '';
const cableText = el('p', { className: 'note', id: 'cable-text', role: 'status' });
const cableButton = el('button', { id: 'add-cables', onclick: () => (cablesDone() ? openGuide() : addCables()) });
const cableNode = el('div', { className: 'cables' }, cableText, cableButton);

async function addCables() {
  addingCables = true;
  cableProblem = '';
  renderCables();
  try {
    render(await invoke('add_cables'));
    cables = await invoke('cables');
    refreshDevices();
    return true;
  } catch (error) {
    cableProblem = String(error);
  } finally {
    addingCables = false;
    renderCables();
  }
}

/** Whether all of these outputs go into b3r Mix's own cables. */
const usesCables = (...outputs) => outputs.every((o) => view.settings.devices.outputs[o]?.name.startsWith('b3r Mix '));

const cablesDone = () => cables?.state === 'ready' && usesCables(STREAM, VOICE, REPLAY);

/** What updating the cables does. */
const CABLE_UPDATES = {
  noReplay: 'It adds one for NVIDIA, so that sounds for your friends are in your replays only once.',
  outdated: 'It names them clearly in every app, and gives Windows your own mic back as the default.',
};

function renderCables() {
  const { steam, state } = cables ?? {};
  const done = cablesDone();
  const noSteam = cables && !steam && state !== 'ready';
  const update = CABLE_UPDATES[state];
  setText(cableText, cableProblem
    || (addingCables ? 'Setting up the cables. Windows may ask for your permission.'
      : done ? 'Your cables are ready. Choose “b3r Mix Voice” as the mic in Discord and Roblox, “b3r Mix Replay” in NVIDIA, and “b3r Mix Stream” in OBS.'
        : noSteam ? 'b3r Mix can make its own cables to other apps. They use the audio driver that comes with Steam, so install Steam and open it once.'
          : `${update ? `Your cables need an update. ${update}` : 'b3r Mix needs three cables of its own: to Discord and Roblox, to NVIDIA, and to OBS.'} Windows will ask for your permission.`));
  cableText.classList.toggle('problem', !!cableProblem);
  setText(cableButton, done ? 'Show me how' : update ? 'Update the cables' : state === 'ready' ? 'Use the b3r Mix cables' : 'Add the cables');
  cableButton.classList.toggle('calm', done);
  cableButton.hidden = !cables || noSteam;
  cableButton.disabled = addingCables;
  renderNotice();
}

$('setup-body').append(
  el('h3', {}, 'Sounds coming in'),
  el('p', { className: 'note' }, 'Leave your apps on your headphones. b3r Mix sets how loud each one is there. An app shows up in these lists once it has played a sound.'),
  ...inputChoices.map((c) => c.node),
  el('h3', {}, 'Sounds going out'),
  cableNode,
  ...outputChoices.map((c) => c.node),
);

$('open-setup').addEventListener('click', () => {
  $('setup').showModal();
  renderSetup();
  refreshDevices();
  refresh = setInterval(refreshDevices, 2000);
});
$('close-setup').addEventListener('click', () => $('setup').close());
$('setup').addEventListener('close', () => clearInterval(refresh));

async function refreshDevices() {
  try {
    [devices, cables] = await Promise.all([invoke('devices'), invoke('cables')]);
    renderSetup();
  } catch (error) {
    console.error('Could not list the sound devices:', error);
  }
}

/** Fills a list, unless that would disturb someone who has it open. */
function fill(select, groups, current, same) {
  const known = groups.flatMap(([, options]) => options);
  let chosen = known.find(([value]) => same(value, current));
  if (!chosen) {
    const name = current.name ?? (current.exe && appName(current.exe));
    chosen = [current, `${name} (not connected)`];
    groups = [['Chosen now', [chosen]], ...groups];
  }
  const shape = JSON.stringify(groups);
  if (select.dataset.shape !== shape) {
    if (select.matches(':open')) return;
    select.dataset.shape = shape;
    select.replaceChildren(...groups.filter(([, options]) => options.length).flatMap(([label, options]) => {
      const items = options.map(([value, text]) => el('option', { value: JSON.stringify(value) }, text));
      return label ? [el('optgroup', { label }, ...items)] : items;
    }));
  }
  select.value = JSON.stringify(chosen[0]);
}

const pickable = (list, make) => list.map(({ id, name, isDefault }) => [make({ id, name }), isDefault ? `${name} (Windows default)` : name]);
const sameDevice = (a, b) => a.id === b.id || a.name === b.name;

function renderSetup() {
  if (!$('setup').open) return;
  renderCables();
  const { inputs, outputs } = view.settings.devices;
  const headphones = outputs[0];

  INPUTS.forEach(({ mic }, i) => {
    const input = inputs[i];
    const recordings = pickable(devices.recording, (device) => ({ kind: 'recording', ...device }));
    const groups = [['', [[{ kind: 'none' }, 'Nothing']]]];
    if (mic) groups.push(['Microphones', recordings]);
    else {
      groups.push(
        ['Apps', [[{ kind: 'browsers' }, 'All web browsers'], [{ kind: 'others' }, 'All other apps'], ...devices.apps.map(({ exe }) => [{ kind: 'app', exe }, appName(exe)])]],
        ['Microphones and other inputs', recordings],
        ['Everything that plays on', pickable(devices.playback, (device) => ({ kind: 'playback', ...device }))],
      );
    }
    fill(inputChoices[i].select, groups, input, (a, b) => a.kind === b.kind
      && (['none', 'browsers', 'others'].includes(a.kind) || (a.kind === 'app' ? a.exe.toLowerCase() === b.exe.toLowerCase() : sameDevice(a, b))));

    const app = input.kind === 'app' && devices.apps.find(({ exe }) => exe.toLowerCase() === input.exe.toLowerCase());
    const elsewhere = app && headphones && !app.playsOn.includes(headphones.id)
      && `${appName(input.exe)} plays on another device than your headphones. Change its output to hear it there.`;
    describe(inputChoices[i], view.status.inputs[i], elsewhere, input);
  });

  OUTPUTS.forEach((_, o) => {
    const output = outputs[o];
    const groups = [['', [[null, 'Nothing']]], ['Playback devices', pickable(devices.playback, (device) => device)]];
    fill(outputChoices[o].select, groups, output, (a, b) => a === b || (a && b && sameDevice(a, b)));
    const shared = output && outputs.findIndex((other, n) => n !== o && other?.id === output.id);
    const problem = view.loops[o]
      ? 'One of your sounds is recorded from here too, so it would echo. Pick another device.'
      : output && shared >= 0 && `This is also used for ${OUTPUTS[shared].name}, so the two would blend together.`;
    describe(outputChoices[o], view.status.outputs[o], problem);
  });
}

function describe({ text }, { state, reason }, problem, input) {
  const words = {
    off: '',
    starting: 'Connecting',
    running: 'Connected',
    missing: input && whatIsClosed(input) ? `${whatIsClosed(input)}. It connects by itself when you open it.` : 'Not found. It connects by itself when you plug it in.',
    failed: reason,
  };
  setText(text, problem || words[state]);
  text.classList.toggle('problem', !!problem || state === 'failed');
}

function renderDevicesBar() {
  const { inputs, outputs } = view.status;
  const all = [...INPUTS.map(({ name }, i) => [name, inputs[i], view.settings.devices.inputs[i].kind]), ...OUTPUTS.map(({ name }, o) => [name, outputs[o]])];
  const named = (test) => all.filter(test).map(([name]) => name).join(', ');
  const unset = named(([, { state }]) => state === 'off');
  // A closed app is nothing to fix, unlike a device that is gone.
  const broken = named(([, { state }, kind]) => state === 'failed' || (state === 'missing' && !['app', 'browsers'].includes(kind)));
  const looping = view.loops.some(Boolean);
  $('devices-bar').classList.toggle('attention', !!(unset || broken || looping));
  setText($('devices-text'), broken ? `Not connected: ${broken}`
    : unset ? `Not set up yet: ${unset}`
      : looping ? 'A mix would echo, see Sound setup'
        : 'All your sound devices are connected');
}

// Meters

const decibels = (peak) => 20 * Math.log10(Math.max(peak, 1e-6));
/** Fills the meter over the loudest 60 dB, which is how loudness is heard. */
const onMeter = (peak) => Math.min(1, Math.max(0, decibels(peak) / 60 + 1));
const FALL = 0.045;

const shown = { ...silence(), cells: CHANNELS.map(() => MIXES.map(() => 0)) };
const settle = (list, n, value) => (list[n] = Math.max(value, list[n] - FALL, 0));

function renderMeters() {
  const { live, muted } = view.settings;
  rows.forEach((row, c) => {
    row.level.show(settle(shown.channels, c, onMeter(heard.channels[c])));
    row.cells.forEach((cell, o) => {
      const { on, vol } = live.mix[c][o];
      const level = on && !muted[c] ? onMeter(heard.channels[c] * (vol / 100) ** 2) : 0;
      cell.level.show(settle(shown.cells[c], o, level));
    });
  });
  heard.outputs.forEach((peak, o) => settle(shown.outputs, o, onMeter(peak)));
  heads.forEach((head, o) => head.level.show(shown.outputs[o]));
  if ($('setup').open) {
    inputChoices.forEach((c, i) => c.level.show(settle(shown.inputs, i, onMeter(heard.inputs[i]))));
    outputChoices.forEach((c, o) => c.level.show(shown.outputs[o]));
  }
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');

async function listenToLevels() {
  try {
    heard = await invoke('meters');
    heard.outputs.forEach((peak, o) => { if (peak >= 0.99) clippedUntil[o] = performance.now() + 1500; });
    renderMeters();
    renderHeads();
    setText(rows[MUSIC].source, sourceText(MUSIC));
    renderTuner();
    renderTrial();
  } finally {
    // Stops by itself while the window is hidden, when nobody sees the meters.
    setTimeout(() => requestAnimationFrame(listenToLevels), calm.matches ? 400 : 40);
  }
}

function render(next) {
  view = next;
  const { preset, duck } = view.settings;
  showPreset(preset);
  $('unsaved').hidden = !view.changed;
  setText($('save'), `Save to ${PRESETS.find(([id]) => id === preset)[1]}`);
  renderHeads();
  renderMixer();
  renderMic();
  renderTuner();
  press($('duck'), duck.on);
  duckSlider.set(duck.to);
  showDuck(duck);
  renderHotkeys();
  renderDevicesBar();
  renderNotice();
  renderUpdates();
  renderSetup();
  renderGuide();
}

document.addEventListener('contextmenu', (event) => {
  // The key can be pasted with a right-click.
  if (event.target.id !== 'key') event.preventDefault();
});
render(await invoke('load'));
invoke('cables').then((found) => { cables = found; renderNotice(); });
listen('view', ({ payload }) => render(payload));
listenToLevels();
