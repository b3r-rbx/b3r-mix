//! Turns the five inputs into the three mixes, one 5 ms block at a time.

use crate::dsp::cleanup::CleanupChain;
use crate::dsp::duck::{Ducker, VoiceDetector};
use crate::dsp::limiter::Limiter;
use crate::model::{
    MicSource, Settings, CHANNELS, DISCORD, DISCORD_MIX, GAME, HEADPHONES, MIC, MIXES, MUSIC, STREAM,
};
use crate::{peak, Frame, BLOCK};

pub const INPUTS: usize = 5;
pub type Block = [Frame; BLOCK];
pub const SILENCE: Block = [[0.0; 2]; BLOCK];

/// Blocks in which one mic fades into the other.
const SWITCH_BLOCKS: f32 = 3.0;

/// The loudest sample of each thing in one block, where 1.0 is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub inputs: [f32; INPUTS],
    pub channels: [f32; CHANNELS],
    /// Before the limiter, so values over 1.0 mean the mix is too loud.
    pub mixes: [f32; MIXES],
    pub ducked: bool,
    /// How far the music is lowered, where 1.0 is not at all.
    pub duck_gain: f32,
}

pub struct Mixer {
    chains: [CleanupChain; 2],
    /// 0 is Voicemod, 1 is the backup mic.
    source: f32,
    voice: VoiceDetector,
    ducker: Ducker,
    duck_gain: f32,
    gains: [[f32; MIXES]; CHANNELS],
    limiters: [Limiter; MIXES],
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            chains: Default::default(),
            source: 0.0,
            voice: VoiceDetector::default(),
            ducker: Ducker::default(),
            duck_gain: 1.0,
            gains: [[0.0; MIXES]; CHANNELS],
            limiters: Default::default(),
        }
    }
}

/// How a 0 to 100 volume sounds. Squared, because hearing isn't linear: 50 sounds
/// about half as loud, where a plain half would still sound loud.
pub fn volume_gain(volume: u8) -> f32 {
    (volume as f32 / 100.0).powi(2)
}

impl Mixer {
    /// `inputs` is in the order of [`crate::model::InputSlot::ALL`].
    pub fn process(
        &mut self,
        inputs: &[Block; INPUTS],
        settings: &Settings,
        outputs: &mut [Block; MIXES],
    ) -> Levels {
        let mut levels = Levels { inputs: std::array::from_fn(|i| peak(&inputs[i])), ..Levels::default() };

        let mic = self.mic(&inputs[0], &inputs[1], settings);
        let mic_heard = !settings.muted[MIC]
            && (settings.live.mix[MIC][STREAM].on || settings.live.mix[MIC][DISCORD_MIX].on);
        let talking = self.voice.process(&mic) && mic_heard && settings.duck.on;
        let duck_from = self.duck_gain;
        self.duck_gain = self.ducker.next(talking, volume_gain(settings.duck.to));
        levels.ducked = self.ducker.is_low();
        levels.duck_gain = self.duck_gain;

        let mut music = inputs[4];
        ramp(&mut music, duck_from, self.duck_gain);

        let channels: [&Block; CHANNELS] = {
            let mut c = [&SILENCE; CHANNELS];
            c[MIC] = &mic;
            c[GAME] = &inputs[2];
            c[DISCORD] = &inputs[3];
            c[MUSIC] = &music;
            c
        };
        levels.channels = channels.map(|c| peak(c));

        for (m, out) in outputs.iter_mut().enumerate() {
            *out = SILENCE;
            // Part of what you hear, but it gets to the headphones without b3r Mix.
            let mut straight = SILENCE;
            for (c, channel) in channels.iter().enumerate() {
                let cell = settings.live.mix[c][m];
                let target = if cell.on && !settings.muted[c] { volume_gain(cell.vol) } else { 0.0 };
                let from = std::mem::replace(&mut self.gains[c][m], target);
                let to = if m == HEADPHONES && settings.plays_itself(c) { &mut straight } else { &mut *out };
                add(to, channel, from, target);
            }
            add(&mut straight, out, 1.0, 1.0);
            levels.mixes[m] = peak(&straight);
            self.limiters[m].process(out);
        }
        levels
    }

    /// The chosen mic, cleaned up. The other one costs nothing while unused.
    fn mic(&mut self, voicemod: &Block, backup: &Block, settings: &Settings) -> Block {
        let target = match settings.source {
            MicSource::Voicemod => 0.0,
            MicSource::Backup => 1.0,
        };
        let from = self.source;
        self.source += (target - from).clamp(-1.0 / SWITCH_BLOCKS, 1.0 / SWITCH_BLOCKS);

        let mut out = SILENCE;
        let sides = [
            (voicemod, MicSource::Voicemod, 1.0 - from, 1.0 - self.source),
            (backup, MicSource::Backup, from, self.source),
        ];
        for (chain, (input, source, from, to)) in self.chains.iter_mut().zip(sides) {
            if from == 0.0 && to == 0.0 {
                chain.reset();
                continue;
            }
            let mut block = *input;
            chain.process(&mut block, settings.live.clean.get(source));
            add(&mut out, &block, from, to);
        }
        out
    }
}

fn step(from: f32, to: f32) -> impl Fn(usize) -> f32 {
    let each = (to - from) / BLOCK as f32;
    move |n| if from == to { to } else { from + each * (n + 1) as f32 }
}

fn ramp(block: &mut Block, from: f32, to: f32) {
    let gain = step(from, to);
    for (n, frame) in block.iter_mut().enumerate() {
        *frame = frame.map(|s| s * gain(n));
    }
}

fn add(out: &mut Block, input: &Block, from: f32, to: f32) {
    if from == 0.0 && to == 0.0 {
        return;
    }
    let gain = step(from, to);
    for (n, (o, i)) in out.iter_mut().zip(input).enumerate() {
        let g = gain(n);
        o[0] += i[0] * g;
        o[1] += i[1] * g;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Cell, Duck, Input, InputSlot};

    /// Runs with a constant value on each input, which makes it easy to see what
    /// went where, and returns the end of the last block.
    fn run(
        mixer: &mut Mixer,
        settings: &Settings,
        inputs: [f32; INPUTS],
        blocks: usize,
    ) -> ([f32; MIXES], Levels) {
        let inputs = inputs.map(|v| [[v, v]; BLOCK]);
        let mut outputs = [SILENCE; MIXES];
        let mut levels = Levels::default();
        for _ in 0..blocks {
            levels = mixer.process(&inputs, settings, &mut outputs);
        }
        (outputs.map(|o| o[BLOCK - 1][0]), levels)
    }

    fn no_duck() -> Settings {
        Settings { duck: Duck { on: false, to: 35 }, ..Settings::default() }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn each_mix_gets_only_what_is_switched_on() {
        let s = no_duck();
        // Streaming: the mic goes to the stream and Discord, but not to you.
        let (out, _) = run(&mut Mixer::default(), &s, [0.1, 0.0, 0.0, 0.0, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.0) && close(out[STREAM], 0.081) && close(out[DISCORD_MIX], 0.081));
        // Friends never hear themselves.
        let (out, _) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.0, 0.1, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.05625) && close(out[STREAM], 0.036) && close(out[DISCORD_MIX], 0.0));
        // Everything adds up.
        let (out, _) = run(&mut Mixer::default(), &s, [0.1; INPUTS], 5);
        assert!(close(out[STREAM], 0.081 + 0.036 + 0.036 + 0.00625));
    }

    #[test]
    fn an_app_that_plays_to_you_itself_is_left_out_of_the_headphones() {
        let mut s = no_duck();
        s.apply(Action::SetInput { slot: InputSlot::Game, input: Input::Others });
        s.apply(Action::SetCell { channel: GAME, output: HEADPHONES, cell: Cell { on: true, vol: 100 } });
        let (out, levels) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.1, 0.1, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.05625), "only Discord, which isn't an app here");
        assert!(close(levels.mixes[HEADPHONES], 0.15625), "but the meter shows all you hear");
        assert!(close(out[STREAM], 0.036 + 0.036));
    }

    #[test]
    fn mute_silences_a_channel_everywhere() {
        let mut s = no_duck();
        s.apply(Action::ToggleMute { channel: GAME });
        let (out, levels) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.5, 0.0, 0.0], 5);
        assert_eq!(out, [0.0; MIXES]);
        assert_eq!(levels.channels[GAME], 0.5, "its own meter still moves");
    }

    #[test]
    fn switching_to_the_backup_mic_leaves_voicemod_behind() {
        let mut s = no_duck();
        s.live.clean.backup.noise.on = false;
        let mut mixer = Mixer::default();
        run(&mut mixer, &s, [0.5, 0.1, 0.0, 0.0, 0.0], 5);
        s.apply(Action::SetSource { source: MicSource::Backup });
        let (out, _) = run(&mut mixer, &s, [0.5, 0.1, 0.0, 0.0, 0.0], 5);
        assert!(close(out[STREAM], 0.081));
    }

    #[test]
    fn music_drops_while_talking_and_returns() {
        let s = Settings::default();
        let mut mixer = Mixer::default();
        let mut inputs = [SILENCE; INPUTS];
        inputs[4] = [[0.4, 0.4]; BLOCK];
        let mut outputs = [SILENCE; MIXES];
        let mut hear = |mixer: &mut Mixer, voice: f32, blocks: usize, s: &Settings| {
            for (n, frame) in inputs[0].iter_mut().enumerate() {
                *frame = [(n as f32 * 0.2).sin() * voice; 2];
            }
            let mut levels = Levels::default();
            for _ in 0..blocks {
                levels = mixer.process(&inputs, s, &mut outputs);
            }
            (outputs[HEADPHONES][BLOCK - 1][0], levels.ducked)
        };
        let normal = 0.4 * volume_gain(45);
        assert_eq!(hear(&mut mixer, 0.0, 50, &s), (normal, false));
        let (talking, ducked) = hear(&mut mixer, 0.3, 50, &s);
        assert!(ducked && close(talking, normal * volume_gain(35)));
        let (after, ducked) = hear(&mut mixer, 0.0, 400, &s);
        assert!(!ducked && close(after, normal));

        // Nobody hears a muted mic, so the music stays up.
        let mut muted = s.clone();
        muted.apply(Action::ToggleMute { channel: MIC });
        assert!(!hear(&mut mixer, 0.3, 200, &muted).1);
    }

    #[test]
    fn too_loud_is_reported_but_never_leaves_the_mixer() {
        let mut s = no_duck();
        for channel in 0..CHANNELS {
            s.apply(Action::SetCell { channel, output: STREAM, cell: Cell { on: true, vol: 100 } });
        }
        let (out, levels) = run(&mut Mixer::default(), &s, [0.7; INPUTS], 20);
        assert!(levels.mixes[STREAM] > 2.5);
        assert!(out[STREAM] <= 0.981);
    }

    #[test]
    fn volume_changes_glide() {
        let mut s = no_duck();
        let mut mixer = Mixer::default();
        run(&mut mixer, &s, [0.0, 0.0, 0.5, 0.0, 0.0], 5);
        s.apply(Action::SetCell { channel: GAME, output: HEADPHONES, cell: Cell { on: false, vol: 80 } });
        let inputs = [0.0, 0.0, 0.5, 0.0, 0.0].map(|v| [[v, v]; BLOCK]);
        let mut outputs = [SILENCE; MIXES];
        mixer.process(&inputs, &s, &mut outputs);
        let jump = outputs[HEADPHONES].windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.002, "jumped by {jump}");
        assert_eq!(outputs[HEADPHONES][BLOCK - 1][0], 0.0);
    }
}
