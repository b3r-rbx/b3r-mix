//! Keeps a mix from ever going past full scale.
//!
//! It hears everything a moment before anyone else does, so it can turn a loud moment down
//! gently in advance. Turning it down at once would bend the waves, and that crackles.

use crate::{frame_peak, smoothing, Frame};
use std::collections::VecDeque;

const CEILING: f32 = 0.98;
/// How far it hears ahead: 1.5 ms.
pub const AHEAD: usize = 72;

pub struct Limiter {
    /// On their way, together with the gain that keeps each one below the ceiling.
    waiting: VecDeque<(Frame, f32)>,
    /// The lowest gain of all that wait, coming back up slowly.
    gain: f32,
    /// The latest of those. Their average is a slope that ends in time.
    slope: VecDeque<f32>,
    release: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            waiting: VecDeque::from([([0.0; 2], 1.0); AHEAD]),
            gain: 1.0,
            slope: VecDeque::from([1.0; AHEAD]),
            release: smoothing(120.0),
        }
    }
}

impl Limiter {
    pub fn process(&mut self, frames: &mut [Frame]) {
        for frame in frames {
            let gain = (CEILING / frame_peak(*frame).max(1e-9)).min(1.0);
            self.waiting.push_back((*frame, gain));
            if gain < self.gain {
                self.gain = gain;
            } else if self.gain < 1.0 {
                let lowest = self.waiting.iter().fold(1.0f32, |lowest, (_, gain)| lowest.min(*gain));
                self.gain = (self.gain + (1.0 - self.gain) * self.release).min(lowest);
                // It would never quite get there.
                if self.gain > 0.999 {
                    self.gain = lowest;
                }
            }
            self.slope.push_back(self.gain);
            self.slope.pop_front();
            let (late, _) = self.waiting.pop_front().unwrap_or_default();
            // Nearly always there is nothing to do.
            let quiet = self.slope.iter().all(|gain| *gain == 1.0);
            let gain = if quiet { 1.0 } else { self.slope.iter().sum::<f32>() / AHEAD as f32 };
            *frame = late.map(|sample| sample * gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of 200 Hz whose loudness changes over time.
    fn tone(seconds: f32, loudness: impl Fn(f32) -> f32) -> Vec<Frame> {
        let time = |n: usize| n as f32 / crate::SAMPLE_RATE as f32;
        let count = (seconds * crate::SAMPLE_RATE as f32) as usize;
        (0..count).map(|n| [(time(n) * 200.0 * std::f32::consts::TAU).sin() * loudness(time(n)); 2]).collect()
    }

    #[test]
    fn leaves_normal_levels_alone_and_catches_loud_ones() {
        let quiet = tone(0.1, |_| 0.97);
        let mut out = quiet.clone();
        Limiter::default().process(&mut out);
        assert_eq!(out[AHEAD..], quiet[..quiet.len() - AHEAD], "only a little later");

        let mut loud = [[2.5, -1.0]; 1000];
        let mut limiter = Limiter::default();
        limiter.process(&mut loud);
        assert!(loud.iter().all(|f| frame_peak(*f) <= CEILING + 1e-4));
        assert!(loud[999][0] > 0.97 && (loud[999][1] + loud[999][0] / 2.5).abs() < 1e-4);

        let mut after = quiet.clone();
        after.extend(tone(3.0, |_| 0.5));
        limiter.process(&mut after);
        assert_eq!(limiter.gain, 1.0, "it comes all the way back");
    }

    #[test]
    fn a_sudden_shout_is_turned_down_without_bending_the_waves() {
        let shout = tone(0.2, |time| if time < 0.1 { 0.5 } else { 2.0 });
        let mut out = shout.clone();
        Limiter::default().process(&mut out);
        assert!(out.iter().all(|f| frame_peak(*f) <= CEILING + 1e-4));
        // Where a wave is cut off, it stays at the same value for a while.
        let flat =
            out.windows(4).filter(|w| w[0][0].abs() > 0.9 && w.iter().all(|f| f[0] == w[0][0])).count();
        assert_eq!(flat, 0);
    }
}
