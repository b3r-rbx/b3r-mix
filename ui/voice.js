// What happens to your voice on its way to others.

import { hearMyself, lowerSound } from './controls.js';
import { $, chevron, el, keyed, meter, press, set, setText, slider, toggle } from './dom.js';
import { inShort } from './known.js';
import { nameField, opens } from './menu.js';
import { MIC, act, channels, decibels, effects, falling, heard, isMuted, micInUse, nameOfChannel, onChange, redraw, run, screen, setDuck, setEffect, setEffects, view } from './state.js';
import { showTalk } from './talk.js';
import { clearVoice, compareVoice } from './trial.js';

/** What a slider says: its value with a unit, such as "+3 dB". */
const amount = (unit, { signed, off } = {}) => (value) => (!value && off ? off : `${signed && value > 0 ? '+' : ''}${value}${unit}`.replace('-', '−'));
const percent = amount('%'), dB = amount(' dB'), change = amount(' dB', { signed: true }), ms = amount(' ms');

/** Each effect draws what it does, in a picture of 240 by 140. */
const steps = Array.from({ length: 48 }, (_, i) => i);
const speech = (i) => Math.abs(Math.sin(i * 1.7) * Math.cos(i * 0.61 + 1)) * (0.45 + 0.55 * Math.abs(Math.sin(i * 0.23)));
const at = (i) => i * 5 + 2.5;
const joined = (points) => `M${points.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join('L')}`;

/** Speech with a hiss, and to the right of the middle without it. */
function drawNoise({ on, strength }) {
  const height = (i) => {
    const hiss = 14 + 10 * Math.abs(Math.sin(i * 7.3));
    const word = i % 24 > 5 && i % 24 < 19 ? 100 * speech(i % 24 + 3) : 0;
    return Math.max(2, word + hiss * (i < 24 || !on ? 1 : (1 - strength / 100) ** 2));
  };
  const bar = (i) => `M${at(i)} ${(70 - height(i) / 2).toFixed(1)}v${height(i).toFixed(1)}`;
  return { grid: 'M0 70H240M120 0V140', back: steps.slice(0, 24).map(bar).join(''), front: steps.slice(24).map(bar).join('') };
}

/** What is louder than the yellow line gets through. Your own voice moves at the end. */
const ofGate = (db) => (136 - (Math.max(db, -70) + 70) / 70 * 128).toFixed(1);
function drawGate({ on, thresholdDb }) {
  const loudness = (i) => -66 + 58 * speech(i + 2) ** 0.6;
  const isOpen = (i) => !on || loudness(i) >= thresholdDb;
  const bars = (open) => steps.slice(0, -4).filter((i) => isOpen(i) === open).map((i) => `M${at(i)} 140V${ofGate(loudness(i))}`).join('');
  return { grid: 'M0 35H240M0 70H240M0 105H240', back: bars(false), front: bars(true), mark: `M0 ${ofGate(thresholdDb)}H240` };
}

/** The middle of each band, and how far the picture goes to both sides. */
const PITCHES = [63, 125, 250, 500, 1000, 2000, 4000, 8000];
const [LOWEST, HIGHEST] = [40, 12500];
const ofPitch = (hz) => Math.log(hz / LOWEST) / Math.log(HIGHEST / LOWEST);

/** How much louder a band makes a pitch, the way its filter does it. */
function gainOf(n, db, hz) {
  const gain = 10 ** (db / 40), last = PITCHES.length - 1;
  const square = (x) => x * x;
  if (n === 0 || n === last) {
    // The outer ones take everything on their side along.
    const w = n ? PITCHES[n] / Math.SQRT2 / hz : hz / PITCHES[n] / Math.SQRT2;
    const slope = 2 * gain * w * w;
    return 20 * Math.log10(gain) + 10 * Math.log10((square(gain - w * w) + slope) / (square(1 - gain * w * w) + slope));
  }
  const w = hz / PITCHES[n];
  return 10 * Math.log10((square(1 - w * w) + square(w * gain) / 2) / (square(1 - w * w) + square(w / gain) / 2));
}

/** How much louder or quieter each pitch gets. */
function drawEq({ on, lowCutHz, bands }) {
  const gain = (hz) => (lowCutHz ? -10 * Math.log10(1 + (lowCutHz / hz) ** 4) : 0) + bands.reduce((sum, db, n) => sum + gainOf(n, db, hz), 0);
  const points = Array.from({ length: 121 }, (_, i) => [i * 2, Math.max(-10, Math.min(150, 70 - (on ? gain(LOWEST * (HIGHEST / LOWEST) ** (i / 120)) : 0) * 4.4))]);
  const lines = PITCHES.map((hz) => `M${(ofPitch(hz) * 240).toFixed(1)} 0V140`).join('');
  return { grid: `M0 17.2H240M0 43.6H240M0 70H240M0 96.4H240M0 122.8H240${lines}`, back: 'M0 70H240', front: joined(points) };
}

/** Sounds to start with. */
const SOUNDS = [
  ['Natural', [0, 0, 0, 0, 0, 0, 0, 0]], ['Clear', [-3, -2, -3, -1, 0, 2, 4, 3]], ['Warm', [1, 3, 2, 0, -1, 0, 1, 0]],
  ['Deep', [4, 4, 1, -2, -1, 1, 2, 1]], ['Radio', [2, 4, -2, -4, 1, 4, 4, 1]],
];

/** The bands as handles on the curve, with what they are set to under it. */
function eqControls() {
  const shown = (hz) => (hz < 1000 ? String(hz) : `${hz / 1000}k`);
  const bands = PITCHES.map((hz, n) => {
    const number = el('span', { className: 'number' });
    const say = (db) => { setText(number, change(db).replace(' dB', '')); set(handle.input, 'aria-valuetext', change(db)); };
    const handle = slider({ className: 'handle', min: -12, max: 12, label: `${hz} Hz`, onmove: (db) => {
      say(db);
      return setEffect('eq', ({ bands }) => ({ bands: bands.map((now, other) => (other === n ? db : now)) }));
    } });
    const text = el('span', {}, el('span', {}, shown(hz)), number);
    for (const node of [handle.node, text]) node.style.left = `${(ofPitch(hz) * 100).toFixed(2)}%`;
    return { handle: handle.node, text, show: (db) => { handle.set(db); say(db); } };
  });
  const sounds = keyed(el('div', { className: 'choices' }), ([name, wanted]) => {
    const node = el('button', { onclick: () => setEffect('eq', () => ({ on: true, bands: wanted })) }, name);
    return { node, show: () => press(node, String(effects().eq.bands) === String(wanted)) };
  }, ([name]) => name);
  return { bands, sounds };
}

/** How loud something comes out, by how loud it goes in. */
function drawComp({ on, amount, boostDb }) {
  const out = (x) => (on ? Math.min(1, x - Math.max(0, x - 0.35) * amount / 100 * 0.85 + boostDb / 60) : x);
  return { grid: 'M80 0V140M160 0V140M0 46.7H240M0 93.3H240', back: 'M0 140L240 0', front: joined(steps.map((i) => [i * 240 / 47, 140 - out(i / 47) * 138])) };
}

/** `expert` ones only show up with more settings, and `small` effects have no picture. */
const EFFECTS = [
  { id: 'noise', name: 'Noise removal', note: 'Takes out keyboards, fans and other sounds that aren’t your voice.', axis: ['Before', 'After'], draw: drawNoise, sliders: [
    { key: 'strength', label: 'Strength', min: 0, max: 100, text: percent },
  ], switches: [{ key: 'breaths', label: 'Take out breaths' }] },
  { id: 'gate', name: 'Gate', note: 'Keeps your mic silent until you are loud enough.', axis: ['Silent below the line', 'You'], draw: drawGate, sliders: [
    { key: 'thresholdDb', label: 'Opens at', min: -70, max: -10, text: dB },
    { key: 'releaseMs', label: 'Closes over', min: 50, max: 1000, step: 50, text: ms },
    { key: 'attackMs', label: 'Opens over', min: 1, max: 50, text: ms, expert: true },
    { key: 'holdMs', label: 'Waits before it closes', min: 0, max: 1000, step: 20, text: ms, expert: true },
  ] },
  { id: 'eq', name: 'EQ', note: 'Pull a dot up to get more of that pitch. Left is deep, right is bright.', draw: drawEq, sliders: [
    { key: 'lowCutHz', label: 'Remove rumble below', min: 0, max: 200, step: 10, text: amount(' Hz', { off: 'Off' }) },
  ] },
  { id: 'comp', name: 'Compressor', note: 'Evens out loud and quiet speech.', axis: ['Quiet speech', 'Loud'], draw: drawComp, sliders: [
    { key: 'amount', label: 'Evenness', min: 0, max: 100, text: percent },
    { key: 'boostDb', label: 'Volume boost', min: 0, max: 18, text: dB },
    { key: 'attackMs', label: 'Reacts within', min: 1, max: 50, text: ms, expert: true },
    { key: 'releaseMs', label: 'Lets go within', min: 20, max: 1000, step: 10, text: ms, expert: true },
  ] },
  { id: 'auto', name: 'Automatic volume', note: 'Keeps you equally loud when you lean back or get excited.', small: true, sliders: [
    { key: 'loudnessDb', label: 'How loud you are', min: -30, max: -10, text: dB },
    { key: 'mostDb', label: 'Turns up by at most', min: 0, max: 30, text: dB, expert: true },
    { key: 'seconds', label: 'Follows within', min: 1, max: 10, text: amount(' s'), expert: true },
  ] },
  { id: 'ess', name: 'De-esser', note: 'Softens sharp “s” and “sh” sounds.', small: true, sliders: [
    { key: 'strength', label: 'Strength', said: 'Strength of the de-esser', min: 0, max: 100, text: percent },
    { key: 'fromHz', label: 'Works above', min: 3000, max: 9000, step: 100, text: (hz) => `${(hz / 1000).toFixed(1)} kHz`, expert: true },
  ] },
  { id: 'pop', name: 'Pop filter', note: 'Takes out the thump when a “p” or “b” blows into your mic.', small: true, sliders: [
    { key: 'strength', label: 'Strength', said: 'Strength of the pop filter', min: 0, max: 100, text: percent },
  ] },
];

/** A slider with its name and what it's set to. `said` is for screen readers. */
function setting({ label, said = label, text, expert = false, ...range }, onmove) {
  const number = el('span', { className: 'number' });
  const say = (value) => { setText(number, text(value)); set(control.input, 'aria-valuetext', text(value)); };
  const control = slider({ ...range, label: said, onmove: (value) => { say(value); return onmove(value); } });
  return {
    node: el('div', { className: `setting ${expert ? 'expert' : ''}` }, el('div', { className: 'line' }, el('span', {}, label), number), control.node),
    show: (value) => { control.set(value); say(value); },
  };
}

const inSvg = (tag) => document.createElementNS('http://www.w3.org/2000/svg', tag);

/** What an effect does, as a picture. */
function drawing(draw) {
  const node = inSvg('svg');
  Object.entries({ viewBox: '0 0 240 140', preserveAspectRatio: 'none', 'aria-hidden': 'true' }).forEach(([key, value]) => node.setAttribute(key, value));
  const lines = Object.fromEntries(['grid', 'back', 'front', 'now', 'mark'].map((kind) => {
    const path = inSvg('path');
    path.setAttribute('class', kind);
    node.append(path);
    return [kind, path];
  }));
  return { node, now: lines.now, show: (effect) => Object.entries(draw(effect)).forEach(([kind, shape]) => set(lines[kind], 'd', shape)) };
}

const cards = EFFECTS.map(({ id, name, note, axis, draw, sliders, switches = [], small = false }) => {
  const power = toggle(el('h2', {}, name), () => setEffect(id, ({ on }) => ({ on: !on })), { ariaLabel: name });
  const picture = draw && drawing(draw);
  const eq = id === 'eq' && eqControls();
  const controls = [
    ...sliders.map(({ key, ...rest }) => ({ key, ...setting(rest, (value) => setEffect(id, () => ({ [key]: value }))) })),
    ...switches.map(({ key, label }) => ({ key, ...toggle(el('span', {}, label), () => setEffect(id, (now) => ({ [key]: !now[key] })), { ariaLabel: label }) })),
  ];
  const node = el('div', { className: `card column effect ${small ? 'small' : ''}` }, power.node,
    ...(picture ? [el('div', { className: 'graph' }, picture.node, ...(eq ? eq.bands.map(({ handle }) => handle) : []),
      eq ? el('div', { className: 'pitches' }, ...eq.bands.map(({ text }) => text)) : el('div', { className: 'axis' }, ...axis.map((text) => el('span', {}, text))))] : []),
    ...(eq ? [eq.sounds.box] : []),
    el('div', { className: 'settings' }, ...controls.map((control) => control.node)), el('p', { className: 'note' }, note));
  $(small ? 'extras' : 'chain').append(node);
  return {
    id,
    now: picture?.now,
    show: (effect) => {
      power.show(effect.on);
      node.classList.toggle('on', effect.on);
      picture?.show(effect);
      controls.forEach(({ key, show }) => show(effect[key]));
      if (!eq) return;
      eq.bands.forEach(({ show }, n) => show(effect.bands[n]));
      eq.sounds.show(SOUNDS);
    },
  };
});

// More settings, which stay open once somebody wants them

const REMEMBERED = 'more voice settings';
let expert = localStorage.getItem(REMEMBERED) === 'yes';
$('expert').addEventListener('click', () => {
  expert = !expert;
  localStorage.setItem(REMEMBERED, expert ? 'yes' : 'no');
  redraw();
});

// Profiles

const profile = () => view.settings.profiles.find(({ id }) => id === view.settings.profile[view.settings.source]);
async function addProfile() {
  const { profiles } = view.settings;
  let number = profiles.length + 1;
  while (profiles.some(({ name }) => name === `Voice ${number}`)) number += 1;
  await act({ type: 'addProfile', name: `Voice ${number}` });
  renameProfile();
}
$('profile-menu').append(chevron(16));
const renameProfile = opens($('profile-menu'), 'below', () => {
  const now = profile();
  return {
    title: 'Voice profiles',
    head: now ? [el('div', { className: 'menu-head' }, nameField(now.name, 18, (name) => act({ type: 'renameProfile', id: now.id, name })))] : [],
    list: () => ({
      hint: profile() ? 'What you change now is saved in this profile.' : 'Save the effects you have now, for example as Gaming or Night. Then switch between profiles here or with a hotkey.',
      groups: [
        { title: 'Profiles', items: view.settings.profiles.map(({ id, name }) => ({ name: name || 'No name', on: id === profile()?.id, pick: () => act({ type: 'pickProfile', id }) })) },
        { title: '', items: [
          { name: 'Save as a new profile', pick: addProfile },
          ...(profile() ? [{ name: 'Delete this profile', tone: 'bad', pick: () => act({ type: 'removeProfile', id: profile().id }) }] : []),
        ] },
      ],
    }),
  };
});

// Hearing yourself

const words = (title, note) => el('span', {}, el('span', { className: 'strong' }, title), el('span', { className: 'note' }, note));
const level = meter(), fall = falling();
$('mic-level').append(level.node);
const skip = toggle(words('Skip Voicemod’s soundboard', 'The effects pause while it plays a sound'), () => setEffects(({ skipSounds }) => ({ skipSounds: !skipSounds })), { ariaLabel: 'Skip Voicemod’s soundboard' });
/** Why Windows didn't change the level, if it didn't. */
let levelProblem = '';
const inWindows = setting({ label: 'Level of your mic', text: percent }, async (level) => {
  try {
    levelProblem = '';
    await run('set_mic_level', { level });
  } catch (error) {
    levelProblem = String(error);
    redraw();
  }
});
const levelName = inWindows.node.querySelector('.line > span');
const problem = el('p', { className: 'problem', role: 'alert' });
$('mic-level').after(inWindows.node, problem, hearMyself(words('Hear myself', 'Live in your headphones, with the effects')), skip.node);
$('compare').addEventListener('click', compareVoice);
$('clear-voice').addEventListener('click', clearVoice);

// Lowering other sounds

$('duck').prepend(lowerSound(el('h2')));
const ducked = keyed($('duck-channels'), ({ id }) => {
  const node = el('button', { onclick: () => setDuck(({ channels }) => ({ channels: channels.includes(id) ? channels.filter((c) => c !== id) : [...channels, id] })) });
  return { node, show: (channel) => { setText(node, nameOfChannel(channel)); press(node, view.settings.duck.channels.includes(id)); } };
}, ({ id }) => id);
const duckTo = setting({ label: 'Lower it to', text: percent }, (to) => { drawDuck({ ...view.settings.duck, to }); return setDuck(() => ({ to })); });
$('duck-to').replaceWith(duckTo.node);

function drawDuck({ on, to }) {
  const top = 12, low = on ? 72 - 60 * to / 100 : top;
  set($('duck-shape'), 'd', `M0 72V${top}H104C114 ${top} 112 ${low} 122 ${low}H246C260 ${low} 264 ${top} 278 ${top}H360V72z`);
}

onChange(() => {
  if (screen !== 'voice') return;
  const { settings } = view;
  const mic = micInUse();
  const name = mic ? inShort(mic.name) : 'your mic';
  const isVoicemod = name === 'Voicemod';
  setText($('voice-note'), isVoicemod ? 'These settings are for Voicemod. If they cut into its effects, turn off noise removal and the gate.'
    : `These settings are for ${name}.${settings.mics.backup ? ' Your other mic has its own.' : ''}`);
  skip.node.hidden = !isVoicemod;
  skip.show(effects().skipSounds);
  $('paused-note').hidden = !isVoicemod || !effects().skipSounds;
  cards.forEach((card) => card.show(effects()[card.id]));
  $('compare').disabled = $('clear-voice').disabled = !mic || view.micLost;
  setText($('expert'), expert ? 'Fewer settings' : 'More settings');
  $('voice').classList.toggle('experts', expert);
  setText($('profile-menu').firstElementChild, profile() ? profile().name || 'No name' : 'Voice profiles');
  inWindows.node.hidden = view.micLevel === null;
  if (view.micLevel !== null) inWindows.show(view.micLevel);
  setText(levelName, `Level of ${view.realMic ? inShort(view.realMic) : 'your mic'} in Windows`);
  setText(problem, levelProblem || (view.notice?.kind === 'loud' ? 'Your mic is too loud, so your voice cracks. Turn it down here.' : ''));
  ducked.show(channels().filter(({ id }) => id !== MIC));
  duckTo.show(settings.duck.to);
  drawDuck(settings.duck);
});

/** How loud your mic is before the gate, in decibels. It falls slowly, like the meters. */
let voice = -Infinity;

export function showVoiceLevels() {
  if (screen !== 'voice') return;
  level.show(fall(isMuted(MIC) ? 0 : heard.channels[MIC]));
  $('voice').classList.toggle('paused', heard.paused);
  voice = Math.max(decibels(heard.inputs[Number(view.settings.source === 'backup')]), voice - 2.5);
  const { now } = cards.find(({ id }) => id === 'gate');
  set(now, 'd', `M232 140V${ofGate(voice)}`);
  now.classList.toggle('open', voice >= effects().gate.thresholdDb);
  showTalk();
}
