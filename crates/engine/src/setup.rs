//! Helps with choosing sound devices.

use crate::engine::{DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Devices, Input, InputSlot, OutputSlot, OUTPUTS};

/// Words in the names of devices that only exist in software.
const VIRTUAL: [&str; 8] =
    ["virtual", "cable", "vb-audio", "voicemod", "voicemeeter", "wave link", "steam streaming", "b3r mix"];

pub(crate) fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL.iter().any(|word| name.contains(word))
}

/// The device Windows uses by default if it is a real one, or else the first real one.
pub fn real_device(devices: &[DeviceInfo]) -> Option<DeviceRef> {
    let mut real: Vec<&DeviceInfo> = devices.iter().filter(|d| !is_virtual(&d.name)).collect();
    real.sort_by_key(|d| !d.is_default);
    real.first().map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() })
}

/// A starting point for the first run: Voicemod, the real mic, the headphones and the
/// usual apps. The cables are added with a button in the sound setup.
pub fn first_devices(list: &DeviceList) -> Devices {
    let voicemod = list
        .recording
        .iter()
        .find(|d| d.name.to_lowercase().contains("voicemod"))
        .map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() });

    let mut devices = Devices::default();
    devices.inputs[InputSlot::Voicemod as usize] = voicemod.map_or(Input::None, Input::Recording);
    devices.inputs[InputSlot::Backup as usize] =
        real_device(&list.recording).map_or(Input::None, Input::Recording);
    devices.outputs[OutputSlot::Headphones as usize] = real_device(&list.playback);
    choose_apps(&mut devices);
    devices
}

/// Every other app counts as the game, which saves choosing each new one.
pub fn choose_apps(devices: &mut Devices) {
    devices.inputs[InputSlot::Game as usize] = Input::Others;
    devices.inputs[InputSlot::Discord as usize] = Input::App { exe: "Discord.exe".into() };
    devices.inputs[InputSlot::Music as usize] = Input::App { exe: "Spotify.exe".into() };
    devices.inputs[InputSlot::Browser as usize] = Input::Browsers;
}

/// Which outputs go to a device that is also listened to. Those would hear themselves,
/// over and over.
pub fn loops(devices: &Devices) -> [bool; OUTPUTS] {
    std::array::from_fn(|slot| {
        let Some(output) = &devices.outputs[slot] else { return false };
        devices.inputs.iter().any(|input| match input {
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
    fn the_first_run_finds_voicemod_the_real_mic_and_headphones() {
        let list = DeviceList {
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
        let devices = first_devices(&list);
        assert_eq!(
            devices.inputs[0],
            Input::Recording(device("Microphone (Voicemod Virtual Audio Device (WDM))"))
        );
        assert_eq!(devices.inputs[1], Input::Recording(device("Microphone (HyperX QuadCast)")));
        assert_eq!(devices.outputs[0], Some(device("Monitor (NVIDIA High Definition Audio)")));
        assert_eq!(devices.outputs[1], None);
    }

    #[test]
    fn a_mix_that_would_hear_itself_is_found() {
        let outputs = [
            "Headset (WH-1000XM4)",
            "CABLE-B Input (VB-Audio Cable B)",
            "CABLE Input (VB-Audio Virtual Cable)",
            "b3r Mix Replay (b3r Mix Replay)",
        ];
        let mut devices = Devices { outputs: outputs.map(|name| Some(device(name))), ..Devices::default() };
        devices.inputs[1] = Input::Recording(device("Headset (WH-1000XM4)"));
        devices.inputs[2] = Input::Recording(device("CABLE-A Output (VB-Audio Cable A)"));
        assert_eq!(loops(&devices), [false; OUTPUTS]);

        devices.inputs[3] = Input::Recording(device("CABLE Output (VB-Audio Virtual Cable)"));
        devices.inputs[4] = Input::Playback(device("Headset (WH-1000XM4)"));
        assert_eq!(loops(&devices), [true, false, true, false]);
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
