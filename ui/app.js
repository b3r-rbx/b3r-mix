// Starts everything, and holds what is around the screens.

import './background.js';
import { $, el, icon, set, setText } from './dom.js';
import './guide.js';
import { ICONS } from './known.js';
import { closeMenu, refreshMenu } from './menu.js';
import { chooseMic, showMixerLevels } from './mixer.js';
import { tellNews } from './news.js';
import './notice.js';
import './settings.js';
import { openSetup, showSetupLevels } from './setup.js';
import { act, findPrograms, go, hear, invoke, onChange, screen, show, view } from './state.js';
import { showTrial } from './trial.js';
import './updates.js';
import { showVoiceLevels } from './voice.js';

const SCREENS = [
  ['mixer', 'Mixer', 'M5 4v7M5 15v5M12 4v3M12 11v9M19 4v10M19 18v2M2.5 13h5M9.5 9h5M16.5 16h5'],
  ['voice', 'Voice', ICONS.mic],
  ['apps', 'Apps', 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z'],
  ['settings', 'Settings', 'M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M18.7 5.3l-2.1 2.1M7.4 16.6l-2.1 2.1'],
];
const tabs = SCREENS.map(([id, name, shape]) => {
  const dot = el('span', { className: 'dot', hidden: true, role: 'img' });
  const node = el('button', { onclick: () => go(id) }, icon(shape, 22, 1.8), el('span', {}, name), dot);
  $('rail').append(node);
  return { id, node, dot };
});

/** What a dot next to the name of a screen says, if there is one. */
const NEWS = {
  apps: () => view.notice && 'Needs a change',
  settings: () => view.update.state === 'ready' && 'Update ready',
};

let shown;
onChange(() => {
  if (shown !== screen) {
    closeMenu();
    shown = screen;
    scrollTo(0, 0);
  }
  $('shell').hidden = screen === 'setup';
  $('setup').hidden = screen !== 'setup';
  for (const { id, node, dot } of tabs) {
    $(id).hidden = screen !== id;
    set(node, 'aria-current', screen === id ? 'page' : 'false');
    const news = NEWS[id]?.();
    dot.hidden = !news;
    if (news) set(dot, 'aria-label', news);
  }

  $('lost').hidden = !view.micLost;
  // Set only when needed, because screen readers announce every change.
  if (!view.micLost) return;
  const [now, other] = view.settings.source === 'main' ? ['main', 'backup'] : ['backup', 'main'];
  setText($('lost-text'), `Your ${now} mic stopped, so nobody can hear you.`);
  setText($('lost-fix'), view.hasSpareMic ? `Use ${other} mic` : 'Choose another mic');
});
onChange(refreshMenu);
$('lost-fix').addEventListener('click', () => {
  if (!view.hasSpareMic) return chooseMic();
  act({ type: 'useMic', mic: view.settings.source === 'main' ? 'backup' : 'main' });
});

const calm = matchMedia('(prefers-reduced-motion: reduce)');
async function listenToLevels() {
  try {
    hear(await invoke('meters'));
    showMixerLevels();
    showVoiceLevels();
    showSetupLevels();
    showTrial();
  } finally {
    // Stops by itself while the window is hidden, when nobody sees the meters.
    setTimeout(() => requestAnimationFrame(listenToLevels), calm.matches ? 400 : 40);
  }
}

// Names can be pasted with a right-click.
document.addEventListener('contextmenu', (event) => { if (event.target.type !== 'text') event.preventDefault(); });
// Listens before it asks, so that no change gets lost in between.
let early;
await window.__TAURI__.event.listen('view', ({ payload }) => { if (view) show(payload); else early = payload; });
show(await invoke('load'));
if (early) show(early);
if (!view.settings.ready) openSetup();
else findPrograms();
tellNews();
listenToLevels();
