// The mixer: a strip for each channel, and what every place gets in the end.

import { hearMyself, lowerSound } from './controls.js';
import { $, PLUS, chevron, el, icon, keyed, meter, press, redrawIcon, segments, set, setText, slider } from './dom.js';
import { BROWSERS, ICONS, NOTHING, OTHERS, appSource, appsHere, channelName, clear, inShort, isAudioTool, isOwnCable, kindOf, nameOf, quoted, sameDevice, sameSource, sortOf } from './known.js';
import { nameField, opens } from './menu.js';
import { FRIENDS, MIC, OUTPUTS, REPLAY, YOU, act, cell, channels, effects, falling, go, heard, installed, isMuted, isUsed, mixes, nameOfChannel, onChange, screen, setCell, view } from './state.js';
import { howToTalk } from './talk.js';
import { startTrial } from './trial.js';

// What can be chosen

const gone = (name) => `${clear(name)} (not connected)`;
const micSource = ({ id, name }) => ({ kind: 'recording', id, name });

/** The devices of one side, and the chosen one even if it isn't there now. */
function devicesWith(all, chosen) {
  const list = all.map(({ id, name }) => ({ id, name, text: clear(name) }));
  if (chosen && !list.some((device) => sameDevice(device, chosen))) list.push({ ...chosen, text: gone(chosen.name) });
  return list;
}

/** Everything a channel can have, apart from what others have already. */
function sources(own) {
  const { devices, settings } = view;
  const others = settings.channels.map(({ from }) => from).filter((from) => from !== own);
  const apps = [OTHERS, BROWSERS, ...appsHere(installed, devices.apps)];
  for (const app of [...devices.apps.filter((app) => !isAudioTool(app)).map(appSource), ...(own?.kind === 'app' ? [own] : [])]) {
    if (!apps.some((known) => sameSource(known, app))) apps.push(app);
  }
  const mine = (kind) => (own?.kind === kind ? own : null);
  const isMic = (device) => Object.values(settings.mics).some((mic) => sameDevice(mic, device));
  const inputs = devices.recording.filter((device) => !isOwnCable(device) && (!isMic(device) || sameDevice(device, mine('recording'))));
  // What plays in your headphones would come back into them.
  const playing = devices.playback.filter((device) => !isOwnCable(device) && !sameDevice(device, settings.outputs[YOU]));
  const group = (title, kind, list) => [title, devicesWith(list, mine(kind)).map(({ text, ...device }) => ({ kind, ...device, text }))];
  return [
    ['Apps', apps.map((app) => ({ ...app, text: nameOf(app) }))],
    group('Mics and other inputs', 'recording', inputs),
    group('Everything that plays on', 'playback', playing),
  ].map(([title, list]) => [title, list.filter((source) => !others.some((other) => sameSource(source, other)))]);
}

const items = (list, pick, own) => list.map(({ text, ...source }) => ({
  name: text, pick: () => pick(source), ...(own && { on: sameSource(source, own) }),
}));

function micMenu() {
  const choose = (mic, device) => act({ type: 'setMic', mic, device });
  return {
    title: 'Source for Mic',
    list: () => {
      const { main, backup } = view.settings.mics;
      const mics = view.devices.recording.filter((device) => !isOwnCable(device));
      const options = (mic, chosen, list) => devicesWith(list, chosen).map(({ text, ...device }) => ({ name: text, on: sameDevice(device, chosen), pick: () => choose(mic, device) }));
      return {
        hint: 'If your main mic stops, switch to the backup with one click or a hotkey.',
        groups: [
          { title: 'Main mic', items: options('main', main, mics) },
          { title: 'Backup mic', items: [{ name: 'No backup', on: !backup, pick: () => choose('backup', null) }, ...options('backup', backup, mics.filter((device) => !sameDevice(device, main)))] },
        ],
      };
    },
  };
}

async function remove(id) {
  await act({ type: 'removeChannel', id });
  $('bring-back').focus();
}

const longestName = 14;
function channelMenu(id) {
  const channel = () => view.settings.channels.find((c) => c.id === id);
  const { name } = channel();
  const bin = el('button', { className: 'square bad', title: 'Remove this channel', 'aria-label': `Remove the channel ${nameOfChannel(channel())}`, onclick: () => remove(id) },
    icon('M4 7h16M9 7V4h6v3M6.5 7l1 13h9l1-13M10 11v5M14 11v5', 18, 1.8));
  return {
    title: `Source for ${nameOfChannel(channel())}`,
    head: [el('div', { className: 'menu-head' }, nameField(name, longestName, (name) => act({ type: 'renameChannel', id, name })), bin)],
    list: () => {
      const { from } = channel();
      const pick = (source) => act({ type: 'setFrom', id, from: source });
      const elsewhere = playsElsewhere(from);
      return {
        problem: !!elsewhere,
        hint: elsewhere ? `${nameOf(from)} plays on ${quoted(elsewhere.name)}. Change its output there to hear it in your headphones.`
          : from.kind === 'others' ? '“All other apps” is everything without a channel of its own.' : 'Pick the sound that comes in here.',
        groups: [
          ...sources(from).map(([title, list]) => ({ title, items: items(list, pick, from) })),
          { title: 'Off', items: items([{ ...NOTHING, text: nameOf(NOTHING) }], pick, from) },
        ],
      };
    },
  };
}

/** The most channels that b3r Mix can take, without the mic. */
const MOST = 15;
function addMenu() {
  const pick = async (from) => {
    const taken = channels().map(nameOfChannel);
    const name = channelName(from);
    await act({ type: 'addChannel', name: taken.includes(name) ? nameOf(from) : name, from });
    $('strips').scrollLeft = $('strips').scrollWidth;
  };
  return {
    title: 'Add a channel',
    head: [el('h2', {}, 'Add a channel')],
    list: () => (view.settings.channels.length < MOST
      ? { hint: 'Pick an app or a device. It gets its own volume in each mix.', groups: sources().map(([title, list]) => ({ title, items: items(list, pick) })) }
      : { hint: `b3r Mix can take ${MOST} channels. Remove one to add another.`, groups: [] }),
  };
}

const HINTS = [
  'Pick where you listen.',
  'OBS and other streaming apps get this mix from its cable.',
  'Discord, Roblox and other voice chats use this cable as your mic.',
  'NVIDIA and other clip recorders use this cable as their mic.',
];
function outputMenu(o) {
  const { slot, name, cable } = OUTPUTS[o];
  return {
    title: `Device for ${name}`,
    list: () => {
      const chosen = view.settings.outputs[o];
      const problem = outputProblem(o);
      const options = devicesWith(view.devices.playback.filter((device) => !isOwnCable(device) || (cable && device.name.startsWith(cable))), chosen)
        .map(({ text, ...device }) => ({ name: text, on: sameDevice(device, chosen), own: isOwnCable(device), pick: () => act({ type: 'setOutput', slot, device }) }));
      return {
        problem: !!problem,
        hint: problem || HINTS[o],
        groups: [
          { title: 'Cable', items: options.filter(({ own }) => own) },
          { title: 'Devices', items: [...options.filter(({ own }) => !own), { name: 'Nothing', on: !chosen, pick: () => act({ type: 'setOutput', slot, device: null }) }] },
        ],
      };
    },
  };
}

// What is going on

/** The other device that an app plays on, if you don't hear it in your headphones. */
function playsElsewhere(from) {
  const you = view.settings.outputs[YOU];
  if (from.kind !== 'app' || !you) return null;
  const { playsOn = [] } = view.devices.apps.find(({ exe }) => sameSource(from, { kind: 'app', exe })) ?? {};
  return playsOn.includes(you.id) ? null : view.devices.playback.find(({ id }) => id === playsOn[0]) ?? null;
}

/** The small line under the name of a channel, and how it looks. */
function noteOf({ id, name, from }) {
  const { state } = view.status.inputs[id === MIC ? Number(view.settings.source === 'backup') : id + 1];
  if (id === MIC && view.micLost) return ['Not running', 'bad'];
  if (state === 'failed') return ['Not working', 'bad'];
  if (id === MIC && heard?.open === false && !isMuted(MIC)) return [howToTalk() || 'Closed'];
  if (state === 'missing') return [from.kind === 'app' ? `${nameOf(from)} isn’t open` : from.kind === 'browsers' ? 'No browser is open' : 'Not connected'];
  if (kindOf(from) === 'chat' && isUsed(OUTPUTS[FRIENDS]) && cell(id, FRIENDS).on && !isMuted(id)) return ['Echo for friends', 'warn'];
  const elsewhere = playsElsewhere(from);
  if (elsewhere) return [`Plays on ${inShort(elsewhere.name)}`, 'warn'];
  if (heard?.ducked && view.settings.duck.on && view.settings.duck.channels.includes(id) && !isMuted(id)) return ['Lowered now'];
  const source = nameOf(from);
  if (source !== name) return [source];
  return [from.kind === 'app' ? `${source} app` : clear(from.name ?? source)];
}

/** The output that plays on the same device, if there is one. */
const twinOf = (o) => OUTPUTS.findIndex((other, n) => n !== o && isUsed(other) && view.settings.outputs[o] && sameDevice(view.settings.outputs[n], view.settings.outputs[o]));

/** What to do about an output that doesn't work. */
function outputProblem(o) {
  const { state, reason } = view.status.outputs[o];
  if (view.loops[o]) return 'One of your channels gets its sound from here, so it would echo. Pick another device.';
  if (twinOf(o) >= 0) return `“${OUTPUTS[twinOf(o)].name}” goes here too, so the two blend together.`;
  if (state === 'missing') return 'This device isn’t there. It connects by itself when you plug it in.';
  return state === 'failed' ? reason : '';
}

function whoGets(o) {
  const device = view.settings.outputs[o];
  const { state } = view.status.outputs[o];
  if (!device) return ['Nothing', 'warn'];
  if (view.loops[o]) return ['Would echo', 'warn'];
  if (state === 'missing') return ['Not found', 'bad'];
  if (state === 'failed') return ['Not working', 'bad'];
  if (twinOf(o) >= 0) return [`Same as ${OUTPUTS[twinOf(o)].name}`, 'warn'];
  if (o === YOU) return [sortOf(device.name)];
  return [device.name.startsWith(OUTPUTS[o].cable) ? OUTPUTS[o].who : inShort(device.name)];
}

const deviceText = (o) => (view.settings.outputs[o] ? clear(view.settings.outputs[o].name) : 'Nothing');
const showNote = (node, [text, tone = '']) => { setText(node, text); set(node, 'data-tone', tone); };

// The strips

const strips = keyed($('channels'), ({ id }) => {
  const picture = icon(ICONS.mic), title = el('span'), note = el('span', { className: 'note' });
  const head = el('button', { className: 'head' }, picture, el('span', { className: 'names' }, el('span', { className: 'title' }, title, chevron(16)), note));
  const open = opens(head, 'below', id === MIC ? micMenu : () => channelMenu(id));
  const box = el('div', { className: 'sends' });
  const sends = keyed(box, (o) => send(id, o), (o) => o);
  const mute = el('button', { className: 'mute', onclick: () => act({ type: 'toggleMute', channel: id }) });
  const node = el('div', { className: 'strip' }, head, box, mute);
  let channel;
  return {
    node,
    open,
    show: (now) => {
      channel = now;
      const name = nameOfChannel(channel), muted = isMuted(id);
      redrawIcon(picture, ICONS[id === MIC ? 'mic' : kindOf(channel.from)]);
      setText(title, name);
      set(head, 'aria-label', `${name} uses ${nameOf(channel.from)}. Choose something else`);
      set(head, 'title', `${name}, ${nameOf(channel.from)}`);
      showNote(note, noteOf(channel));
      sends.show(mixes());
      setText(mute, muted ? 'Muted' : 'Mute');
      set(mute, 'aria-label', `${muted ? 'Unmute' : 'Mute'} ${name} everywhere`);
      press(mute, muted);
    },
    level: () => {
      showNote(note, noteOf(channel));
      sends.all().forEach((part) => part.level());
    },
  };
}, ({ id }) => id);

/** One sound going to one place. */
function send(id, o) {
  const { name, full } = OUTPUTS[o];
  const number = el('div', { className: 'number' });
  const volume = slider({
    className: 'fader',
    onmove: (vol) => {
      setText(number, String(vol));
      return setCell(id, o, () => ({ vol }));
    },
  });
  const level = meter(true), fall = falling();
  volume.node.append(el('i', { className: 'ticks' }), el('i', { className: 'slot' }), el('i', { className: 'fill' }), level.node);
  const key = el('button', { className: 'key', onclick: () => setCell(id, o, ({ on }) => ({ on: !on })) }, name);
  const node = el('div', { className: 'send' }, number, volume.node, key);
  return {
    node,
    show: () => {
      const { on, vol } = cell(id, o);
      const channel = nameOfChannel(channels().find((c) => c.id === id));
      node.classList.toggle('on', on);
      node.classList.toggle('lit', on && !isMuted(id));
      setText(number, String(vol));
      volume.set(vol);
      set(volume.input, 'aria-label', `${channel} volume in ${full}`);
      set(key, 'aria-label', `${channel} to ${full}`);
      press(key, on);
    },
    level: () => {
      const { on, vol } = cell(id, o);
      level.show(fall(on && !isMuted(id) ? heard.channels[id] * (vol / 100) ** 2 : 0));
    },
  };
}

// The outputs

const loudUntil = OUTPUTS.map(() => 0);
const outs = keyed($('outs'), (o) => {
  const { name, full } = OUTPUTS[o];
  const loud = el('span', { hidden: true }, 'Too loud');
  const level = meter(true, 'big'), fall = falling();
  set(level.node, 'role', 'img');
  const who = el('span', { className: 'who' });
  const head = el('button', { className: 'out-head' }, el('span', { className: 'title' }, name, chevron(13)), who);
  opens(head, 'above', () => outputMenu(o));
  const test = o === YOU ? el('div', { className: 'no-test' }) : el('button', { className: 'test', 'aria-label': `Test ${full}`, title: 'Record a few seconds and hear them', onclick: () => startTrial(o) }, 'Test');
  return {
    node: el('div', { className: 'out' }, el('div', { className: 'loud' }, loud), level.node, head, test),
    show: () => {
      set(head, 'aria-label', `${name} uses ${deviceText(o)}. Choose something else`);
      set(head, 'title', deviceText(o));
      showNote(who, whoGets(o));
    },
    level: () => {
      const now = performance.now();
      if (heard.outputs[o] >= 0.99) loudUntil[o] = now + 1500;
      level.show(fall(heard.outputs[o]));
      loud.hidden = loudUntil[o] < now;
      set(level.node, 'aria-label', `Level in ${full}${loud.hidden ? '' : ', too loud'}`);
    },
  };
}, (o) => o);

const replayWho = el('span', { className: 'note' }), replayLevel = meter(), replayFall = falling();
$('replay').append(el('span', { className: 'names' }, el('span', { className: 'title' }, OUTPUTS[REPLAY].name, chevron(13)), replayWho), replayLevel.node);
opens($('replay'), 'above', () => outputMenu(REPLAY));

// The top and the bottom

const showPresets = segments($('presets'), (id) => act({ type: 'pickPreset', id }));
const preset = () => view.settings.presets.find(({ id }) => id === view.settings.preset);
const presetName = () => preset().name || 'No name';
$('undo').addEventListener('click', () => act({ type: 'undoChanges' }));
$('save').addEventListener('click', () => act({ type: 'savePreset' }));
$('new-preset').append(icon(PLUS, 18, 2));
$('preset-menu').append(icon('M5 12h.01M12 12h.01M19 12h.01', 20, 3));
$('add').append(icon(PLUS, 22, 2));
opens($('add'), 'beside', addMenu);

async function copyPreset() {
  const { presets } = view.settings;
  let number = presets.length + 1;
  while (presets.some(({ name }) => name === `Preset ${number}`)) number += 1;
  await act({ type: 'addPreset', name: `Preset ${number}` });
  renamePreset();
}
$('new-preset').addEventListener('click', copyPreset);
const renamePreset = opens($('preset-menu'), 'below', () => {
  const { id, name } = preset();
  return {
    title: 'This preset',
    head: [el('div', { className: 'menu-head' }, nameField(name, 18, (name) => act({ type: 'renamePreset', id, name })))],
    list: () => ({
      groups: [{ title: '', items: [
        { name: 'Make a copy', pick: copyPreset },
        ...(view.settings.presets.length > 1 ? [{ name: 'Delete this preset', tone: 'bad', pick: () => act({ type: 'removePreset', id }) }] : []),
      ] }],
    }),
  };
});

$('quick-switches').append(hearMyself(el('span', {}, 'Hear myself')), lowerSound(el('span')));
$('open-voice').addEventListener('click', () => go('voice'));
$('bring-back').addEventListener('click', () => act({ type: 'bringBack' }));
$('let-go').addEventListener('click', () => act({ type: 'letGo' }));

/** A removed app goes back to the channel for all others, if there is one. */
function removedText({ from, ...channel }) {
  const others = view.settings.channels.find((c) => c.from.kind === 'others');
  const moves = others && ['app', 'browsers'].includes(from.kind);
  return `${nameOfChannel(channel)} is removed.${moves ? ` Its sound now comes in through ${nameOfChannel(others)}.` : ''}`;
}

onChange(() => {
  if (screen !== 'mixer') return;
  const { settings, changed, removed } = view;
  showPresets(settings.presets.map(({ id, name }) => [id, name || 'No name']), settings.preset);
  set($('preset-menu'), 'aria-label', `Rename or delete the preset ${presetName()}`);
  $('unsaved').hidden = !changed;
  setText($('save'), `Save to ${presetName()}`);
  $('removed').hidden = !removed;
  if (removed) setText($('removed-text'), removedText(removed));
  strips.show(channels());
  outs.show(mixes());
  $('replay').hidden = !isUsed(OUTPUTS[REPLAY]);
  set($('replay'), 'aria-label', `Replay mic uses ${deviceText(REPLAY)}. Choose something else`);
  set($('replay'), 'title', deviceText(REPLAY));
  showNote(replayWho, whoGets(REPLAY));
  setText($('open-voice'), `Voice effects, ${Object.values(effects()).filter(({ on }) => on).length} on`);
});

export function showMixerLevels() {
  if (screen !== 'mixer') return;
  [...strips.all(), ...outs.all()].forEach((part) => part.level());
  replayLevel.show(replayFall(heard.outputs[REPLAY]));
}

/** Opens the list of mics, for when the one in use is gone. */
export function chooseMic() {
  go('mixer');
  strips.all()[0].open();
}
