//! The sound for muting the mic and opening it again.

use crate::{Frame, SAMPLE_RATE};
use std::f32::consts::{PI, TAU};

/// How long each of the two notes is: 70 ms.
const NOTE: usize = SAMPLE_RATE as usize * 7 / 100;
const LOW_HZ: f32 = 440.0;
const HIGH_HZ: f32 = 660.0;
/// Quiet enough for the middle of a game.
const LOUDNESS: f32 = 0.12;

/// Two notes that go up or down.
pub fn chime(up: bool) -> Vec<Frame> {
    let notes = if up { [LOW_HZ, HIGH_HZ] } else { [HIGH_HZ, LOW_HZ] };
    let note = |hz: f32| {
        (0..NOTE).map(move |n| {
            // Each one swells and fades, or it would click.
            let swell = (PI * n as f32 / NOTE as f32).sin().powi(2);
            [LOUDNESS * swell * (TAU * hz * n as f32 / SAMPLE_RATE as f32).sin(); 2]
        })
    };
    notes.into_iter().flat_map(note).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_peak;

    #[test]
    fn is_short_quiet_and_without_clicks() {
        for up in [true, false] {
            let sound = chime(up);
            assert_eq!(sound.len(), 2 * NOTE);
            assert!(sound.iter().copied().map(frame_peak).fold(0.0, f32::max) <= LOUDNESS);
            let steps = sound.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
            assert!(steps.fold(0.0, f32::max) < 0.015);
            assert!(frame_peak(sound[0]) < 1e-6 && frame_peak(sound[2 * NOTE - 1]) < 1e-4);
        }
    }

    #[test]
    fn goes_up_or_down() {
        // How often it crosses zero says how high a note is.
        let height = |part: &[Frame]| part.windows(2).filter(|p| (p[0][0] < 0.0) != (p[1][0] < 0.0)).count();
        let (up, down) = (chime(true), chime(false));
        assert!(height(&up[..NOTE]) < height(&up[NOTE..]));
        assert!(height(&down[..NOTE]) > height(&down[NOTE..]));
    }
}
