// New versions of b3r Mix.

import { $, setText } from './dom.js';
import { go, onChange, redraw, run, invoke, screen, view } from './state.js';

let busy = false;
let problem = '';

/** Runs a command that has to do with updates, and says so if it doesn't work. */
async function attempt(command) {
  busy = true;
  problem = '';
  redraw();
  try {
    await command();
  } catch (error) {
    problem = String(error);
  } finally {
    busy = false;
    redraw();
  }
}

export async function updateNow() {
  await attempt(() => invoke('update_now'));
  // It worked if b3r Mix is gone by now.
  if (problem) go('settings');
}
$('update-now').addEventListener('click', updateNow);
$('look-now').addEventListener('click', () => attempt(() => run('look_for_update')));

/** 1.0.0 is called 1.0. */
export const short = (version) => version.replace(/^(\d+\.\d+)\.0$/, '$1');

onChange(() => {
  if (screen !== 'settings') return;
  const { version, update: { state, reason, version: newer } } = view;
  const have = `You have version ${short(version)}.`;
  setText($('update-text'), {
    waiting: `${have} b3r Mix is looking for a newer one.`,
    newest: `You have the newest version, ${short(version)}.`,
    ready: `Version ${short(newer ?? '')} is ready. Your sound stops for a few seconds while it installs.`,
    failed: `${have} ${reason}`,
  }[state]);
  setText($('update-problem'), problem);
  $('update-now').hidden = state !== 'ready';
  setText($('whats-new'), state === 'ready' ? `What’s new in ${short(newer)}` : 'What’s new');
  setText($('look-now'), busy && state !== 'ready' ? 'Looking' : 'Look now');
  $('update-now').disabled = $('look-now').disabled = busy;
});
