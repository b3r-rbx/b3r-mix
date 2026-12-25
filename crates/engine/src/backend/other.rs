//! b3r Mix only plays sound on Windows. This lets the rest build and be tested
//! anywhere.

use super::{Failure, Run};
use crate::apps::Process;
use crate::engine::DeviceList;
use crate::model::{DeviceRef, Input};
use crate::puller::Puller;
use crate::Frame;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub fn capture(_: &Input, _: &Run, _: impl FnMut(&[Frame])) -> Result<(), Failure> {
    Err(Failure::Missing)
}

pub fn mic_level(_: DeviceRef) -> Result<u8, String> {
    Ok(100)
}

pub fn set_mic_level(_: DeviceRef, _: u8) -> Result<(), String> {
    Ok(())
}

pub fn is_held(_: u16) -> bool {
    false
}

pub fn turn_down(_: DeviceRef) -> Result<bool, String> {
    Ok(true)
}

pub fn render(_: &DeviceRef, _: &mut Puller, _: &Run) -> Result<(), Failure> {
    Err(Failure::Missing)
}

pub fn list_devices() -> Result<DeviceList, String> {
    Ok(DeviceList::default())
}

pub fn installed() -> Vec<String> {
    Vec::new()
}

pub fn is_running(_exe_prefix: &str) -> bool {
    false
}

pub fn prepare_audio_thread() {}

pub fn processes() -> Vec<Process> {
    Vec::new()
}

pub fn listen(_: u32, _: &Run, _: impl FnMut(&mut [Frame], Instant)) -> Result<(), Failure> {
    Err(Failure::Missing)
}

/// Only remembers its volume, for tests.
#[derive(Clone, Default)]
pub struct Session {
    pub pid: u32,
    pub device: String,
    pub app: String,
    pub id: String,
    pub level: Arc<Mutex<f32>>,
    pub peak: f32,
    pub muted: bool,
}

impl Session {
    pub fn volume(&self) -> Option<f32> {
        self.level.lock().ok().map(|level| *level)
    }

    pub fn set_volume(&self, volume: f32) -> bool {
        self.level.lock().map(|mut level| *level = volume).is_ok()
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn mute(&self, _: bool) -> bool {
        false
    }

    pub fn peak(&self) -> f32 {
        self.peak
    }
}

pub struct Sessions;

impl Sessions {
    pub fn new(_: Arc<AtomicBool>) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn list(&mut self) -> Vec<Session> {
        Vec::new()
    }
}

pub mod cables {
    use crate::cables::{Cable, CableError, Ends};
    use crate::model::DeviceRef;
    use std::path::PathBuf;

    pub fn driver_file() -> Option<PathBuf> {
        None
    }

    pub fn create(_: &[Cable]) -> Result<(), CableError> {
        Err(CableError::NoSteam)
    }

    pub fn remove() -> Result<(), CableError> {
        Ok(())
    }

    #[derive(Default)]
    pub struct Defaults;

    pub fn defaults() -> Defaults {
        Defaults
    }

    pub fn give_defaults_back(_: Defaults, _: Option<DeviceRef>, _: Option<DeviceRef>) {}

    pub fn use_by_default(_: DeviceRef, _: bool) -> Result<(), i32> {
        Ok(())
    }

    pub fn find(_: Cable) -> Option<Ends> {
        None
    }

    pub fn describe(code: i32) -> String {
        format!("error {code}")
    }

    pub fn run_as_administrator(_: &str) -> Result<i32, CableError> {
        Err(CableError::Refused)
    }
}
