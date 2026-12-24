const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const CHANNELS = [
  { name: 'Mic', color: '#ff9a5c', icon: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3' },
  { name: 'Game', color: '#5fd6d0', source: 'Your game', icon: 'M7 7h10a4 4 0 0 1 4 4.5l-.6 4a2.4 2.4 0 0 1-4.4 1L14.5 14h-5L8 16.5a2.4 2.4 0 0 1-4.4-1l-.6-4A4 4 0 0 1 7 7zM8.5 9.3v2.8M7.1 10.7h2.8M15.5 10h.01M17 11.5h.01' },
  { name: 'Discord', color: '#aab6ff', source: 'Your friends', icon: 'M4 5h16v11h-9l-5 4v-4H4zM8.5 10.5h.01M12 10.5h.01M15.5 10.5h.01' },
  { name: 'Music', color: '#ffd166', source: 'Music player', icon: 'M9 17.5V6l10-2v11.5M9 17.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM19 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z' },
];
const [MIC, , DISCORD, MUSIC] = CHANNELS.keys();

const OUTPUTS = [
  { slot: 'headphones', name: 'Your headphones', short: 'Headphones', who: 'what you hear', hint: 'Where you listen' },
  { slot: 'stream', name: 'Stream', short: 'Stream', who: 'what viewers hear in OBS', hint: 'Goes to OBS' },
  { slot: 'discord', name: 'Discord', short: 'Discord', who: 'what friends hear', hint: 'Goes to Discord as your mic' },
];

// In the order the engine reports them.
const INPUTS = [
  { slot: 'voicemod', name: 'Voicemod', hint: "Voicemod's virtual microphone", mic: true },
  { slot: 'backup', name: 'Backup mic', hint: 'Your real microphone', mic: true },
  { slot: 'game', name: 'Game', hint: 'One game, or everything else that plays' },
  { slot: 'discord', name: 'Discord', hint: 'The Discord app' },
  { slot: 'music', name: 'Music', hint: 'Your music app' },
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
let heard = { inputs: [0, 0, 0, 0, 0], channels: [0, 0, 0, 0], mixes: [0, 0, 0] };
const clippedUntil = [0, 0, 0];

async function act(action) {
  render(await invoke('act', { action }));
}

// The mixer

const heads = OUTPUTS.map((output) => {
  const who = el('span', { className: 'who' });
  const level = meter();
  level.node.setAttribute('role', 'img');
  const node = el('div', { className: 'head' }, el('div', {}, el('h2', {}, output.name), who), level.node);
  $('heads').append(node);
  return { node, who, level };
});

const rows = CHANNELS.map((channel, c) => {
  const source = el('span', { className: 'source' });
  const level = meter();
  const mute = el('button', { className: 'mute', onclick: () => act({ type: 'toggleMute', channel: c }) });
  const lead = el('div', { className: 'lead' }, icon(channel.icon, 34, 1.9), el('div', {}, el('h3', {}, channel.name), source, level.node), mute);
  const cells = OUTPUTS.map((output, o) => {
    const change = (patch) => act({ type: 'setCell', channel: c, output: o, cell: { ...view.settings.live.mix[c][o], ...patch } });
    const word = el('span');
    const number = el('span', { className: 'number' });
    const cellLevel = meter();
    const toggle = el('button', { onclick: () => change({ on: !view.settings.live.mix[c][o].on }) },
      icon('M12 3v9M6.5 6.8a8 8 0 1 0 11 0', 22, 2.4), el('span', { className: 'mixname' }, output.short), word);
    toggle.setAttribute('aria-label', `${channel.name} to ${output.name}`);
    const volume = slider({
      label: `${channel.name} volume in ${output.name}`,
      oninput: (vol) => { number.textContent = vol; change({ vol }); },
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
  if (c === MIC && o === 0) return 'On, you hear yourself';
  if (c === DISCORD && o === 2) return 'On, friends hear an echo';
  return 'On';
}

function sourceText(c) {
  const i = inputOf(c, view);
  const input = view.settings.devices.inputs[i];
  const { state } = view.status.inputs[i];
  if (c === MIC && view.voicemodLost) return 'Not running';
  if (state === 'off') return 'Not set up yet';
  if (state === 'missing') return input.kind === 'app' ? `${appName(input.exe)} isn't open` : 'Not connected';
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
    setText(head.who, clip ? 'Too loud' : unheard ?? OUTPUTS[o].who);
    head.level.node.setAttribute('aria-label', `${OUTPUTS[o].name} level${clip ? ', too loud' : ''}`);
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
$('hear').addEventListener('click', () => {
  const cell = view.settings.live.mix[MIC][0];
  act({ type: 'setCell', channel: MIC, output: 0, cell: { ...cell, on: !cell.on } });
});

const cleanup = () => view.settings.live.clean[view.settings.source];
function setCleaner(id, patch) {
  const current = cleanup();
  return act({ type: 'setCleanup', source: view.settings.source, cleanup: { ...current, [id]: { ...current[id], ...patch } } });
}

const cleaners = CLEANERS.map((cleaner) => {
  const button = el('button', {
    title: 'Right-click to adjust',
    onclick: () => setCleaner(cleaner.id, { on: !cleanup()[cleaner.id].on }),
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
  press($('hear'), live.mix[MIC][0].on);
  setText($('clean-note'), `${backup ? 'Helps your real mic sound clearer' : 'Best left off, it can cut into Voicemod effects'}. Right-click one to adjust it.`);
  CLEANERS.forEach(({ id }, n) => press(cleaners[n], cleanup()[id].on));
}

// The small window with a cleaner's settings

let tuning;
function openTuner(cleaner, button) {
  setText($('tuner-title'), cleaner.name);
  const sliders = cleaner.sliders.map(({ key, label, unit, ...range }) => {
    const number = el('span', { className: 'number' });
    const show = (value) => setText(number, `${value}${unit}`.replace('-', '−'));
    const control = slider({ ...range, label, oninput: (value) => { show(value); setCleaner(cleaner.id, { [key]: value }); } });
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

// Lowering the music

$('duck').addEventListener('click', () => act({ type: 'setDuck', duck: { ...view.settings.duck, on: !view.settings.duck.on } }));
const duckSlider = slider({
  label: 'Lower music to, percent of its normal volume',
  oninput: (to) => { showDuck({ ...view.settings.duck, to }); act({ type: 'setDuck', duck: { ...view.settings.duck, to } }); },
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
  choice({ name: `${name} mix`.replace('Your headphones mix', 'Your headphones'), hint, onpick: (device) => act({ type: 'setOutput', slot, device }) }));

// b3r Mix's own cables

let cables;
let addingCables = false;
let cableProblem = '';
const cableText = el('p', { className: 'note', id: 'cable-text', role: 'status' });
const cableButton = el('button', { id: 'add-cables', onclick: addCables });
const cableNode = el('div', { className: 'cables' }, cableText, cableButton);

async function addCables() {
  addingCables = true;
  cableProblem = '';
  renderCables();
  try {
    render(await invoke('add_cables'));
    cables = await invoke('cables');
    refreshDevices();
  } catch (error) {
    cableProblem = String(error);
  } finally {
    addingCables = false;
    renderCables();
  }
}

/** Whether the stream and Discord mixes go into b3r Mix's own cables. */
const cablesUsed = () => view.settings.devices.outputs.slice(1).every((output) => output?.name.startsWith('b3r Mix '));

function renderCables() {
  const done = cables?.ready && !cables.outdated && cablesUsed();
  setText(cableText, cableProblem
    || (addingCables ? 'Setting up the cables. Windows may ask for your permission.'
      : done ? 'Now choose “b3r Mix Discord” as the input device in Discord, and “b3r Mix Stream” as an audio input in OBS.'
        : cables && !cables.steam && !cables.ready ? 'b3r Mix can make its own cables to OBS and Discord. They use the audio driver that comes with Steam, so install Steam and open it once.'
          : cables?.outdated ? 'Your cables need an update. It gives Windows your own mic back as the default, and names the cables clearly in every app. Windows will ask for your permission.'
            : 'b3r Mix needs two cables of its own, one to OBS and one to Discord. Windows will ask for your permission.'));
  cableText.classList.toggle('problem', !!cableProblem);
  setText(cableButton, cables?.outdated ? 'Update the cables' : cables?.ready ? 'Use the b3r Mix cables' : 'Add the cables');
  cableButton.hidden = !cables || done || (!cables.steam && !(cables.ready && !cables.outdated));
  cableButton.disabled = addingCables;
}

$('setup-body').append(
  el('h3', {}, 'Sounds coming in'),
  el('p', { className: 'note' }, 'Leave your apps on your headphones. b3r Mix sets how loud each one is there. An app shows up in these lists once it has played a sound.'),
  ...inputChoices.map((c) => c.node),
  el('h3', {}, 'Where each mix goes'),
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
        ['Apps', [[{ kind: 'others' }, 'All other apps'], ...devices.apps.map(({ exe }) => [{ kind: 'app', exe }, appName(exe)])]],
        ['Microphones and other inputs', recordings],
        ['Everything that plays on', pickable(devices.playback, (device) => ({ kind: 'playback', ...device }))],
      );
    }
    fill(inputChoices[i].select, groups, input, (a, b) => a.kind === b.kind
      && (['none', 'others'].includes(a.kind) || (a.kind === 'app' ? a.exe.toLowerCase() === b.exe.toLowerCase() : sameDevice(a, b))));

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
    missing: input?.kind === 'app' ? `${appName(input.exe)} isn't open. It connects by itself when you open it.` : 'Not found. It connects by itself when you plug it in.',
    failed: reason,
  };
  setText(text, problem || words[state]);
  text.classList.toggle('problem', !!problem || state === 'failed');
}

function renderDevicesBar() {
  const { inputs, outputs } = view.status;
  const all = [...INPUTS.map(({ name }, i) => [name, inputs[i], view.settings.devices.inputs[i].kind]), ...OUTPUTS.map(({ name }, o) => [o ? `${name} mix` : name, outputs[o]])];
  const named = (test) => all.filter(test).map(([name]) => name).join(', ');
  const unset = named(([, { state }]) => state === 'off');
  // A closed app is nothing to fix, unlike a device that is gone.
  const broken = named(([, { state }, kind]) => state === 'failed' || (state === 'missing' && kind !== 'app'));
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

const shown = { inputs: [0, 0, 0, 0, 0], channels: [0, 0, 0, 0], mixes: [0, 0, 0], cells: CHANNELS.map(() => [0, 0, 0]) };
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
  heads.forEach((head, o) => head.level.show(settle(shown.mixes, o, onMeter(heard.mixes[o]))));
  if ($('setup').open) {
    inputChoices.forEach((c, i) => c.level.show(settle(shown.inputs, i, onMeter(heard.inputs[i]))));
    outputChoices.forEach((c, o) => c.level.show(shown.mixes[o]));
  }
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');

async function listenToLevels() {
  try {
    heard = await invoke('meters');
    heard.mixes.forEach((peak, o) => { if (peak >= 0.99) clippedUntil[o] = performance.now() + 1500; });
    renderMeters();
    renderHeads();
    setText(rows[MUSIC].source, sourceText(MUSIC));
    renderTuner();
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
  renderSetup();
}

document.addEventListener('contextmenu', (event) => event.preventDefault());
render(await invoke('load'));
listen('view', ({ payload }) => render(payload));
listenToLevels();
