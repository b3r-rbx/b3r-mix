// What is wrong outside of b3r Mix, or new. The most important one shows above the mixer.

import { $, WARNING, icon, redrawIcon, setText } from './dom.js';
import { addCables, adding, problem as cableProblem, trouble } from './cables.js';
import { echoText, fixDefault, fixProblem, stopEcho, turnMicDown } from './fixes.js';
import { clear, quoted } from './known.js';
import { showNews } from './news.js';
import { FRIENDS, OUTPUTS, act, go, onChange, redraw, screen, view } from './state.js';
import { openSetup } from './setup.js';
import { short, updateNow } from './updates.js';

const PROGRAMS = { voicemod: 'Voicemod', discord: 'Discord', roblox: 'Roblox', teamspeak: 'TeamSpeak', steam: 'Steam', obs: 'OBS', nvidia: 'NVIDIA' };

/** `device` is what the app uses instead of what it should. */
function wrongText(program, device) {
  const name = PROGRAMS[program];
  switch (program) {
    case 'voicemod': return `Voicemod listens to ${quoted(device)}. Choose your real mic there.`;
    case 'obs': return `OBS records ${quoted(device)} instead of “b3r Mix Stream”.`;
    case 'nvidia': return clear(device) === OUTPUTS[FRIENDS].cable
      ? 'Sounds for your friends are in your NVIDIA replays twice. Choose “b3r Mix Replay” as the mic there.'
      : `NVIDIA records ${quoted(device)} instead of “b3r Mix Replay”.`;
    default: return `${name} uses ${quoted(device)} as your mic, so ${program === 'roblox' ? 'players' : 'friends'} don’t hear your mix.`;
  }
}

const showApps = () => go('apps');

/** Every kind of notice, with the button that helps. */
const NOTICES = {
  loud: () => ({ text: fixProblem || 'Your mic is too loud, so your voice cracks.', button: 'Turn it down', fix: turnMicDown }),
  echo: (echo) => ({ text: echoText(echo), button: 'Turn it off', fix: () => stopEcho(echo) }),
  speakers: ({ device }) => ({
    text: fixProblem || `Windows plays new apps on ${quoted(device)}, where you can’t hear them.`, button: 'Use your headphones', fix: () => fixDefault(true),
  }),
  mic: ({ device }) => ({
    text: fixProblem || `Windows gives apps ${quoted(device)} as the mic, and nobody can hear you there.`, button: 'Use your own mic', fix: () => fixDefault(false),
  }),
  app: ({ program, uses }) => ({
    text: uses.state === 'both' ? `OBS also records ${quoted(uses.device)}, so viewers hear everything twice.` : wrongText(program, uses.device),
    button: 'Show me how', fix: showApps,
  }),
  cables: ({ why, button, steam }) => ({
    text: cableProblem || (adding ? 'Adding the cables. Windows may ask for your permission.' : why),
    button: steam ? button : 'Show me how',
    // The apps still have to choose them.
    fix: async () => { if (!steam) openSetup(2); else if (await addCables()) showApps(); },
  }),
  update: ({ version }) => ({ text: `b3r Mix ${short(version)} is ready. Your sound stops for a few seconds while it installs.`, button: 'Update now', fix: updateNow, wait: 'Later' }),
};

/** Whether news about updates can wait until b3r Mix starts the next time. */
let later = false;

/** What makes others hear the wrong thing goes first. */
function next() {
  const { notice, update, settings } = view;
  const cables = trouble();
  return [
    notice,
    cables && { kind: 'cables', ...cables },
    update.state === 'ready' && !later && { kind: 'update', ...update },
  ].find((one) => one && !settings.ignored.includes(one.key));
}

const NEWS = 'M12 4v10.5M7.5 10.5 12 15l4.5-4.5M5 19.5h14';
const picture = icon(WARNING, 20, 2);
$('notice').prepend(picture);
let notice;

onChange(() => {
  if (screen !== 'mixer') return;
  notice = next();
  // The red one is more important.
  $('notice').hidden = !notice || view.micLost;
  if (!notice) return;
  const { text, button, wait = 'Ignore' } = NOTICES[notice.kind](notice);
  setText($('notice-text'), text);
  setText($('notice-fix'), button);
  setText($('notice-ignore'), wait);
  $('notice-fix').disabled = adding;
  $('notice-more').hidden = notice.kind !== 'update';
  redrawIcon(picture, notice.kind === 'update' ? NEWS : WARNING);
});
$('notice-fix').addEventListener('click', () => NOTICES[notice.kind](notice).fix());
$('notice-more').addEventListener('click', showNews);
$('notice-ignore').addEventListener('click', () => {
  if (notice.key) return act({ type: 'ignoreWarning', key: notice.key });
  later = true;
  redraw();
});
