//! A small windowed-sinc interpolator, for nudging the speed of a stream by a
//! fraction of a percent.

use crate::Frame;
use std::sync::OnceLock;

/// Input frames needed around each output frame.
pub const TAPS: usize = 16;
const PHASES: usize = 256;

type Table = Vec<[f32; TAPS]>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=PHASES)
            .map(|phase| {
                let offset = phase as f64 / PHASES as f64;
                let center = (TAPS / 2 - 1) as f64 + offset;
                let mut taps = [0.0; TAPS];
                for (k, tap) in taps.iter_mut().enumerate() {
                    let x = k as f64 - center;
                    let sinc = if x.abs() < 1e-9 {
                        1.0
                    } else {
                        (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
                    };
                    let w = std::f64::consts::PI * x / (TAPS as f64 / 2.0);
                    // Blackman window, zero outside the taps.
                    let window = if x.abs() >= TAPS as f64 / 2.0 {
                        0.0
                    } else {
                        0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos()
                    };
                    *tap = sinc * window;
                }
                let sum: f64 = taps.iter().sum();
                taps.map(|t| (t / sum) as f32)
            })
            .collect()
    })
}

/// Builds the table ahead of time, so that no audio thread has to.
pub fn prepare() {
    table();
}

/// Reads between `input[TAPS / 2 - 1]` and the next frame. `input` holds at
/// least [`TAPS`] frames and `offset` is between 0 and 1.
pub fn interpolate(input: &[Frame], offset: f64) -> Frame {
    let table = table();
    let position = offset * PHASES as f64;
    let phase = (position as usize).min(PHASES - 1);
    let blend = (position - phase as f64) as f32;
    let (a, b) = (&table[phase], &table[phase + 1]);
    let mut out = [0.0; 2];
    for (k, frame) in input[..TAPS].iter().enumerate() {
        let tap = a[k] + (b[k] - a[k]) * blend;
        out[0] += frame[0] * tap;
        out[1] += frame[1] * tap;
    }
    out
}
