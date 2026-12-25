//! Helps with choosing sound devices.

use crate::engine::{DeviceInfo, DeviceList};
use crate::model::{Action, DeviceRef, Input, Settings, HEADPHONES, OUTPUTS};

/// Words in the names of devices that only exist in software.
const VIRTUAL: [&str; 7] =
    ["virtual", "cable", "vb-audio", "voicemeeter", "wave link", "steam streaming", "b3r mix"];

/// Words in the names of mics that carry a changed voice.
const VOICE_CHANGERS: [&str; 4] = ["voicemod", "voice.ai", "morphvox", "clownfish"];

pub(crate) fn is_virtual(name: &str) -> bool {
    has_word(name, &VIRTUAL) || is_voice_changer(name)
}

pub(crate) fn is_voice_changer(name: &str) -> bool {
    has_word(name, &VOICE_CHANGERS)
}

fn has_word(name: &str, words: &[&str]) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|word| name.contains(word))
}

/// The device Windows uses by default if it is a real one, or else the first real one.
pub fn real_device(devices: &[DeviceInfo]) -> Option<DeviceRef> {
    let mut real: Vec<&DeviceInfo> = devices.iter().filter(|d| !is_virtual(&d.name)).collect();
    real.sort_by_key(|d| !d.is_default);
    real.first().map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() })
}

/// The mic that someone talks into, whatever else it goes through after.
pub fn own_mic(settings: &Settings, list: &DeviceList) -> Option<DeviceRef> {
    let chosen = [&settings.mics.main, &settings.mics.backup].into_iter().flatten();
    let mut real = chosen.filter(|mic| !is_virtual(&mic.name));
    real.find_map(|mic| here(mic, &list.recording)).or_else(|| real_device(&list.recording))
}

/// The mic that somebody talks into, whose level in Windows counts.
pub fn real_mic(settings: &Settings, list: &DeviceList) -> Option<DeviceRef> {
    let in_use = settings.mics.get(settings.source).as_ref().filter(|mic| !is_virtual(&mic.name));
    in_use.and_then(|mic| here(mic, &list.recording)).or_else(|| own_mic(settings, list))
}

/// The device as Windows knows it now, if it's connected.
pub fn here(wanted: &DeviceRef, list: &[DeviceInfo]) -> Option<DeviceRef> {
    let same =
        list.iter().find(|d| d.id == wanted.id).or_else(|| list.iter().find(|d| d.name == wanted.name));
    same.map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() })
}

/// A starting point for the first run. A voice changer comes before the real mic, which it
/// listens to itself. `programs` are the ones on this PC, as in [`crate::engine::installed`].
pub fn first_settings(list: &DeviceList, programs: &[String]) -> Settings {
    let changer = list.recording.iter().find(|d| is_voice_changer(&d.name));
    let changer = changer.map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() });
    let mut settings = Settings::default();
    let real = real_device(&list.recording);
    (settings.mics.main, settings.mics.backup) =
        if changer.is_some() { (changer, real) } else { (real, None) };
    settings.outputs[HEADPHONES] = real_device(&list.playback);

    let is_there = |exe: &str, name: &str| {
        let mut known = programs.iter().chain(list.apps.iter().map(|app| &app.exe));
        known.any(|found| found.eq_ignore_ascii_case(exe) || found.eq_ignore_ascii_case(name))
    };
    for channel in settings.channels.clone() {
        match channel.from {
            Input::App { exe, name } if !is_there(&exe, &name) => {
                settings.apply(Action::RemoveChannel { id: channel.id });
            }
            _ => {}
        }
    }
    settings.apply(Action::LetGo);
    settings
}

/// Which outputs go to a device that is also listened to. Those would hear themselves,
/// over and over.
pub fn loops(settings: &Settings) -> [bool; OUTPUTS] {
    let (inputs, outputs) = (settings.inputs(), settings.outputs());
    outputs.map(|output| {
        let Some(output) = output else { return false };
        inputs.iter().any(|input| match input {
            Input::Playback(source) => source.id == output.id,
            Input::Recording(source) => same_cable(&output.name, &source.name),
            _ => false,
        })
    })
}

/// The end of a cable that other apps listen to, when b3r Mix plays into `output`.
pub fn other_end(output: &DeviceRef, list: &DeviceList) -> Option<DeviceRef> {
    let end = list.recording.iter().find(|d| same_cable(&output.name, &d.name))?;
    Some(DeviceRef { id: end.id.clone(), name: end.name.clone() })
}

/// Whether two names are the ends of one virtual cable, such as "Speakers (VB-Audio
/// Virtual Cable)" and "CABLE Output (VB-Audio Virtual Cable)".
///
/// The part in brackets names the driver. Drivers with several cables number them in
/// front of it, as in "Line 2 (Virtual Audio Cable)". Both ends of b3r Mix's own cables
/// have the same name.
pub(crate) fn same_cable(playback: &str, recording: &str) -> bool {
    let cable = |name: &str| {
        let name = name.to_lowercase().replace("16ch", "").replace("16 ch", "");
        let (front, driver) = name.split_once('(')?;
        if front.starts_with("b3r mix") {
            return Some((front.to_string(), String::new()));
        }
        let number: String = front.chars().filter(char::is_ascii_digit).collect();
        Some((number, driver.to_string()))
    };
    is_virtual(playback) && cable(playback).is_some() && cable(playback) == cable(recording)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str, is_default: bool) -> DeviceInfo {
        DeviceInfo { id: format!("id of {name}"), name: name.into(), is_default }
    }

    fn device(name: &str) -> DeviceRef {
        DeviceRef { id: format!("id of {name}"), name: name.into() }
    }

    #[test]
    fn the_first_run_finds_the_mics_and_headphones() {
        let mut list = DeviceList {
            recording: vec![
                info("CABLE Output (VB-Audio Virtual Cable)", false),
                info("Microphone (Voicemod Virtual Audio Device (WDM))", true),
                info("Microphone (HyperX QuadCast)", false),
            ],
            playback: vec![
                info("CABLE Input (VB-Audio Virtual Cable)", true),
                info("Monitor (NVIDIA High Definition Audio)", false),
            ],
            apps: vec![],
        };
        let settings = first_settings(&list, &[]);
        let voicemod = device("Microphone (Voicemod Virtual Audio Device (WDM))");
        assert_eq!(settings.mics.main, Some(voicemod));
        assert_eq!(settings.mics.backup, Some(device("Microphone (HyperX QuadCast)")));
        assert_eq!(settings.outputs[0], Some(device("Monitor (NVIDIA High Definition Audio)")));
        assert_eq!(settings.outputs[1], None);

        list.recording.remove(1);
        let without = first_settings(&list, &[]);
        assert_eq!(without.mics.main, Some(device("Microphone (HyperX QuadCast)")));
        assert_eq!(without.mics.backup, None, "it can be chosen later");
    }

    #[test]
    fn the_first_run_has_channels_for_the_apps_on_this_pc() {
        let names = |settings: Settings| settings.channels.into_iter().map(|c| c.name).collect::<Vec<_>>();
        let programs = ["Discord", "OBS Studio (64bit)"].map(String::from);
        assert_eq!(names(first_settings(&DeviceList::default(), &programs)), ["Game", "Chat", "Browser"]);
        let from_the_store = ["spotify.exe".to_string()];
        let settings = first_settings(&DeviceList::default(), &from_the_store);
        assert_eq!(settings.removed(), None);
        assert_eq!(names(settings), ["Game", "Music", "Browser"]);
    }

    #[test]
    fn a_mix_that_would_hear_itself_is_found() {
        let outputs = [
            "Headset (WH-1000XM4)",
            "CABLE-B Input (VB-Audio Cable B)",
            "CABLE Input (VB-Audio Virtual Cable)",
            "b3r Mix Replay (b3r Mix Replay)",
        ];
        let mut settings = Settings::default();
        settings.ready = true;
        settings.outputs = outputs.map(|name| Some(device(name)));
        settings.mics.backup = Some(device("Headset (WH-1000XM4)"));
        settings.channels[0].from = Input::Recording(device("CABLE-A Output (VB-Audio Cable A)"));
        assert_eq!(loops(&settings), [false; OUTPUTS]);

        settings.channels[1].from = Input::Recording(device("CABLE Output (VB-Audio Virtual Cable)"));
        settings.channels[2].from = Input::Playback(device("Headset (WH-1000XM4)"));
        assert_eq!(loops(&settings), [true, false, true, false]);
        settings.uses.voice = false;
        assert_eq!(loops(&settings), [true, false, false, false], "nothing plays into that one now");
    }

    #[test]
    fn knows_the_two_ends_of_a_cable() {
        let output = "CABLE Output (VB-Audio Virtual Cable)";
        assert!(same_cable("CABLE Input (VB-Audio Virtual Cable)", output));
        assert!(same_cable("Speakers (VB-Audio Virtual Cable)", output));
        assert!(same_cable("CABLE In 16ch (VB-Audio Virtual Cable)", output));
        assert!(same_cable("Line 1 (Virtual Audio Cable)", "Line 1 (Virtual Audio Cable)"));
        assert!(!same_cable("Line 1 (Virtual Audio Cable)", "Line 2 (Virtual Audio Cable)"));
        assert!(same_cable("b3r Mix Stream (b3r Mix)", "b3r Mix Stream (2- Steam Streaming Microphone)"));
        assert!(!same_cable("b3r Mix Stream (b3r Mix)", "b3r Mix Voice (b3r Mix)"));
        assert!(!same_cable("CABLE-A Input (VB-Audio Cable A)", "CABLE-B Output (VB-Audio Cable B)"));
        assert!(!same_cable("Speakers (Realtek(R) Audio)", "Microphone (Realtek(R) Audio)"));
    }
}
