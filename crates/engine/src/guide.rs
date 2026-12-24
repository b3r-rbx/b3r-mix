//! Compares what other apps and Windows use with what fits b3r Mix, for the setup guide
//! and its warnings.

use crate::apps::Process;
use crate::backend;
use crate::cables::is_poor_default;
use crate::engine::{list_devices, AppInfo, DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Devices, Input, InputSlot, Settings, HEADPHONES, MIC, STREAM, VOICE};
use crate::programs::Program;
use crate::setup::{is_virtual, other_end, real_device, same_cable};
use serde::Serialize;

/// The sound devices, and what other programs do with them.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub list: DeviceList,
    pub processes: Vec<Process>,
}

impl Seen {
    /// Takes a moment, so nobody should have to wait for it.
    pub fn now() -> Result<Self, String> {
        Ok(Self { list: list_devices()?, processes: backend::processes() })
    }
}

/// What an app takes in right now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Uses {
    Closed,
    /// It's open, but doesn't listen to anything at the moment, or b3r Mix doesn't know yet
    /// what would be right.
    Nothing,
    Right {
        device: String,
    },
    Wrong {
        device: String,
    },
    /// The right one, and another one that has the same sounds in it.
    Both {
        device: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct App {
    pub program: Program,
    pub uses: Uses,
}

/// A sound that an app gets twice. Switching off `channel` in the mix `output` helps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Echo {
    pub program: Program,
    pub channel: usize,
    pub output: usize,
    /// Whether the app was seen listening, or this only happens if it does.
    pub now: bool,
}

/// What Windows gives to apps that don't choose a device themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Usual {
    pub device: String,
    /// What would be better.
    pub better: Option<String>,
    /// Nobody would hear anything this way.
    pub useless: bool,
}

/// The names of the devices to choose in other apps.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Names {
    pub mic: Option<String>,
    pub headphones: Option<String>,
    pub stream: Option<String>,
    pub voice: Option<String>,
}

/// Worth telling even when nobody opened the guide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Warning {
    Echo(Echo),
    /// The usual speakers of Windows.
    Speakers(Usual),
    Mic(Usual),
    App(App),
}

impl Warning {
    /// Stays the same for as long as it's about the same thing.
    pub fn key(&self) -> String {
        match self {
            Warning::Echo(Echo { program, channel, output, .. }) => {
                format!("echo {program:?} {channel} {output}").to_lowercase()
            }
            Warning::Speakers(_) => "speakers".into(),
            Warning::Mic(_) => "mic".into(),
            Warning::App(app) => format!("app {:?}", app.program).to_lowercase(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Guide {
    pub names: Names,
    pub speakers: Option<Usual>,
    pub mic: Option<Usual>,
    pub apps: Vec<App>,
    pub echoes: Vec<Echo>,
}

impl Guide {
    pub fn new(settings: &Settings, Seen { list, processes }: &Seen) -> Self {
        let devices = &settings.devices;
        let names = Names::new(devices, list);
        let apps: Vec<App> = Program::ALL
            .into_iter()
            .map(|program| look_at(program, names.wanted_by(program).is_some(), devices, list, processes))
            .collect();
        Self {
            names,
            speakers: usual_speakers(devices, list),
            mic: usual_mic(devices, list),
            echoes: apps.iter().flat_map(|app| echoes(app, settings)).collect(),
            apps,
        }
    }

    /// The most important one first.
    pub fn warnings(&self) -> Vec<Warning> {
        let useless = |usual: &Option<Usual>| usual.clone().filter(|usual| usual.useless);
        let mut found: Vec<Warning> =
            self.echoes.iter().filter(|e| e.now).copied().map(Warning::Echo).collect();
        found.extend(useless(&self.speakers).map(Warning::Speakers));
        found.extend(useless(&self.mic).map(Warning::Mic));
        let unfit = |app: &&App| matches!(app.uses, Uses::Wrong { .. } | Uses::Both { .. });
        found.extend(self.apps.iter().filter(unfit).cloned().map(Warning::App));
        found
    }
}

impl Names {
    fn new(devices: &Devices, list: &DeviceList) -> Self {
        let cable = |mix: usize| Some(other_end(devices.outputs[mix].as_ref()?, list)?.name);
        Self {
            mic: own_mic(devices, list).map(|mic| mic.name),
            headphones: devices.outputs[HEADPHONES].as_ref().map(|d| d.name.clone()),
            stream: cable(STREAM),
            voice: cable(VOICE),
        }
    }

    /// What this app should listen to.
    fn wanted_by(&self, program: Program) -> &Option<String> {
        match program {
            Program::Voicemod => &self.mic,
            Program::Obs => &self.stream,
            Program::Discord | Program::Roblox | Program::Nvidia => &self.voice,
        }
    }
}

/// The real mic, which is the backup mic in b3r Mix.
fn own_mic(devices: &Devices, list: &DeviceList) -> Option<DeviceRef> {
    let chosen = match &devices.inputs[InputSlot::Backup as usize] {
        Input::Recording(mic) if !is_virtual(&mic.name) => here(mic, &list.recording),
        _ => None,
    };
    chosen.or_else(|| real_device(&list.recording))
}

/// The device as Windows knows it now, if it's connected.
fn here(wanted: &DeviceRef, list: &[DeviceInfo]) -> Option<DeviceRef> {
    let same =
        list.iter().find(|d| d.id == wanted.id).or_else(|| list.iter().find(|d| d.name == wanted.name));
    same.map(|d| DeviceRef { id: d.id.clone(), name: d.name.clone() })
}

/// The device that Windows should give to apps that don't choose one themselves.
pub fn best_default(settings: &Settings, list: &DeviceList, playback: bool) -> Option<DeviceRef> {
    if playback {
        settings.devices.outputs[HEADPHONES].as_ref().and_then(|wanted| here(wanted, &list.playback))
    } else {
        own_mic(&settings.devices, list)
    }
}

fn usual(list: &[DeviceInfo]) -> Option<&DeviceInfo> {
    list.iter().find(|d| d.is_default)
}

/// Apps play straight to the headphones, so Windows should use the same ones.
fn usual_speakers(devices: &Devices, list: &DeviceList) -> Option<Usual> {
    let now = usual(&list.playback)?;
    let wanted = here(devices.outputs[HEADPHONES].as_ref()?, &list.playback);
    let better = wanted.filter(|wanted| wanted.id != now.id).map(|wanted| wanted.name);
    Some(Usual { device: now.name.clone(), useless: better.is_some() && is_virtual(&now.name), better })
}

fn usual_mic(devices: &Devices, list: &DeviceList) -> Option<Usual> {
    let now = usual(&list.recording)?;
    let better = own_mic(devices, list).filter(|_| is_poor_default(&now.name, false)).map(|mic| mic.name);
    Some(Usual { device: now.name.clone(), useless: better.is_some(), better })
}

/// `ready` is whether what it should listen to exists by now.
fn look_at(
    program: Program,
    ready: bool,
    devices: &Devices,
    list: &DeviceList,
    processes: &[Process],
) -> App {
    if !processes.iter().any(|p| Program::of(&p.exe) == Some(program)) {
        return App { program, uses: Uses::Closed };
    }
    if !ready {
        return App { program, uses: Uses::Nothing };
    }
    let own: Vec<&AppInfo> = list.apps.iter().filter(|a| Program::of(&a.exe) == Some(program)).collect();
    let carries = |mix: usize, name: &str| {
        devices.outputs[mix].as_ref().is_some_and(|output| same_cable(&output.name, name))
    };
    let mics = || {
        let named = |id: &String| list.recording.iter().find(|d| d.id == *id).map(|d| &d.name);
        own.iter().flat_map(|a| &a.listens_to).filter_map(named)
    };
    let fits = |name: &str| match program {
        Program::Voicemod => !is_virtual(name),
        Program::Obs => carries(STREAM, name),
        _ => carries(VOICE, name),
    };
    // Windows doesn't tell whether OBS records what plays there or plays something itself.
    // Neither belongs together with the stream mix, which has all of it already.
    let speakers = || {
        let named = |id: &String| list.playback.iter().find(|d| d.id == *id).map(|d| &d.name);
        let all = own.iter().flat_map(|a| &a.plays_on).filter_map(named);
        all.filter(|name| program == Program::Obs && !is_virtual(name))
    };
    let right = mics().find(|name| fits(name));
    let wrong = mics().find(|name| !fits(name));
    let uses = match (right, wrong) {
        (Some(_), Some(device)) if program == Program::Obs => Uses::Both { device: device.clone() },
        (Some(device), _) => match speakers().next() {
            Some(device) => Uses::Both { device: device.clone() },
            None => Uses::Right { device: device.clone() },
        },
        (None, Some(device)) => Uses::Wrong { device: device.clone() },
        (None, None) => Uses::Nothing,
    };
    App { program, uses }
}

/// Sounds the app has already and would get from the voice chat mix once more.
fn echoes(app: &App, settings: &Settings) -> Vec<Echo> {
    let now = match app.uses {
        Uses::Right { .. } | Uses::Both { .. } => true,
        Uses::Closed | Uses::Nothing => false,
        // Then it doesn't get this mix.
        Uses::Wrong { .. } => return Vec::new(),
    };
    let on = |channel: usize, mix: usize| settings.live.mix[channel][mix].on && !settings.muted[channel];
    let echo = |channel, output| Echo { program: app.program, channel, output, now };
    let twice = |channel: &usize| on(*channel, VOICE);
    match app.program {
        // They hear what they play themselves: the voices of friends.
        Program::Discord | Program::Roblox => home(app.program, &settings.devices)
            .filter(twice)
            .map(|channel| echo(channel, VOICE))
            .into_iter()
            .collect(),
        // Replays have everything that plays in the headphones.
        Program::Nvidia => {
            let apps = (MIC + 1..settings.muted.len()).filter(twice).filter(|c| on(*c, HEADPHONES));
            let voice = Some(MIC).filter(twice).filter(|mic| on(*mic, HEADPHONES));
            voice.map(|mic| echo(mic, HEADPHONES)).into_iter().chain(apps.map(|c| echo(c, VOICE))).collect()
        }
        Program::Voicemod | Program::Obs => Vec::new(),
    }
}

/// The channel that a program plays in.
fn home(program: Program, devices: &Devices) -> Option<usize> {
    let channels = || devices.inputs.iter().enumerate().skip(InputSlot::Game as usize);
    let chosen = |input: &Input| matches!(input, Input::App { exe } if Program::of(exe) == Some(program));
    let found = channels().find(|(_, input)| chosen(input));
    found.or_else(|| channels().find(|(_, input)| **input == Input::Others)).map(|(slot, _)| slot - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Cell, DeviceRef, OutputSlot, BROWSER, DISCORD, GAME, MUSIC};
    use crate::setup::choose_apps;

    const HEADSET: &str = "Headphones (Arctis 7 Game)";
    const HEADSET_MIC: &str = "Headset Microphone (Arctis 7 Chat)";
    const VOICE_CABLE: &str = "b3r Mix Voice (b3r Mix Voice)";
    const STREAM_CABLE: &str = "b3r Mix Stream (b3r Mix Stream)";

    fn info(name: &str, is_default: bool) -> DeviceInfo {
        DeviceInfo { id: format!("id of {name}"), name: name.into(), is_default }
    }

    fn settings() -> Settings {
        let mut settings = Settings::default();
        let device = |name: &str| DeviceRef { id: format!("id of {name}"), name: name.into() };
        choose_apps(&mut settings.devices);
        settings.devices.inputs[InputSlot::Backup as usize] = Input::Recording(device(HEADSET_MIC));
        for (slot, name) in OutputSlot::ALL.into_iter().zip([HEADSET, STREAM_CABLE, VOICE_CABLE]) {
            settings.apply(Action::SetOutput { slot, device: Some(device(name)) });
        }
        settings
    }

    /// `apps` are the file, what it listens to and what it plays on.
    fn list(apps: &[(&str, &[&str], &[&str])]) -> DeviceList {
        let ids = |names: &[&str]| names.iter().map(|name| format!("id of {name}")).collect();
        DeviceList {
            recording: vec![
                info(HEADSET_MIC, true),
                info(VOICE_CABLE, false),
                info(STREAM_CABLE, false),
                info("Microphone (Voicemod Virtual Audio Device (WDM))", false),
            ],
            playback: vec![info(HEADSET, true), info(VOICE_CABLE, false), info(STREAM_CABLE, false)],
            apps: apps
                .iter()
                .map(|(exe, mics, speakers)| AppInfo {
                    exe: exe.to_string(),
                    listens_to: ids(mics),
                    plays_on: ids(speakers),
                })
                .collect(),
        }
    }

    fn guide(settings: &Settings, apps: &[(&str, &[&str], &[&str])]) -> Guide {
        let open = |(n, exe): (usize, &str)| Process { pid: n as u32, parent: 0, exe: exe.into() };
        let processes = apps.iter().map(|app| app.0).enumerate().map(open).collect();
        Guide::new(settings, &Seen { list: list(apps), processes })
    }

    fn uses(guide: &Guide, program: Program) -> &Uses {
        &guide.apps.iter().find(|app| app.program == program).unwrap().uses
    }

    #[test]
    fn everything_set_up_right_gives_no_warning() {
        let guide = guide(
            &settings(),
            &[
                ("VoicemodV3.exe", &[HEADSET_MIC], &[HEADSET]),
                ("Discord.exe", &[VOICE_CABLE], &[HEADSET]),
                ("obs64.exe", &[STREAM_CABLE], &[]),
                ("nvcontainer.exe", &[VOICE_CABLE], &[HEADSET]),
            ],
        );
        assert_eq!(guide.warnings(), []);
        assert_eq!(uses(&guide, Program::Discord), &Uses::Right { device: VOICE_CABLE.into() });
        assert_eq!(uses(&guide, Program::Roblox), &Uses::Closed);
        assert_eq!(guide.names.voice.as_deref(), Some(VOICE_CABLE));
        assert_eq!(guide.names.stream.as_deref(), Some(STREAM_CABLE));
        assert_eq!(guide.names.mic.as_deref(), Some(HEADSET_MIC));
    }

    #[test]
    fn an_app_with_the_wrong_mic_is_found() {
        let found = guide(
            &settings(),
            &[
                ("VoicemodV3.exe", &[VOICE_CABLE], &[]),
                ("Discord.exe", &[HEADSET_MIC], &[HEADSET]),
                ("RobloxPlayerBeta.exe", &[STREAM_CABLE], &[HEADSET]),
                ("obs64.exe", &[], &[]),
            ],
        );
        let wrong = |device: &str| Uses::Wrong { device: device.into() };
        assert_eq!(uses(&found, Program::Voicemod), &wrong(VOICE_CABLE), "it would hear itself");
        assert_eq!(uses(&found, Program::Discord), &wrong(HEADSET_MIC));
        assert_eq!(uses(&found, Program::Roblox), &wrong(STREAM_CABLE));
        assert_eq!(uses(&found, Program::Obs), &Uses::Nothing);
        assert_eq!(found.warnings().len(), 3);
    }

    #[test]
    fn obs_must_not_record_the_same_twice() {
        let both = |device: &str| Uses::Both { device: device.into() };
        let desktop = guide(&settings(), &[("obs64.exe", &[STREAM_CABLE], &[HEADSET])]);
        assert_eq!(uses(&desktop, Program::Obs), &both(HEADSET));
        let mic = guide(&settings(), &[("obs64.exe", &[HEADSET_MIC, STREAM_CABLE], &[])]);
        assert_eq!(uses(&mic, Program::Obs), &both(HEADSET_MIC));
    }

    #[test]
    fn replays_with_an_echo_are_found() {
        let mut settings = settings();
        let on = Cell { on: true, vol: 50 };
        settings.apply(Action::SetCell { channel: MIC, output: HEADPHONES, cell: on });
        settings.apply(Action::SetCell { channel: GAME, output: VOICE, cell: on });
        settings.apply(Action::SetCell { channel: MUSIC, output: VOICE, cell: on });
        settings.apply(Action::ToggleMute { channel: MUSIC });
        let echo = |channel, output, now| Echo { program: Program::Nvidia, channel, output, now };

        let recording = guide(&settings, &[("nvcontainer.exe", &[VOICE_CABLE], &[HEADSET])]);
        let nvidia = |guide: &Guide| -> Vec<Echo> {
            guide.echoes.iter().filter(|e| e.program == Program::Nvidia).copied().collect()
        };
        assert_eq!(nvidia(&recording), [echo(MIC, HEADPHONES, true), echo(GAME, VOICE, true)]);
        assert_eq!(recording.warnings()[0], Warning::Echo(echo(MIC, HEADPHONES, true)));

        let idle = guide(&settings, &[("nvcontainer.exe", &[], &[])]);
        assert_eq!(nvidia(&idle), [echo(MIC, HEADPHONES, false), echo(GAME, VOICE, false)]);
        assert_eq!(idle.warnings(), [], "only a possibility");
    }

    #[test]
    fn friends_who_hear_themselves_are_found() {
        let mut settings = settings();
        let on = Cell { on: true, vol: 50 };
        settings.apply(Action::SetCell { channel: DISCORD, output: VOICE, cell: on });
        settings.apply(Action::SetCell { channel: GAME, output: VOICE, cell: on });
        settings.apply(Action::SetCell { channel: BROWSER, output: VOICE, cell: on });
        let apps: [(&str, &[&str], &[&str]); 2] = [
            ("Discord.exe", &[VOICE_CABLE], &[HEADSET]),
            ("RobloxPlayerBeta.exe", &[VOICE_CABLE], &[HEADSET]),
        ];
        let found = guide(&settings, &apps);
        let echo = |program, channel| Warning::Echo(Echo { program, channel, output: VOICE, now: true });
        assert_eq!(found.warnings(), [echo(Program::Discord, DISCORD), echo(Program::Roblox, GAME)]);
    }

    #[test]
    fn windows_should_use_the_headphones_and_a_real_mic() {
        let settings = settings();
        let mut list = list(&[]);
        for (devices, usual) in [(&mut list.playback, VOICE_CABLE), (&mut list.recording, STREAM_CABLE)] {
            devices.iter_mut().for_each(|d| d.is_default = d.name == usual);
        }
        let better = |device: &str, better: &str| Usual {
            device: device.into(),
            better: Some(better.into()),
            useless: true,
        };
        let guide = Guide::new(&settings, &Seen { list, processes: Vec::new() });
        assert_eq!(
            guide.warnings(),
            [
                Warning::Speakers(better(VOICE_CABLE, HEADSET)),
                Warning::Mic(better(STREAM_CABLE, HEADSET_MIC))
            ]
        );
    }

    #[test]
    fn nothing_is_wrong_before_the_cables_are_there() {
        let mut settings = settings();
        settings.apply(Action::SetOutput { slot: OutputSlot::Voice, device: None });
        let guide = guide(&settings, &[("Discord.exe", &[HEADSET_MIC], &[HEADSET])]);
        assert_eq!(uses(&guide, Program::Discord), &Uses::Nothing);
        assert_eq!((guide.names.voice.clone(), guide.warnings()), (None, vec![]));
    }

    #[test]
    fn every_warning_can_be_told_apart() {
        let app = |program| Warning::App(App { program, uses: Uses::Nothing });
        let echo = |channel, output| Echo { program: Program::Nvidia, channel, output, now: true };
        let each = [
            app(Program::Discord),
            app(Program::Obs),
            Warning::Echo(echo(MIC, HEADPHONES)),
            Warning::Echo(echo(GAME, VOICE)),
        ];
        let keys: std::collections::BTreeSet<String> = each.iter().map(Warning::key).collect();
        assert_eq!(keys.len(), each.len());
        assert!(keys.contains("echo nvidia 1 2") && keys.contains("app obs"), "{keys:?}");
    }

    #[test]
    fn other_real_speakers_are_only_mentioned_in_the_guide() {
        let mut list = list(&[]);
        list.playback[0].is_default = false;
        list.playback.push(info("Monitor (NVIDIA High Definition Audio)", true));
        let guide = Guide::new(&settings(), &Seen { list, processes: Vec::new() });
        assert_eq!(guide.warnings(), []);
        assert_eq!(guide.speakers.unwrap().better.as_deref(), Some(HEADSET));
    }
}
