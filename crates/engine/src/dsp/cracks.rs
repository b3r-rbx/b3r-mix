//! Notices a mic that is too loud for itself.
//!
//! A mic can only tell so much loudness. Whatever is above gets cut off, which sounds broken,
//! and nothing after the mic can bring it back. What was cut off is flat, and a voice never is.

use crate::{Frame, SAMPLE_RATE};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Samples of exactly the same value in a row. The top of a very deep and quiet tone can
/// have three or four.
const FLAT: usize = 5;
const LOUD: f32 = 0.2;
/// A mic that Windows changes to another speed isn't exactly flat any more, but stays at the
/// very top. A loud voice only gets there for a moment.
const TOP: f32 = 0.985;
/// So many cut off waves in one second can be heard.
const TOO_MANY: u32 = 15;
/// What each broken second adds, while every other one takes away one. That way, a single
/// knock on the mic doesn't count.
const BROKEN: u32 = 10;
const CERTAIN: u32 = 3 * BROKEN;
const MOST: u32 = 6 * BROKEN;

/// What is known about one mic, for others to see.
#[derive(Default)]
pub struct Health {
    /// Every wave that was cut off so far.
    cuts: AtomicU32,
    doubt: AtomicU32,
    cracks: AtomicBool,
}

impl Health {
    pub fn cuts(&self) -> u32 {
        self.cuts.load(Ordering::Relaxed)
    }

    /// Whether it keeps happening, or did a minute ago.
    pub fn cracks(&self) -> bool {
        self.cracks.load(Ordering::Relaxed)
    }

    /// For when something was done about it.
    pub fn forget(&self) {
        self.doubt.store(0, Ordering::Relaxed);
        self.cracks.store(false, Ordering::Relaxed);
    }

    fn add_second(&self, cuts: u32) {
        let before = self.doubt.load(Ordering::Relaxed);
        let doubt = if cuts >= TOO_MANY { (before + BROKEN).min(MOST) } else { before.saturating_sub(1) };
        self.doubt.store(doubt, Ordering::Relaxed);
        if doubt >= CERTAIN {
            self.cracks.store(true, Ordering::Relaxed);
        } else if doubt == 0 {
            self.cracks.store(false, Ordering::Relaxed);
        }
    }
}

/// Listens to one mic.
#[derive(Default)]
pub struct Cracks {
    last: f32,
    same: usize,
    top: usize,
    /// Since this second began.
    frames: usize,
    cuts: u32,
}

impl Cracks {
    pub fn listen(&mut self, frames: &[Frame], health: &Health) {
        for frame in frames {
            // A mic has one side that counts, and both are the same most of the time.
            let sample = if frame[0].abs() >= frame[1].abs() { frame[0] } else { frame[1] };
            let is_loud = sample.abs() > LOUD;
            self.same = if is_loud && sample == self.last { self.same + 1 } else { 1 };
            self.top = if sample.abs() > TOP { self.top + 1 } else { 0 };
            self.last = sample;
            if self.same == FLAT || (self.top == FLAT && self.same < FLAT) {
                self.cuts += 1;
                health.cuts.fetch_add(1, Ordering::Relaxed);
            }
            self.frames += 1;
            if self.frames == SAMPLE_RATE as usize {
                health.add_second(self.cuts);
                (self.frames, self.cuts) = (0, 0);
            }
        }
    }
}

/// Whether a recording of `seconds` with so many waves cut off sounds broken. People
/// don't talk all the time.
pub fn is_broken(cuts: u32, seconds: f32) -> bool {
    cuts as f32 > seconds * TOO_MANY as f32 / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deep voice at this loudness, as a mic with 16 bits gives it.
    fn voice(seconds: usize, loudness: f32) -> Vec<Frame> {
        let wave = |n: usize| {
            let time = n as f32 / SAMPLE_RATE as f32 * std::f32::consts::TAU;
            let word = (time * 1.5).sin().max(0.0);
            ((time * 90.0).sin() * 0.7 + (time * 450.0).sin() * 0.3) * word * loudness
        };
        let steps = |s: f32| (s.clamp(-1.0, 32767.0 / 32768.0) * 32768.0).round() / 32768.0;
        (0..seconds * SAMPLE_RATE as usize).map(|n| [steps(wave(n)); 2]).collect()
    }

    fn cracks(frames: &[Frame]) -> bool {
        let health = Health::default();
        Cracks::default().listen(frames, &health);
        health.cracks()
    }

    #[test]
    fn tells_a_broken_voice_from_a_loud_one() {
        for loudness in [0.0, 0.1, 0.3, 0.7, 0.99] {
            assert!(!cracks(&voice(10, loudness)), "{loudness} is fine");
        }
        assert!(cracks(&voice(10, 2.0)));
        // Turned down by Windows after it was cut off.
        let half: Vec<Frame> = voice(10, 2.0).iter().map(|f| f.map(|s| s * 0.43)).collect();
        assert!(cracks(&half));
    }

    #[test]
    fn a_knock_on_the_mic_is_no_reason_to_worry() {
        let mut frames = voice(1, 5.0);
        frames.extend(voice(12, 0.3));
        assert!(!cracks(&frames.repeat(3)));
    }

    #[test]
    fn it_is_over_a_minute_later_or_when_something_was_done() {
        let (health, mut mic) = (Health::default(), Cracks::default());
        mic.listen(&voice(4, 3.0), &health);
        assert!(health.cracks() && health.cuts() > 40);
        mic.listen(&voice(20, 0.3), &health);
        assert!(health.cracks());
        mic.listen(&voice(40, 0.3), &health);
        assert!(!health.cracks());

        mic.listen(&voice(6, 3.0), &health);
        assert!(health.cracks());
        health.forget();
        mic.listen(&voice(2, 0.3), &health);
        assert!(!health.cracks());
    }
}
