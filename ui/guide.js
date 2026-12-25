// What to choose in other apps, and whether they do.

import { $, el, keyed, segments, set, setText } from './dom.js';
import { echoText, fixDefault, fixProblem, stopEcho } from './fixes.js';
import { clear, isHere, quoted } from './known.js';
import { OUTPUTS, installed, onChange, screen, view } from './state.js';

const HEADPHONES = 'Your headphones', MIC = 'Your real mic';

/**
 * `program` is how b3r Mix knows an app, and `start` what the Start menu calls it. The names
 * in `picks` are the same as in the app, each with what to choose there.
 */
export const GUIDE = [
  {
    program: 'nvidia', name: 'NVIDIA replays', use: 'replay', start: /^(nvidia app|geforce experience)$/i,
    where: 'Alt+Z, then Settings > Audio',
    tip: 'NVIDIA records everything you hear by itself, so this mic adds only your voice. Is your voice missing? Ctrl+Alt+M turns NVIDIA’s mic on and off.',
    picks: [['Microphone', 'replay']],
  },
  {
    program: 'discord', name: 'Discord', use: 'voice', start: /^discord/i,
    where: 'User Settings > Voice & Video', tip: 'Turn off Noise Suppression if it cuts into your voice',
    picks: [['Input device', 'voice'], ['Output device', 'headphones']],
  },
  {
    program: 'roblox', name: 'Roblox', use: 'voice', start: /^roblox player$/i,
    where: 'In a game, Esc, then Settings', tip: 'Some games don’t have voice chat, so there is nothing to choose',
    picks: [['Input device', 'voice']],
  },
  {
    program: 'obs', name: 'OBS', use: 'stream', start: /^(obs studio|streamlabs)/i,
    where: 'Sources > + > Audio Input Capture', tip: 'In Settings > Audio, disable Desktop Audio and Mic/Auxiliary Audio',
    picks: [['Device', 'stream']],
  },
  {
    program: 'teamspeak', name: 'TeamSpeak 3', use: 'voice', start: /^teamspeak/i,
    where: 'Tools > Options, then Capture and Playback', picks: [['Capture Device', 'voice'], ['Playback Device', 'headphones']],
  },
  {
    program: 'steam', name: 'Steam voice chat', use: 'voice',
    where: 'Steam > Settings > Voice', picks: [['Voice Input Device', 'voice'], ['Voice Output Device', 'headphones']],
  },
  { program: 'windows', name: 'Windows', where: 'Settings > System > Sound', tip: 'Apps that don’t let you choose a device use these', picks: [['Output', 'headphones'], ['Input', 'mic']] },
  {
    program: 'voicemod', name: 'Voicemod', start: /^voicemod/i,
    where: 'Voicemod’s settings', tip: 'Keep “Hear myself” off there, because b3r Mix has its own. The voice effects here pause for every sound that you hear from Voicemod.',
    picks: [['Microphone', 'mic'], ['Headphones', 'headphones']],
  },
  { name: 'Another voice chat or game', use: 'voice', where: 'Its voice or audio settings', picks: [['Microphone', 'voice'], ['Speakers', 'headphones']] },
  { name: 'Another streaming app', use: 'stream', where: 'Its microphone or audio source', tip: 'Turn off its own desktop sound, or viewers hear everything twice', picks: [['Microphone', 'stream']] },
  { name: 'Another clip recorder', use: 'replay', where: 'Its audio settings', picks: [['Microphone', 'replay']] },
];

const usesOf = (program) => view.guide.apps.find((app) => app.program === program)?.uses ?? { state: 'closed' };

/** Whether an app is on this PC. Everybody has Steam, but not for its voice chat. */
function isThere({ program, start }) {
  if (program === 'windows') return true;
  const { state } = usesOf(program);
  if (program === 'steam') return !['closed', 'nothing'].includes(state);
  if (program === 'voicemod' && Object.values(view.settings.mics).some((mic) => /voicemod/i.test(mic?.name ?? ''))) return true;
  return state !== 'closed' || (!!start && isHere(installed, start));
}

/** The rows for this PC, or for all apps, without uses that are turned off. */
export const rows = (all) => GUIDE.filter((app) => (!app.use || view.settings.uses[app.use]) && (all || isThere(app)));

/** What to choose, with the names that Windows and other apps show. */
export function choices({ picks }) {
  const { names } = view.guide;
  const cable = (slot) => OUTPUTS.find((output) => output.slot === slot).cable;
  const usual = { headphones: HEADPHONES, mic: MIC };
  return picks.map(([label, what]) => [label, names[what] ? clear(names[what]) : usual[what] ?? cable(what)]);
}

const STATES = {
  closed: () => ({ state: 'Not open' }),
  nothing: (program) => ({ state: { nvidia: 'Not recording now', obs: 'Open, but it records no sound now' }[program] ?? 'Open, but it uses no mic now' }),
  right: () => ({ state: 'Set up right', tone: 'good' }),
  wrong: (_, device) => ({ state: 'Needs a change', tone: 'warn', why: [`It uses ${quoted(device)}.`] }),
  both: (_, device) => ({ state: 'Needs a change', tone: 'warn', why: [`It also records ${quoted(device)}, so viewers hear everything twice.`] }),
};

/** What an app does now, what's wrong with that, and the button that helps. */
function look({ program }) {
  if (!program) return {};
  if (program === 'windows') {
    const { speakers, mic } = view.guide;
    const [usual, playback] = speakers?.better ? [speakers, true] : [mic, false];
    if (!usual?.better) return STATES.right();
    return {
      state: 'Needs a change', tone: 'warn', why: [fixProblem || `Its ${playback ? 'output' : 'input'} is ${quoted(usual.device)}.`],
      button: playback ? 'Use your headphones' : 'Use your own mic', fix: () => fixDefault(playback),
    };
  }
  const { state, device } = usesOf(program);
  const now = STATES[state](program, device);
  const echo = view.guide.echoes.find((one) => one.program === program);
  return echo ? { ...now, why: [...(now.why ?? []), echoText(echo)], ...(echo.now && { state: 'Needs a change', tone: 'warn' }), button: 'Turn it off', fix: () => stopEcho(echo) } : now;
}

export const pickLine = ([label, value]) => el('div', { className: 'pick' }, el('span', {}, label), el('strong', {}, value));

let all = false;
const showWhich = segments($('which-apps'), (which) => { all = which; draw(); });
const table = keyed($('guide'), (app) => {
  const picks = el('td'), state = el('span', { className: 'state' }), why = el('p', { className: 'why' });
  let fix;
  const button = el('button', { onclick: () => fix() });
  const where = el('td', {}, app.where, ...(app.tip ? [el('p', { className: 'note' }, app.tip)] : []));
  const node = el('tr', {}, el('th', { scope: 'row' }, app.name), where, picks, el('td', {}, state, why, button));
  if (app.program) node.id = `guide-${app.program}`;
  return {
    node,
    show: () => {
      const list = choices(app), shape = JSON.stringify(list);
      if (picks.dataset.shape !== shape) {
        picks.dataset.shape = shape;
        picks.replaceChildren(...list.map(pickLine));
      }
      const now = look(app);
      ({ fix } = now);
      setText(state, now.state ?? '');
      set(state, 'data-tone', now.tone ?? '');
      node.classList.toggle('wrong', now.tone === 'warn');
      setText(why, now.why?.join(' ') ?? '');
      button.hidden = !fix;
      setText(button, now.button ?? '');
    },
  };
}, ({ name }) => name);

function draw() {
  if (screen !== 'apps') return;
  showWhich([[false, 'On this PC'], [true, 'All apps']], all);
  table.show(rows(all));
}
onChange(draw);
