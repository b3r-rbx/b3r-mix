// The first start: what b3r Mix is for, the devices, the cables, the channels and the apps.

import { addCables, adding, allReady, cabled, problem as cableProblem, stateOf } from './cables.js';
import { USES, useSwitches } from './controls.js';
import { $, WARNING, check, el, icon, keyed, meter, press, set, setText } from './dom.js';
import { choices, pickLine, rows } from './guide.js';
import { BROWSERS, ICONS, LIKE, OTHERS, appsHere, channelName, clear, isOwnCable, kindOf, nameOf, sameDevice, sameSource } from './known.js';
import { YOU, act, falling, findPrograms, go, heard, installed, invoke, onChange, redraw, run, screen, view } from './state.js';

// What it's for

const uses = el('div', { className: 'card rows' });
const showUses = useSwitches(uses, true);
uses.append(el('p', { className: 'note' }, 'You always hear a mix of your own, whatever you pick here.'));

// Your sound

/** A list to pick one device from. */
function pickOne(heading, pick) {
  const box = el('div', { className: 'parts' });
  const list = keyed(box, (device) => {
    const node = el('button', { onclick: () => pick(device) }, el('span', {}, device.text), check());
    return { node, show: ({ on }) => press(node, on) };
  }, ({ id, text }) => id + text);
  const node = el('section', { className: 'card picks' }, el('h2', {}, heading), box);
  const show = (all, chosen) => {
    const devices = all.filter((device) => !isOwnCable(device)).map(({ id, name }) => ({ id, name, text: clear(name), on: sameDevice({ id, name }, chosen) }));
    if (chosen && !devices.some(({ on }) => on)) devices.push({ ...chosen, text: `${clear(chosen.name)} (not connected)`, on: true });
    list.show(devices);
  };
  return { node, show };
}
const plain = ({ id, name }) => ({ id, name });
const listen = pickOne('Where you listen', (device) => act({ type: 'setOutput', slot: 'headphones', device: plain(device) }));
const speak = pickOne('Your mic', (device) => act({ type: 'setMic', mic: 'main', device: plain(device) }));
const micTip = el('p', { className: 'note' });
speak.node.append(micTip);
const level = meter(), fall = falling();

// The cables

const cableRows = el('div', { className: 'parts' });
const cableList = keyed(cableRows, ({ cable, slot }) => {
  const state = el('span', { className: 'state' });
  const { who } = USES.find((use) => use.slot === slot);
  return {
    node: el('div', { className: 'cable' }, el('span', {}, el('span', { className: 'strong' }, cable), el('span', { className: 'note' }, who)), state),
    show: (output) => {
      const now = stateOf(output);
      const isBusy = adding && now !== 'ready';
      setText(state, isBusy ? 'Adding' : { ready: 'Ready', outdated: 'Needs an update' }[now] ?? 'Not added yet');
      set(state, 'data-tone', now === 'ready' ? 'good' : '');
    },
  };
}, ({ slot }) => slot);
const cableTitle = el('span', { className: 'strong' }, 'The cables need Steam, and it isn’t on this PC.');
const cableText = el('span');
const cableWords = el('span', { role: 'status' }, cableTitle, cableText);
const cableWarning = icon(WARNING, 24, 2);
const cableButton = el('button', { className: 'main', onclick: addCables });
const getSteam = el('button', { className: 'main', onclick: () => invoke('get_steam') }, 'Get Steam');
const lookAgain = el('button', { onclick: () => run('look') }, 'Look again');

function showCables() {
  cableList.show(cabled());
  const { steam = true } = view.cables ?? {};
  const ready = allReady();
  const update = cabled().some((output) => stateOf(output) === 'outdated') && !cabled().some((output) => stateOf(output) === 'missing');
  const wrong = !ready && !adding && (cableProblem || !steam);
  setText(cableText, ready ? 'The cables are ready. They stay on this PC, also after a restart.'
    : adding ? 'Adding them now. This takes a few seconds.'
      : !steam ? 'They use the audio driver that comes with it. Install Steam, open it once, then come back here. You don’t need a game.'
        : cableProblem || 'Steam is on this PC, so everything is here. Windows asks for permission once. Choose Yes.');
  cableTitle.hidden = ready || steam;
  cableWarning.toggleAttribute('hidden', !wrong);
  cableButton.hidden = ready || adding || !steam;
  setText(cableButton, update ? 'Update the cables' : 'Add the cables');
  getSteam.hidden = lookAgain.hidden = ready || steam;
}

// The channels

const tiles = el('div', { className: 'tiles' });
const tileList = keyed(tiles, ({ source }) => {
  const name = el('span', { className: 'strong' }), note = el('span', { className: 'note' });
  const node = el('button', { onclick: () => flip(source) }, icon(ICONS[kindOf(source)], 24), el('span', { className: 'names' }, name, note), el('span', { className: 'box' }, check()));
  return {
    node,
    show: ({ channel }) => {
      const app = nameOf(source);
      setText(name, channel?.name || channelName(source));
      setText(note, source.kind === 'others' ? 'Every app without a channel of its own' : app === name.textContent ? '' : app);
      press(node, !!channel);
      // Without it, new apps would have no volume.
      node.disabled = source.kind === 'others' && !!channel;
    },
  };
}, ({ source }) => `${source.kind} ${source.exe?.toLowerCase()}`);

const channelOf = (source) => view.settings.channels.find(({ from }) => sameSource(from, source));
const flip = (source) => act(() => {
  const channel = channelOf(source);
  return channel ? { type: 'removeChannel', id: channel.id } : { type: 'addChannel', name: channelName(source), from: source, like: LIKE[kindOf(source)] };
});

/** What could have a channel: the usual ones, more apps on this PC, and whatever has one by now. */
function sounds() {
  const apps = appsHere(installed, view.devices.apps);
  const isUsual = (app) => channelName(app) !== nameOf(app);
  const found = [OTHERS, ...apps.filter(isUsual), BROWSERS, ...apps.filter((app) => !isUsual(app))];
  const more = view.settings.channels.map(({ from }) => from).filter((from) => from.kind === 'app' && !found.some((known) => sameSource(known, from)));
  return [...found, ...more].map((source) => ({ source, channel: channelOf(source) }));
}

// The apps

const todoRows = el('div', { className: 'parts' });
const todo = keyed(todoRows, (app) => {
  const picks = el('span');
  return {
    node: el('div', { className: 'todo' }, el('span', {}, el('span', { className: 'strong' }, app.name), el('span', { className: 'note' }, app.where)), picks),
    show: () => {
      const list = choices(app), shape = JSON.stringify(list);
      if (picks.dataset.shape === shape) return;
      picks.dataset.shape = shape;
      picks.replaceChildren(...list.map(pickLine));
    },
  };
}, ({ name }) => name);

// All steps

const heading = (name, note) => el('div', {}, el('h1', { tabIndex: -1 }, name), el('p', {}, note));
const STEPS = [
  {
    name: 'What it’s for',
    parts: [heading('What will you use b3r Mix for?', 'Turn on what you need. You can change it later in Settings.'), uses],
    show: showUses,
  },
  {
    name: 'Your sound',
    parts: [
      heading('Choose your headphones and mic', 'These are the devices Windows has right now.'),
      el('div', { className: 'pair' }, listen.node, speak.node),
      el('div', { className: 'card line' }, el('span', { className: 'strong' }, 'Say something. The bar should move.'), level.node),
    ],
    show: () => {
      const { outputs, mics } = view.settings;
      listen.show(view.devices.playback, outputs[YOU]);
      speak.show(view.devices.recording, mics.main);
      setText(micTip, /voicemod/i.test(mics.main?.name ?? '') ? 'Good. In Voicemod itself, choose your real mic.' : 'Do you use a voice changer? Pick its mic here instead of your real one.');
    },
  },
  {
    name: 'Cables',
    parts: [
      heading('Add the cables', 'A cable shows up in other apps as a mic. That is how they get your mix.'),
      el('div', { className: 'card rows' }, cableRows, el('div', { className: 'ask' }, cableWarning, cableWords, el('span', { className: 'buttons' }, cableButton, getSteam, lookAgain))),
    ],
    show: showCables,
  },
  {
    name: 'Channels',
    parts: [
      heading('Which sounds do you want to control?', 'Each one becomes a channel with its own volume. b3r Mix found these apps on your PC.'),
      tiles, el('p', { className: 'note' }, 'Your mic always has a channel. You can rename, add and remove channels in the mixer.'),
    ],
    show: () => tileList.show(sounds()),
  },
  {
    name: 'Your apps',
    parts: [
      heading('Choose the cables in your apps', 'This is the last step. You’ll find this list again under Apps.'),
      el('div', { className: 'card rows' }, todoRows, el('p', { className: 'note' }, 'While an app is open, b3r Mix checks what it uses and tells you if something is off.')),
    ],
    show: () => todo.show(rows(false)),
  },
];
const LAST = STEPS.length - 1;

/** The step that shows, the furthest one so far, and where to go after. */
let step = 0;
let reached = 0;
let before = 'mixer';

export function openSetup(first = 0) {
  if (screen !== 'setup') before = screen;
  reached = view.settings.ready ? LAST : first;
  step = null;
  go('setup');
  goTo(first);
  findPrograms();
}

function goTo(next) {
  if (next !== step) {
    step = next;
    reached = Math.max(step, reached);
    $('stage').replaceChildren(...STEPS[step].parts);
  }
  redraw();
  $('stage').querySelector('h1').focus();
}

async function leave(to) {
  if (!view.settings.ready) await act({ type: 'finishSetup' });
  go(to);
}

const stepList = keyed($('step-list'), (n) => {
  const number = el('span', { className: 'dot' });
  const node = el('button', { 'aria-label': STEPS[n].name, onclick: () => goTo(n) }, number, el('span', { className: 'word' }, STEPS[n].name));
  return {
    node,
    show: () => {
      const mark = n < step ? 'done' : String(n + 1);
      if (number.dataset.mark !== mark) {
        number.dataset.mark = mark;
        number.replaceChildren(n < step ? check() : mark);
      }
      set(node, 'aria-current', n === step ? 'step' : 'false');
      node.disabled = n > reached;
    },
  };
}, (n) => n);

$('back').addEventListener('click', () => goTo(step - 1));
$('next').addEventListener('click', () => (step === LAST ? leave('mixer') : goTo(step + 1)));
$('skip').addEventListener('click', () => leave(before));

onChange(() => {
  if (screen !== 'setup' || step === null) return;
  STEPS[step].show();
  stepList.show([...STEPS.keys()]);
  const nothing = step === 0 && !cabled().length;
  const later = STEPS[step].show === showCables && !allReady();
  setText($('next'), step === LAST ? 'Open the mixer' : later ? 'Do this later' : 'Next');
  $('next').className = later ? '' : 'main';
  $('next').disabled = nothing || adding;
  setText($('next-note'), nothing ? 'Choose at least one.' : '');
  $('back').hidden = step === 0;
  setText($('skip'), view.settings.ready ? 'Close setup' : 'Skip setup');
});

export function showSetupLevels() {
  if (screen === 'setup') level.show(fall(heard.inputs[0]));
}
