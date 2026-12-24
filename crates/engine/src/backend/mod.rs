//! The part that talks to the operating system.
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

use crate::engine::StreamStatus;
use std::sync::atomic::AtomicBool;

/// Why a stream could not run. It is tried again after a moment either way.
pub enum Failure {
    /// The device is unplugged or the app isn't open.
    Missing,
    Failed(String),
}

impl From<Failure> for StreamStatus {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Missing => StreamStatus::Missing,
            Failure::Failed(reason) => StreamStatus::Failed { reason },
        }
    }
}

/// What a stream needs from the thread that runs it.
pub struct Run<'a> {
    pub stop: &'a AtomicBool,
    /// Called once sound can flow.
    pub started: &'a dyn Fn(),
}

impl Run<'_> {
    pub fn stopped(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
}
