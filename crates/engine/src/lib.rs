//! The audio side of b3r Mix: a mic and up to 15 channels mixed into three separate mixes,
//! and your voice by itself for replays.
//!
//! [`model`] holds everything the person can change, [`mixer`] turns sound and
//! settings into the outputs, and [`engine`] runs it live on real devices.

pub mod apps;
pub mod cables;
pub mod dsp;
pub mod engine;
pub mod guide;
pub mod keys;
pub mod level;
mod listeners;
pub mod mixer;
pub mod model;
pub mod programs;
pub mod puller;
pub mod ring;
pub mod setup;
pub mod sign;
mod soundboard;
pub mod trial;
pub mod tune;

pub mod backend;

/// Everything inside the engine runs at this rate. Windows converts to and from
/// whatever each device uses.
pub const SAMPLE_RATE: u32 = 48_000;

/// Frames mixed per step: 2.5 ms.
pub const BLOCK: usize = 120;

/// One stereo sample.
pub type Frame = [f32; 2];

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-9).log10()
}

pub(crate) fn frame_peak(frame: Frame) -> f32 {
    frame[0].abs().max(frame[1].abs())
}

pub(crate) fn peak(frames: &[Frame]) -> f32 {
    frames.iter().fold(0.0, |p, f| p.max(frame_peak(*f)))
}

/// Smoothing coefficient for a one-pole filter that covers about 63% of the way
/// in `ms` milliseconds.
pub(crate) fn smoothing(ms: f32) -> f32 {
    1.0 - (-1000.0 / (ms * SAMPLE_RATE as f32)).exp()
}
