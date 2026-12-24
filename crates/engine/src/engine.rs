//! Runs the mixer on real devices.
//!
//! Each device has its own thread that only moves sound in or out of a queue. One
//! more thread mixes every 5 ms. No device sets the pace, so any of them can be
//! unplugged and come back without the others noticing.

use crate::backend::{self, Run};
use crate::mixer::{Mixer, INPUTS, SILENCE};
use crate::model::{Devices, Input, Settings, CHANNELS, MIXES};
use crate::puller::Puller;
use crate::ring::Ring;
use crate::{BLOCK, SAMPLE_RATE};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const BLOCK_TIME: Duration = Duration::from_micros(BLOCK as u64 * 1_000_000 / SAMPLE_RATE as u64);
/// Falling further behind than this means the PC slept, so don't try to catch up.
const GIVE_UP: Duration = Duration::from_millis(200);
const RETRY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum StreamStatus {
    /// Nothing is chosen.
    #[default]
    Off,
    Starting,
    Running,
    /// Unplugged, or the app isn't open. It starts by itself once it's back.
    Missing,
    Failed { reason: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    pub inputs: [StreamStatus; INPUTS],
    pub outputs: [StreamStatus; MIXES],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// An app that has sound open, and the devices it plays on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub exe: String,
    pub plays_on: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeviceList {
    pub recording: Vec<DeviceInfo>,
    pub playback: Vec<DeviceInfo>,
    pub apps: Vec<AppInfo>,
}

/// The loudest moments since the last reading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Meters {
    pub inputs: [f32; INPUTS],
    pub channels: [f32; CHANNELS],
    pub mixes: [f32; MIXES],
    pub ducked: bool,
}

pub fn list_devices() -> Result<DeviceList, String> {
    backend::list_devices()
}

/// Whether any program whose file name starts with `exe_prefix` is open.
pub fn is_running(exe_prefix: &str) -> bool {
    backend::is_running(exe_prefix)
}

/// A meter that remembers its highest value until someone reads it.
#[derive(Default)]
struct Peak(AtomicU32);

impl Peak {
    fn raise(&self, value: f32) {
        // For positive floats, comparing the bits compares the values.
        self.0.fetch_max(value.to_bits(), Ordering::Relaxed);
    }

    fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Ordering::Relaxed))
    }
}

struct Shared {
    settings: Mutex<Arc<Settings>>,
    inputs: [Arc<Ring>; INPUTS],
    outputs: [Arc<Ring>; MIXES],
    input_peaks: [Peak; INPUTS],
    channel_peaks: [Peak; CHANNELS],
    mix_peaks: [Peak; MIXES],
    ducked: AtomicBool,
    stop: AtomicBool,
}

pub struct Engine {
    shared: Arc<Shared>,
    mixer: Option<JoinHandle<()>>,
    devices: Devices,
    inputs: [Option<Worker>; INPUTS],
    outputs: [Option<Worker>; MIXES],
}

impl Engine {
    pub fn start(settings: &Settings) -> Self {
        crate::dsp::resample::prepare();
        let shared = Arc::new(Shared {
            settings: Mutex::new(Arc::new(settings.clone())),
            inputs: Default::default(),
            outputs: Default::default(),
            input_peaks: Default::default(),
            channel_peaks: Default::default(),
            mix_peaks: Default::default(),
            ducked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let mixer = {
            let shared = shared.clone();
            spawn("mixer", move || mix_forever(&shared))
        };
        let mut engine = Self {
            shared,
            mixer: Some(mixer),
            devices: Devices::default(),
            inputs: Default::default(),
            outputs: Default::default(),
        };
        engine.update(settings);
        engine
    }

    /// Takes over new settings, and restarts only the devices that changed.
    pub fn update(&mut self, settings: &Settings) {
        *lock(&self.shared.settings) = Arc::new(settings.clone());

        for (slot, wanted) in settings.devices.inputs.iter().enumerate() {
            if *wanted == self.devices.inputs[slot] {
                continue;
            }
            let before = self.inputs[slot].take().map(Worker::stop);
            let ring = self.shared.inputs[slot].clone();
            let input = wanted.clone();
            if input == Input::None {
                // Its queue empties by itself within a moment.
                continue;
            }
            self.inputs[slot] = Some(Worker::start(before, move |run| {
                ring.clear();
                backend::capture(&input, &ring, run)
            }));
        }
        for (slot, wanted) in settings.devices.outputs.iter().enumerate() {
            if *wanted == self.devices.outputs[slot] {
                continue;
            }
            let before = self.outputs[slot].take().map(Worker::stop);
            let ring = self.shared.outputs[slot].clone();
            let Some(device) = wanted.clone() else { continue };
            self.outputs[slot] = Some(Worker::start(before, move |run| {
                ring.clear();
                backend::render(&device, &mut Puller::new(ring.clone()), run)
            }));
        }
        self.devices = settings.devices.clone();
    }

    pub fn status(&self) -> Status {
        let of = |worker: &Option<Worker>| match worker {
            Some(worker) => lock(&worker.status).clone(),
            None => StreamStatus::Off,
        };
        Status {
            inputs: std::array::from_fn(|i| of(&self.inputs[i])),
            outputs: std::array::from_fn(|i| of(&self.outputs[i])),
        }
    }

    pub fn meters(&self) -> Meters {
        let s = &self.shared;
        Meters {
            inputs: std::array::from_fn(|i| s.input_peaks[i].take()),
            channels: std::array::from_fn(|i| s.channel_peaks[i].take()),
            mixes: std::array::from_fn(|i| s.mix_peaks[i].take()),
            ducked: s.ducked.load(Ordering::Relaxed),
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let workers = self.inputs.iter_mut().chain(&mut self.outputs);
        let stopping: Vec<_> = workers.filter_map(Option::take).map(Worker::stop).collect();
        for thread in stopping.into_iter().chain(self.mixer.take()) {
            let _ = thread.join();
        }
    }
}

fn mix_forever(shared: &Shared) {
    backend::prepare_audio_thread();
    let mut mixer = Mixer::default();
    let mut pullers = shared.inputs.clone().map(Puller::new);
    let mut inputs = [SILENCE; INPUTS];
    let mut outputs = [SILENCE; MIXES];
    let mut settings = lock(&shared.settings).clone();
    let mut due = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) {
        due += BLOCK_TIME;
        let now = Instant::now();
        if let Some(early) = due.checked_duration_since(now) {
            std::thread::sleep(early);
        } else if now.duration_since(due) > GIVE_UP {
            due = now;
        }

        // Never wait for the screen. The next block picks up the change instead.
        if let Ok(latest) = shared.settings.try_lock() {
            if !Arc::ptr_eq(&settings, &latest) {
                settings = latest.clone();
            }
        }
        for (puller, block) in pullers.iter_mut().zip(&mut inputs) {
            puller.pull(block);
        }
        let levels = mixer.process(&inputs, &settings, &mut outputs);
        for (ring, block) in shared.outputs.iter().zip(&outputs) {
            ring.push(block);
        }

        let raise = |peaks: &[Peak], values: &[f32]| {
            peaks.iter().zip(values).for_each(|(peak, value)| peak.raise(*value));
        };
        raise(&shared.input_peaks, &levels.inputs);
        raise(&shared.channel_peaks, &levels.channels);
        raise(&shared.mix_peaks, &levels.mixes);
        shared.ducked.store(levels.ducked, Ordering::Relaxed);
    }
}

/// Keeps one device running, trying again whenever it goes away.
struct Worker {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<StreamStatus>>,
    thread: JoinHandle<()>,
}

impl Worker {
    /// `before` is the thread that used the same queue, which has to finish first.
    fn start(
        before: Option<JoinHandle<()>>,
        mut stream: impl FnMut(&Run) -> Result<(), backend::Failure> + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(StreamStatus::Starting));
        let thread = {
            let (stop, status) = (stop.clone(), status.clone());
            spawn("device", move || {
                if let Some(before) = before {
                    let _ = before.join();
                }
                backend::prepare_audio_thread();
                let started = || *lock(&status) = StreamStatus::Running;
                while !stop.load(Ordering::Relaxed) {
                    let run = Run { stop: &stop, started: &started };
                    if let Err(failure) = stream(&run) {
                        *lock(&status) = failure.into();
                    }
                    let retry = Instant::now() + RETRY;
                    while Instant::now() < retry && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            })
        };
        Self { stop, status, thread }
    }

    fn stop(self) -> JoinHandle<()> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread
    }
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name(format!("b3r-{name}"))
        .spawn(run)
        .expect("Windows can start a thread")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, DeviceRef, OutputSlot};

    #[test]
    fn mixes_in_real_time_and_stops_cleanly() {
        let mut settings = Settings::default();
        let mut engine = Engine::start(&settings);
        settings.apply(Action::SetOutput {
            slot: OutputSlot::Stream,
            device: Some(DeviceRef { id: "none".into(), name: "none".into() }),
        });
        engine.update(&settings);
        let before = engine.shared.outputs[0].len();
        std::thread::sleep(Duration::from_millis(500));
        let mixed = engine.shared.outputs[0].len() - before;
        assert!((20_000..28_000).contains(&mixed), "mixed {mixed} frames in half a second");
        assert_eq!(engine.status().inputs[0], StreamStatus::Off);
        assert_eq!(engine.status().outputs[1], StreamStatus::Missing);
        drop(engine);
    }

    #[test]
    fn meters_keep_the_loudest_moment_until_read() {
        let peak = Peak::default();
        peak.raise(0.4);
        peak.raise(0.9);
        peak.raise(0.1);
        assert_eq!(peak.take(), 0.9);
        assert_eq!(peak.take(), 0.0);
    }
}
