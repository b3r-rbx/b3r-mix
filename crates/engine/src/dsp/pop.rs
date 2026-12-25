//! Takes the thump out of a "p" or a "b" that blows into the mic.
//!
//! Such a thump is deeper than any voice, and at that moment louder than the voice.

use super::shelf::{power_to_db, Corner, Follower, Shelf, Split};
use crate::model::Pop;
use crate::{smoothing, Frame};

/// No voice is deeper than this.
const DEEP_HZ: f32 = 70.0;
/// The voice itself is above this.
const VOICE_HZ: f32 = 200.0;
/// A thump reaches up to here.
const THUMP_HZ: f32 = 150.0;
/// The most that is taken away.
const MOST_DB: f32 = 24.0;
/// Quieter ones don't bother anybody.
const QUIET_DB: f32 = -50.0;
/// How much louder than the rest the deep part has to be, at no and at full strength.
const FROM_DB: [f32; 2] = [10.0, -10.0];
/// Frames between two looks at it.
const STEP: usize = 12;

pub struct PopFilter {
    splits: [Split; 3],
    deep: Follower,
    rest: Follower,
    sides: [Split; 2],
    less_db: f32,
    speeds: Speeds,
    corners: [Corner; 2],
}

struct Speeds {
    up: f32,
    down: f32,
    less: f32,
    more: f32,
}

impl Default for PopFilter {
    fn default() -> Self {
        Self {
            splits: Default::default(),
            deep: Follower::default(),
            rest: Follower::default(),
            sides: Default::default(),
            less_db: 0.0,
            speeds: Speeds {
                up: smoothing(3.0),
                down: smoothing(30.0),
                less: smoothing(2.0 / STEP as f32),
                more: smoothing(40.0 / STEP as f32),
            },
            corners: [DEEP_HZ, VOICE_HZ].map(Corner::at),
        }
    }
}

impl PopFilter {
    pub fn process(&mut self, frames: &mut [Frame], settings: &Pop) {
        if !settings.on && self.less_db == 0.0 {
            return;
        }
        let from = FROM_DB[0] + (FROM_DB[1] - FROM_DB[0]) * settings.strength as f32 / 100.0;
        for piece in frames.chunks_mut(STEP) {
            let (mut deep, mut rest) = (0.0, 0.0);
            for frame in piece.iter() {
                let sample = (frame[0] + frame[1]) / 2.0;
                let [deep_corner, voice_corner] = &self.corners;
                // Twice, because the deepest voices are close to it.
                let below = self.splits[0].below(deep_corner, sample);
                let below = self.splits[1].below(deep_corner, below);
                let above = self.splits[2].above(voice_corner, sample);
                deep = self.deep.next(below, self.speeds.up, self.speeds.down);
                rest = self.rest.next(above, self.speeds.up, self.speeds.down);
            }
            let (deep, rest) = (power_to_db(deep), power_to_db(rest));
            let over = (deep - rest - from).min(deep - QUIET_DB);
            let wanted = if settings.on { (3.0 * over).clamp(0.0, MOST_DB) } else { 0.0 };
            let speed = if wanted > self.less_db { self.speeds.less } else { self.speeds.more };
            self.less_db += (wanted - self.less_db) * speed;
            if self.less_db < 0.01 {
                self.less_db = 0.0;
            }
            let shelf = Shelf::low(THUMP_HZ, -self.less_db);
            for frame in piece {
                for (memory, sample) in self.sides.iter_mut().zip(frame) {
                    *sample = shelf.next(memory, *sample);
                }
            }
        }
        self.sides.iter_mut().chain(&mut self.splits).for_each(Split::settle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gain_to_db, BLOCK, SAMPLE_RATE};

    const ON: Pop = Pop { on: true, strength: 60 };

    /// A deep voice, and a thump of 60 ms after half a second.
    fn voice(n: usize) -> f32 {
        let time = n as f32 / SAMPLE_RATE as f32 * std::f32::consts::TAU;
        (1..12).map(|k| (time * 100.0 * k as f32).sin() / 10.0).sum::<f32>() * 0.3
    }

    fn thump(n: usize) -> f32 {
        let at = n as f32 / SAMPLE_RATE as f32 - 0.5;
        if !(0.0..0.06).contains(&at) {
            return 0.0;
        }
        (at * 40.0 * std::f32::consts::TAU).sin() * (at / 0.06 * std::f32::consts::PI).sin() * 0.9
    }

    fn run(wave: impl Fn(usize) -> f32, settings: &Pop) -> Vec<Frame> {
        let mut out: Vec<Frame> = (0..SAMPLE_RATE as usize).map(|n| [wave(n); 2]).collect();
        let mut filter = PopFilter::default();
        out.chunks_mut(BLOCK).for_each(|block| filter.process(block, settings));
        out
    }

    #[test]
    fn a_thump_gets_quieter_and_a_deep_voice_stays() {
        let before: Vec<Frame> = (0..SAMPLE_RATE as usize).map(|n| [voice(n); 2]).collect();
        let after = run(voice, &ON);
        let apart = before.iter().zip(&after).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max);
        assert!(apart < 0.02, "the voice changes by {apart}");

        let during = 25_000..27_000;
        let loud = |frames: &[Frame]| gain_to_db(crate::peak(&frames[during.clone()]));
        let (off, on) = (Pop { on: false, ..ON }, run(thump, &ON));
        assert!(loud(&run(thump, &off)) - loud(&on) > 10.0);
        assert!(loud(&run(|n| voice(n) + thump(n), &ON)) < loud(&run(|n| voice(n) + thump(n), &off)) - 5.0);
    }
}
