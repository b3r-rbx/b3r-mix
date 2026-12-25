// Records a few seconds of what others get and plays them, to check a mix before it counts.

import { $, CROSS, icon, meter, setText } from './dom.js';
import { OUTPUTS, YOU, heard, invoke, view } from './state.js';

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
};

const progress = meter();
$('trial-text').after(progress.node);
$('close-trial').append(icon(CROSS, 18, 2));

/** The mix that is tested, whether that began, and why it isn't possible, if it isn't. */
let testing = null;

export async function startTrial(o) {
  const mine = testing = { slot: OUTPUTS[o].slot, began: false, problem: '' };
  setText($('trial-title'), TEXTS[mine.slot].title);
  showTrial();
  try {
    await invoke('try_out', { mix: mine.slot });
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
$('again').addEventListener('click', () => startTrial(OUTPUTS.findIndex(({ slot }) => slot === testing.slot)));
$('close-trial').addEventListener('click', stop);
addEventListener('keydown', (event) => { if (event.key === 'Escape' && !event.defaultPrevented) stop(); });

export function showTrial() {
  $('trial').hidden = !testing;
  if (!testing) return;
  const texts = TEXTS[testing.slot];
  // Before it began, this is still about the last one.
  const { state = 'recording', done = 0, verdict, reason } = (testing.began && heard?.trial) || {};
  const over = !!testing.problem || ['finished', 'failed'].includes(state);
  const unheard = state === 'playing' && view.status.outputs[YOU].state !== 'running';
  setText($('trial-text'), testing.problem || (state === 'finished' ? texts[verdict]
    : state === 'failed' ? reason
      : unheard ? 'To hear it, choose your headphones under You in the mixer.' : texts[state]));
  $('trial').classList.toggle('playing', state === 'playing');
  progress.node.hidden = over;
  progress.show(done);
  $('again').hidden = !over;
}
