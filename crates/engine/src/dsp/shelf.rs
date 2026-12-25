//! A filter that can be told at any moment to make the deep or the high part of a sound quieter.
//!
//! This is the state variable filter from Andrew Simper's "Linear Trapezoidal Integrated SVF",
//! which stays calm when it changes all the time.

use crate::{db_to_gain, SAMPLE_RATE};
use std::f32::consts::{PI, SQRT_2};

/// Splits a sound in what's below and what's above a pitch.
#[derive(Clone, Copy, Default)]
pub struct Split {
    memory: [f32; 2],
}

/// Where to split.
#[derive(Clone, Copy)]
pub struct Corner([f32; 3]);

impl Corner {
    pub fn at(hz: f32) -> Self {
        Self::of(warped(hz))
    }

    fn of(g: f32) -> Self {
        let a1 = 1.0 / (1.0 + g * (g + SQRT_2));
        Self([a1, g * a1, g * g * a1])
    }
}

/// How fast the filter moves for a pitch.
fn warped(hz: f32) -> f32 {
    (PI * hz / SAMPLE_RATE as f32).tan()
}

impl Split {
    /// Returns the middle and the deep part.
    fn next(&mut self, corner: &Corner, input: f32) -> [f32; 2] {
        let ([a1, a2, a3], [one, two]) = (corner.0, self.memory);
        let v3 = input - two;
        let middle = a1 * one + a2 * v3;
        let deep = two + a2 * one + a3 * v3;
        self.memory = [2.0 * middle - one, 2.0 * deep - two];
        [middle, deep]
    }

    pub fn below(&mut self, corner: &Corner, input: f32) -> f32 {
        self.next(corner, input)[1]
    }

    pub fn above(&mut self, corner: &Corner, input: f32) -> f32 {
        let [middle, deep] = self.next(corner, input);
        input - SQRT_2 * middle - deep
    }

    /// Processors slow down a lot on the tiny numbers that silence leaves behind.
    pub fn settle(&mut self) {
        self.memory.iter_mut().filter(|m| m.abs() < 1e-20).for_each(|m| *m = 0.0);
    }
}

/// How much quieter one side of a pitch gets. At 0 dB nothing changes at all.
#[derive(Clone, Copy)]
pub struct Shelf {
    corner: Corner,
    mix: [f32; 3],
}

impl Shelf {
    pub fn low(hz: f32, db: f32) -> Self {
        let a = db_to_gain(db / 2.0);
        Self { corner: Corner::of(warped(hz) / a.sqrt()), mix: [1.0, SQRT_2 * (a - 1.0), a * a - 1.0] }
    }

    pub fn high(hz: f32, db: f32) -> Self {
        let a = db_to_gain(db / 2.0);
        Self { corner: Corner::of(warped(hz) * a.sqrt()), mix: [a * a, SQRT_2 * (1.0 - a) * a, 1.0 - a * a] }
    }

    pub fn next(&self, memory: &mut Split, input: f32) -> f32 {
        let [middle, deep] = memory.next(&self.corner, input);
        self.mix[0] * input + self.mix[1] * middle + self.mix[2] * deep
    }
}

/// How loud something is by now: up fast, down slowly.
#[derive(Clone, Copy, Default)]
pub struct Follower(f32);

impl Follower {
    /// `up` and `down` are from [`crate::smoothing`]. Returns the power.
    pub fn next(&mut self, sample: f32, up: f32, down: f32) -> f32 {
        let power = sample * sample;
        self.0 += (power - self.0) * if power > self.0 { up } else { down };
        self.0
    }
}

pub fn power_to_db(power: f32) -> f32 {
    10.0 * power.max(1e-12).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much louder a tone gets, in dB.
    fn gain(hz: f32, mut each: impl FnMut(f32) -> f32) -> f32 {
        let wave = |n: usize| (std::f32::consts::TAU * hz * n as f32 / SAMPLE_RATE as f32).sin();
        let after = (0..SAMPLE_RATE as usize).map(|n| each(wave(n))).skip(SAMPLE_RATE as usize / 2);
        crate::gain_to_db(after.fold(0.0, |peak, s| peak.max(s.abs())))
    }

    #[test]
    fn a_shelf_changes_only_its_side() {
        let mut memory = Split::default();
        let low = Shelf::low(150.0, -20.0);
        assert!((gain(20.0, |s| low.next(&mut memory, s)) + 20.0).abs() < 0.5);
        assert!((gain(150.0, |s| low.next(&mut memory, s)) + 10.0).abs() < 0.5);
        assert!(gain(1500.0, |s| low.next(&mut memory, s)).abs() < 0.2);
        let high = Shelf::high(5000.0, -10.0);
        assert!((gain(18_000.0, |s| high.next(&mut memory, s)) + 10.0).abs() < 0.5);
        assert!(gain(500.0, |s| high.next(&mut memory, s)).abs() < 0.1);
        for flat in [Shelf::low(150.0, 0.0), Shelf::high(5000.0, 0.0)] {
            assert_eq!(flat.next(&mut memory, 0.3), 0.3);
        }
    }

    #[test]
    fn a_split_keeps_its_side() {
        let (mut memory, corner) = (Split::default(), Corner::at(1000.0));
        assert!((gain(1000.0, |s| memory.below(&corner, s)) + 3.0).abs() < 0.1);
        assert!(gain(10_000.0, |s| memory.below(&corner, s)) < -39.0);
        assert!(gain(100.0, |s| memory.above(&corner, s)) < -39.0);
        assert!(gain(10_000.0, |s| memory.above(&corner, s)).abs() < 0.1);
    }
}
