//! Sets the voice effects from a short recording of someone who talks.

use crate::dsp::cleanup::CleanupChain;
use crate::model::Cleanup;
use crate::{db_to_gain, frame_peak, gain_to_db, Frame, BLOCK, SAMPLE_RATE};

/// How loud the loud parts of a voice should be. That is as loud as most people are in a
/// voice chat, with some room left for a laugh.
const WANTED_DB: f32 = -16.0;
/// If less than this is between the voice and the pauses, the room is noisy.
const NOISY_DB: f32 = 35.0;
/// In a quiet room a bit of its sound may stay, because that sounds more natural.
const SOME: u8 = 85;
const MOST: u8 = 100;

/// How loud the loud parts and the pauses are, in decibels.
pub fn loudness(frames: &[Frame]) -> (f32, f32) {
    let power =
        |piece: &[Frame]| piece.iter().map(|f| frame_peak(*f).powi(2)).sum::<f32>() / piece.len() as f32;
    let mut pieces: Vec<f32> = frames.chunks_exact(SAMPLE_RATE as usize / 20).map(power).collect();
    pieces.sort_by(f32::total_cmp);
    let tenth = |n: usize| gain_to_db(pieces.get(pieces.len() * n / 10).copied().unwrap_or(0.0).sqrt());
    (tenth(9), tenth(1))
}

/// A voice with some effects that already know it. Finding that out takes a second or two.
pub struct Settled {
    pub effects: Cleanup,
    pub sound: Vec<Frame>,
    /// Goes on from here.
    pub chain: CleanupChain,
}

/// What suits this voice. One that comes `changed` out of a voice changer keeps its noise,
/// because that can belong to it.
pub fn tune(voice: &[Frame], changed: bool, before: &Cleanup) -> Settled {
    let mut effects = Cleanup { skip_sounds: before.skip_sounds, ..Cleanup::default() };
    let (loud, pauses) = loudness(voice);
    effects.noise.on = !changed;
    effects.noise.breaths = before.noise.breaths;
    effects.noise.strength = if loud - pauses < NOISY_DB { MOST } else { SOME };
    effects.pop.on = !changed;
    effects.ess.on = true;
    effects.eq.on = true;
    effects.auto.on = true;
    effects.comp.on = true;
    effects.comp.boost_db = 0;
    let mut settled = settle(voice, &effects.limited());
    let (now, _) = loudness(&settled.sound);
    effects.comp.boost_db = (WANTED_DB - now).round().max(0.0) as u8;
    settled.effects = effects.limited();
    // The boost comes last, so this is the same as doing all of it again.
    let boost = db_to_gain(settled.effects.comp.boost_db as f32);
    settled.sound.iter_mut().flatten().for_each(|sample| *sample *= boost);
    settled
}

/// The way it sounds with these effects.
pub fn settle(voice: &[Frame], effects: &Cleanup) -> Settled {
    let mut chain = CleanupChain::default();
    let mut sound = [voice, voice].concat();
    sound.chunks_mut(BLOCK).for_each(|block| chain.process(block, effects, false));
    Settled { effects: *effects, sound: sound.split_off(voice.len()), chain }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five seconds of words and pauses, with some noise from the room.
    fn voice(loudness: f32, noise: f32) -> Vec<Frame> {
        let mut seed = 1u32;
        let mut room = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as f32 / 32768.0 - 1.0
        };
        let wave = |n: usize| {
            let time = n as f32 / SAMPLE_RATE as f32 * std::f32::consts::TAU;
            let word = (time * 0.7).sin().max(0.0);
            (1..12).map(|k| (time * 130.0 * k as f32).sin() / k as f32).sum::<f32>() * word * 0.5
        };
        (0..5 * SAMPLE_RATE as usize).map(|n| [wave(n) * loudness + room() * noise; 2]).collect()
    }

    #[test]
    fn every_voice_gets_equally_loud() {
        for loud in [0.02, 0.05, 0.3, 1.0] {
            let voice = voice(loud, 0.0);
            // Its made-up sound isn't one that noise removal keeps.
            let Settled { effects, sound, .. } = tune(&voice, true, &Cleanup::default());
            let after = settle(&voice, &effects).sound;
            assert!(after.iter().zip(sound).all(|(a, b)| (a[0] - b[0]).abs() < 1e-3), "it's what comes out");
            let (after, _) = loudness(&after);
            assert!((after - WANTED_DB).abs() < 1.5, "{loud} gets to {after} dB with {effects:?}");
        }
        let whisper = tune(&voice(0.001, 0.0), true, &Cleanup::default());
        assert_eq!(whisper.effects.comp.boost_db, 18, "there is a limit");
    }

    #[test]
    fn a_noisy_room_needs_more_noise_removal() {
        let strength = |noise| tune(&voice(0.5, noise), false, &Cleanup::default()).effects.noise.strength;
        assert_eq!((strength(0.0001), strength(0.05)), (SOME, MOST));
    }

    #[test]
    fn a_voice_changer_keeps_its_sound() {
        let mut before = Cleanup { skip_sounds: false, ..Cleanup::default() };
        before.noise.breaths = false;
        let effects = tune(&voice(0.3, 0.01), true, &before).effects;
        assert!(!effects.noise.on && !effects.gate.on && effects.eq.on && effects.comp.on);
        assert!(!effects.skip_sounds && !effects.noise.breaths, "those are choices of their own");
    }
}
