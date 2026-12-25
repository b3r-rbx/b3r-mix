//! b3r Mix's own virtual cables, which carry its outputs to other apps. How they are made
//! is in the Windows part of [`crate::backend`].

use crate::backend::cables as backend;
use crate::engine::list_devices;
use crate::model::{DeviceRef, OutputSlot, Settings, HEADPHONES};
use crate::setup::{own_mic, real_device};
use serde::Serialize;

/// How the names of all of them start.
const OWN: &str = "b3r Mix ";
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

    /// How it's called on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Cable::Stream => "stream",
            Cable::Voice => "voice",
            Cable::Replay => "replay",
        }
    }

    /// The output that it carries.
    pub fn slot(self) -> OutputSlot {
        match self {
            Cable::Stream => OutputSlot::Stream,
            Cable::Voice => OutputSlot::Voice,
            Cable::Replay => OutputSlot::Replay,
        }
    }

    /// The ones that go with what someone uses b3r Mix for.
    pub fn needed(settings: &Settings) -> Vec<Cable> {
        Cable::ALL.into_iter().filter(|cable| settings.uses.has(cable.slot() as usize)).collect()
    }

    /// What other apps show. Windows can add a number.
    pub fn name(self) -> &'static str {
        match self {
            Cable::Stream => "b3r Mix Stream",
            Cable::Voice => "b3r Mix Voice",
            Cable::Replay => "b3r Mix Replay",
        }
    }

    /// Whether an output is free for this cable, or has it already. Other devices are
    /// somebody's choice.
    pub fn fits(self, settings: &Settings) -> bool {
        let chosen = &settings.outputs[self.slot() as usize];
        chosen.as_ref().is_none_or(|device| device.name.starts_with(OWN))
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
    pub stream: State,
    pub voice: State,
    pub replay: State,
}

impl Cables {
    /// Whether the ones that go with what someone uses b3r Mix for are all fine.
    pub fn are_ready(&self, settings: &Settings) -> bool {
        let state = |cable| match cable {
            Cable::Stream => self.stream,
            Cable::Voice => self.voice,
            Cable::Replay => self.replay,
        };
        Cable::needed(settings).into_iter().all(|cable| state(cable) == State::Ready)
    }
}

/// Making the cables again helps with all of these but the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Missing,
    /// Older versions gave them names that not every app shows or that say too little.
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
                "Windows doesn’t show the cables yet. Restart your PC and try again.".into()
            }
            CableError::Refused => "Windows needs your permission for this. Nothing was changed.".into(),
            CableError::Windows(code) => {
                format!("Windows couldn’t add the cables: {} ({code:#010x})", backend::describe(code))
            }
        }
    }
}

/// Makes these cables, apart from the ones that exist already. Needs administrator rights.
pub fn create(wanted: &[Cable]) -> Result<(), CableError> {
    backend::create(wanted)
}

/// Takes them away again. Needs administrator rights.
pub fn remove() -> Result<(), CableError> {
    backend::remove()
}

pub fn find(cable: Cable) -> Option<Ends> {
    backend::find(cable)
}

pub fn look() -> Cables {
    let [stream, voice, replay] =
        Cable::ALL.map(|cable| state(cable, find(cable).map(|ends| ends.recording.name)));
    Cables { steam: backend::driver_file().is_some(), stream, voice, replay }
}

/// `name` is what other apps show.
fn state(cable: Cable, name: Option<String>) -> State {
    match name {
        None => State::Missing,
        Some(name) if cable.is_clear(&name) => State::Ready,
        Some(_) => State::Outdated,
    }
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
pub fn give_defaults_back(before: Defaults, settings: &Settings) {
    let list = list_devices().unwrap_or_default();
    let headphones = settings.outputs[HEADPHONES].clone();
    let headphones = headphones.or_else(|| real_device(&list.playback));
    backend::give_defaults_back(before, own_mic(settings, &list), headphones);
}

/// Makes this the device that Windows gives to apps that don't choose one themselves.
pub fn use_by_default(device: DeviceRef, playback: bool) -> Result<(), String> {
    backend::use_by_default(device, playback)
        .map_err(|code| format!("Windows didn’t change it: {} ({code:#010x})", backend::describe(code)))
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
    fn a_default_that_nobody_can_use_is_noticed() {
        let poor = |name| is_poor_default(name, false);
        assert!(poor("Microphone (Steam Streaming Microphone)"));
        assert!(poor("b3r Mix Stream (3- b3r Mix Stream)"));
        assert!(!poor("b3r Mix Voice (b3r Mix Voice)"));
        assert!(!poor("b3r Mix Discord (2- Steam Streaming Microphone)"));
        assert!(!poor("Microphone (Voicemod Virtual Audio Device (WDM))"));
        assert!(is_poor_default("b3r Mix Voice (b3r Mix Voice)", true), "as headphones");
    }

    #[test]
    fn cables_from_older_versions_need_an_update() {
        let look = |cable, name: &str| state(cable, Some(name.into()));
        assert_eq!(look(Cable::Stream, "b3r Mix Stream (3- b3r Mix Stream)"), State::Ready);
        assert_eq!(look(Cable::Stream, "b3r Mix Stream (Steam Streaming Microphone)"), State::Outdated);
        assert_eq!(look(Cable::Voice, "b3r Mix Discord (b3r Mix Discord)"), State::Outdated);
        assert_eq!(state(Cable::Replay, None), State::Missing);
    }

    #[test]
    fn only_what_someone_uses_needs_a_cable() {
        let mut settings = Settings::default();
        assert_eq!(Cable::needed(&settings), Cable::ALL);
        let [missing, ready] = [State::Missing, State::Ready];
        let cables = Cables { steam: true, stream: missing, voice: ready, replay: ready };
        assert!(!cables.are_ready(&settings));
        settings.uses.stream = false;
        assert_eq!(Cable::needed(&settings), [Cable::Voice, Cable::Replay]);
        assert!(cables.are_ready(&settings));
    }

    #[test]
    fn a_cable_takes_no_place_that_has_another_device() {
        let mut settings = Settings::default();
        assert!(Cable::Stream.fits(&settings));
        for (name, fits) in
            [("b3r Mix Stream (b3r Mix Stream)", true), ("Line 1 (Virtual Audio Cable)", false)]
        {
            settings.outputs[1] = Some(DeviceRef { id: name.into(), name: name.into() });
            assert_eq!(Cable::Stream.fits(&settings), fits);
        }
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
