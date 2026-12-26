//! Noise removal by small neural networks that have learned how voices sound.
//!
//! FastEnhancer is the good one, but it needs a processor with AVX2, like every one since about
//! 2015. The others get RNNoise.

use super::cleanup::{blend, FADE};
use crate::model::Noise;
use crate::{smoothing, Frame, SAMPLE_RATE};
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;

/// Runs before the result is heard, while the network settles.
const WARM_UP: usize = SAMPLE_RATE as usize / 20;

#[derive(Default)]
pub struct NoiseRemoval {
    active: Option<Box<Active>>,
    /// 0 is the untouched mic, 1 is the cleaned one.
    blend: f32,
}

impl NoiseRemoval {
    /// `untouched` gets the same sound at the same time, but with its noise.
    pub fn process(&mut self, frames: &mut [Frame], untouched: &mut [Frame], settings: &Noise) {
        untouched.copy_from_slice(frames);
        if !settings.on && self.blend == 0.0 {
            self.active = None;
            return;
        }
        let active = self.active.get_or_insert_with(|| Box::new(Active::new(Network::best())));
        let left = left_at(settings.strength);
        for (frame, untouched) in frames.iter_mut().zip(untouched) {
            let [late, mut clean] = active.next(*frame);
            blend(&mut clean, late, left);
            let target = if settings.on && active.warm_up == 0 { 1.0 } else { 0.0 };
            self.blend += (target - self.blend).clamp(-FADE, FADE);
            blend(frame, clean, self.blend);
            blend(untouched, late, self.blend);
        }
    }

    /// How many frames later everything comes out.
    #[cfg(test)]
    pub fn delay(&self) -> usize {
        self.active.as_ref().map_or(0, |active| active.network.chunk() - 1 + active.network.delay())
    }
}

/// How much of the noise a strength leaves. A third of a noise still sounds half as loud, so
/// this gets small quickly.
fn left_at(strength: u8) -> f32 {
    (1.0 - strength as f32 / 100.0).powi(2)
}

enum Network {
    #[cfg(target_arch = "x86_64")]
    Good(Box<faster_enhancer_rs::Enhancer>),
    Old(Box<DenoiseState<'static>>),
}

impl Network {
    fn best() -> Self {
        #[cfg(target_arch = "x86_64")]
        if let Ok(good) = faster_enhancer_rs::Enhancer::new() {
            return Self::Good(Box::new(good));
        }
        Self::old()
    }

    fn old() -> Self {
        Self::Old(DenoiseState::new())
    }

    /// How many samples it takes at a time.
    fn chunk(&self) -> usize {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Good(_) => faster_enhancer_rs::FRAME_SIZE,
            Self::Old(_) => DenoiseState::FRAME_SIZE,
        }
    }

    /// How many samples its answer is behind.
    fn delay(&self) -> usize {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Good(_) => faster_enhancer_rs::ALGORITHM_DELAY,
            Self::Old(_) => DenoiseState::FRAME_SIZE,
        }
    }

    /// Cleans one chunk.
    fn clean(&mut self, chunk: &[f32], out: &mut VecDeque<f32>) {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Good(network) => {
                let mut samples = [0.0; faster_enhancer_rs::FRAME_SIZE];
                samples.copy_from_slice(chunk);
                network.process_frame(&mut samples);
                out.extend(samples);
            }
            Self::Old(network) => {
                // It counts like 16-bit sound.
                let mut input = [0.0; DenoiseState::FRAME_SIZE];
                input.iter_mut().zip(chunk).for_each(|(scaled, sample)| *scaled = sample * 32768.0);
                let mut samples = [0.0; DenoiseState::FRAME_SIZE];
                network.process_frame(&mut samples, &input);
                out.extend(samples.map(|sample| sample / 32768.0));
            }
        }
    }
}

struct Active {
    network: Network,
    side: LouderSide,
    waiting: Vec<f32>,
    late: VecDeque<Frame>,
    clean: VecDeque<f32>,
    /// Samples to go.
    warm_up: usize,
}

impl Active {
    fn new(network: Network) -> Self {
        // The first chunk has to be full before there is an answer.
        let wait = network.chunk() - 1;
        Self {
            side: LouderSide::default(),
            waiting: Vec::with_capacity(network.chunk()),
            late: vec![[0.0; 2]; wait + network.delay()].into(),
            clean: vec![0.0; wait].into(),
            warm_up: WARM_UP,
            network,
        }
    }

    /// Takes a frame, and returns an earlier one with and without its noise.
    fn next(&mut self, frame: Frame) -> [Frame; 2] {
        self.warm_up = self.warm_up.saturating_sub(1);
        self.late.push_back(frame);
        self.waiting.push(self.side.of(frame));
        if self.waiting.len() == self.network.chunk() {
            self.network.clean(&self.waiting, &mut self.clean);
            self.waiting.clear();
        }
        [self.late.pop_front().unwrap_or_default(), [self.clean.pop_front().unwrap_or_default(); 2]]
    }
}

/// A mic has one voice, so one side is enough. On some mics the other one is silent.
struct LouderSide {
    power: [f32; 2],
    speed: f32,
    right: bool,
    /// 0 is the left side, 1 the right one.
    blend: f32,
}

impl Default for LouderSide {
    fn default() -> Self {
        Self { power: [0.0; 2], speed: smoothing(50.0), right: false, blend: 0.0 }
    }
}

impl LouderSide {
    fn of(&mut self, [left, right]: Frame) -> f32 {
        for (power, sample) in self.power.iter_mut().zip([left, right]) {
            *power += (sample * sample - *power) * self.speed;
        }
        // It has to be twice as loud, or this would go back and forth.
        let [now, other] = if self.right { [self.power[1], self.power[0]] } else { self.power };
        if other > now * 4.0 + 1e-9 {
            self.right = !self.right;
        }
        let target = if self.right { 1.0 } else { 0.0 };
        self.blend += (target - self.blend).clamp(-FADE, FADE);
        left + (right - left) * self.blend
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BLOCK;

    fn noise(amplitude: f32, seconds: f32) -> Vec<Frame> {
        let mut seed = 1u32;
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                [(seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude; 2]
            })
            .collect()
    }

    /// Something like an "a": a deep tone with its overtones.
    fn hum(amplitude: f32, seconds: f32) -> Vec<Frame> {
        let wave = |n: usize| {
            let time = n as f32 / SAMPLE_RATE as f32 * std::f32::consts::TAU;
            let tone = 130.0 * (1.0 + 0.02 * (time * 0.8).sin());
            (1..20).map(|k| (time * tone * k as f32).sin() / k as f32).sum::<f32>()
        };
        (0..(seconds * SAMPLE_RATE as f32) as usize).map(|n| [wave(n) * amplitude; 2]).collect()
    }

    fn rms(frames: &[Frame]) -> f32 {
        (frames.iter().map(|f| f[0] * f[0]).sum::<f32>() / frames.len() as f32).sqrt()
    }

    fn removal(network: fn() -> Network) -> NoiseRemoval {
        NoiseRemoval { active: Some(Box::new(Active::new(network()))), blend: 0.0 }
    }

    /// The sound without and with its noise.
    fn run(network: fn() -> Network, input: &[Frame], strength: u8) -> [Vec<Frame>; 2] {
        let settings = Noise { on: true, strength, ..Noise::default() };
        let mut removal = removal(network);
        let (mut out, mut untouched) = (input.to_vec(), input.to_vec());
        for (out, untouched) in out.chunks_mut(BLOCK).zip(untouched.chunks_mut(BLOCK)) {
            removal.process(out, untouched, &settings);
        }
        [out, untouched]
    }

    const BOTH: [fn() -> Network; 2] = [Network::best, Network::old];

    #[test]
    fn steady_noise_gets_quieter_by_the_strength() {
        // Rumbling noise like a fan's, made by softening white noise, with one word in it.
        let mut input = noise(0.02, 3.0);
        let mut soft = 0.0;
        for (frame, word) in input.iter_mut().zip([noise(0.0, 0.5), hum(0.1, 1.0), noise(0.0, 1.5)].concat())
        {
            soft = soft * 0.95 + frame[0];
            *frame = [soft + word[0]; 2];
        }
        for network in BOTH {
            let left = |strength| {
                let last_second = 2 * SAMPLE_RATE as usize..;
                rms(&run(network, &input, strength)[0][last_second.clone()]) / rms(&input[last_second])
            };
            let [full, half] = [100, 50].map(left);
            assert!(full < 0.05, "only down to {full}");
            assert!((0.2..0.3).contains(&half), "half strength left {half}");
        }
    }

    #[test]
    fn both_sounds_come_at_the_same_time() {
        // If the untouched and cleaned mic were out of step, mixing them would cancel some of
        // the voice.
        let input = noise(0.3, 0.5);
        for network in BOTH {
            let delay = removal(network).delay();
            let [out, untouched] = run(network, &input, 0);
            for n in 10_000..20_000 {
                assert!((out[n][0] - input[n - delay][0]).abs() < 1e-4);
                assert!((untouched[n][0] - input[n - delay][0]).abs() < 1e-4);
            }

            let input = hum(0.1, 1.5);
            let [out, _] = run(network, &input, 100);
            let score =
                |late: usize| -> f32 { (30_000..70_000).map(|n| out[n][0] * input[n - late][0]).sum() };
            let best = (delay - 50..delay + 50).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
            assert!(best.abs_diff(delay) <= 6, "the cleaned mic is {best} frames late, not {delay}");
        }
    }

    #[test]
    fn a_mic_on_one_side_is_as_loud_as_on_both() {
        let both = hum(0.1, 1.5);
        let loudness = |side: fn(f32) -> Frame| {
            let input: Vec<Frame> = both.iter().map(|f| side(f[0])).collect();
            let [out, _] = run(Network::best, &input, 100);
            assert!(out[60_000..].iter().all(|f| (f[0] - f[1]).abs() < 1e-6), "it's heard on both sides");
            rms(&out[50_000..])
        };
        let usual = loudness(|s| [s, s]);
        assert!(usual > rms(&both) * 0.7, "a voice stays");
        for other in [loudness(|s| [s, 0.0]), loudness(|s| [0.0, s]), loudness(|s| [s, -s])] {
            assert!((other / usual - 1.0).abs() < 0.05, "{other} instead of {usual}");
        }
    }
}
