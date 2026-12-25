//! Keeps a voice equally loud, whether someone leans back or gets excited.
//!
//! Only talking counts. In a pause everything stays the way it is, so that the noise of the
//! room doesn't come up.

use super::shelf::power_to_db;
use crate::model::Auto;
use crate::{db_to_gain, smoothing, Frame, SAMPLE_RATE};

/// The power is looked at in pieces of 10 ms.
const PIECE: usize = SAMPLE_RATE as usize / 100;
const PIECES_PER_SECOND: f32 = 100.0;
/// The most that a loud voice is turned down.
const MOST_DOWN_DB: f32 = 20.0;
/// How far talking is over the noise of the room.
const OVER_ROOM_DB: f32 = 12.0;
/// Nobody talks as quietly as this.
const QUIET_DB: f32 = -60.0;
/// How fast the noise of the room can get louder.
const ROOM_DB_PER_SECOND: f32 = 2.0;
/// The end of a word is this much quieter, and hardly counts. After this many pieces
/// without a loud one, it is the voice that got quieter.
const END_OF_WORD_DB: f32 = 12.0;
const LONGEST_END: usize = 80;

pub struct AutoVolume {
    power: f32,
    counted: usize,
    room_db: f32,
    /// How loud the voice is, and how well that's known, from 0 to 1.
    voice: f32,
    known: f32,
    /// Pieces since the last loud one.
    quiet: usize,
    wanted_db: f32,
    gain_db: f32,
    glide: f32,
}

impl Default for AutoVolume {
    fn default() -> Self {
        Self {
            power: 0.0,
            counted: 0,
            room_db: QUIET_DB,
            voice: 0.0,
            known: 0.0,
            quiet: 0,
            wanted_db: 0.0,
            gain_db: 0.0,
            glide: smoothing(30.0),
        }
    }
}

impl AutoVolume {
    /// With `ignore` it stays as loud as it is, for a sound that isn't the voice.
    pub fn process(&mut self, frames: &mut [Frame], settings: &Auto, ignore: bool) {
        if !settings.on && self.gain_db.abs() < 0.01 {
            *self = Self::default();
            return;
        }
        for frame in frames {
            self.power += (frame[0] * frame[0]).max(frame[1] * frame[1]) / PIECE as f32;
            self.counted += 1;
            if self.counted == PIECE {
                if !ignore {
                    self.listen(settings);
                }
                (self.power, self.counted) = (0.0, 0);
            }
            let wanted = if settings.on { self.wanted_db } else { 0.0 };
            self.gain_db += (wanted - self.gain_db) * self.glide;
            let gain = db_to_gain(self.gain_db);
            *frame = frame.map(|sample| sample * gain);
        }
    }

    fn listen(&mut self, settings: &Auto) {
        let now = power_to_db(self.power);
        self.room_db = now.min(self.room_db + ROOM_DB_PER_SECOND / PIECES_PER_SECOND).max(-90.0);
        let known = power_to_db(self.voice);
        if now < QUIET_DB.max(self.room_db + OVER_ROOM_DB) {
            return;
        }
        let pieces = settings.seconds as f32 * PIECES_PER_SECOND / 2.0;
        self.quiet = if self.known > 0.0 && now < known - END_OF_WORD_DB { self.quiet + 1 } else { 0 };
        let is_end = (1..LONGEST_END).contains(&self.quiet);
        let learn = if is_end { 0.1 } else { 1.0 } / pieces;
        self.known += (1.0 - self.known) * learn;
        self.voice += (self.power - self.voice) * learn / self.known;
        let wanted = settings.loudness_db as f32 - power_to_db(self.voice);
        let wanted = wanted.clamp(-MOST_DOWN_DB, settings.most_db as f32);
        // Too loud hurts, so that is faster.
        let step = 20.0 / settings.seconds as f32 / PIECES_PER_SECOND;
        self.wanted_db += (wanted - self.wanted_db).clamp(-3.0 * step, step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gain_to_db, BLOCK};

    const ON: Auto = Auto { on: true, loudness_db: -20, most_db: 15, seconds: 2 };

    /// Words of a third of a second with pauses, in a room with some noise.
    fn talk(loud_db: f32, seconds: usize) -> Vec<Frame> {
        let word = |n: usize| n / (SAMPLE_RATE as usize / 3) % 2 == 0;
        let wave = |n: usize| (n as f32 * 0.05).sin();
        (0..seconds * SAMPLE_RATE as usize)
            .map(|n| [wave(n) * if word(n) { db_to_gain(loud_db + 3.0) } else { 0.0003 }; 2])
            .collect()
    }

    fn run(volume: &mut AutoVolume, frames: &[Frame], ignore: bool) -> Vec<Frame> {
        let mut out = frames.to_vec();
        out.chunks_mut(BLOCK).for_each(|block| volume.process(block, &ON, ignore));
        out
    }

    /// How loud the last second is.
    fn end(frames: &[Frame]) -> f32 {
        gain_to_db(crate::peak(&frames[frames.len() - SAMPLE_RATE as usize..])) - 3.0
    }

    #[test]
    fn a_voice_gets_equally_loud() {
        let mut volume = AutoVolume::default();
        for loud in [-30.0, -12.0, -20.0, -34.0] {
            let after = end(&run(&mut volume, &talk(loud, 9), false));
            assert!((after + 20.0).abs() < 2.0, "{loud} dB gets to {after} dB");
        }
        assert!((end(&run(&mut volume, &talk(-45.0, 12), false)) + 30.0).abs() < 1.0, "there is a limit");
    }

    #[test]
    fn a_pause_and_other_sounds_change_nothing() {
        let mut volume = AutoVolume::default();
        run(&mut volume, &talk(-30.0, 6), false);
        let gain = volume.gain_db;
        let room: Vec<Frame> = (0..480_000).map(|n| [(n as f32 * 0.1).sin() * 0.001; 2]).collect();
        run(&mut volume, &room, false);
        assert!((volume.gain_db - gain).abs() < 0.5, "from {gain} to {} dB", volume.gain_db);
        run(&mut volume, &talk(-3.0, 3), true);
        assert!((volume.gain_db - gain).abs() < 0.5);
    }

    #[test]
    fn off_changes_nothing_in_the_end() {
        let mut volume = AutoVolume::default();
        run(&mut volume, &talk(-30.0, 4), false);
        let mut out = talk(-30.0, 1);
        out.chunks_mut(BLOCK).for_each(|block| volume.process(block, &Auto { on: false, ..ON }, false));
        assert_eq!(out[40_000..], talk(-30.0, 1)[40_000..]);
    }
}
