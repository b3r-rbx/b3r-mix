use super::{Failure, Run};
use crate::engine::{AppInfo, DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Input};
use crate::puller::Puller;
use crate::ring::Ring;
use crate::{Frame, SAMPLE_RATE};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use wasapi::{
    AudioClient, Device, DeviceEnumerator, DeviceState, Direction, SampleType, StreamMode, WasapiError,
    WaveFormat,
};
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
const RENDER_BUFFER: i64 = 30 * MS;
/// Sound kept ready for the device on top of what it takes at once. Everything
/// beyond this would only be delay.
const RENDER_SPARE: usize = SAMPLE_RATE as usize * 5 / 1000;
/// How often a waiting thread looks up to see whether it should stop.
const WAIT_MS: u32 = 100;
const APP_CHECK: Duration = Duration::from_secs(2);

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
            SERVICE_NOT_RUNNING => "The Windows sound service isn't running.".into(),
            _ => error.to_string(),
        })
    }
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

pub fn capture(input: &Input, ring: &Ring, run: &Run) -> Result<(), Failure> {
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: CAPTURE_BUFFER };
    let mut app = None;
    let mut client = match input {
        Input::None => return Ok(()),
        Input::Recording(device) => find_device(device, Direction::Capture)?.get_iaudioclient()?,
        Input::Playback(device) => find_device(device, Direction::Render)?.get_iaudioclient()?,
        Input::App { exe } => {
            let pid = main_process(&processes(), exe).ok_or(Failure::Missing)?;
            app = Some((exe, pid));
            AudioClient::new_application_loopback_client(pid, true)?
        }
    };
    client.initialize_client(&format(), Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    (run.started)();

    let mut bytes = Vec::new();
    let mut frames = Vec::new();
    let mut checked = Instant::now();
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
            let (count, _) = reader.read_from_device(&mut bytes)?;
            frames.clear();
            frames.extend(bytes[..count as usize * FRAME_BYTES].chunks_exact(FRAME_BYTES).map(to_frame));
            ring.push(&frames);
        }
        // A closed app doesn't end the stream, it only goes quiet.
        if let Some((exe, pid)) = app {
            if checked.elapsed() > APP_CHECK {
                checked = Instant::now();
                if main_process(&processes(), exe) != Some(pid) {
                    return Err(Failure::Missing);
                }
            }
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
    let mut ready = (period + RENDER_SPARE).min(size);

    let mut frames: Vec<Frame> = Vec::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut fill = |silent: bool| -> Result<(), Failure> {
        let left = client.get_current_padding()? as usize;
        if left == 0 && !silent {
            // It ran dry before this thread woke up, so keep more ready from now on.
            ready = (ready + RENDER_SPARE / 2).min(size);
        }
        let space = ready.saturating_sub(left);
        if space == 0 {
            return Ok(());
        }
        frames.clear();
        frames.resize(space, [0.0; 2]);
        if !silent {
            puller.pull(&mut frames);
        }
        bytes.clear();
        bytes.extend(frames.iter().flatten().flat_map(|s| s.to_le_bytes()));
        Ok(writer.write_to_device(&bytes, None)?)
    };
    fill(true)?;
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
        fill(false)?;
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
            if direction == Direction::Render {
                for pid in playing_processes(&device) {
                    let Some(process) = processes.iter().find(|p| p.pid == pid) else { continue };
                    if pid == own {
                        continue;
                    }
                    let known = apps.iter_mut().find(|a| a.exe.eq_ignore_ascii_case(&process.exe));
                    match known {
                        Some(app) if app.plays_on.contains(&id) => {}
                        Some(app) => app.plays_on.push(id.clone()),
                        None => apps.push(AppInfo { exe: process.exe.clone(), plays_on: vec![id.clone()] }),
                    }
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

/// Every process with a volume slider on this device.
fn playing_processes(device: &Device) -> HashSet<u32> {
    let mut found = HashSet::new();
    let Ok(sessions) = device.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else {
        return found;
    };
    for index in 0..sessions.get_count().unwrap_or(0) {
        if let Ok(pid) = sessions.get_session(index).and_then(|s| s.get_process_id()) {
            found.insert(pid);
        }
    }
    found.remove(&0);
    found
}

struct Process {
    pid: u32,
    parent: u32,
    exe: String,
}

fn processes() -> Vec<Process> {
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

/// Apps such as Discord run as many processes with one name. The one that started
/// the others stands for the whole app.
fn main_process(all: &[Process], exe: &str) -> Option<u32> {
    let same: Vec<&Process> = all.iter().filter(|p| p.exe.eq_ignore_ascii_case(exe)).collect();
    same.iter()
        .filter(|p| !same.iter().any(|other| other.pid == p.parent && other.pid != p.pid))
        .max_by_key(|p| {
            let children = same.iter().filter(|c| c.parent == p.pid).count();
            (children, std::cmp::Reverse(p.pid))
        })
        .map(|p| p.pid)
}

pub fn is_running(exe_prefix: &str) -> bool {
    let prefix = exe_prefix.to_lowercase();
    processes().iter().any(|p| p.exe.to_lowercase().starts_with(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_that_started_the_others_stands_for_the_app() {
        let p = |pid, parent, exe: &str| Process { pid, parent, exe: exe.into() };
        let all = [
            p(1, 0, "explorer.exe"),
            p(20, 10, "Discord.exe"),
            p(10, 1, "Discord.exe"),
            p(30, 10, "Discord.exe"),
            p(5, 1, "discord.exe"),
        ];
        assert_eq!(main_process(&all, "discord.exe"), Some(10));
        assert_eq!(main_process(&all, "Spotify.exe"), None);
    }

    #[test]
    fn finds_this_very_process() {
        let own = std::process::id();
        assert!(processes().iter().any(|p| p.pid == own));
    }
}
