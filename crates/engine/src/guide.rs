//! Compares what other apps and Windows use with what fits b3r Mix, for the setup guide
//! and its warnings.

use crate::apps::Process;
use crate::backend;
use crate::cables::is_poor_default;
use crate::engine::{list_devices, AppInfo, DeviceInfo, DeviceList};
use crate::model::{DeviceRef, Input, Settings, HEADPHONES, MIC, OUTPUTS, REPLAY, STREAM, VOICE};
use crate::programs::Program;
use crate::setup::{here, is_virtual, other_end, own_mic, same_cable};
use serde::Serialize;

type Outputs = [Option<DeviceRef>; OUTPUTS];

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
    pub replay: Option<String>,
}

/// Worth telling even when nobody opened the guide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Warning {
    /// The mic cuts off the loud parts of the voice.
    Loud,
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
            Warning::Loud => "loud".into(),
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
        let outputs = settings.outputs();
        let names = Names::new(settings, &outputs, list);
        let apps: Vec<App> = Program::ALL
            .into_iter()
            .map(|program| look_at(program, names.wanted_by(program).is_some(), &outputs, list, processes))
            .collect();
        Self {
            names,
            speakers: usual_speakers(&outputs, list),
            mic: usual_mic(settings, list),
            echoes: apps.iter().filter_map(|app| echo(app, settings)).collect(),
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
    fn new(settings: &Settings, outputs: &Outputs, list: &DeviceList) -> Self {
        let cable = |output: usize| Some(other_end(outputs[output].as_ref()?, list)?.name);
        Self {
            mic: own_mic(settings, list).map(|mic| mic.name),
            headphones: outputs[HEADPHONES].as_ref().map(|d| d.name.clone()),
            stream: cable(STREAM),
            voice: cable(VOICE),
            replay: cable(REPLAY),
        }
    }

    /// What this app should listen to.
    fn wanted_by(&self, program: Program) -> &Option<String> {
        match program {
            Program::Voicemod => &self.mic,
            Program::Obs => &self.stream,
            Program::Discord | Program::Roblox | Program::TeamSpeak | Program::Steam => &self.voice,
            Program::Nvidia => &self.replay,
        }
    }
}

/// The device that Windows should give to apps that don't choose one themselves.
pub fn best_default(settings: &Settings, list: &DeviceList, playback: bool) -> Option<DeviceRef> {
    if playback {
        settings.outputs[HEADPHONES].as_ref().and_then(|wanted| here(wanted, &list.playback))
    } else {
        own_mic(settings, list)
    }
}

fn usual(list: &[DeviceInfo]) -> Option<&DeviceInfo> {
    list.iter().find(|d| d.is_default)
}

/// Apps play straight to the headphones, so Windows should use the same ones.
fn usual_speakers(outputs: &Outputs, list: &DeviceList) -> Option<Usual> {
    let now = usual(&list.playback)?;
    let wanted = here(outputs[HEADPHONES].as_ref()?, &list.playback);
    let better = wanted.filter(|wanted| wanted.id != now.id).map(|wanted| wanted.name);
    Some(Usual { device: now.name.clone(), useless: better.is_some() && is_virtual(&now.name), better })
}

fn usual_mic(settings: &Settings, list: &DeviceList) -> Option<Usual> {
    let now = usual(&list.recording)?;
    let better = own_mic(settings, list).filter(|_| is_poor_default(&now.name, false)).map(|mic| mic.name);
    Some(Usual { device: now.name.clone(), useless: better.is_some(), better })
}

/// `ready` is whether what it should listen to exists by now.
fn look_at(
    program: Program,
    ready: bool,
    outputs: &Outputs,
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
    let carries = |output: usize, name: &str| {
        outputs[output].as_ref().is_some_and(|output| same_cable(&output.name, name))
    };
    let mics = || {
        let named = |id: &String| list.recording.iter().find(|d| d.id == *id).map(|d| &d.name);
        own.iter().flat_map(|a| &a.listens_to).filter_map(named)
    };
    let fits = |name: &str| match program {
        Program::Voicemod => !is_virtual(name),
        Program::Obs => carries(STREAM, name),
        Program::Discord | Program::Roblox | Program::TeamSpeak | Program::Steam => carries(VOICE, name),
        Program::Nvidia => carries(REPLAY, name),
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

/// A sound that the app would get twice.
fn echo(app: &App, settings: &Settings) -> Option<Echo> {
    let now = match app.uses {
        Uses::Right { .. } | Uses::Both { .. } => true,
        Uses::Closed | Uses::Nothing => false,
        // Then it doesn't get what b3r Mix sends it.
        Uses::Wrong { .. } => return None,
    };
    let on = |channel: usize, output: usize| settings.volume(channel, output).is_some();
    let (channel, output) = match app.program {
        // They hear what they play themselves: the voices of friends.
        program if program.is_for_friends() => (home(program, settings)?, VOICE),
        // Replays have everything that plays in the headphones. That can be your own voice.
        Program::Nvidia if on(MIC, REPLAY) => (MIC, HEADPHONES),
        _ => return None,
    };
    on(channel, output).then_some(Echo { program: app.program, channel, output, now })
}

/// The channel that a program plays in.
fn home(program: Program, settings: &Settings) -> Option<usize> {
    let find = |test: &dyn Fn(&Input) -> bool| settings.channels.iter().find(|c| test(&c.from));
    let own = find(&|from| matches!(from, Input::App { exe, .. } if Program::of(exe) == Some(program)));
    own.or_else(|| find(&|from| *from == Input::Others)).map(|channel| channel.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Cell, OutputSlot, BROWSER, CHAT, GAME, MUSIC};

    const HEADSET: &str = "Headphones (Arctis 7 Game)";
    const HEADSET_MIC: &str = "Headset Microphone (Arctis 7 Chat)";
    const VOICE_CABLE: &str = "b3r Mix Voice (b3r Mix Voice)";
    const STREAM_CABLE: &str = "b3r Mix Stream (b3r Mix Stream)";
    const REPLAY_CABLE: &str = "b3r Mix Replay (b3r Mix Replay)";

    fn info(name: &str, is_default: bool) -> DeviceInfo {
        DeviceInfo { id: format!("id of {name}"), name: name.into(), is_default }
    }

    fn settings() -> Settings {
        let mut settings = Settings::default();
        settings.apply(Action::FinishSetup);
        let device = |name: &str| DeviceRef { id: format!("id of {name}"), name: name.into() };
        settings.mics.main = Some(device("Microphone (Voicemod Virtual Audio Device (WDM))"));
        settings.mics.backup = Some(device(HEADSET_MIC));
        let names = [HEADSET, STREAM_CABLE, VOICE_CABLE, REPLAY_CABLE];
        for (slot, name) in OutputSlot::ALL.into_iter().zip(names) {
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
                info(REPLAY_CABLE, false),
                info("Microphone (Voicemod Virtual Audio Device (WDM))", false),
            ],
            playback: vec![
                info(HEADSET, true),
                info(VOICE_CABLE, false),
                info(STREAM_CABLE, false),
                info(REPLAY_CABLE, false),
            ],
            apps: apps
                .iter()
                .map(|(exe, mics, speakers)| AppInfo {
                    exe: exe.to_string(),
                    name: String::new(),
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
        let mut settings = settings();
        // Music for friends doesn't get to the cable for replays.
        let on = Cell { on: true, vol: 25 };
        settings.apply(Action::SetCell { channel: MUSIC, output: VOICE, cell: on });
        let guide = guide(
            &settings,
            &[
                ("VoicemodV3.exe", &[HEADSET_MIC], &[HEADSET]),
                ("Discord.exe", &[VOICE_CABLE], &[HEADSET]),
                ("obs64.exe", &[STREAM_CABLE], &[]),
                ("nvcontainer.exe", &[REPLAY_CABLE], &[HEADSET]),
            ],
        );
        assert_eq!(guide.warnings(), []);
        assert_eq!(uses(&guide, Program::Discord), &Uses::Right { device: VOICE_CABLE.into() });
        assert_eq!(uses(&guide, Program::Roblox), &Uses::Closed);
        assert_eq!(guide.names.voice.as_deref(), Some(VOICE_CABLE));
        assert_eq!(guide.names.stream.as_deref(), Some(STREAM_CABLE));
        assert_eq!(guide.names.replay.as_deref(), Some(REPLAY_CABLE));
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
                ("nvcontainer.exe", &[VOICE_CABLE], &[HEADSET]),
            ],
        );
        let wrong = |device: &str| Uses::Wrong { device: device.into() };
        assert_eq!(uses(&found, Program::Voicemod), &wrong(VOICE_CABLE), "it would hear itself");
        assert_eq!(uses(&found, Program::Discord), &wrong(HEADSET_MIC));
        assert_eq!(uses(&found, Program::Roblox), &wrong(STREAM_CABLE));
        assert_eq!(uses(&found, Program::Obs), &Uses::Nothing);
        assert_eq!(uses(&found, Program::Nvidia), &wrong(VOICE_CABLE), "it can have music in it");
        assert_eq!(found.warnings().len(), 4);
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
    fn replays_with_your_voice_twice_are_found() {
        let mut settings = settings();
        let hear_myself = Cell { on: true, vol: 50 };
        settings.apply(Action::SetCell { channel: MIC, output: HEADPHONES, cell: hear_myself });
        let echo = |now| Echo { program: Program::Nvidia, channel: MIC, output: HEADPHONES, now };

        let recording = guide(&settings, &[("nvcontainer.exe", &[REPLAY_CABLE], &[HEADSET])]);
        assert_eq!(recording.warnings(), [Warning::Echo(echo(true))]);
        let idle = guide(&settings, &[("nvcontainer.exe", &[], &[])]);
        assert_eq!((idle.echoes.clone(), idle.warnings()), (vec![echo(false)], vec![]), "only a possibility");

        settings.apply(Action::ToggleMute { channel: MIC });
        let muted = guide(&settings, &[("nvcontainer.exe", &[REPLAY_CABLE], &[HEADSET])]);
        assert_eq!(muted.warnings(), []);
    }

    #[test]
    fn friends_who_hear_themselves_are_found() {
        let mut settings = settings();
        let on = Cell { on: true, vol: 50 };
        settings.apply(Action::SetCell { channel: CHAT, output: VOICE, cell: on });
        settings.apply(Action::SetCell { channel: GAME, output: VOICE, cell: on });
        settings.apply(Action::SetCell { channel: BROWSER, output: VOICE, cell: on });
        let apps: [(&str, &[&str], &[&str]); 2] = [
            ("Discord.exe", &[VOICE_CABLE], &[HEADSET]),
            ("RobloxPlayerBeta.exe", &[VOICE_CABLE], &[HEADSET]),
        ];
        let found = guide(&settings, &apps);
        let echo = |program, channel| Warning::Echo(Echo { program, channel, output: VOICE, now: true });
        assert_eq!(found.warnings(), [echo(Program::Discord, CHAT), echo(Program::Roblox, GAME)]);

        settings.apply(Action::RemoveChannel { id: CHAT });
        let without = guide(&settings, &apps);
        assert_eq!(without.warnings()[0], echo(Program::Discord, GAME), "it's one of the other apps now");
    }

    #[test]
    fn what_nobody_uses_gives_no_warning() {
        let mut settings = settings();
        let apps: [(&str, &[&str], &[&str]); 3] = [
            ("Discord.exe", &[HEADSET_MIC], &[HEADSET]),
            ("obs64.exe", &[HEADSET_MIC], &[]),
            ("ts3client_win64.exe", &[HEADSET_MIC], &[HEADSET]),
        ];
        assert_eq!(guide(&settings, &apps).warnings().len(), 3);
        settings.apply(Action::SetUse { slot: OutputSlot::Voice, on: false });
        let guide = guide(&settings, &apps);
        assert_eq!(guide.warnings().iter().map(Warning::key).collect::<Vec<_>>(), ["app obs"]);
        assert_eq!(guide.names.voice, None);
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
        settings.apply(Action::SetOutput { slot: OutputSlot::Replay, device: None });
        let apps: [(&str, &[&str], &[&str]); 2] =
            [("Discord.exe", &[HEADSET_MIC], &[HEADSET]), ("nvcontainer.exe", &[VOICE_CABLE], &[HEADSET])];
        let guide = guide(&settings, &apps);
        assert_eq!(uses(&guide, Program::Discord), &Uses::Nothing);
        assert_eq!(uses(&guide, Program::Nvidia), &Uses::Nothing);
        assert_eq!((guide.names.voice.clone(), guide.warnings()), (None, vec![]));
    }

    #[test]
    fn every_warning_can_be_told_apart() {
        let app = |program| Warning::App(App { program, uses: Uses::Nothing });
        let echo = |program, channel, output| Warning::Echo(Echo { program, channel, output, now: true });
        let each = [
            app(Program::Discord),
            app(Program::Obs),
            echo(Program::Nvidia, MIC, HEADPHONES),
            echo(Program::Roblox, GAME, VOICE),
        ];
        let keys: std::collections::BTreeSet<String> = each.iter().map(Warning::key).collect();
        assert_eq!(keys.len(), each.len());
        assert!(keys.contains("echo roblox 1 2") && keys.contains("app obs"), "{keys:?}");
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
