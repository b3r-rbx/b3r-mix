//! The voice effects: noise removal, a pop filter, a gate, a de-esser, an equalizer, an
//! automatic volume and a compressor.
//!
//! Every part can be switched while sound is playing, and so can all of them at once.
//! Gains always glide to their new value, so nothing clicks.

use super::auto::AutoVolume;
use super::eq::EqState;
use super::ess::DeEsser;
use super::pop::PopFilter;
use crate::model::{Cleanup, Compressor, Gate, Noise};
use crate::{db_to_gain, frame_peak, gain_to_db, smoothing, Frame, BLOCK, SAMPLE_RATE};
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;

#[derive(Default)]
pub struct CleanupChain {
    noise: NoiseRemoval,
    pop: PopFilter,
    gate: GateState,
    ess: DeEsser,
    eq: EqState,
    auto: AutoVolume,
    comp: CompressorState,
    /// 0 is with the effects, 1 is without.
    bypass: f32,
}

impl CleanupChain {
    /// Takes up to one block. With `bypass` it stays the way it came, and the effects only
    /// keep listening, so that they fit again right away.
    pub fn process(&mut self, frames: &mut [Frame], settings: &Cleanup, bypass: bool) {
        let mut untouched = [[0.0; 2]; BLOCK];
        let untouched = &mut untouched[..frames.len()];
        self.noise.process(frames, untouched, &settings.noise);
        self.pop.process(frames, &settings.pop);
        self.gate.process(frames, &settings.gate);
        self.ess.process(frames, &settings.ess);
        self.eq.process(frames, &settings.eq);
        self.auto.process(frames, &settings.auto, bypass);
        self.comp.process(frames, &settings.comp);
        let target = if bypass { 1.0 } else { 0.0 };
        for (frame, untouched) in frames.iter_mut().zip(untouched) {
            self.bypass += (target - self.bypass).clamp(-FADE, FADE);
            blend(frame, *untouched, self.bypass);
        }
    }

    /// Forgets old sound, for a mic that hasn't been used for a while.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

const CHUNK: usize = DenoiseState::FRAME_SIZE;
/// Chunks to run before the result is heard, while the noise model settles.
const WARM_UP: usize = 3;
/// Goes all the way in 10 ms.
const FADE: f32 = 1.0 / CHUNK as f32;

/// Mixes in some of another sound, from 0 to 1.
fn blend(frame: &mut Frame, other: Frame, amount: f32) {
    for (sample, other) in frame.iter_mut().zip(other) {
        *sample += (other - *sample) * amount;
    }
}

/// RNNoise works on 10 ms chunks and answers one chunk late.
struct NoiseRemoval {
    active: Option<Box<Active>>,
    /// 0 is the untouched mic, 1 is the cleaned one.
    blend: f32,
}

struct Active {
    models: [Box<DenoiseState<'static>>; 2],
    waiting: Vec<Frame>,
    previous: Vec<Frame>,
    /// Untouched and cleaned.
    ready: VecDeque<[Frame; 2]>,
    warm_up: usize,
}

impl Default for NoiseRemoval {
    fn default() -> Self {
        Self { active: None, blend: 0.0 }
    }
}

impl NoiseRemoval {
    /// `untouched` gets the same sound at the same time, but with its noise.
    fn process(&mut self, frames: &mut [Frame], untouched: &mut [Frame], settings: &Noise) {
        untouched.copy_from_slice(frames);
        if !settings.on && self.blend == 0.0 {
            self.active = None;
            return;
        }
        let active = self.active.get_or_insert_with(|| Box::new(Active::new()));
        let strength = settings.strength as f32 / 100.0;
        for (frame, untouched) in frames.iter_mut().zip(untouched) {
            active.push(*frame, strength);
            let [late, clean] = active.ready.pop_front().unwrap_or_default();
            let target = if settings.on && active.warm_up == 0 { 1.0 } else { 0.0 };
            self.blend += (target - self.blend).clamp(-FADE, FADE);
            blend(frame, clean, self.blend);
            blend(untouched, late, self.blend);
        }
    }
}

impl Active {
    fn new() -> Self {
        Self {
            models: [DenoiseState::new(), DenoiseState::new()],
            waiting: Vec::with_capacity(CHUNK),
            previous: vec![[0.0; 2]; CHUNK],
            ready: VecDeque::from(vec![[[0.0; 2]; 2]; CHUNK - 1]),
            warm_up: WARM_UP,
        }
    }

    fn push(&mut self, frame: Frame, strength: f32) {
        self.waiting.push(frame);
        if self.waiting.len() < CHUNK {
            return;
        }
        let mut clean = [[0.0f32; CHUNK]; 2];
        // Most mics are mono, and then one side is enough work.
        let mono = self.waiting.iter().all(|f| f[0] == f[1]);
        for side in 0..if mono { 1 } else { 2 } {
            let mut input = [0.0f32; CHUNK];
            for (scaled, frame) in input.iter_mut().zip(&self.waiting) {
                *scaled = frame[side] * 32768.0;
            }
            self.models[side].process_frame(&mut clean[side], &input);
        }
        if mono {
            clean[1] = clean[0];
        }
        for (n, late) in self.previous.iter().enumerate() {
            let mut frame = *late;
            blend(&mut frame, [clean[0][n] / 32768.0, clean[1][n] / 32768.0], strength);
            self.ready.push_back([*late, frame]);
        }
        std::mem::swap(&mut self.previous, &mut self.waiting);
        self.waiting.clear();
        self.warm_up = self.warm_up.saturating_sub(1);
    }
}

/// The mic has to get this much quieter than the opening level to close again,
/// so that a voice near the limit doesn't flutter.
const GATE_SLACK_DB: f32 = 5.0;

struct GateState {
    level: f32,
    open: bool,
    hold: usize,
    gain: f32,
    fall: f32,
}

impl Default for GateState {
    fn default() -> Self {
        Self { level: 0.0, open: false, hold: 0, gain: 1.0, fall: 1.0 - smoothing(20.0) }
    }
}

impl GateState {
    fn process(&mut self, frames: &mut [Frame], settings: &Gate) {
        let opens = db_to_gain(settings.threshold_db as f32);
        let closes = db_to_gain(settings.threshold_db as f32 - GATE_SLACK_DB);
        // A third of the time gets it 95% closed by the end.
        let release = smoothing(settings.release_ms as f32 / 3.0);
        let attack = smoothing(settings.attack_ms as f32);
        let hold = SAMPLE_RATE as usize * settings.hold_ms as usize / 1000;
        for frame in frames {
            self.level = frame_peak(*frame).max(self.level * self.fall);
            if self.level > opens {
                self.open = true;
            }
            if self.level > closes && self.open {
                self.hold = hold;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.open = false;
            }
            if self.open || !settings.on {
                self.gain += (1.0 - self.gain) * attack;
            } else {
                self.gain -= self.gain * release;
            }
            frame[0] *= self.gain;
            frame[1] *= self.gain;
        }
    }
}

const KNEE_DB: f32 = 8.0;

struct CompressorState {
    reduction_db: f32,
    boost_db: f32,
    glide: f32,
}

impl Default for CompressorState {
    fn default() -> Self {
        Self { reduction_db: 0.0, boost_db: 0.0, glide: smoothing(30.0) }
    }
}

impl CompressorState {
    fn process(&mut self, frames: &mut [Frame], settings: &Compressor) {
        let amount = if settings.on { settings.amount as f32 / 100.0 } else { 0.0 };
        let boost = if settings.on { settings.boost_db as f32 } else { 0.0 };
        if !settings.on && self.reduction_db < 0.01 && self.boost_db < 0.01 {
            self.reduction_db = 0.0;
            self.boost_db = 0.0;
            return;
        }
        let threshold = -14.0 - 18.0 * amount;
        let slope = 1.0 - 1.0 / (1.0 + 6.0 * amount);
        let (attack, release) = (smoothing(settings.attack_ms as f32), smoothing(settings.release_ms as f32));
        for frame in frames {
            let over = gain_to_db(frame_peak(*frame)) - threshold;
            let wanted = slope
                * if over <= -KNEE_DB / 2.0 {
                    0.0
                } else if over >= KNEE_DB / 2.0 {
                    over
                } else {
                    (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
                };
            let speed = if wanted > self.reduction_db { attack } else { release };
            self.reduction_db += (wanted - self.reduction_db) * speed;
            self.boost_db += (boost - self.boost_db) * self.glide;
            let gain = db_to_gain(self.boost_db - self.reduction_db);
            frame[0] *= gain;
            frame[1] *= gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Auto, Equalizer, Ess, Pop};
    use crate::peak;

    fn off() -> Cleanup {
        Cleanup::default()
    }

    fn run(chain: &mut CleanupChain, input: &[Frame], settings: &Cleanup) -> Vec<Frame> {
        pass(chain, input, settings, false)
    }

    fn pass(chain: &mut CleanupChain, input: &[Frame], settings: &Cleanup, bypass: bool) -> Vec<Frame> {
        let mut out = input.to_vec();
        for block in out.chunks_mut(BLOCK) {
            chain.process(block, settings, bypass);
        }
        out
    }

    fn sine(amplitude: f32, seconds: f32) -> Vec<Frame> {
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|n| {
                let s = (n as f32 * 0.05).sin() * amplitude;
                [s, s]
            })
            .collect()
    }

    fn noise(amplitude: f32, seconds: f32) -> Vec<Frame> {
        let mut seed = 1u32;
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let s = (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude;
                [s, s]
            })
            .collect()
    }

    fn rms(frames: &[Frame]) -> f32 {
        (frames.iter().map(|f| f[0] * f[0]).sum::<f32>() / frames.len() as f32).sqrt()
    }

    #[test]
    fn everything_off_changes_nothing() {
        let input = sine(0.4, 0.5);
        assert_eq!(run(&mut CleanupChain::default(), &input, &off()), input);
    }

    #[test]
    fn a_bypass_gives_the_same_sound_at_the_same_time() {
        let settings = Cleanup {
            noise: Noise { on: true, strength: 100 },
            pop: Pop { on: true, strength: 100 },
            gate: Gate { on: true, threshold_db: -10, release_ms: 50, ..off().gate },
            ess: Ess { on: true, strength: 100, ..off().ess },
            eq: Equalizer { on: true, bands: [12, 12, 0, 0, 0, 0, -12, -12], ..off().eq },
            auto: Auto { on: true, ..off().auto },
            comp: Compressor { on: true, amount: 100, boost_db: 18, ..off().comp },
            ..off()
        };
        let input = noise(0.1, 3.0);
        let second = SAMPLE_RATE as usize;
        let mut chain = CleanupChain::default();
        let before = run(&mut chain, &input[..second], &settings);
        assert!(peak(&before[second / 2..]) < 1e-4, "the effects leave nothing of it");
        let bypassed = pass(&mut chain, &input[second..2 * second], &settings, true);
        let delay = 2 * CHUNK - 1;
        for n in CHUNK..second {
            assert!((bypassed[n][0] - input[second + n - delay][0]).abs() < 1e-5, "differs at {n}");
        }
        let after = run(&mut chain, &input[2 * second..], &settings);
        assert!(peak(&after[CHUNK..]) < 1e-4, "they are back at once");
    }

    #[test]
    fn noise_removal_quiets_steady_noise_by_its_strength() {
        // Rumbling noise like a fan's, made by softening white noise.
        let mut input = noise(0.02, 3.0);
        let mut soft = 0.0;
        for frame in &mut input {
            soft = soft * 0.95 + frame[0];
            *frame = [soft, soft];
        }
        let mut settings = off();
        settings.noise = Noise { on: true, strength: 100 };
        let full = run(&mut CleanupChain::default(), &input, &settings);
        settings.noise.strength = 50;
        let half = run(&mut CleanupChain::default(), &input, &settings);

        let last_second = 2 * SAMPLE_RATE as usize..;
        let before = rms(&input[last_second.clone()]);
        let full = rms(&full[last_second.clone()]) / before;
        let half = rms(&half[last_second]) / before;
        assert!(full < 0.15, "only down to {full}");
        assert!((0.4..0.65).contains(&half), "half strength left {half}");
    }

    #[test]
    fn half_strength_lines_up_the_two_signals() {
        // If the untouched and cleaned mic were out of step, mixing them would
        // cancel some of the voice. With no cleaning, the result must be the
        // input, exactly two chunks minus one frame later.
        let input = noise(0.3, 0.5);
        let mut settings = off();
        settings.noise = Noise { on: true, strength: 0 };
        let out = run(&mut CleanupChain::default(), &input, &settings);
        let delay = 2 * CHUNK - 1;
        for n in 10_000..20_000 {
            assert!((out[n][0] - input[n - delay][0]).abs() < 1e-4);
        }

        let mut model = Active::new();
        let mut raw = Vec::new();
        for frame in &sine(0.3, 1.0) {
            model.push(*frame, 1.0);
            raw.extend(model.ready.pop_front().map(|[_, clean]| clean));
        }
        let input = sine(0.3, 1.0);
        let best = (delay - 50..delay + 50)
            .max_by(|a, b| {
                let score = |d: usize| -> f32 { (20_000..40_000).map(|n| raw[n][0] * input[n - d][0]).sum() };
                score(*a).total_cmp(&score(*b))
            })
            .unwrap();
        assert!(best.abs_diff(delay) <= 6, "cleaned mic is {best} frames late, not {delay}");
    }

    #[test]
    fn gate_silences_quiet_sound_and_passes_a_voice() {
        let mut settings = off();
        settings.gate = Gate { on: true, threshold_db: -40, release_ms: 200, ..off().gate };
        let mut chain = CleanupChain::default();
        let quiet = run(&mut chain, &sine(0.004, 1.0), &settings);
        assert!(peak(&quiet[40_000..]) < 1e-5);
        let voice = run(&mut chain, &sine(0.2, 0.5), &settings);
        assert!(peak(&voice[2_000..]) > 0.195);
        let after = run(&mut chain, &sine(0.004, 1.0), &settings);
        assert!(peak(&after[40_000..]) < 1e-5);
    }

    #[test]
    fn compressor_brings_loud_and_quiet_closer_and_can_boost() {
        let mut settings = off();
        settings.comp = Compressor { on: true, amount: 60, boost_db: 6, ..off().comp };
        let level = |amplitude| {
            let out = run(&mut CleanupChain::default(), &sine(amplitude, 1.0), &settings);
            gain_to_db(peak(&out[24_000..]))
        };
        let (loud, quiet) = (level(0.9), level(0.05));
        let before = gain_to_db(0.9) - gain_to_db(0.05);
        assert!(loud - quiet < before - 8.0, "{loud} and {quiet} are still far apart");
        assert!((quiet - gain_to_db(0.05) - 6.0).abs() < 0.5, "boost gave {quiet}");
    }

    #[test]
    fn switching_effects_on_and_off_does_not_click() {
        let input = sine(0.3, 3.0);
        let mut chain = CleanupChain::default();
        let mut out = input.clone();
        for (i, block) in out.chunks_mut(BLOCK).enumerate() {
            let on = (i / 100) % 2 == 1;
            let mut settings = off();
            settings.gate.on = on;
            settings.comp.on = on;
            chain.process(block, &settings, (i / 70) % 2 == 1);
        }
        let jump = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        // The sine itself moves by at most 0.015 per frame, plus the 4 dB boost.
        assert!(jump < 0.03, "jumped by {jump}");
    }
}
