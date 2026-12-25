//! Turns the inputs into the outputs, one 2.5 ms block at a time.

use crate::dsp::cleanup::CleanupChain;
use crate::dsp::duck::{Ducker, VoiceDetector};
use crate::dsp::limiter::Limiter;
use crate::model::{MicSource, Settings, CHANNELS, HEADPHONES, INPUTS, MIC, OUTPUTS, REPLAY, STREAM, VOICE};
use crate::{peak, Frame, BLOCK};

pub type Block = [Frame; BLOCK];
pub const SILENCE: Block = [[0.0; 2]; BLOCK];

/// The most a volume or a switch between mics moves per block. All the way takes 10 ms,
/// which doesn't click.
const GLIDE: f32 = 0.25;

/// The loudest sample of each thing in one block, where 1.0 is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub inputs: [f32; INPUTS],
    pub channels: [f32; CHANNELS],
    /// Before the limiter, so values over 1.0 mean it's too loud.
    pub outputs: [f32; OUTPUTS],
    pub ducked: bool,
    /// How far the chosen channels are lowered, where 1.0 is not at all.
    pub duck_gain: f32,
}

/// What is true for the mic just now.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// Whether it goes without its effects.
    pub bypass: bool,
    /// Whether anybody can hear it. A key can decide that.
    pub open: bool,
}

pub struct Mixer {
    chains: [CleanupChain; 2],
    /// 0 is the main mic, 1 is the backup mic.
    source: f32,
    /// How far the mic is open, from 0 to 1.
    open: f32,
    voice: VoiceDetector,
    ducker: Ducker,
    gains: [[f32; OUTPUTS]; CHANNELS],
    limiters: [Limiter; OUTPUTS],
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            chains: Default::default(),
            source: 0.0,
            open: 0.0,
            voice: VoiceDetector::default(),
            ducker: Ducker::default(),
            gains: [[0.0; OUTPUTS]; CHANNELS],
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
    /// `inputs` is in the order of [`Settings::inputs`]. `for_you` is only heard in the
    /// headphones.
    pub fn process(
        &mut self,
        inputs: &[Block; INPUTS],
        for_you: &Block,
        settings: &Settings,
        now: Moment,
        outputs: &mut [Block; OUTPUTS],
    ) -> Levels {
        let mut levels = Levels { inputs: std::array::from_fn(|i| peak(&inputs[i])), ..Levels::default() };

        let mic = self.mic(&inputs[0], &inputs[1], settings, now);
        let mic_heard = [STREAM, VOICE, REPLAY].iter().any(|output| settings.volume(MIC, *output).is_some());
        let talking = self.voice.process(&mic) && mic_heard && settings.duck.on;
        levels.duck_gain = self.ducker.next(talking, volume_gain(settings.duck.to));
        levels.ducked = self.ducker.is_low();
        let lowered = |c: usize| if settings.duck.channels.contains(&c) { levels.duck_gain } else { 1.0 };

        let channels: [&Block; CHANNELS] =
            std::array::from_fn(|c| if c == MIC { &mic } else { &inputs[c + 1] });
        levels.channels = std::array::from_fn(|c| peak(channels[c]) * lowered(c));

        for (o, out) in outputs.iter_mut().enumerate() {
            *out = if o == HEADPHONES { *for_you } else { SILENCE };
            // Part of what you hear, but it gets to the headphones without b3r Mix.
            let mut straight = SILENCE;
            for (c, channel) in channels.iter().enumerate() {
                let from = self.gains[c][o];
                let wanted = settings.volume(c, o).map_or(0.0, |volume| volume_gain(volume) * lowered(c));
                let gain = glide(from, wanted);
                self.gains[c][o] = gain;
                let to = if o == HEADPHONES && settings.plays_itself(c) { &mut straight } else { &mut *out };
                add(to, channel, from, gain);
            }
            add(&mut straight, out, 1.0, 1.0);
            levels.outputs[o] = peak(&straight);
            self.limiters[o].process(out);
        }
        levels
    }

    /// The chosen mic with its effects. The other one costs nothing while unused.
    fn mic(&mut self, main: &Block, backup: &Block, settings: &Settings, now: Moment) -> Block {
        let target = match settings.source {
            MicSource::Main => 0.0,
            MicSource::Backup => 1.0,
        };
        let from = self.source;
        self.source = glide(from, target);
        let was_open = self.open;
        self.open = glide(was_open, if now.open { 1.0 } else { 0.0 });

        let mut out = SILENCE;
        let sides = [
            (main, MicSource::Main, 1.0 - from, 1.0 - self.source),
            (backup, MicSource::Backup, from, self.source),
        ];
        for (chain, (input, source, from, to)) in self.chains.iter_mut().zip(sides) {
            if from == 0.0 && to == 0.0 {
                chain.reset();
                continue;
            }
            let mut block = *input;
            chain.process(&mut block, settings.effects.get(source), now.bypass && source == settings.source);
            add(&mut out, &block, from * was_open, to * self.open);
        }
        out
    }
}

/// Where a volume gets to within one block on its way to `target`.
fn glide(from: f32, target: f32) -> f32 {
    from + (target - from).clamp(-GLIDE, GLIDE)
}

fn step(from: f32, to: f32) -> impl Fn(usize) -> f32 {
    let each = (to - from) / BLOCK as f32;
    move |n| if from == to { to } else { from + each * (n + 1) as f32 }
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
    use crate::model::{Action, Cell, DeviceRef, Duck, Gate, Input, OutputSlot, BROWSER, CHAT, GAME, MUSIC};
    use crate::SAMPLE_RATE;

    const NOW: Moment = Moment { bypass: false, open: true };

    /// The mics and the usual channels, without the empty places.
    type Usual = [f32; 6];

    /// Runs with a constant value on each input, which makes it easy to see what
    /// went where, and returns the end of the last block.
    fn run(mixer: &mut Mixer, settings: &Settings, heard: Usual, blocks: usize) -> ([f32; OUTPUTS], Levels) {
        let mut inputs = [SILENCE; INPUTS];
        inputs.iter_mut().zip(heard).for_each(|(input, v)| *input = [[v, v]; BLOCK]);
        let mut outputs = [SILENCE; OUTPUTS];
        let mut levels = Levels::default();
        for _ in 0..blocks {
            levels = mixer.process(&inputs, &SILENCE, settings, NOW, &mut outputs);
        }
        (outputs.map(|o| o[BLOCK - 1][0]), levels)
    }

    /// Everything comes from devices, so that it all goes through the mixer.
    fn settings() -> Settings {
        let mut s = Settings::default();
        s.apply(Action::FinishSetup);
        s.channels.iter_mut().for_each(|channel| channel.from = Input::None);
        s
    }

    fn no_duck() -> Settings {
        let mut s = settings();
        s.duck.on = false;
        s
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn each_mix_gets_only_what_is_switched_on() {
        let s = no_duck();
        // Streaming: the mic goes to the stream and to friends, but not to you.
        let (out, _) = run(&mut Mixer::default(), &s, [0.1, 0.0, 0.0, 0.0, 0.0, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.0) && close(out[STREAM], 0.081) && close(out[VOICE], 0.081));
        // Friends never hear themselves.
        let (out, _) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.0, 0.1, 0.0, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.05625) && close(out[STREAM], 0.036) && close(out[VOICE], 0.0));
        // Everything adds up.
        let (out, _) = run(&mut Mixer::default(), &s, [0.1; 6], 5);
        assert!(close(out[STREAM], 0.081 + 0.036 + 0.036 + 0.00625 + 0.036));
    }

    #[test]
    fn a_mix_that_nobody_needs_stays_silent() {
        let mut s = no_duck();
        s.apply(Action::SetUse { slot: OutputSlot::Stream, on: false });
        let (out, levels) = run(&mut Mixer::default(), &s, [0.1; 6], 5);
        assert_eq!((out[STREAM], levels.outputs[STREAM]), (0.0, 0.0));
        assert!(close(out[VOICE], 0.081));
    }

    #[test]
    fn channels_can_come_and_go() {
        let mut s = no_duck();
        let mut mixer = Mixer::default();
        s.apply(Action::RemoveChannel { id: GAME });
        s.apply(Action::RemoveChannel { id: MUSIC });
        s.apply(Action::AddChannel { name: "New".into(), from: Input::None, like: None });
        s.apply(Action::SetCell { channel: GAME, output: VOICE, cell: Cell { on: true, vol: 100 } });
        let (out, _) = run(&mut mixer, &s, [0.0, 0.0, 0.1, 0.0, 0.2, 0.0], 5);
        assert!(
            close(out[HEADPHONES], 0.064) && close(out[VOICE], 0.1) && close(out[STREAM], 0.0),
            "{out:?}"
        );
    }

    #[test]
    fn an_app_that_plays_to_you_itself_is_left_out_of_the_headphones() {
        let mut s = no_duck();
        s.apply(Action::SetFrom { id: GAME, from: Input::Others });
        s.apply(Action::SetCell { channel: GAME, output: HEADPHONES, cell: Cell { on: true, vol: 100 } });
        let (out, levels) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.1, 0.1, 0.0, 0.0], 5);
        assert!(close(out[HEADPHONES], 0.05625), "only the chat, which isn't an app here");
        assert!(close(levels.outputs[HEADPHONES], 0.15625), "but the meter shows all you hear");
        assert!(close(out[STREAM], 0.036 + 0.036));
    }

    #[test]
    fn replays_get_the_voice_that_friends_hear_and_nothing_else() {
        let mut s = no_duck();
        for channel in GAME..=BROWSER {
            s.apply(Action::SetCell { channel, output: VOICE, cell: Cell { on: true, vol: 100 } });
        }
        s.apply(Action::SetCell { channel: MIC, output: VOICE, cell: Cell { on: true, vol: 70 } });
        let (out, _) = run(&mut Mixer::default(), &s, [0.1; 6], 5);
        assert!(close(out[VOICE], 0.049 + 0.4) && close(out[REPLAY], 0.049), "{out:?}");

        // With the same effects as for friends, too.
        s.effects.main.gate = Gate { on: true, threshold_db: -10, release_ms: 50, ..Gate::default() };
        let (out, _) = run(&mut Mixer::default(), &s, [0.1; 6], 400);
        assert!(close(out[VOICE], 0.4) && close(out[REPLAY], 0.0), "{out:?}");

        s.apply(Action::ToggleMute { channel: MIC });
        let (out, _) = run(&mut Mixer::default(), &s, [0.9; 6], 5);
        assert_eq!(out[REPLAY], 0.0);
    }

    #[test]
    fn the_mic_in_use_can_go_without_its_effects() {
        let mut s = no_duck();
        s.effects.main.gate = Gate { on: true, threshold_db: -10, release_ms: 50, ..Gate::default() };
        let mut mixer = Mixer::default();
        let mut inputs = [SILENCE; INPUTS];
        inputs[0] = [[0.1; 2]; BLOCK];
        let mut outputs = [SILENCE; OUTPUTS];
        let mut hear = |bypass| {
            for _ in 0..400 {
                mixer.process(&inputs, &SILENCE, &s, Moment { bypass, ..NOW }, &mut outputs);
            }
            [STREAM, VOICE, REPLAY].map(|output| outputs[output][BLOCK - 1][0])
        };
        assert!(hear(false).iter().all(|heard| close(*heard, 0.0)));
        assert!(hear(true).iter().all(|heard| close(*heard, 0.081)));
        assert!(hear(false).iter().all(|heard| close(*heard, 0.0)));
    }

    #[test]
    fn nobody_hears_a_closed_mic() {
        let s = no_duck();
        let mut mixer = Mixer::default();
        let mut inputs = [SILENCE; INPUTS];
        inputs[0] = [[0.1; 2]; BLOCK];
        let mut outputs = [SILENCE; OUTPUTS];
        let mut heard = Vec::new();
        let mut hear = |open| {
            let mut levels = Levels::default();
            for _ in 0..8 {
                levels = mixer.process(&inputs, &SILENCE, &s, Moment { open, ..NOW }, &mut outputs);
                heard.extend(outputs[VOICE]);
            }
            (outputs[VOICE][BLOCK - 1][0], levels.inputs[0], levels.channels[MIC])
        };
        assert_eq!(hear(false), (0.0, 0.1, 0.0));
        assert!(close(hear(true).0, 0.081));
        assert_eq!(hear(false).0, 0.0);
        let jump = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.001, "jumped by {jump}");
    }

    #[test]
    fn mute_silences_a_channel_everywhere() {
        let mut s = no_duck();
        s.apply(Action::ToggleMute { channel: GAME });
        let (out, levels) = run(&mut Mixer::default(), &s, [0.0, 0.0, 0.5, 0.0, 0.0, 0.0], 5);
        assert_eq!(out, [0.0; OUTPUTS]);
        assert_eq!(levels.channels[GAME], 0.5, "its own meter still moves");
    }

    #[test]
    fn switching_to_the_backup_mic_leaves_the_main_one_behind() {
        let mut s = no_duck();
        s.mics.backup = Some(DeviceRef { id: "mic".into(), name: "mic".into() });
        s.effects.backup.noise.on = false;
        let mut mixer = Mixer::default();
        run(&mut mixer, &s, [0.5, 0.1, 0.0, 0.0, 0.0, 0.0], 5);
        assert_eq!(mixer.source, 0.0);
        s.apply(Action::UseMic { mic: MicSource::Backup });
        let (out, _) = run(&mut mixer, &s, [0.5, 0.1, 0.0, 0.0, 0.0, 0.0], 5);
        assert!(close(out[STREAM], 0.081));
    }

    #[test]
    fn chosen_channels_drop_while_talking_and_return() {
        let mut s = settings();
        let mut mixer = Mixer::default();
        let mut inputs = [SILENCE; INPUTS];
        inputs[MUSIC + 1] = [[0.4, 0.4]; BLOCK];
        let mut outputs = [SILENCE; OUTPUTS];
        let mut hear = |mixer: &mut Mixer, voice: f32, blocks: usize, s: &Settings| {
            for (n, frame) in inputs[0].iter_mut().enumerate() {
                *frame = [(n as f32 * 0.2).sin() * voice; 2];
            }
            let mut levels = Levels::default();
            for _ in 0..blocks {
                levels = mixer.process(&inputs, &SILENCE, s, NOW, &mut outputs);
            }
            (outputs[HEADPHONES][BLOCK - 1][0], levels)
        };
        let a_second = SAMPLE_RATE as usize / BLOCK;
        let normal = 0.4 * volume_gain(45);
        let (before, levels) = hear(&mut mixer, 0.0, a_second / 4, &s);
        assert!(!levels.ducked && close(before, normal) && levels.channels[MUSIC] == 0.4);
        let (talking, levels) = hear(&mut mixer, 0.3, a_second / 4, &s);
        assert!(levels.ducked && close(talking, normal * volume_gain(35)));
        assert!(close(levels.channels[MUSIC], 0.4 * volume_gain(35)));
        let (after, levels) = hear(&mut mixer, 0.0, 2 * a_second, &s);
        assert!(!levels.ducked && close(after, normal));

        // Only the ones that the person chose.
        s.apply(Action::SetDuck { duck: Duck { on: true, to: 35, channels: [GAME, CHAT].into() } });
        let (chosen, levels) = hear(&mut mixer, 0.3, a_second / 4, &s);
        assert!(levels.ducked && close(chosen, normal));

        // Nobody hears a muted mic, so everything stays as it is.
        s.apply(Action::ToggleMute { channel: MIC });
        assert!(!hear(&mut mixer, 0.3, a_second, &s).1.ducked);
    }

    #[test]
    fn too_loud_is_reported_but_never_leaves_the_mixer() {
        let mut s = no_duck();
        for channel in MIC..=BROWSER {
            s.apply(Action::SetCell { channel, output: STREAM, cell: Cell { on: true, vol: 100 } });
        }
        let (out, levels) = run(&mut Mixer::default(), &s, [0.7; 6], 40);
        assert!(levels.outputs[STREAM] > 2.5);
        assert!(out[STREAM] <= 0.981);
    }

    #[test]
    fn volume_changes_glide() {
        let mut s = no_duck();
        let mut mixer = Mixer::default();
        run(&mut mixer, &s, [0.0, 0.0, 0.5, 0.0, 0.0, 0.0], 5);
        s.apply(Action::SetCell { channel: GAME, output: HEADPHONES, cell: Cell { on: false, vol: 80 } });
        let mut inputs = [SILENCE; INPUTS];
        inputs[GAME + 1] = [[0.5, 0.5]; BLOCK];
        let mut outputs = [SILENCE; OUTPUTS];
        let mut heard = Vec::new();
        for _ in 0..4 {
            mixer.process(&inputs, &SILENCE, &s, NOW, &mut outputs);
            heard.extend(outputs[HEADPHONES]);
        }
        let jump = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.0015, "jumped by {jump}");
        assert_eq!(heard[4 * BLOCK - 1][0], 0.0);
    }

    #[test]
    fn a_test_is_only_heard_in_the_headphones() {
        let mut outputs = [SILENCE; OUTPUTS];
        let recording = [[0.3; 2]; BLOCK];
        let mut mixer = Mixer::default();
        for _ in 0..2 {
            mixer.process(&[SILENCE; INPUTS], &recording, &no_duck(), NOW, &mut outputs);
        }
        assert_eq!(outputs, [recording, SILENCE, SILENCE, SILENCE]);
    }
}
