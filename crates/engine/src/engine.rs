//! Runs the mixer on real devices.
//!
//! Each device has its own thread that only moves sound in or out of a queue. Apps are
//! looked after in [`crate::listeners`]. One more thread mixes, block by block. No device
//! sets the pace, so any of them can be unplugged and come back without the others
//! noticing.

use crate::backend::{self, Run};
use crate::dsp::chime::chime;
use crate::dsp::cracks::{Cracks, Health};
use crate::keys;
use crate::listeners::{self, Statuses};
use crate::mixer::{Mixer, Moment, SILENCE};
use crate::model::{DeviceRef, Input, MicSource, Settings, Talk, When, CHANNELS, INPUTS, OUTPUTS};
use crate::puller::Puller;
use crate::ring::Ring;
use crate::setup::is_virtual;
use crate::trial::{self, Subject, Tap, Trial};
use crate::{Frame, BLOCK, SAMPLE_RATE};
use serde::Serialize;
use std::path::PathBuf;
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
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    pub inputs: [StreamStatus; INPUTS],
    pub outputs: [StreamStatus; OUTPUTS],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// An app that has sound open, and the ids of the devices it does that on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub exe: String,
    /// What its maker calls it, or nothing.
    pub name: String,
    /// Also has the ones it records the sound of.
    pub plays_on: Vec<String>,
    /// The mics it uses right now.
    pub listens_to: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DeviceList {
    pub recording: Vec<DeviceInfo>,
    pub playback: Vec<DeviceInfo>,
    pub apps: Vec<AppInfo>,
}

/// The loudest moments since the last reading, and other things that change all the time.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Meters {
    pub inputs: [f32; INPUTS],
    pub channels: [f32; CHANNELS],
    pub outputs: [f32; OUTPUTS],
    pub ducked: bool,
    /// Whether the voice effects pause, because Voicemod plays a sound.
    pub paused: bool,
    /// Whether the key lets others hear the mic now.
    pub open: bool,
    pub trial: Option<trial::Report>,
}

pub fn list_devices() -> Result<DeviceList, String> {
    backend::list_devices()
}

/// How loud a mic is in Windows, from 0 to 100.
pub fn mic_level(mic: DeviceRef) -> Option<u8> {
    backend::mic_level(mic).ok()
}

pub fn set_mic_level(mic: DeviceRef, level: u8) -> Result<(), String> {
    backend::set_mic_level(mic, level)
        .map_err(|e| format!("Windows didn’t change the level of your mic: {e}"))
}

/// Makes a mic quieter in Windows, because it is too loud for itself.
pub fn turn_down(mic: DeviceRef) -> Result<(), String> {
    match backend::turn_down(mic) {
        Ok(true) => Ok(()),
        Ok(false) => Err("Windows can’t turn this mic down any further. Use the knob on the mic, or move away from it a little.".into()),
        Err(reason) => Err(format!("Windows didn’t turn your mic down: {reason}")),
    }
}

/// The names of programs on this PC, as they are in the Start menu.
pub fn installed() -> Vec<String> {
    backend::installed()
}

/// Whether any program whose file name starts with `exe_prefix` is open.
pub fn is_running(exe_prefix: &str) -> bool {
    backend::is_running(exe_prefix)
}

/// How many times this program is open, this one included.
pub fn running_copies() -> usize {
    let all = backend::processes();
    let own = all.iter().find(|p| p.pid == std::process::id());
    own.map_or(1, |own| all.iter().filter(|p| p.exe == own.exe).count())
}

/// Gives apps the volume they had, if b3r Mix was closed before it could do that.
pub fn put_volumes_back(file: PathBuf) {
    listeners::put_back(file);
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

/// The queues of the apps on one channel.
type Rings = Arc<Vec<Arc<Ring>>>;

pub(crate) struct Shared {
    pub settings: Mutex<Arc<Settings>>,
    pub apps: [Mutex<Rings>; INPUTS],
    inputs: [Arc<Ring>; INPUTS],
    outputs: [Arc<Ring>; OUTPUTS],
    input_peaks: [Peak; INPUTS],
    channel_peaks: [Peak; CHANNELS],
    output_peaks: [Peak; OUTPUTS],
    ducked: AtomicBool,
    duck_gain: AtomicU32,
    /// Lets the mic in use through without its effects.
    pub pause_effects: AtomicBool,
    /// Whether the key lets others hear the mic.
    open: AtomicBool,
    /// Lets the recording of a test through without the effects.
    pub plain: AtomicBool,
    /// Where a copy of one mix or mic goes while it's tested.
    pub tap: Mutex<Option<(Tap, Arc<Ring>)>>,
    /// Whether the mics are too loud for themselves.
    pub mics: Arc<[Health; 2]>,
    /// Only for the headphones.
    pub playback: Ring,
    /// Keeps the apps quiet, so that the playback can be heard.
    pub hush: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// How far the chosen channels are lowered right now.
    pub fn duck_gain(&self) -> f32 {
        f32::from_bits(self.duck_gain.load(Ordering::Relaxed))
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    apps: Arc<Statuses>,
    /// What each input and output is set to by now.
    from: [Input; INPUTS],
    to: [Option<DeviceRef>; OUTPUTS],
    inputs: [Option<Worker>; INPUTS],
    outputs: [Option<Worker>; OUTPUTS],
    trial: Option<Trial>,
}

impl Engine {
    /// `volumes` is a file for the volumes that apps had before.
    pub fn start(settings: &Settings, volumes: PathBuf) -> Self {
        crate::dsp::resample::prepare();
        let shared = Arc::new(Shared {
            settings: Mutex::new(Arc::new(settings.clone())),
            apps: Default::default(),
            inputs: Default::default(),
            outputs: Default::default(),
            input_peaks: Default::default(),
            channel_peaks: Default::default(),
            output_peaks: Default::default(),
            ducked: AtomicBool::new(false),
            duck_gain: AtomicU32::new(1f32.to_bits()),
            pause_effects: AtomicBool::new(false),
            open: AtomicBool::new(true),
            plain: AtomicBool::new(false),
            tap: Mutex::default(),
            mics: Arc::default(),
            playback: Ring::default(),
            hush: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let mixer = {
            let shared = shared.clone();
            spawn("mixer", move || mix_forever(&shared))
        };
        let apps = Arc::new(Statuses::default());
        let listeners = listeners::start(shared.clone(), apps.clone(), volumes);
        let mut engine = Self {
            shared,
            threads: vec![mixer, listeners],
            apps,
            from: Default::default(),
            to: Default::default(),
            inputs: Default::default(),
            outputs: Default::default(),
            trial: None,
        };
        engine.update(settings);
        engine
    }

    /// Takes over new settings, and restarts only the devices that changed.
    pub fn update(&mut self, settings: &Settings) {
        *lock(&self.shared.settings) = Arc::new(settings.clone());

        let from = settings.inputs();
        for (slot, wanted) in from.iter().enumerate() {
            if *wanted == self.from[slot] {
                continue;
            }
            let before = self.inputs[slot].take().map(Worker::stop);
            let ring = self.shared.inputs[slot].clone();
            let input = wanted.clone();
            if !matches!(input, Input::Recording(_) | Input::Playback(_)) {
                // Its queue empties by itself within a moment.
                continue;
            }
            // What comes out of another app was made there, so Windows can't turn it down first.
            let is_mic = matches!(&input, Input::Recording(mic) if slot < 2 && !is_virtual(&mic.name));
            let mics = self.shared.mics.clone();
            if slot < 2 {
                mics[slot].forget();
            }
            self.inputs[slot] = Some(Worker::start(before, move |run| {
                ring.clear();
                let mut cracks = Cracks::default();
                backend::capture(&input, run, |frames| {
                    if is_mic {
                        cracks.listen(frames, &mics[slot]);
                    }
                    ring.push(frames);
                })
            }));
        }
        let to = settings.outputs();
        for (slot, wanted) in to.iter().enumerate() {
            if *wanted == self.to[slot] {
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
        (self.from, self.to) = (from, to);
    }

    pub fn status(&self) -> Status {
        let of = |worker: &Option<Worker>| match worker {
            Some(worker) => worker.status(),
            None => StreamStatus::Off,
        };
        let apps = lock(&self.apps).clone();
        Status {
            inputs: std::array::from_fn(|i| {
                if self.from[i].plays_itself() {
                    apps[i].clone().unwrap_or(StreamStatus::Starting)
                } else {
                    of(&self.inputs[i])
                }
            }),
            outputs: std::array::from_fn(|i| of(&self.outputs[i])),
        }
    }

    pub fn meters(&self) -> Meters {
        let s = &self.shared;
        Meters {
            inputs: std::array::from_fn(|i| s.input_peaks[i].take()),
            channels: std::array::from_fn(|i| s.channel_peaks[i].take()),
            outputs: std::array::from_fn(|i| s.output_peaks[i].take()),
            ducked: s.ducked.load(Ordering::Relaxed),
            paused: s.pause_effects.load(Ordering::Relaxed),
            open: s.open.load(Ordering::Relaxed),
            trial: self.trial.as_ref().map(Trial::report),
        }
    }

    /// Whether the key for push to talk or push to mute lets others hear the mic now.
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::Relaxed)
    }

    /// Plays two short notes in the headphones, and nowhere else. They go up when others can
    /// hear the mic from now on, and down when they can't.
    pub fn chime(&self, up: bool) {
        self.shared.playback.push(&chime(up));
    }

    /// Whether this mic is so loud that it cuts off a part of the voice.
    pub fn cracks(&self, mic: MicSource) -> bool {
        self.shared.mics[mic as usize].cracks()
    }

    /// For when the mic was turned down.
    pub fn forget_cracks(&self) {
        self.shared.mics.iter().for_each(Health::forget);
    }

    /// Records something and plays it back.
    pub fn try_out(&mut self, subject: Subject) {
        // The one before has to stop first.
        self.trial = None;
        self.play_plain(false);
        self.trial = Some(Trial::start(self.shared.clone(), subject));
    }

    /// Whether the recording that plays goes without the effects, to compare.
    pub fn play_plain(&self, plain: bool) {
        self.shared.plain.store(plain, Ordering::Relaxed);
    }

    pub fn stop_trial(&mut self) {
        self.trial = None;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.trial = None;
        let workers = self.inputs.iter_mut().chain(&mut self.outputs);
        let stopping: Vec<_> = workers.filter_map(Option::take).map(Worker::stop).collect();
        for thread in stopping.into_iter().chain(self.threads.drain(..)) {
            let _ = thread.join();
        }
    }
}

/// Watches the key for push to talk or push to mute.
#[derive(Default)]
struct TalkKey {
    /// When it was held last.
    held: Option<Instant>,
}

impl TalkKey {
    fn is_open(&mut self, talk: &Talk, is_held: impl Fn(u16) -> bool) -> bool {
        let Some(code) = keys::code(&talk.key).filter(|_| talk.needs_key()) else { return true };
        let held = is_held(code);
        if held {
            self.held = Some(Instant::now());
        }
        match talk.when {
            When::Always => true,
            When::Held => {
                held || self.held.is_some_and(|at| at.elapsed() < Duration::from_millis(talk.hold_ms.into()))
            }
            When::Unheld => !held,
        }
    }
}

fn mix_forever(shared: &Shared) {
    backend::prepare_audio_thread();
    let mut mixer = Mixer::default();
    let mut sources = shared.inputs.clone().map(Source::new);
    let mut inputs = [SILENCE; INPUTS];
    let mut outputs = [SILENCE; OUTPUTS];
    let mut playback = Vec::with_capacity(BLOCK);
    let mut for_you;
    let mut settings = lock(&shared.settings).clone();
    let mut key = TalkKey::default();
    let mut due = Instant::now();

    while !shared.stop.load(Ordering::Relaxed) {
        due += BLOCK_TIME;
        let now = Instant::now();
        if let Some(early) = due.checked_duration_since(now) {
            std::thread::sleep(early);
        } else if now.duration_since(due) > GIVE_UP {
            due = now;
        }

        // Never wait for the screen. The next block picks up a change instead.
        if let Ok(latest) = shared.settings.try_lock() {
            if !Arc::ptr_eq(&settings, &latest) {
                settings = latest.clone();
            }
        }
        for ((source, apps), block) in sources.iter_mut().zip(&shared.apps).zip(&mut inputs) {
            source.follow(apps);
            source.pull(block);
        }
        playback.clear();
        shared.playback.pop_into(&mut playback, BLOCK);
        for_you = SILENCE;
        for_you[..playback.len()].copy_from_slice(&playback);
        let open = key.is_open(&settings.talk, backend::is_held);
        shared.open.store(open, Ordering::Relaxed);
        let now = Moment { bypass: shared.pause_effects.load(Ordering::Relaxed), open };
        let levels = mixer.process(&inputs, &for_you, &settings, now, &mut outputs);
        for (ring, block) in shared.outputs.iter().zip(&outputs) {
            ring.push(block);
        }
        if let Ok(Some((tap, copy))) = shared.tap.try_lock().as_deref() {
            copy.push(match tap {
                Tap::Mix(mix) => &outputs[*mix],
                Tap::Mic(mic) => &inputs[*mic],
            });
        }

        let raise = |peaks: &[Peak], values: &[f32]| {
            peaks.iter().zip(values).for_each(|(peak, value)| peak.raise(*value));
        };
        raise(&shared.input_peaks, &levels.inputs);
        raise(&shared.channel_peaks, &levels.channels);
        raise(&shared.output_peaks, &levels.outputs);
        shared.ducked.store(levels.ducked, Ordering::Relaxed);
        shared.duck_gain.store(levels.duck_gain.to_bits(), Ordering::Relaxed);
    }
}

/// Everything that comes in on one input: a device, or any number of apps.
struct Source {
    device: Puller,
    rings: Rings,
    apps: Vec<(Arc<Ring>, Puller)>,
}

impl Source {
    fn new(device: Arc<Ring>) -> Self {
        Self { device: Puller::new(device), rings: Rings::default(), apps: Vec::new() }
    }

    fn follow(&mut self, latest: &Mutex<Rings>) {
        let Ok(latest) = latest.try_lock() else { return };
        if Arc::ptr_eq(&self.rings, &latest) {
            return;
        }
        self.rings = latest.clone();
        self.apps.retain(|(ring, _)| self.rings.iter().any(|r| Arc::ptr_eq(r, ring)));
        for ring in self.rings.iter() {
            if !self.apps.iter().any(|(r, _)| Arc::ptr_eq(r, ring)) {
                self.apps.push((ring.clone(), Puller::new(ring.clone())));
            }
        }
    }

    fn pull(&mut self, block: &mut [Frame; BLOCK]) {
        self.device.pull(block);
        for (_, app) in &mut self.apps {
            let mut own = SILENCE;
            app.pull(&mut own);
            block.iter_mut().flatten().zip(own.iter().flatten()).for_each(|(sum, s)| *sum += s);
        }
    }
}

/// Keeps one device or app running, trying again whenever it goes away.
pub(crate) struct Worker {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<StreamStatus>>,
    thread: JoinHandle<()>,
}

impl Worker {
    /// `before` is the thread that used the same queue, which has to finish first.
    pub fn start(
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

    pub fn status(&self) -> StreamStatus {
        lock(&self.status).clone()
    }

    pub fn stop(self) -> JoinHandle<()> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread
    }
}

pub(crate) fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    std::thread::Builder::new().name(format!("b3r-{name}")).spawn(run).expect("Windows can start a thread")
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, DeviceRef, OutputSlot};

    #[test]
    fn mixes_in_real_time_and_stops_cleanly() {
        let mut settings = Settings::default();
        let mut engine = Engine::start(&settings, std::env::temp_dir().join("b3r-mix-no-volumes.json"));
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
    fn a_key_opens_or_closes_the_mic() {
        let talk = |when, hold_ms| Talk { when, key: "KeyV".into(), hold_ms };
        let (held, free) = (|code| code == 0x56, |_| false);
        let mut key = TalkKey::default();
        assert!(!key.is_open(&talk(When::Held, 60), free));
        assert!(key.is_open(&talk(When::Held, 60), held));
        assert!(key.is_open(&talk(When::Held, 60), free), "the last word still gets through");
        std::thread::sleep(Duration::from_millis(80));
        assert!(!key.is_open(&talk(When::Held, 60), free));
        assert!(!key.is_open(&talk(When::Unheld, 60), held));
        assert!(key.is_open(&talk(When::Unheld, 60), free));
        assert!(key.is_open(&talk(When::Always, 60), free));
        let without = Talk { key: String::new(), ..talk(When::Held, 60) };
        assert!(key.is_open(&without, free), "nobody is silent without a way to talk");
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
