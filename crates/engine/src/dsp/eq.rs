//! Shapes the sound of a voice: a low cut, bass, middle and treble.
//!
//! The filters are the well-known ones from Robert Bristow-Johnson's "Audio EQ Cookbook".

use crate::model::Equalizer;
use crate::{Frame, SAMPLE_RATE};
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

const BASS_HZ: f64 = 200.0;
const MIDDLE_HZ: f64 = 1_000.0;
const TREBLE_HZ: f64 = 4_500.0;
/// Below everything that can be heard, for when there is no low cut.
const NO_CUT_HZ: f64 = 5.0;
/// How far a slider's change goes per block. Small steps don't click.
const STEP_DB: f64 = 0.25;
const STEP_OCTAVES: f64 = 0.06;
/// Switching on or off takes 20 ms.
const FADE: f32 = 50.0 / SAMPLE_RATE as f32;

#[derive(Default)]
pub struct EqState {
    tone: Tone,
    bands: [Band; 4],
    /// 0 is the untouched mic, 1 is the changed one.
    blend: f32,
}

impl EqState {
    pub fn process(&mut self, frames: &mut [Frame], settings: &Equalizer) {
        if !settings.on && self.blend == 0.0 {
            return;
        }
        let wanted = Tone::from(settings);
        if self.blend == 0.0 {
            // Nothing of it is heard yet, so it can start right there.
            *self = Self { tone: wanted, bands: wanted.bands(), blend: 0.0 };
        } else if self.tone != wanted {
            self.tone = self.tone.toward(wanted);
            for (band, new) in self.bands.iter_mut().zip(self.tone.bands()) {
                band.shape = new.shape;
            }
        }
        let target = if settings.on { 1.0 } else { 0.0 };
        for frame in frames {
            self.blend += (target - self.blend).clamp(-FADE, FADE);
            for (side, sample) in frame.iter_mut().enumerate() {
                let changed = self.bands.iter_mut().fold(*sample as f64, |s, band| band.next(side, s));
                *sample += (changed as f32 - *sample) * self.blend;
            }
        }
        self.bands.iter_mut().for_each(Band::settle);
    }
}

/// What the sliders say, in numbers that can move bit by bit.
#[derive(Clone, Copy, Default, PartialEq)]
struct Tone {
    low_cut_octave: f64,
    /// Bass, middle and treble.
    db: [f64; 3],
}

impl From<&Equalizer> for Tone {
    fn from(eq: &Equalizer) -> Self {
        let hz = (eq.low_cut_hz as f64).max(NO_CUT_HZ);
        Self { low_cut_octave: hz.log2(), db: [eq.bass_db, eq.middle_db, eq.treble_db].map(f64::from) }
    }
}

impl Tone {
    fn toward(self, wanted: Self) -> Self {
        let step = |now: f64, wanted: f64, most: f64| now + (wanted - now).clamp(-most, most);
        Self {
            low_cut_octave: step(self.low_cut_octave, wanted.low_cut_octave, STEP_OCTAVES),
            db: std::array::from_fn(|i| step(self.db[i], wanted.db[i], STEP_DB)),
        }
    }

    fn bands(self) -> [Band; 4] {
        let [bass, middle, treble] = self.db;
        [
            Shape::low_cut(self.low_cut_octave.exp2()),
            Shape::bass(BASS_HZ, bass),
            Shape::middle(MIDDLE_HZ, middle),
            Shape::treble(TREBLE_HZ, treble),
        ]
        .map(|shape| Band { shape, ..Band::default() })
    }
}

/// One filter, with a memory for each side.
#[derive(Clone, Copy, Default)]
struct Band {
    shape: Shape,
    memory: [[f64; 2]; 2],
}

impl Band {
    fn next(&mut self, side: usize, input: f64) -> f64 {
        let Shape { b, a } = &self.shape;
        let memory = &mut self.memory[side];
        let output = b[0] * input + memory[0];
        memory[0] = b[1] * input - a[0] * output + memory[1];
        memory[1] = b[2] * input - a[1] * output;
        output
    }

    /// Processors slow down a lot on the tiny numbers that silence leaves behind.
    fn settle(&mut self) {
        self.memory.iter_mut().flatten().filter(|m| m.abs() < 1e-20).for_each(|m| *m = 0.0);
    }
}

/// How a filter weighs what went in and what came out before.
#[derive(Clone, Copy, Default)]
struct Shape {
    b: [f64; 3],
    a: [f64; 2],
}

impl Shape {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { b: b.map(|b| b / a[0]), a: [a[1] / a[0], a[2] / a[0]] }
    }

    fn low_cut(hz: f64) -> Self {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        let alpha = sin / (2.0 * FRAC_1_SQRT_2);
        let b = (1.0 + cos) / 2.0;
        Self::new([b, -2.0 * b, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn middle(hz: f64, db: f64) -> Self {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        let (gain, alpha) = (10f64.powf(db / 40.0), sin / (2.0 * FRAC_1_SQRT_2));
        Self::new(
            [1.0 + alpha * gain, -2.0 * cos, 1.0 - alpha * gain],
            [1.0 + alpha / gain, -2.0 * cos, 1.0 - alpha / gain],
        )
    }

    fn bass(hz: f64, db: f64) -> Self {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        Self::shelf(sin, cos, db)
    }

    fn treble(hz: f64, db: f64) -> Self {
        // The bass filter with high and low swapped.
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        let Shape { b, a } = Self::shelf(sin, -cos, db);
        Self { b: [b[0], -b[1], b[2]], a: [-a[0], a[1]] }
    }

    fn shelf(sin: f64, cos: f64, db: f64) -> Self {
        let gain = 10f64.powf(db / 40.0);
        let slope = gain.sqrt() * sin * 2f64.sqrt();
        let (up, down) = (gain + 1.0, gain - 1.0);
        Self::new(
            [
                gain * (up - down * cos + slope),
                2.0 * gain * (down - up * cos),
                gain * (up - down * cos - slope),
            ],
            [up + down * cos + slope, -2.0 * (down + up * cos), up + down * cos - slope],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gain_to_db, BLOCK};

    const FLAT: Equalizer = Equalizer { on: true, low_cut_hz: 0, bass_db: 0, middle_db: 0, treble_db: 0 };

    fn sine(hz: f32, seconds: f32) -> Vec<Frame> {
        let step = std::f32::consts::TAU * hz / SAMPLE_RATE as f32;
        (0..(seconds * SAMPLE_RATE as f32) as usize).map(|n| [(n as f32 * step).sin() * 0.1; 2]).collect()
    }

    fn run(state: &mut EqState, input: &[Frame], settings: &Equalizer) -> Vec<Frame> {
        let mut out = input.to_vec();
        out.chunks_mut(BLOCK).for_each(|block| state.process(block, settings));
        out
    }

    /// How much louder a tone gets, in dB.
    fn gain(hz: f32, settings: &Equalizer) -> f32 {
        let out = run(&mut EqState::default(), &sine(hz, 0.5), settings);
        gain_to_db(crate::peak(&out[out.len() / 2..]) / 0.1)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.5
    }

    #[test]
    fn each_slider_changes_its_own_part() {
        for hz in [60.0, 1000.0, 10_000.0] {
            assert!(gain(hz, &FLAT).abs() < 0.05);
        }
        let bass = Equalizer { bass_db: 6, ..FLAT };
        assert!(close(gain(50.0, &bass), 6.0) && close(gain(3000.0, &bass), 0.0));
        let middle = Equalizer { middle_db: -9, ..FLAT };
        assert!(close(gain(1000.0, &middle), -9.0));
        assert!(gain(60.0, &middle) > -0.7 && gain(15_000.0, &middle) > -0.7);
        let treble = Equalizer { treble_db: 12, ..FLAT };
        assert!(close(gain(15_000.0, &treble), 12.0) && close(gain(300.0, &treble), 0.0));
    }

    #[test]
    fn the_low_cut_takes_out_rumble_and_leaves_the_voice() {
        let cut = Equalizer { low_cut_hz: 100, ..FLAT };
        assert!(gain(25.0, &cut) < -22.0);
        assert!(close(gain(100.0, &cut), -3.0));
        assert!(close(gain(300.0, &cut), 0.0));
    }

    #[test]
    fn off_changes_nothing_and_switching_does_not_click() {
        let input = sine(200.0, 2.0);
        let settings = Equalizer { bass_db: 9, treble_db: -6, low_cut_hz: 80, ..FLAT };
        let off = Equalizer { on: false, ..settings };
        assert_eq!(run(&mut EqState::default(), &input, &off), input);

        let mut state = EqState::default();
        let mut out = input.clone();
        for (i, block) in out.chunks_mut(BLOCK).enumerate() {
            let bass_db = if (i / 40) % 2 == 0 { 9 } else { -9 };
            state.process(block, &Equalizer { on: (i / 100) % 2 == 1, bass_db, ..settings });
        }
        let jump = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        // The sine itself moves by at most 0.0026 per frame, and up to 9 dB more here.
        assert!(jump < 0.0095, "jumped by {jump}");
    }

    #[test]
    fn both_sides_stay_apart() {
        let mut frames: Vec<Frame> = sine(100.0, 0.1).iter().map(|f| [f[0], 0.0]).collect();
        EqState::default().process(&mut frames, &Equalizer { bass_db: 6, ..FLAT });
        assert!(frames.iter().all(|f| f[1] == 0.0));
    }
}
