// What happens to your voice on its way to others.

import { hearMyself, lowerSound } from './controls.js';
import { $, el, icon, keyed, meter, press, set, setText, slider, toggle } from './dom.js';
import { inShort } from './known.js';
import { FRIENDS, MIC, OUTPUTS, REPLAY, STREAM, channels, decibels, effects, falling, heard, isMuted, isUsed, micInUse, nameOfChannel, onChange, screen, setDuck, setEffect, setEffects, view } from './state.js';
import { clearVoice, startTrial } from './trial.js';

/** What a slider says: its value with a unit, such as "+3 dB". */
const amount = (unit, { signed, off } = {}) => (value) => (!value && off ? off : `${signed && value > 0 ? '+' : ''}${value}${unit}`.replace('-', '−'));
const percent = amount('%'), dB = amount(' dB'), change = amount(' dB', { signed: true });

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
    return Math.max(2, word + hiss * (i < 24 || !on ? 1 : 1 - strength / 100));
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

/** How much louder or quieter each pitch gets, from 20 Hz to 20 kHz. */
function drawEq({ on, lowCutHz, bassDb, middleDb, trebleDb }) {
  const gain = (hz) => (lowCutHz ? -10 * Math.log10(1 + (lowCutHz / hz) ** 4) : 0)
    + bassDb / (1 + (hz / 200) ** 2) + middleDb * Math.exp(-((Math.log2(hz / 1000) / 1.3) ** 2)) + trebleDb / (1 + (4500 / hz) ** 2);
  const points = Array.from({ length: 121 }, (_, i) => [i * 2, Math.min(150, 70 - (on ? gain(20 * 1000 ** (i / 120)) : 0) * 4.4)]);
  return { grid: 'M0 17.2H240M0 43.6H240M0 70H240M0 96.4H240M0 122.8H240M80 0V140M160 0V140', back: 'M0 70H240', front: joined(points) };
}

/** How loud something comes out, by how loud it goes in. */
function drawComp({ on, amount, boostDb }) {
  const out = (x) => (on ? Math.min(1, x - Math.max(0, x - 0.35) * amount / 100 * 0.85 + boostDb / 60) : x);
  return { grid: 'M80 0V140M160 0V140M0 46.7H240M0 93.3H240', back: 'M0 140L240 0', front: joined(steps.map((i) => [i * 240 / 47, 140 - out(i / 47) * 138])) };
}

const EFFECTS = [
  { id: 'noise', name: 'Noise removal', note: 'Takes out steady sounds such as fans and keyboards.', axis: ['Before', 'After'], draw: drawNoise, sliders: [
    { key: 'strength', label: 'Strength', min: 0, max: 100, text: percent },
  ] },
  { id: 'gate', name: 'Gate', note: 'Keeps your mic silent until you are loud enough.', axis: ['Silent below the yellow line', 'You'], draw: drawGate, sliders: [
    { key: 'thresholdDb', label: 'Opens at', min: -70, max: -10, text: dB },
    { key: 'releaseMs', label: 'Closes over', min: 50, max: 1000, step: 50, text: amount(' ms') },
  ] },
  { id: 'eq', name: 'EQ', note: 'Changes how deep and how bright you sound.', axis: ['20 Hz', '200', '2k', '20k'], draw: drawEq, sliders: [
    { key: 'lowCutHz', label: 'Remove rumble below', min: 0, max: 200, step: 10, text: amount(' Hz', { off: 'Off' }) },
    { key: 'bassDb', label: 'Bass', min: -12, max: 12, text: change },
    { key: 'middleDb', label: 'Middle', min: -12, max: 12, text: change },
    { key: 'trebleDb', label: 'Treble', min: -12, max: 12, text: change },
  ] },
  { id: 'comp', name: 'Compressor', note: 'Evens out loud and quiet speech.', axis: ['Quiet speech', 'Loud'], draw: drawComp, sliders: [
    { key: 'amount', label: 'Evenness', min: 0, max: 100, text: percent },
    { key: 'boostDb', label: 'Volume boost', min: 0, max: 18, text: dB },
  ] },
];

/** A slider with its name and what it's set to. */
function setting({ label, text, ...range }, onmove) {
  const number = el('span', { className: 'number' });
  const say = (value) => { setText(number, text(value)); set(control.input, 'aria-valuetext', text(value)); };
  const control = slider({ ...range, label, onmove: (value) => { say(value); return onmove(value); } });
  return {
    node: el('div', { className: 'setting' }, el('div', { className: 'line' }, el('span', {}, label), number), control.node),
    show: (value) => { control.set(value); say(value); },
  };
}

const cards = EFFECTS.map(({ id, name, note, axis, draw, sliders }) => {
  const power = toggle(el('h2', {}, name), () => setEffect(id, ({ on }) => ({ on: !on })), { ariaLabel: name });
  const picture = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const attributes = { viewBox: '0 0 240 140', preserveAspectRatio: 'none', 'aria-hidden': 'true' };
  Object.entries(attributes).forEach(([key, value]) => picture.setAttribute(key, value));
  const line = (kind) => {
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('class', kind);
    picture.append(path);
    return path;
  };
  const [grid, back, front, now, mark] = ['grid', 'back', 'front', 'now', 'mark'].map(line);
  const controls = sliders.map(({ key, ...rest }) => ({ key, ...setting(rest, (value) => setEffect(id, () => ({ [key]: value }))) }));
  const node = el('div', { className: 'card column effect' }, power.node,
    el('div', {}, picture, el('div', { className: 'axis' }, ...axis.map((text) => el('span', {}, text)))),
    el('div', { className: 'settings' }, ...controls.map((control) => control.node)), el('p', { className: 'note' }, note));
  $('chain').append(node);
  return {
    id,
    now,
    show: (effect) => {
      power.show(effect.on);
      node.classList.toggle('on', effect.on);
      const shapes = draw(effect);
      set(grid, 'd', shapes.grid);
      set(back, 'd', shapes.back);
      set(front, 'd', shapes.front);
      set(mark, 'd', shapes.mark ?? '');
      controls.forEach(({ key, show }) => show(effect[key]));
    },
  };
});

// Hearing yourself

const words = (title, note) => el('span', {}, el('span', { className: 'strong' }, title), el('span', { className: 'note' }, note));
const level = meter(), fall = falling();
$('mic-level').append(level.node);
const skip = toggle(words('Skip Voicemod’s soundboard', 'The effects pause while it plays a sound'), () => setEffects(({ skipSounds }) => ({ skipSounds: !skipSounds })), { ariaLabel: 'Skip Voicemod’s soundboard' });
$('mic-level').after(hearMyself(words('Hear myself', 'Live in your headphones, with the effects')), skip.node);
/** What is closest to your voice alone. */
const testable = () => [FRIENDS, REPLAY, STREAM].find((o) => isUsed(OUTPUTS[o]));
$('try-voice').addEventListener('click', () => startTrial(testable()));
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
  $('try-voice').disabled = testable() === undefined;
  $('clear-voice').disabled = !mic || view.micLost;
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
}
