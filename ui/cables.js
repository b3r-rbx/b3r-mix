// b3r Mix's own cables to other apps.

import { USES } from './controls.js';
import { isOwnCable, listed } from './known.js';
import { OUTPUTS, isUsed, redraw, run, view } from './state.js';

/** Whether Windows is adding them right now, and why that didn't work the last time. */
export let adding = false;
export let problem = '';

export async function addCables() {
  adding = true;
  problem = '';
  redraw();
  try {
    await run('add_cables');
    return true;
  } catch (error) {
    problem = String(error);
    return false;
  } finally {
    adding = false;
    redraw();
  }
}

/** The outputs that go into a cable, as long as somebody needs them. */
export const cabled = () => USES.map(({ slot }) => OUTPUTS.find((output) => output.slot === slot)).filter(isUsed);
/** missing, outdated or ready. Nothing until b3r Mix looked. */
export const stateOf = ({ slot }) => view.cables?.[slot];
export const allReady = () => cabled().every((output) => stateOf(output) === 'ready');

/** The ones in this state that would be used if they were ready. */
export const inState = (state) => cabled().filter((output) => {
  const chosen = view.settings.outputs[OUTPUTS.indexOf(output)];
  return stateOf(output) === state && (!chosen || isOwnCable(chosen));
});

/** What is wrong with the cables, if anything is, and what helps. */
export function trouble() {
  const missing = inState('missing'), outdated = inState('outdated');
  if (!missing.length && !outdated.length) return null;
  const key = `cables ${[...missing, ...outdated].map(({ slot }) => slot).join(' ')}`;
  const which = missing.length === 1 ? 'the cable' : 'the cables';
  const why = !missing.length ? 'Your cables need an update, so that other apps show clear names for them.'
    : missing.length > 1 ? 'Your cables aren’t there yet, so other apps can’t get your mixes.'
      : `“${missing[0].cable}” isn’t there yet, so ${{ stream: 'streaming apps can’t get your mix', voice: 'voice chats can’t get your mix', replay: 'clip recorders can’t get your voice' }[missing[0].slot]}.`;
  return { key, why, button: missing.length ? `Add ${which}` : 'Update the cables', steam: view.cables.steam };
}

export const names = () => listed(cabled().map(({ cable }) => cable));
