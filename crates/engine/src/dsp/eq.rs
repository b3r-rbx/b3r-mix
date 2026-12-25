//! Shapes the sound of a voice: a low cut, and eight bands that are an octave apart.
//!
//! The filters are the well-known ones from Robert Bristow-Johnson's "Audio EQ Cookbook".

use crate::model::{Equalizer, BANDS};
use crate::{Frame, SAMPLE_RATE};
use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2, TAU};

/// The first band has everything deeper, and the last one everything higher.
const HZ: [f64; BANDS] = [63.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0];
/// Bands that are this narrow add up to an even sound.
const Q: f64 = SQRT_2;
/// From where on the outer ones count, compared to their middle.
const REACH: f64 = SQRT_2;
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
    bands: [Band; BANDS + 1],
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
    db: [f64; BANDS],
}

impl From<&Equalizer> for Tone {
    fn from(eq: &Equalizer) -> Self {
        let hz = (eq.low_cut_hz as f64).max(NO_CUT_HZ);
        Self { low_cut_octave: hz.log2(), db: eq.bands.map(f64::from) }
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

    fn bands(self) -> [Band; BANDS + 1] {
        let shape = |n: usize| match n.checked_sub(1) {
            None => Shape::low_cut(self.low_cut_octave.exp2()),
            Some(0) => Shape::bass(HZ[0] * REACH, self.db[0]),
            Some(n) if n == BANDS - 1 => Shape::treble(HZ[n] / REACH, self.db[n]),
            Some(n) => Shape::middle(HZ[n], self.db[n], Q),
        };
        std::array::from_fn(|n| Band { shape: shape(n), ..Band::default() })
    }
}

/// The bands that sound like the bass, middle and treble from before version 1.1.
pub(crate) fn from_three(before: [i8; 3]) -> [i8; BANDS] {
    let [bass, middle, treble] = before.map(f64::from);
    let before = [
        Shape::bass(200.0, bass),
        Shape::middle(1_000.0, middle, FRAC_1_SQRT_2),
        Shape::treble(4_500.0, treble),
    ];
    // From 45 Hz to 14 kHz, which is all there is in a voice.
    let pitches: Vec<f64> = (0..34).map(|third| 45.0 * (third as f64 / 4.0).exp2()).collect();
    let wanted: Vec<f64> =
        pitches.iter().map(|hz| before.iter().map(|shape| shape.gain_db(*hz)).sum()).collect();
    let apart = |bands: [i8; BANDS]| -> f64 {
        let now = Tone { db: bands.map(f64::from), ..Tone::default() }.bands();
        let gain = |hz: f64| now[1..].iter().map(|band| band.shape.gain_db(hz)).sum::<f64>();
        pitches.iter().zip(&wanted).map(|(hz, wanted)| (gain(*hz) - wanted).powi(2)).sum()
    };
    let mut best = [0; BANDS];
    let mut least = apart(best);
    // One step on one band at a time, for as long as that gets closer.
    loop {
        let steps = (0..BANDS).flat_map(|n| [(n, 1), (n, -1)]).map(|(n, step)| {
            let mut next = best;
            next[n] = (next[n] + step).clamp(-12, 12);
            (apart(next), next)
        });
        match steps.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((closer, next)) if closer < least => (least, best) = (closer, next),
            _ => return best,
        }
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

    /// How much louder a pitch gets.
    fn gain_db(&self, hz: f64) -> f64 {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        // The last one belongs to a pitch that is twice as high.
        let (sin2, cos2) = (2.0 * sin * cos, 2.0 * cos * cos - 1.0);
        let power = |[now, one, two]: [f64; 3]| {
            (now + one * cos + two * cos2).powi(2) + (one * sin + two * sin2).powi(2)
        };
        10.0 * (power(self.b) / power([1.0, self.a[0], self.a[1]])).log10()
    }

    fn low_cut(hz: f64) -> Self {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        let alpha = sin / (2.0 * FRAC_1_SQRT_2);
        let b = (1.0 + cos) / 2.0;
        Self::new([b, -2.0 * b, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn middle(hz: f64, db: f64, q: f64) -> Self {
        let (sin, cos) = (TAU * hz / SAMPLE_RATE as f64).sin_cos();
        let (gain, alpha) = (10f64.powf(db / 40.0), sin / (2.0 * q));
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

    const FLAT: Equalizer = Equalizer { on: true, low_cut_hz: 0, bands: [0; BANDS] };

    fn band(n: usize, db: i8) -> Equalizer {
        let mut settings = FLAT;
        settings.bands[n] = db;
        settings
    }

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
        for (n, hz) in HZ.into_iter().enumerate() {
            let settings = band(n, 9);
            let outer = n == 0 || n == BANDS - 1;
            let there = gain(hz as f32, &settings);
            assert!(if outer { there > 6.5 } else { close(there, 9.0) }, "{there} dB at {hz}");
            for (other, hz) in HZ.into_iter().enumerate().filter(|(other, _)| other.abs_diff(n) > 1) {
                let there = gain(hz as f32, &settings);
                assert!(there < 1.5, "band {n} gives band {other} {there} dB");
            }
        }
        assert!(close(gain(30.0, &band(0, -9)), -9.0) && close(gain(16_000.0, &band(BANDS - 1, 12)), 12.0));
    }

    #[test]
    fn the_same_db_everywhere_is_nearly_even() {
        let all = Equalizer { bands: [6; BANDS], ..FLAT };
        for hz in [40.0, 90.0, 125.0, 700.0, 1000.0, 3000.0, 6000.0, 14_000.0] {
            let there = gain(hz, &all);
            assert!((5.0..9.0).contains(&there), "{there} dB at {hz}");
        }
    }

    #[test]
    fn older_settings_go_on_sounding_the_same() {
        assert_eq!(from_three([0; 3]), [0; BANDS]);
        let old = |three: [i8; 3], hz| {
            let [bass, middle, treble] = three.map(f64::from);
            Shape::bass(200.0, bass).gain_db(hz)
                + Shape::middle(1000.0, middle, FRAC_1_SQRT_2).gain_db(hz)
                + Shape::treble(4500.0, treble).gain_db(hz)
        };
        for (three, most) in [([-2, 0, 3], 0.6), ([4, -3, 5], 0.8), ([-12, 0, 12], 1.8), ([12, 12, -12], 1.8)]
        {
            let settings = Equalizer { bands: from_three(three), ..FLAT };
            for hz in
                [50.0, 80.0, 150.0, 200.0, 350.0, 700.0, 1000.0, 1500.0, 3000.0, 4500.0, 7000.0, 12_000.0]
            {
                let apart = gain(hz, &settings) as f64 - old(three, hz as f64);
                assert!(
                    apart.abs() < most,
                    "{three:?} is {apart} dB apart at {hz} Hz with {:?}",
                    settings.bands
                );
            }
        }
    }

    #[test]
    fn off_changes_nothing_and_switching_does_not_click() {
        let input = sine(200.0, 2.0);
        let settings = Equalizer { bands: [0, 9, 9, 0, 0, 0, -6, -6], low_cut_hz: 80, ..FLAT };
        let off = Equalizer { on: false, ..settings };
        assert_eq!(run(&mut EqState::default(), &input, &off), input);

        let mut state = EqState::default();
        let mut out = input.clone();
        for (i, block) in out.chunks_mut(BLOCK).enumerate() {
            let mut now = Equalizer { on: (i / 100) % 2 == 1, ..settings };
            now.bands[1] = if (i / 40) % 2 == 0 { 9 } else { -9 };
            state.process(block, &now);
        }
        let jump = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        // The sine itself moves by at most 0.0026 per frame, and up to 9 dB more here.
        assert!(jump < 0.0095, "jumped by {jump}");
    }

    #[test]
    fn both_sides_stay_apart() {
        let mut frames: Vec<Frame> = sine(100.0, 0.1).iter().map(|f| [f[0], 0.0]).collect();
        EqState::default().process(&mut frames, &band(1, 6));
        assert!(frames.iter().all(|f| f[1] == 0.0));
    }
}
