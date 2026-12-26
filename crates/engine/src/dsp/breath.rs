//! Softens the breaths between words, and what is left of the noise right after one.
//!
//! Noise removal keeps breaths, because they come from the same mouth as the voice. But they
//! are quieter than a voice, they have no tone, and they are longer than a "p" or an "h". The
//! numbers in [`BreathFilter::doubt`] fit 70 recorded sentences with breaths best.

use super::shelf::{power_to_db, Corner, Split};
use crate::{db_to_gain, smoothing, Frame, SAMPLE_RATE};

/// It listens to 5 ms at a time.
const HOP: usize = SAMPLE_RATE as usize / 200;
/// The tone of a voice is deep, so 8 kHz are enough to find it.
const STEP: usize = 6;
/// Looks for a tone in the last 45 ms, from 70 to 400 Hz.
const SEEN: usize = 360;
const TONES: std::ops::RangeInclusive<usize> = 20..=114;
const SILENCE_DB: f32 = -68.0;
/// How much quieter a breath gets.
const LESS_DB: f32 = 24.0;
/// The doubt starts below zero, so a short sound doesn't get quieter at all.
const NO_DOUBT: f32 = -3.0;
const FULL_DOUBT: f32 = 4.0;
const MOST_DOUBT: f32 = 6.0;

pub struct BreathFilter {
    tones: [Corner; 2],
    middle: [Corner; 2],
    splits: [Split; 4],
    /// The deep part of the sound, oldest first.
    seen: [f32; SEEN],
    count: usize,
    /// Of everything, and of the part from 300 to 2500 Hz, where a breath is the loudest.
    power: [f32; 2],
    /// The power of the voice, once there was one.
    voice: f32,
    /// Whether this is still a voice. It goes from [`NO_DOUBT`] to [`MOST_DOUBT`].
    doubt: f32,
    gain: f32,
    target: f32,
    up: f32,
    down: f32,
}

impl Default for BreathFilter {
    fn default() -> Self {
        Self {
            tones: [90.0, 900.0].map(Corner::at),
            middle: [300.0, 2500.0].map(Corner::at),
            splits: Default::default(),
            seen: [0.0; SEEN],
            count: 0,
            power: [0.0; 2],
            voice: 0.0,
            doubt: NO_DOUBT,
            gain: 1.0,
            target: 1.0,
            up: smoothing(2.0),
            down: smoothing(10.0),
        }
    }
}

impl BreathFilter {
    pub fn process(&mut self, frames: &mut [Frame], on: bool) {
        if !on {
            if self.gain > 0.999 {
                if self.voice > 0.0 {
                    *self = Self::default();
                }
                return;
            }
            self.target = 1.0;
        }
        for frame in frames {
            if on {
                self.listen((frame[0] + frame[1]) / 2.0);
            }
            let speed = if self.target > self.gain { self.up } else { self.down };
            self.gain += (self.target - self.gain) * speed;
            *frame = frame.map(|sample| sample * self.gain);
        }
    }

    fn listen(&mut self, sample: f32) {
        let mut band = |n: usize, [from, to]: &[Corner; 2]| {
            let above = self.splits[n].above(from, sample);
            self.splits[n + 1].below(to, above)
        };
        let (deep, middle) = (band(0, &self.tones), band(2, &self.middle));
        self.power[0] += sample * sample / HOP as f32;
        self.power[1] += middle * middle / HOP as f32;
        self.count += 1;
        if self.count % STEP == 0 {
            // The end of it is free after every decision.
            self.seen[SEEN - (HOP - self.count) / STEP - 1] = deep;
        }
        if self.count == HOP {
            self.doubt = self.doubt();
            self.target = db_to_gain(-LESS_DB * (self.doubt / FULL_DOUBT).clamp(0.0, 1.0));
            self.seen.copy_within(HOP / STEP.., 0);
            self.count = 0;
            self.power = [0.0; 2];
            self.splits.iter_mut().for_each(Split::settle);
        }
    }

    fn doubt(&mut self) -> f32 {
        let [power, middle] = self.power;
        if power_to_db(power) < SILENCE_DB {
            return self.doubt + (NO_DOUBT - self.doubt) * 0.07;
        }
        let tone = self.tone();
        if tone > 0.75 {
            // Follows a voice that gets louder in a tenth of a second, and a quieter one slowly.
            // The end of a word can be a lot quieter, and says little about the voice.
            let speed = match power / self.voice {
                louder if louder > 1.0 => 0.05,
                quieter if quieter > 0.03 => 0.003,
                _ => 0.0005,
            };
            self.voice += (power - self.voice) * speed;
        }
        let below = power_to_db(self.voice) - power_to_db(power);
        if below < 7.0 || below < 12.0 && tone > 0.55 {
            // So that no word starts late.
            return self.doubt.min(-0.5);
        }
        let share = power_to_db(middle / power).max(-20.0);
        let breath = 2.0 + 0.14 * below.min(40.0) - 9.6 * tone + 0.21 * share;
        let change = breath.clamp(-4.0, 4.0) * if breath > 0.0 { 0.15 } else { 0.3 };
        (self.doubt * 0.98 + change).clamp(NO_DOUBT, MOST_DOUBT)
    }

    /// How much of a tone there is, from 0 to 1.
    fn tone(&self) -> f32 {
        let alike = |lag: usize| {
            let (mut both, mut one, mut two) = (0.0, 0.0, 1e-12);
            for (a, b) in self.seen[lag..].iter().zip(&self.seen) {
                both += a * b;
                one += a * a;
                two += b * b;
            }
            both / (one * two + 1e-15f32).sqrt()
        };
        TONES.map(alike).fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BLOCK;

    /// Something like an "a": a deep tone with its overtones.
    fn voice(ms: usize) -> Vec<Frame> {
        let wave = |n: usize| {
            let time = n as f32 / SAMPLE_RATE as f32 * std::f32::consts::TAU;
            (1..12).map(|k| (time * 130.0 * k as f32).sin() / k as f32).sum::<f32>() * 0.2
        };
        (0..ms * 48).map(|n| [wave(n); 2]).collect()
    }

    /// Noise between two pitches, like a breath or an "s".
    fn air(ms: usize, from: f32, to: f32, amplitude: f32) -> Vec<Frame> {
        let corners = [from, to].map(Corner::at);
        let mut splits = [Split::default(); 2];
        let mut seed = 7u32;
        (0..ms * 48)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let above = splits[0].above(&corners[0], (seed >> 16) as f32 / 32768.0 - 1.0);
                [splits[1].below(&corners[1], above) * amplitude; 2]
            })
            .collect()
    }

    fn breath(ms: usize) -> Vec<Frame> {
        air(ms, 300.0, 2500.0, 0.1)
    }

    /// How much quieter each part gets in its second half, in dB, when they come one after another.
    fn quieter<const N: usize>(parts: [Vec<Frame>; N]) -> [f32; N] {
        let before = parts.concat();
        let mut after = before.clone();
        let mut filter = BreathFilter::default();
        after.chunks_mut(BLOCK).for_each(|block| filter.process(block, true));
        let mut end = 0;
        parts.map(|part| {
            end += part.len();
            let power =
                |all: &[Frame]| all[end - part.len() / 2..end].iter().map(|f| f[0] * f[0]).sum::<f32>();
            power_to_db(power(&before)) - power_to_db(power(&after))
        })
    }

    #[test]
    fn a_breath_gets_quieter_and_the_words_around_it_do_not() {
        let [first, breath, second] = quieter([voice(500), breath(400), voice(30)]);
        assert!(breath > 15.0, "only {breath} dB quieter");
        assert!(first < 0.1 && second < 0.5, "the words got {first} and {second} dB quieter");
    }

    #[test]
    fn soft_letters_stay() {
        let [_, h, _, s, _] =
            quieter([voice(500), breath(60), voice(200), air(200, 5000.0, 12_000.0, 0.1), voice(200)]);
        assert!(h < 2.0, "an h got {h} dB quieter");
        assert!(s < 0.5, "an s got {s} dB quieter");
    }

    #[test]
    fn nothing_changes_before_somebody_talks_or_when_it_is_off() {
        assert!(quieter([breath(1000)])[0] < 0.1);
        let input = [voice(300), breath(500)].concat();
        let mut out = input.clone();
        BreathFilter::default().process(&mut out, false);
        assert!(out == input);
    }

    #[test]
    fn switching_it_off_opens_it_again() {
        let mut filter = BreathFilter::default();
        filter.process(&mut [voice(500), breath(400)].concat(), true);
        let input = breath(100);
        let mut out = input.clone();
        filter.process(&mut out, false);
        assert!(out[0][0].abs() < input[0][0].abs() / 2.0);
        assert!((2400..4800).all(|n| (out[n][0] - input[n][0]).abs() < 1e-5));
    }
}
