// Things that are wrong outside of b3r Mix, and that it can put right by itself.

import { FRIENDS, OUTPUTS, nameOfChannel, redraw, run, setCell, view } from './state.js';

/** Who hears what twice. `now` is false if the app isn't listening at the moment. */
export function echoText({ program, channel, now }) {
  if (program === 'nvidia') return `Your voice ${now ? 'is' : 'would be'} in your NVIDIA replays twice, because Hear myself is on.`;
  const name = nameOfChannel(view.settings.channels.find(({ id }) => id === channel) ?? {});
  return `${program === 'roblox' ? 'Other Roblox players' : 'Your friends'} ${now ? 'hear' : 'would hear'} themselves, because ${name} is on under ${OUTPUTS[FRIENDS].name}.`;
}
export const stopEcho = ({ channel, output }) => setCell(channel, output, () => ({ on: false }));

/** Why Windows kept its default device, if it did. */
export let fixProblem = '';
export async function fixDefault(playback) {
  fixProblem = '';
  try {
    await run('fix_default', { playback });
  } catch (error) {
    fixProblem = String(error);
    redraw();
  }
}
