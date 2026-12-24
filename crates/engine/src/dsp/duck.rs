//! Lowers the music while someone talks.

use crate::{gain_to_db, peak, Frame, BLOCK, SAMPLE_RATE};

const BLOCKS_PER_SECOND: f32 = SAMPLE_RATE as f32 / BLOCK as f32;
/// How far above the background noise counts as talking.
const ABOVE_FLOOR_DB: f32 = 14.0;
const QUIETEST_VOICE_DB: f32 = -48.0;
const LOUDEST_FLOOR_DB: f32 = -48.0;
const HOLD_SECONDS: f32 = 0.5;
const DOWN_SECONDS: f32 = 0.08;
const UP_SECONDS: f32 = 0.6;

/// Tells talking from background noise by following how loud the room is.
pub struct VoiceDetector {
    floor_db: f32,
    level_db: f32,
    hold: f32,
}

impl Default for VoiceDetector {
    fn default() -> Self {
        Self { floor_db: -60.0, level_db: -90.0, hold: 0.0 }
    }
}

impl VoiceDetector {
    pub fn process(&mut self, block: &[Frame]) -> bool {
        let now = gain_to_db(peak(block)).max(-90.0);
        // Peaks count at once and fade at 60 dB a second.
        self.level_db = now.max(self.level_db - 60.0 / BLOCKS_PER_SECOND);
        // The floor drops quickly to a quieter room and creeps up slowly, so
        // the pauses in speech keep it down.
        self.floor_db = if self.level_db < self.floor_db {
            self.floor_db + (self.level_db - self.floor_db) * 20.0 / BLOCKS_PER_SECOND
        } else {
            (self.floor_db + 2.0 / BLOCKS_PER_SECOND).min(self.level_db)
        }
        .clamp(-90.0, LOUDEST_FLOOR_DB);

        let threshold = (self.floor_db + ABOVE_FLOOR_DB).max(QUIETEST_VOICE_DB);
        if now > threshold {
            self.hold = HOLD_SECONDS;
        } else {
            self.hold = (self.hold - 1.0 / BLOCKS_PER_SECOND).max(0.0);
        }
        self.hold > 0.0
    }
}

/// Moves the music's volume down and back up without a jump.
pub struct Ducker {
    amount: f32,
}

impl Default for Ducker {
    fn default() -> Self {
        Self { amount: 0.0 }
    }
}

impl Ducker {
    /// Returns the gain for the end of this block. `low` is the gain while talking.
    pub fn next(&mut self, talking: bool, low: f32) -> f32 {
        let step = if talking {
            1.0 / (DOWN_SECONDS * BLOCKS_PER_SECOND)
        } else {
            -1.0 / (UP_SECONDS * BLOCKS_PER_SECOND)
        };
        self.amount = (self.amount + step).clamp(0.0, 1.0);
        let eased = self.amount * self.amount * (3.0 - 2.0 * self.amount);
        1.0 + (low - 1.0) * eased
    }

    pub fn is_low(&self) -> bool {
        self.amount > 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many blocks there are in this time.
    fn blocks(seconds: f32) -> usize {
        (seconds * BLOCKS_PER_SECOND) as usize
    }

    fn block(amplitude: f32) -> Vec<Frame> {
        (0..BLOCK)
            .map(|i| {
                let s = (i as f32 * 0.3).sin() * amplitude;
                [s, s]
            })
            .collect()
    }

    #[test]
    fn background_noise_is_not_talking() {
        let mut voice = VoiceDetector::default();
        let hiss = block(0.002); // -54 dB
        let talking = (0..blocks(2.0)).filter(|_| voice.process(&hiss)).count();
        assert_eq!(talking, 0);
    }

    #[test]
    fn speech_with_pauses_stays_detected_then_ends() {
        let mut voice = VoiceDetector::default();
        for i in 0..blocks(10.0) {
            let speaks = i % blocks(0.5) < blocks(0.3);
            let talking = voice.process(&block(if speaks { 0.2 } else { 0.001 }));
            assert!(talking, "lost the voice at block {i}");
        }
        let after = (0..blocks(2.0)).filter(|_| voice.process(&block(0.001))).count();
        assert!(after < blocks(0.75), "kept hearing a voice for {after} blocks");
    }

    #[test]
    fn music_goes_down_and_comes_back() {
        let mut ducker = Ducker::default();
        let mut gain = 1.0;
        for _ in 0..blocks(0.2) {
            gain = ducker.next(true, 0.25);
        }
        assert!((gain - 0.25).abs() < 1e-3);
        for _ in 0..blocks(1.0) {
            gain = ducker.next(false, 0.25);
        }
        assert!((gain - 1.0).abs() < 1e-3);
    }
}
