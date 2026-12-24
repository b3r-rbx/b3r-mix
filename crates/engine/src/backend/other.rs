//! b3r Mix only plays sound on Windows. This lets the rest build and be tested
//! anywhere.

use super::{Failure, Run};
use crate::engine::DeviceList;
use crate::model::{DeviceRef, Input};
use crate::puller::Puller;
use crate::ring::Ring;

pub fn capture(_: &Input, _: &Ring, _: &Run) -> Result<(), Failure> {
    Err(Failure::Missing)
}

pub fn render(_: &DeviceRef, _: &mut Puller, _: &Run) -> Result<(), Failure> {
    Err(Failure::Missing)
}

pub fn list_devices() -> Result<DeviceList, String> {
    Ok(DeviceList::default())
}

pub fn is_running(_exe_prefix: &str) -> bool {
    false
}

pub fn prepare_audio_thread() {}
