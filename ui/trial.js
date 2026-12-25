// Records a few seconds of what others get and plays them, to check a mix before it counts.
// Clear voice does the same with your voice alone, and sets the effects that suit it.

import { $, CROSS, icon, meter, segments, setText } from './dom.js';
import { OUTPUTS, YOU, act, heard, invoke, run, view } from './state.js';

const CRACKED = 'Your mic itself is too loud, so your voice cracks. Turn it down, and b3r Mix records you again.';
const TEXTS = {
  stream: {
    title: 'Test your stream',
    recording: 'Talk now, with a game or music on. This records 5 seconds of what viewers get.',
    playing: 'This is what viewers hear.',
    good: 'That worked, and the volume is good.',
    quiet: 'It works, but it’s very quiet. Turn up the faders for Stream.',
    silent: 'Nothing came through. Turn on a channel for Stream and make some sound.',
    loud: 'It works, but some parts are too loud. Turn down the loudest faders for Stream.',
  },
  voice: {
    title: 'Test your voice chat',
    recording: 'Talk now. This records 5 seconds of what your friends get.',
    playing: 'This is what your friends hear.',
    good: 'That worked, and the volume is good.',
    quiet: 'It works, but you’re very quiet. Turn up Mic for Friends.',
    silent: 'Nothing came through. Check that Mic is on for Friends, and that your mic isn’t muted.',
    loud: 'It works, but you’re too loud at times. Turn down Mic for Friends.',
  },
  replay: {
    title: 'Test your voice',
    recording: 'Talk now. This records 5 seconds of your voice, the way your replays get it.',
    playing: 'This is how you sound there.',
    good: 'That worked, and the volume is good.',
    quiet: 'It works, but you’re very quiet. Turn up the volume boost of the compressor.',
    silent: 'Nothing came through. Check your mic, and that it isn’t muted.',
    loud: 'It works, but you’re too loud at times. Turn down the volume boost of the compressor.',
  },
  clear: {
    title: 'Clear voice',
    recording: 'Talk now, the way you always do. After 5 seconds, b3r Mix sets the effects for your voice.',
    playing: 'Done. This is how others hear you now. You can still change each effect while you listen.',
    good: 'Done. The effects are set for your voice, and you can still change each of them.',
    quiet: 'Done, but you’re still very quiet. Turn your mic up in Windows, or move closer to it.',
    silent: 'Nothing came through, so everything stays as it was. Check that your mic is turned on.',
    loud: 'Done. You’re quite loud now. If that is too much, turn down the volume boost of the compressor.',
  },
  compare: {
    title: 'Before and after',
    recording: 'Talk now, the way you always do. This records 5 seconds.',
    playing: 'This is you, over and over. Change the effects while you listen.',
    good: 'That’s it. Record again to listen once more.',
    quiet: 'You’re very quiet. Press “Clear voice”, or turn your mic up in Windows.',
    silent: 'Nothing came through. Check that your mic is turned on.',
    loud: 'You’re too loud at times. Turn down the volume boost of the compressor.',
  },
};

const progress = meter();
$('trial-text').after(progress.node);
$('close-trial').append(icon(CROSS, 18, 2));

/**
 * What is tested, whether that began, why it isn't possible, if it isn't, and the effects from
 * before, once there are new ones.
 */
let testing = null;

export const startTrial = (o) => start(OUTPUTS[o].slot);
export const clearVoice = () => start('clear');
export const compareVoice = () => start('compare');
const isVoice = () => ['clear', 'compare'].includes(testing.slot);

async function start(slot) {
  const mine = testing = { slot, began: false, problem: '', before: null, plain: false };
  setText($('trial-title'), TEXTS[slot].title);
  setText($('again'), isVoice() ? 'Record again' : 'Test again');
  showTrial();
  try {
    await invoke('try_out', { mix: isVoice() ? null : slot, tune: slot === 'clear' });
    mine.began = true;
  } catch (error) {
    mine.problem = String(error);
    showTrial();
  }
}

function stop() {
  if (!testing) return;
  testing = null;
  showTrial();
  invoke('stop_trial');
}
const showSides = segments($('compare-with'), (plain) => {
  testing.plain = plain;
  invoke('play_plain', { plain });
  showTrial();
});
$('again').addEventListener('click', () => start(testing.slot));
$('undo-voice').addEventListener('click', () => { act({ type: 'setEffects', ...testing.before }); stop(); });
$('mic-down').addEventListener('click', async () => {
  const mine = testing;
  try {
    await run('turn_mic_down');
    if (testing === mine) start(mine.slot);
  } catch (error) {
    mine.problem = String(error);
    showTrial();
  }
});
$('close-trial').addEventListener('click', stop);
addEventListener('keydown', (event) => { if (event.key === 'Escape' && !event.defaultPrevented) stop(); });

export function showTrial() {
  $('trial').hidden = !testing;
  if (!testing) return;
  const texts = TEXTS[testing.slot];
  // Before it began, this is still about the last one.
  const { state = 'recording', done = 0, verdict, reason, effects } = (testing.began && heard?.trial) || {};
  if (effects && !testing.before) {
    const [mic, better] = effects;
    testing.before = { mic, effects: view.settings.effects[mic] };
    act({ type: 'setEffects', mic, effects: better });
  }
  const cracked = verdict === 'cracked';
  const loops = isVoice() && state === 'playing';
  const over = !!testing.problem || loops || ['finished', 'failed'].includes(state);
  const unheard = state === 'playing' && view.status.outputs[YOU].state !== 'running';
  setText($('trial-text'), testing.problem || (cracked && (over || state === 'finished') ? CRACKED : state === 'finished' ? texts[verdict]
    : state === 'failed' ? reason
      : unheard ? 'To hear it, choose your headphones under You in the mixer.' : texts[state]));
  $('trial').classList.toggle('playing', state === 'playing');
  progress.node.hidden = over && !loops;
  progress.show(done);
  $('again').hidden = !over;
  $('again').classList.toggle('main', !cracked && !loops);
  $('compare-with').hidden = !loops;
  if (loops) showSides([[false, 'With effects'], [true, 'Without']], testing.plain);
  $('mic-down').hidden = !over || !cracked;
  $('undo-voice').hidden = !over || !testing.before;
}
