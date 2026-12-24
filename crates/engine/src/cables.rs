//! b3r Mix's own virtual cables, which carry its outputs to other apps. How they are made
//! is in the Windows part of [`crate::backend`].

use crate::backend::cables as backend;
use crate::engine::{list_devices, DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Devices, Input, InputSlot, OutputSlot};
use crate::setup::real_device;
use serde::Serialize;

/// What the voice cable was called up to version 0.2.
const VOICE_BEFORE: &str = "b3r Mix Discord";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cable {
    Stream,
    Voice,
    /// Your voice by itself, for programs that record everything you hear on their own.
    Replay,
}

impl Cable {
    pub const ALL: [Cable; 3] = [Cable::Stream, Cable::Voice, Cable::Replay];

    /// What other apps show. Windows can add a number.
    pub fn name(self) -> &'static str {
        match self {
            Cable::Stream => "b3r Mix Stream",
            Cable::Voice => "b3r Mix Voice",
            Cable::Replay => "b3r Mix Replay",
        }
    }

    /// Whether both parts of a device's name, "Microphone (Driver)", say what it is.
    pub(crate) fn is_clear(self, device: &str) -> bool {
        device.matches(self.name()).count() == 2
    }
}

/// The two ends of a cable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ends {
    /// Where b3r Mix plays into.
    pub playback: DeviceRef,
    /// What other apps use as a mic.
    pub recording: DeviceRef,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Cables {
    /// The driver they run on comes with Steam.
    pub steam: bool,
    pub state: State,
}

/// Making the cables again helps with all of these but the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Missing,
    /// Only the one for replays is missing, as before version 0.4.
    NoReplay,
    /// Older versions gave them names that not every app shows or that say too little, and
    /// could leave Windows with a default mic that nobody can use.
    Outdated,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CableError {
    NoSteam,
    /// Everything is installed, but Windows doesn't show the devices.
    NotShown,
    /// The person said no when Windows asked for permission.
    Refused,
    /// An error number from Windows.
    Windows(i32),
}

impl CableError {
    /// Only a number gets from the helper with administrator rights to b3r Mix.
    pub fn code(self) -> i32 {
        match self {
            CableError::NoSteam => 2,
            CableError::NotShown => 3,
            CableError::Refused => 4,
            CableError::Windows(code) => code,
        }
    }

    pub fn from_code(code: i32) -> Self {
        match code {
            2 => CableError::NoSteam,
            3 => CableError::NotShown,
            4 => CableError::Refused,
            code => CableError::Windows(code),
        }
    }

    pub fn text(self) -> String {
        match self {
            CableError::NoSteam => {
                "Install Steam and open it once. b3r Mix uses the audio driver it brings.".into()
            }
            CableError::NotShown => {
                "Windows doesn't show the cables yet. Restart your PC and try again.".into()
            }
            CableError::Refused => "Windows needs your permission for this. Nothing was changed.".into(),
            CableError::Windows(code) => {
                format!("Windows couldn't add the cables: {} ({code:#010x})", backend::describe(code))
            }
        }
    }
}

/// Makes the cables that don't exist yet. Needs administrator rights.
pub fn create() -> Result<(), CableError> {
    backend::create()
}

/// Takes them away again. Needs administrator rights.
pub fn remove() -> Result<(), CableError> {
    backend::remove()
}

pub fn find(cable: Cable) -> Option<Ends> {
    backend::find(cable)
}

pub fn look() -> Cables {
    let names = Cable::ALL.map(|cable| find(cable).map(|ends| ends.recording.name));
    let mic_is_lost = || list_devices().is_ok_and(|list| lost_mic(&list));
    Cables { steam: backend::driver_file().is_some(), state: state(names, mic_is_lost) }
}

/// `names` is what other apps show, in the order of [`Cable::ALL`].
fn state([stream, voice, replay]: [Option<String>; 3], mic_is_lost: impl FnOnce() -> bool) -> State {
    let (Some(stream), Some(voice)) = (stream, voice) else { return State::Missing };
    let Some(replay) = replay else { return State::NoReplay };
    let names = [(Cable::Stream, stream), (Cable::Voice, voice), (Cable::Replay, replay)];
    if names.iter().all(|(cable, name)| cable.is_clear(name)) && !mic_is_lost() {
        State::Ready
    } else {
        State::Outdated
    }
}

/// Whether Windows uses a mic by default that nobody can use, although there is another.
fn lost_mic(list: &DeviceList) -> bool {
    let poor = |d: &DeviceInfo| d.is_default && is_poor_default(&d.name, false);
    list.recording.iter().any(poor) && real_device(&list.recording).is_some()
}

/// Whether this can't be what someone wants as their usual device: the silent one that
/// comes with Steam's driver, the stream as a mic, or a cable as headphones. Using one
/// with your voice as the usual mic is fine.
pub fn is_poor_default(name: &str, playback: bool) -> bool {
    let with_voice = [Cable::Voice.name(), VOICE_BEFORE, Cable::Replay.name()];
    if with_voice.iter().any(|cable| name.starts_with(cable)) {
        return playback;
    }
    name.starts_with(Cable::Stream.name()) || name.to_lowercase().contains("steam streaming microphone")
}

/// What Windows used by default at some moment.
pub use backend::Defaults;

pub fn defaults() -> Defaults {
    backend::defaults()
}

/// Puts the default devices back to what they were `before`, or to the person's own mic
/// and headphones if that was a device nobody can use.
pub fn give_defaults_back(before: Defaults, devices: &Devices) {
    let list = list_devices().unwrap_or_default();
    let mic = match &devices.inputs[InputSlot::Backup as usize] {
        Input::Recording(mic) if list.recording.iter().any(|d| d.id == mic.id) => Some(mic.clone()),
        _ => real_device(&list.recording),
    };
    let headphones = devices.outputs[OutputSlot::Headphones as usize].clone();
    backend::give_defaults_back(before, mic, headphones.or_else(|| real_device(&list.playback)));
}

/// Makes this the device that Windows gives to apps that don't choose one themselves.
pub fn use_by_default(device: DeviceRef, playback: bool) -> Result<(), String> {
    backend::use_by_default(device, playback)
        .map_err(|code| format!("Windows didn't change it: {} ({code:#010x})", backend::describe(code)))
}

/// Starts this program again with administrator rights, which Windows asks the person
/// about, and waits until it is done.
pub fn as_administrator(arguments: &str) -> Result<(), CableError> {
    match backend::run_as_administrator(arguments)? {
        0 => Ok(()),
        code => Err(CableError::from_code(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_mic_nobody_can_use_is_noticed() {
        let list = |default: &str, other: &str| DeviceList {
            recording: vec![
                DeviceInfo { id: "1".into(), name: default.into(), is_default: true },
                DeviceInfo { id: "2".into(), name: other.into(), is_default: false },
            ],
            ..DeviceList::default()
        };
        const REAL: &str = "Headset Microphone (Arctis 7 Chat)";
        assert!(lost_mic(&list("Microphone (Steam Streaming Microphone)", REAL)));
        assert!(lost_mic(&list("b3r Mix Stream (3- b3r Mix Stream)", REAL)));
        assert!(!lost_mic(&list("b3r Mix Voice (b3r Mix Voice)", REAL)));
        assert!(!lost_mic(&list("b3r Mix Discord (2- Steam Streaming Microphone)", REAL)));
        assert!(!lost_mic(&list("Microphone (Voicemod Virtual Audio Device (WDM))", REAL)));
        assert!(!lost_mic(&list("Microphone (Steam Streaming Microphone)", "b3r Mix Voice (b3r Mix Voice)")));
        assert!(is_poor_default("b3r Mix Voice (b3r Mix Voice)", true), "as headphones");
    }

    #[test]
    fn cables_from_older_versions_need_an_update() {
        let look = |names: [&str; 3], mic_is_lost| {
            state(names.map(|name| Some(name.to_string()).filter(|name| !name.is_empty())), || mic_is_lost)
        };
        const STREAM: &str = "b3r Mix Stream (3- b3r Mix Stream)";
        const VOICE: &str = "b3r Mix Voice (b3r Mix Voice)";
        const REPLAY: &str = "b3r Mix Replay (b3r Mix Replay)";
        assert_eq!(look([STREAM, VOICE, REPLAY], false), State::Ready);
        assert_eq!(look([STREAM, VOICE, REPLAY], true), State::Outdated);
        assert_eq!(
            look(["b3r Mix Stream (Steam Streaming Microphone)", VOICE, REPLAY], false),
            State::Outdated
        );
        assert_eq!(look([STREAM, "b3r Mix Discord (b3r Mix Discord)", REPLAY], false), State::Outdated);
        assert_eq!(look([STREAM, VOICE, ""], false), State::NoReplay);
        assert_eq!(look([STREAM, "", ""], false), State::Missing);
    }

    #[test]
    fn errors_survive_the_trip_as_a_number() {
        let each = [CableError::NoSteam, CableError::NotShown, CableError::Refused, CableError::Windows(-7)];
        for error in each {
            assert_eq!(CableError::from_code(error.code()), error);
            assert_ne!(error.code(), 0, "that means it worked");
        }
    }
}
