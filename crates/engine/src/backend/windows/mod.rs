pub mod cables;
mod programs;
mod volumes;

pub use programs::installed;
pub use volumes::{mic_level, set_mic_level, turn_down, Session, Sessions};

use super::{Failure, Run};
use crate::apps::Process;
use crate::engine::{AppInfo, DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Input};
use crate::puller::Puller;
use crate::{Frame, SAMPLE_RATE};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use wasapi::{
    AudioClient, Device, DeviceEnumerator, DeviceState, Direction, SampleType, SessionState, StreamMode,
    WasapiError, WaveFormat,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

const FRAME_BYTES: usize = size_of::<Frame>();
/// 100 ns units, as Windows counts them.
const MS: i64 = 10_000;
/// Room for a late thread. Sound is read as soon as it arrives, so a bigger buffer
/// here adds no delay.
const CAPTURE_BUFFER: i64 = 100 * MS;
/// The puller decides how much of it is used.
const RENDER_BUFFER: i64 = 50 * MS;
/// How often a waiting thread looks up to see whether it should stop.
const WAIT_MS: u32 = 100;
/// How long before the time stamp of a packet of an app's sound Windows gave it its
/// volume. Measured as 27 to 34 ms on Windows Server 2025, and always the same while one
/// stream runs.
const VOLUME_BEFORE_STAMP: Duration = Duration::from_millis(31);
/// How long after its time stamp a packet gets here.
const USUAL_AGE: Duration = Duration::from_millis(10);

const NOT_FOUND: u32 = 0x8007_0490;
const ACCESS_DENIED: u32 = 0x8007_0005;
const DEVICE_INVALIDATED: u32 = 0x8889_0004;
const DEVICE_IN_USE: u32 = 0x8889_000A;
const SERVICE_NOT_RUNNING: u32 = 0x8889_0010;

impl From<WasapiError> for Failure {
    fn from(error: WasapiError) -> Self {
        let code = match &error {
            WasapiError::Windows(e) => e.code().0 as u32,
            WasapiError::DeviceNotFound(_) => return Failure::Missing,
            _ => 0,
        };
        Failure::Failed(match code {
            NOT_FOUND | DEVICE_INVALIDATED => return Failure::Missing,
            ACCESS_DENIED => {
                "Windows is blocking it. Allow desktop apps to use the microphone in Windows privacy settings.".into()
            }
            DEVICE_IN_USE => "Another app is using this device all by itself.".into(),
            SERVICE_NOT_RUNNING => "The Windows sound service isn’t running.".into(),
            _ => error.to_string(),
        })
    }
}

/// Whether a key or mouse button is down right now, whatever program is in front.
pub fn is_held(code: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    // SAFETY: it takes any number. The highest bit says that it's down.
    unsafe { GetAsyncKeyState(code.into()) < 0 }
}

/// Gets the calling thread ready for Windows audio calls and gives it the
/// priority that Windows keeps for sound.
pub fn prepare_audio_thread() {
    use windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
    let _ = wasapi::initialize_mta();
    let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    let mut index = 0;
    // Without it sound still works, only with less protection from a busy PC.
    unsafe { AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index) };
}

fn format() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None)
}

fn find_device(wanted: &DeviceRef, direction: Direction) -> Result<Device, Failure> {
    let enumerator = DeviceEnumerator::new()?;
    if let Ok(device) = enumerator.get_device(&wanted.id) {
        if matches!(device.get_state(), Ok(DeviceState::Active)) {
            return Ok(device);
        }
    }
    Ok(enumerator.get_device_collection(direction)?.get_device_with_name(&wanted.name)?)
}

/// Takes in the sound of a device.
pub fn capture(input: &Input, run: &Run, mut heard: impl FnMut(&[Frame])) -> Result<(), Failure> {
    let client = match input {
        Input::Recording(device) => find_device(device, Direction::Capture)?.get_iaudioclient()?,
        Input::Playback(device) => find_device(device, Direction::Render)?.get_iaudioclient()?,
        Input::None | Input::App { .. } | Input::Browsers | Input::Others => return Ok(()),
    };
    read(client, run, |frames, _| heard(frames))
}

/// Takes in the sound of one app and everything it started, at the volume Windows
/// plays it. Also tells when Windows gave each part that volume.
pub fn listen(pid: u32, run: &Run, mut heard: impl FnMut(&mut [Frame], Instant)) -> Result<(), Failure> {
    let client = AudioClient::new_application_loopback_client(pid, true)?;
    read(client, run, |frames, stamp| {
        let now = Instant::now();
        // Packets can arrive late on a busy PC, but their time stamps stay right.
        let age = stamp.and_then(|stamp| Some(Duration::from_nanos(clock().checked_sub(stamp)? * 100)));
        let age = age.filter(|age| *age < Duration::from_secs(1)).unwrap_or(USUAL_AGE);
        heard(frames, now.checked_sub(age + VOLUME_BEFORE_STAMP).unwrap_or(now));
    })
}

/// The clock Windows stamps sound with, in units of 100 ns.
fn clock() -> u64 {
    let (mut now, mut a_second) = (0, 0);
    // Neither fails on any Windows since XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut now);
        let _ = QueryPerformanceFrequency(&mut a_second);
    }
    (now as u128 * 10_000_000 / a_second.max(1) as u128) as u64
}

/// Hands over each packet with its time stamp, if it has one.
fn read(
    mut client: AudioClient,
    run: &Run,
    mut heard: impl FnMut(&mut [Frame], Option<u64>),
) -> Result<(), Failure> {
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: CAPTURE_BUFFER };
    client.initialize_client(&format(), Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    (run.started)();

    let mut bytes = Vec::new();
    let mut frames = Vec::new();
    while !run.stopped() {
        // Playback devices send nothing while nothing plays, so a timeout is fine.
        let _ = event.wait_for_event(WAIT_MS);
        loop {
            let waiting = reader.get_next_packet_size()?.unwrap_or(0) as usize;
            if waiting == 0 {
                break;
            }
            if bytes.len() < waiting * FRAME_BYTES {
                bytes.resize(waiting * FRAME_BYTES, 0);
            }
            let (count, info) = reader.read_from_device(&mut bytes)?;
            frames.clear();
            frames.extend(bytes[..count as usize * FRAME_BYTES].chunks_exact(FRAME_BYTES).map(to_frame));
            let stamp = (info.timestamp > 0 && !info.flags.timestamp_error).then_some(info.timestamp);
            heard(&mut frames, stamp);
        }
    }
    let _ = client.stop_stream();
    Ok(())
}

pub fn render(device: &DeviceRef, puller: &mut Puller, run: &Run) -> Result<(), Failure> {
    let mut client = find_device(device, Direction::Render)?.get_iaudioclient()?;
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: RENDER_BUFFER };
    client.initialize_client(&format(), Direction::Render, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let writer = client.get_audiorenderclient()?;
    if let Ok(session) = client.get_audiosessioncontrol() {
        let _ = session.set_display_name("b3r Mix");
        // Windows would otherwise turn this down whenever a call starts.
        let _ = session.set_ducking_preference(true);
    }

    let (period, _) = client.get_device_period()?;
    let period = (period * SAMPLE_RATE as i64 / (1000 * MS)) as usize;
    let size = client.get_buffer_size()? as usize;

    let mut frames: Vec<Frame> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut fill = || -> Result<(), Failure> {
        let left = client.get_current_padding()? as usize;
        puller.feed(&mut frames, left, period, size.saturating_sub(left));
        bytes.clear();
        bytes.extend(frames.iter().flatten().flat_map(|s| s.to_le_bytes()));
        Ok(writer.write_to_device(&bytes, None)?)
    };
    fill()?;
    client.start_stream()?;
    (run.started)();

    let mut last_event = Instant::now();
    while !run.stopped() {
        if event.wait_for_event(WAIT_MS).is_ok() {
            last_event = Instant::now();
        } else if last_event.elapsed() > Duration::from_secs(2) {
            // A running output always asks for more, so this one has gone away.
            return Err(Failure::Missing);
        }
        fill()?;
    }
    let _ = client.stop_stream();
    Ok(())
}

fn to_frame(bytes: &[u8]) -> Frame {
    let sample = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
    let clean = |s: f32| if s.is_finite() { s } else { 0.0 };
    [clean(sample(0)), clean(sample(4))]
}

pub fn list_devices() -> Result<DeviceList, String> {
    // Runs on its own thread, because the caller's may belong to a window.
    std::thread::spawn(|| {
        let _ = wasapi::initialize_mta();
        read_devices().map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "Windows stopped answering".to_string())?
}

fn read_devices() -> Result<DeviceList, WasapiError> {
    let enumerator = DeviceEnumerator::new()?;
    let processes = processes();
    let own = std::process::id();
    let mut apps: Vec<AppInfo> = Vec::new();

    let mut side = |direction: Direction| -> Result<Vec<DeviceInfo>, WasapiError> {
        let default = enumerator.get_default_device(direction).and_then(|d| d.get_id()).ok();
        let mut found = Vec::new();
        for device in &enumerator.get_device_collection(direction)? {
            let Ok(device) = device else { continue };
            let (Ok(id), Ok(name)) = (device.get_id(), device.get_friendlyname()) else {
                continue;
            };
            for pid in users(&device, direction == Direction::Capture) {
                let Some(process) = processes.iter().find(|p| p.pid == pid && pid != own) else { continue };
                let known = apps.iter().position(|a| a.exe.eq_ignore_ascii_case(&process.exe));
                let known = known.unwrap_or_else(|| {
                    let name = programs::app_name(pid).unwrap_or_default();
                    apps.push(AppInfo { exe: process.exe.clone(), name, ..AppInfo::default() });
                    apps.len() - 1
                });
                let app = &mut apps[known];
                let used =
                    if direction == Direction::Render { &mut app.plays_on } else { &mut app.listens_to };
                if !used.contains(&id) {
                    used.push(id.clone());
                }
            }
            found.push(DeviceInfo { is_default: default.as_ref() == Some(&id), id, name });
        }
        Ok(found)
    };

    let recording = side(Direction::Capture)?;
    let playback = side(Direction::Render)?;
    apps.sort_by_key(|a| a.exe.to_lowercase());
    Ok(DeviceList { recording, playback, apps })
}

/// Every process that has sound open on this device, or uses it at this moment.
fn users(device: &Device, only_now: bool) -> HashSet<u32> {
    let mut found = HashSet::new();
    let Ok(sessions) = device.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else {
        return found;
    };
    for index in 0..sessions.get_count().unwrap_or(0) {
        let Ok(session) = sessions.get_session(index) else { continue };
        match session.get_state() {
            Ok(SessionState::Active) => {}
            Ok(SessionState::Inactive) if !only_now => {}
            _ => continue,
        }
        if let Ok(pid) = session.get_process_id() {
            found.insert(pid);
        }
    }
    found.remove(&0);
    found
}

pub fn processes() -> Vec<Process> {
    let mut found = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            found.push(Process {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&entry.szExeFile[..length]),
            });
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

pub fn is_running(exe_prefix: &str) -> bool {
    let prefix = exe_prefix.to_lowercase();
    processes().iter().any(|p| p.exe.to_lowercase().starts_with(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_this_very_process() {
        let own = std::process::id();
        assert!(processes().iter().any(|p| p.pid == own));
    }
}
