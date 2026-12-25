//! Softens an "s" or "sh" that is sharp for this voice.

use super::shelf::{power_to_db, Corner, Follower, Shelf, Split};
use crate::model::Ess;
use crate::{smoothing, Frame};

/// The most that is taken away.
const MOST_DB: f32 = 15.0;
/// How far under the voice a sharp sound gets, at no and at full strength.
const UNDER_DB: [f32; 2] = [0.0, -24.0];
/// Nobody talks as quietly as this.
const QUIET_DB: f32 = -58.0;
/// If this much of a sound is high, it isn't a vowel.
const HISS_DB: f32 = -10.0;
/// How long it takes to know a voice.
const VOICE_MS: f32 = 1500.0;
/// Frames between two looks at it.
const STEP: usize = 12;

pub struct DeEsser {
    split: Split,
    high: Follower,
    all: Follower,
    sides: [Split; 2],
    /// The power of the vowels, and how well that's known, from 0 to 1.
    voice: f32,
    known: f32,
    less_db: f32,
}

impl Default for DeEsser {
    fn default() -> Self {
        Self {
            split: Split::default(),
            high: Follower::default(),
            all: Follower::default(),
            sides: Default::default(),
            voice: 0.0,
            known: 0.0,
            less_db: 0.0,
        }
    }
}

impl DeEsser {
    pub fn process(&mut self, frames: &mut [Frame], settings: &Ess) {
        if !settings.on && self.less_db == 0.0 {
            return;
        }
        let hz = settings.from_hz as f32;
        let corner = Corner::at(hz);
        let (up, down) = (smoothing(1.0), smoothing(20.0));
        let (less, more) = (smoothing(1.5 / STEP as f32), smoothing(30.0 / STEP as f32));
        let learn = smoothing(VOICE_MS / STEP as f32);
        let under = UNDER_DB[0] + (UNDER_DB[1] - UNDER_DB[0]) * settings.strength as f32 / 100.0;
        for piece in frames.chunks_mut(STEP) {
            let (mut high, mut all) = (0.0, 0.0);
            for frame in piece.iter() {
                let sample = (frame[0] + frame[1]) / 2.0;
                high = self.high.next(self.split.above(&corner, sample), up, down);
                all = self.all.next(sample, up, down);
            }
            let (high_db, all_db) = (power_to_db(high), power_to_db(all));
            if all_db > QUIET_DB && high_db < all_db + HISS_DB {
                self.known += (1.0 - self.known) * learn;
                self.voice += (all - self.voice) * (learn / self.known);
            }
            let sharp = settings.on && self.known > 0.0 && high_db > QUIET_DB;
            let over = high_db - power_to_db(self.voice) - under;
            let wanted = if sharp { over.clamp(0.0, MOST_DB) } else { 0.0 };
            self.less_db += (wanted - self.less_db) * if wanted > self.less_db { less } else { more };
            if self.less_db < 0.01 {
                self.less_db = 0.0;
            }
            let shelf = Shelf::high(hz, -self.less_db);
            for frame in piece {
                for (memory, sample) in self.sides.iter_mut().zip(frame) {
                    *sample = shelf.next(memory, *sample);
                }
            }
        }
        self.sides.iter_mut().chain([&mut self.split]).for_each(Split::settle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gain_to_db, BLOCK, SAMPLE_RATE};

    /// A second of a vowel, a fifth of an "s", and the vowel again.
    fn word(loud: f32, sharp: f32) -> Vec<Frame> {
        let mut seed = 1u32;
        let mut before = 0.0;
        let second = SAMPLE_RATE as usize;
        (0..2 * second)
            .map(|n| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
                let hiss = noise - std::mem::replace(&mut before, noise);
                let time = n as f32 / second as f32 * std::f32::consts::TAU;
                let vowel = (1..12).map(|k| (time * 130.0 * k as f32).sin() / k as f32).sum::<f32>() * 0.3;
                [loud * if (second..second * 6 / 5).contains(&n) { hiss * sharp } else { vowel }; 2]
            })
            .collect()
    }

    /// How much quieter the "s" and the vowel get, in dB.
    fn less(loud: f32, sharp: f32, strength: u8) -> [f32; 2] {
        let before = word(loud, sharp);
        let mut after = before.clone();
        let (mut filter, on) = (DeEsser::default(), Ess { on: true, strength, ..Ess::default() });
        after.chunks_mut(BLOCK).for_each(|block| filter.process(block, &on));
        [50_000..57_000, 20_000..40_000].map(|part| {
            let loud =
                |frames: &[Frame]| frames[part.clone()].iter().map(|f| f[0] * f[0]).sum::<f32>().sqrt();
            gain_to_db(loud(&before)) - gain_to_db(loud(&after))
        })
    }

    #[test]
    fn a_sharp_s_gets_softer_and_a_vowel_stays() {
        for loud in [0.05, 0.8] {
            let [sharp, vowel] = less(loud, 0.4, 50);
            assert!(sharp > 6.0 && vowel.abs() < 0.1, "{sharp} and {vowel} dB at {loud}");
        }
        assert!(less(0.5, 0.02, 50)[0] < 0.5, "a soft one is fine");
        assert!(less(0.5, 0.1, 100)[0] > less(0.5, 0.1, 30)[0] + 3.0);
    }
}
