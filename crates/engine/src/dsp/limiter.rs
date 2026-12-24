//! Keeps a mix from ever going past full scale.

use crate::{frame_peak, smoothing, Frame};

const CEILING: f32 = 0.98;

pub struct Limiter {
    gain: f32,
    release: f32,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            gain: 1.0,
            release: smoothing(120.0),
        }
    }
}

impl Limiter {
    pub fn process(&mut self, frames: &mut [Frame]) {
        for frame in frames {
            self.gain += (1.0 - self.gain) * self.release;
            let peak = frame_peak(*frame);
            if peak * self.gain > CEILING {
                self.gain = CEILING / peak;
            }
            frame[0] *= self.gain;
            frame[1] *= self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_normal_levels_alone_and_catches_loud_ones() {
        let mut limiter = Limiter::default();
        let mut quiet = [[0.5, -0.5]; 100];
        limiter.process(&mut quiet);
        assert_eq!(quiet, [[0.5, -0.5]; 100]);

        let mut loud = [[2.5, -1.0]; 100];
        limiter.process(&mut loud);
        assert!(loud.iter().all(|f| frame_peak(*f) <= CEILING + 1e-4));
    }
}
