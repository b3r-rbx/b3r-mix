//! The running mixer together with its settings.

use crate::store;
use crate::update::{self, News};
use b3rmix_engine::cables::{find, Cable};
use b3rmix_engine::engine::{is_running, list_devices, Engine, Meters, Status, StreamStatus};
use b3rmix_engine::guide::{best_default, Guide, Seen, Warning};
use b3rmix_engine::model::{
    Action, DeviceRef, Devices, HotkeyId, Hotkeys, Input, InputSlot, MicSource, OutputSlot, Settings,
    DISCORD, MIC, OUTPUTS,
};
use b3rmix_engine::setup;
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const VOICEMOD_CHECK: Duration = Duration::from_secs(2);

/// The cables that exist, with the output that belongs in each.
fn own_cables() -> impl Iterator<Item = (OutputSlot, DeviceRef)> {
    [
        (OutputSlot::Stream, Cable::Stream),
        (OutputSlot::Voice, Cable::Voice),
        (OutputSlot::Replay, Cable::Replay),
    ]
    .into_iter()
    .filter_map(|(slot, cable)| Some((slot, find(cable)?.playback)))
}

/// Everything the window shows, apart from the meters.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    version: &'static str,
    settings: Settings,
    changed: bool,
    /// Outputs that would feed back into themselves.
    loops: [bool; OUTPUTS],
    taken_hotkeys: Vec<HotkeyId>,
    #[serde(flatten)]
    now: Now,
}

/// The part that changes by itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Now {
    status: Status,
    voicemod_lost: bool,
    notice: Option<Notice>,
    update: News,
}

/// The most important thing that's wrong in another app or in Windows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Notice {
    key: String,
    #[serde(flatten)]
    warning: Warning,
}

pub struct Mix {
    settings: Settings,
    engine: Option<Engine>,
    file: PathBuf,
    unsaved: bool,
    taken_hotkeys: Vec<HotkeyId>,
    voicemod_open: bool,
    voicemod_checked: Instant,
    seen: Seen,
    news: News,
    /// What the window knows by now.
    shown: Option<Now>,
}

impl Mix {
    pub fn start(file: PathBuf, volumes: PathBuf) -> Self {
        let saved = store::load(&file);
        let mut unsaved = saved.is_none();
        let mut settings = saved.unwrap_or_else(|| {
            let mut settings = Settings::default();
            if let Ok(list) = list_devices() {
                settings.devices = setup::first_devices(&list);
            }
            for (output, cable) in own_cables() {
                settings.apply(Action::SetOutput { slot: output, device: Some(cable) });
            }
            settings
        });
        // Version 0.1.0 needed a cable for these, so they were left empty at first.
        if settings.devices.inputs[InputSlot::Game as usize..].iter().all(|input| *input == Input::None) {
            setup::choose_apps(&mut settings.devices);
            unsaved = true;
        }
        Self {
            engine: Some(Engine::start(&settings, volumes)),
            settings,
            file,
            unsaved,
            taken_hotkeys: Vec::new(),
            voicemod_open: is_running("voicemod"),
            voicemod_checked: Instant::now(),
            seen: Seen::default(),
            news: if update::key::read().is_some() { News::Waiting } else { News::NoKey },
            shown: None,
        }
    }

    pub fn apply(&mut self, action: Action) {
        self.settings.apply(action);
        self.unsaved = true;
        if let Some(engine) = &mut self.engine {
            engine.update(&self.settings);
        }
    }

    /// Sends everything for other apps into b3r Mix's own cables.
    pub fn use_cables(&mut self) {
        for (slot, device) in own_cables() {
            self.apply(Action::SetOutput { slot, device: Some(device) });
        }
    }

    pub fn devices(&self) -> &Devices {
        &self.settings.devices
    }

    pub fn press(&mut self, id: HotkeyId) {
        let action = match id {
            HotkeyId::Mic => Action::ToggleMute { channel: MIC },
            HotkeyId::Discord => Action::ToggleMute { channel: DISCORD },
            // Pressing again goes back, but never to a Voicemod that isn't there.
            HotkeyId::Backup => Action::SetSource {
                source: match self.settings.source {
                    MicSource::Backup if !self.voicemod_gone() => MicSource::Voicemod,
                    _ => MicSource::Backup,
                },
            },
        };
        self.apply(action);
    }

    pub fn hotkeys(&self) -> &Hotkeys {
        &self.settings.hotkeys
    }

    pub fn set_taken_hotkeys(&mut self, taken: Vec<HotkeyId>) {
        self.taken_hotkeys = taken;
    }

    pub fn meters(&self) -> Meters {
        self.engine.as_ref().map(Engine::meters).unwrap_or_default()
    }

    /// Records what others get to hear and plays it back.
    pub fn try_out(&mut self, mix: OutputSlot) {
        let output = self.settings.devices.outputs[mix as usize].as_ref();
        let cable = output.and_then(|output| setup::other_end(output, &self.seen.list));
        if let Some(engine) = &mut self.engine {
            engine.try_out(mix, cable);
        }
    }

    pub fn stop_trial(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.stop_trial();
        }
    }

    /// Takes over what other programs do with the sound devices now.
    pub fn see(&mut self, seen: Seen) {
        self.seen = seen;
    }

    pub fn set_news(&mut self, news: News) {
        self.news = news;
    }

    pub fn guide(&self) -> Guide {
        Guide::new(&self.settings, &self.seen)
    }

    pub fn best_default(&self, playback: bool) -> Option<DeviceRef> {
        best_default(&self.settings, &self.seen.list, playback)
    }

    fn notice(&self) -> Option<Notice> {
        let warnings = self.guide().warnings().into_iter();
        let mut all = warnings.map(|warning| Notice { key: warning.key(), warning });
        all.find(|notice| !self.settings.ignored.contains(&notice.key))
    }

    fn now(&self) -> Now {
        Now {
            status: self.status(),
            voicemod_lost: self.voicemod_lost(),
            notice: self.notice(),
            update: self.news.clone(),
        }
    }

    pub fn view(&mut self) -> View {
        let now = self.now();
        self.shown = Some(now.clone());
        View {
            version: update::VERSION,
            changed: self.settings.changed(),
            loops: setup::loops(&self.settings.devices),
            settings: self.settings.clone(),
            taken_hotkeys: self.taken_hotkeys.clone(),
            now,
        }
    }

    /// Regular upkeep. Returns whether the window should be told about a change.
    pub fn check(&mut self) -> bool {
        if self.voicemod_checked.elapsed() > VOICEMOD_CHECK {
            self.voicemod_checked = Instant::now();
            self.voicemod_open = is_running("voicemod");
        }
        if self.unsaved && store::save(&self.file, &self.settings).is_ok() {
            self.unsaved = false;
        }
        self.shown.as_ref() != Some(&self.now())
    }

    /// Saves and lets go of all devices before the app closes.
    pub fn finish(&mut self) {
        if self.unsaved {
            let _ = store::save(&self.file, &self.settings);
        }
        self.engine = None;
    }

    fn status(&self) -> Status {
        self.engine.as_ref().map(Engine::status).unwrap_or_default()
    }

    fn voicemod_lost(&self) -> bool {
        self.settings.source == MicSource::Voicemod && self.voicemod_gone()
    }

    /// Voicemod's microphone stays in Windows after Voicemod closes and only goes
    /// silent, so the app itself has to be checked too.
    fn voicemod_gone(&self) -> bool {
        let slot = InputSlot::Voicemod as usize;
        let is_voicemod = match &self.settings.devices.inputs[slot] {
            Input::None => return false,
            Input::Recording(device) => device.name.to_lowercase().contains("voicemod"),
            _ => false,
        };
        let broken =
            matches!(self.status().inputs[slot], StreamStatus::Missing | StreamStatus::Failed { .. });
        broken || (is_voicemod && !self.voicemod_open)
    }
}
