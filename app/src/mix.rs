//! The running mixer together with its settings.

use crate::tray::Shown;
use crate::update::{self, News};
use crate::{problems, store};
use b3rmix_engine::cables::{find, Cable, Cables};
use b3rmix_engine::engine::{
    installed, is_running, list_devices, AppInfo, DeviceInfo, DeviceList, Engine, Meters, Status,
    StreamStatus,
};
use b3rmix_engine::guide::{best_default, Guide, Seen, Warning};
use b3rmix_engine::model::{
    Action, Channel, Corner, DeviceRef, Hotkey, Job, MicSource, OutputSlot, Settings, MIC, OUTPUTS,
};
use b3rmix_engine::setup;
use b3rmix_engine::sign::{Face, Watcher};
use b3rmix_engine::trial::Subject;
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const VOICEMOD_CHECK: Duration = Duration::from_secs(2);

/// Everything the window shows, apart from the meters.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    version: &'static str,
    /// Higher each time, so that the window knows which one is newer.
    number: u64,
    settings: Settings,
    changed: bool,
    /// The channel that was just removed, and can come back.
    removed: Option<Channel>,
    /// Outputs that would feed back into themselves.
    loops: [bool; OUTPUTS],
    /// Shortcuts that don't work, because another app has them.
    taken_hotkeys: Vec<Job>,
    #[serde(flatten)]
    now: Now,
}

/// The part that changes by itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Now {
    status: Status,
    /// Whether the mic in use stopped, so that nobody can hear the person.
    mic_lost: bool,
    /// Whether the other mic would work.
    has_spare_mic: bool,
    devices: DeviceList,
    /// Nothing until somebody looked.
    cables: Option<Cables>,
    guide: Guide,
    notice: Option<Notice>,
    update: News,
    /// How loud the real mic is in Windows, from 0 to 100, and what it's called.
    mic_level: Option<u8>,
    real_mic: Option<String>,
    /// Whether the person switched b3r Mix off in the list of what Windows starts.
    start_blocked: bool,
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
    /// The shortcuts that are claimed.
    hotkeys: Vec<Hotkey>,
    taken_hotkeys: Vec<Job>,
    voicemod_open: bool,
    voicemod_checked: Instant,
    seen: Seen,
    cables: Option<Cables>,
    mic_level: Option<u8>,
    start_blocked: bool,
    news: News,
    /// What the window knows by now.
    shown: Option<Now>,
    /// How often it was told.
    views: u64,
}

impl Mix {
    pub fn start(file: PathBuf, volumes: PathBuf) -> Self {
        let saved = store::load(&file);
        let unsaved = saved.is_none();
        let settings = saved.unwrap_or_else(|| {
            let mut settings = setup::first_settings(&list_devices().unwrap_or_default(), &installed());
            use_cables(&Cable::ALL, |action| settings.apply(action));
            settings
        });
        Self {
            engine: Some(Engine::start(&settings, volumes)),
            settings,
            file,
            unsaved,
            hotkeys: Vec::new(),
            taken_hotkeys: Vec::new(),
            voicemod_open: is_running("voicemod"),
            voicemod_checked: Instant::now(),
            seen: Seen::default(),
            cables: None,
            mic_level: None,
            start_blocked: false,
            news: News::default(),
            shown: None,
            views: 0,
        }
    }

    pub fn apply(&mut self, action: Action) {
        let new_use = match action {
            Action::SetUse { slot, on: true } => Cable::ALL.into_iter().find(|cable| cable.slot() == slot),
            _ => None,
        };
        self.settings.apply(action);
        self.unsaved = true;
        if let Some(engine) = &mut self.engine {
            engine.update(&self.settings);
        }
        if let Some(cable) = new_use.filter(|cable| cable.fits(&self.settings)) {
            self.use_cables(&[cable]);
        }
    }

    /// Sends the sound for other apps into these cables, as far as they exist.
    pub fn use_cables(&mut self, cables: &[Cable]) {
        use_cables(cables, |action| self.apply(action));
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn press(&mut self, job: Job) {
        let action = match job {
            Job::Mute { channel } => Action::ToggleMute { channel },
            Job::Preset { id } => Action::PickPreset { id },
            Job::Voice { id } => Action::PickProfile { id },
            // Never to a mic that isn't there.
            Job::Mic if self.is_gone(self.other_mic()) => return,
            Job::Mic => Action::UseMic { mic: self.other_mic() },
        };
        self.apply(action);
        if job == (Job::Mute { channel: MIC }) && self.settings.sign.sound {
            if let Some(engine) = &self.engine {
                engine.chime(!self.settings.muted.contains(&MIC));
            }
        }
    }

    /// The sign that belongs on the screen now, and where.
    pub fn sign(&self, watcher: &mut Watcher) -> Option<(Face, Corner)> {
        let open = self.engine.as_ref().is_none_or(Engine::is_open);
        let face = watcher.look(&self.settings, open, Instant::now())?;
        Some((face, self.settings.sign.corner))
    }

    pub fn for_tray(&self) -> Shown {
        let newer = match &self.news {
            News::Ready { version } => Some(version.clone()),
            _ => None,
        };
        Shown { muted: self.settings.muted.contains(&MIC), newer }
    }

    /// The shortcuts that have something to do.
    pub fn hotkeys(&self) -> Vec<Hotkey> {
        self.settings.hotkeys.iter().filter(|hotkey| self.settings.can_do(hotkey.job)).cloned().collect()
    }

    /// Whether others have to be claimed than the ones that are.
    pub fn hotkeys_changed(&self) -> bool {
        self.hotkeys != self.hotkeys()
    }

    pub fn set_hotkeys(&mut self, claimed: Vec<Hotkey>, taken: Vec<Job>) {
        (self.hotkeys, self.taken_hotkeys) = (claimed, taken);
    }

    pub fn meters(&self) -> Meters {
        self.engine.as_ref().map(Engine::meters).unwrap_or_default()
    }

    /// Records what others get to hear and plays it back. Without a `mix`, it's the mic
    /// alone, and with `tune` b3r Mix also finds the effects that suit the voice.
    pub fn try_out(&mut self, mix: Option<OutputSlot>, tune: bool) {
        let subject = mix.map_or(Subject::Voice { tune }, |mix| {
            let output = self.settings.outputs[mix as usize].as_ref();
            Subject::Mix { mix, cable: output.and_then(|output| setup::other_end(output, &self.seen.list)) }
        });
        if let Some(engine) = &mut self.engine {
            engine.try_out(subject);
        }
    }

    pub fn play_plain(&self, plain: bool) {
        if let Some(engine) = &self.engine {
            engine.play_plain(plain);
        }
    }

    pub fn stop_trial(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.stop_trial();
        }
    }

    /// Takes over what other programs do with the sound devices now, and the cables if
    /// those were looked at too.
    pub fn see(&mut self, seen: Seen, cables: Option<Cables>) {
        self.seen = seen;
        self.cables = cables.or(self.cables);
    }

    /// Whether the cables can be different from what is known, now that there are these
    /// devices. Looking at them takes longer than the rest.
    pub fn is_unsure_about_cables(&self, devices: &DeviceList) -> bool {
        let known = &self.seen.list;
        (&known.recording, &known.playback) != (&devices.recording, &devices.playback)
            || !self.cables.is_some_and(|cables| cables.are_ready(&self.settings))
    }

    pub fn set_news(&mut self, news: News) {
        match &news {
            // It tries again and again, and once is enough to know.
            News::Failed { reason } if news != self.news => {
                problems::note(format!("no news about updates: {reason}"));
            }
            _ => {}
        }
        self.news = news;
    }

    pub fn best_default(&self, playback: bool) -> Option<DeviceRef> {
        best_default(&self.settings, &self.seen.list, playback)
    }

    /// The real mic, whose level is the one in Windows.
    pub fn real_mic(&self) -> Option<DeviceRef> {
        setup::real_mic(&self.settings, &self.seen.list)
    }

    pub fn set_mic_level(&mut self, level: Option<u8>) {
        self.mic_level = level;
    }

    pub fn set_start_blocked(&mut self, blocked: bool) {
        self.start_blocked = blocked;
    }

    pub fn forget_cracks(&self) {
        if let Some(engine) = &self.engine {
            engine.forget_cracks();
        }
    }

    fn notice(&self, guide: &Guide) -> Option<Notice> {
        let cracks = self.engine.as_ref().is_some_and(|engine| engine.cracks(self.settings.source));
        let warnings = cracks.then_some(Warning::Loud).into_iter().chain(guide.warnings());
        let warnings = warnings.filter(|_| self.settings.ready);
        let mut all = warnings.map(|warning| Notice { key: warning.key(), warning });
        all.find(|notice| !self.settings.ignored.contains(&notice.key))
    }

    fn now(&self) -> Now {
        let other = self.other_mic();
        let guide = Guide::new(&self.settings, &self.seen);
        Now {
            status: self.status(),
            mic_lost: self.is_gone(self.settings.source),
            has_spare_mic: self.settings.mics.get(other).is_some() && !self.is_gone(other),
            devices: self.seen.list.clone(),
            cables: self.cables,
            notice: self.notice(&guide),
            guide,
            update: self.news.clone(),
            mic_level: self.mic_level,
            real_mic: self.real_mic().map(|mic| mic.name),
            start_blocked: self.start_blocked,
        }
    }

    pub fn view(&mut self) -> View {
        let now = self.now();
        self.shown = Some(now.clone());
        self.views += 1;
        View {
            version: update::VERSION,
            number: self.views,
            changed: self.settings.changed(),
            removed: self.settings.removed().cloned(),
            loops: setup::loops(&self.settings),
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
        if self.unsaved {
            self.save();
        }
        let now = self.now();
        let changed = self.shown.as_ref() != Some(&now);
        if changed {
            self.note_failures(&now.status);
        }
        changed
    }

    fn save(&mut self) {
        match store::save(&self.file, &self.settings) {
            Ok(()) => self.unsaved = false,
            Err(e) => problems::note(format!("the settings couldn't be saved: {e}")),
        }
    }

    /// Saves and lets go of all devices before the app closes.
    pub fn finish(&mut self) {
        if self.unsaved {
            self.save();
        }
        self.engine = None;
    }

    /// For the report about a problem.
    fn note_failures(&self, now: &Status) {
        let before = self.shown.as_ref().map(|shown| shown.status.clone()).unwrap_or_default();
        let sides = [
            ("input", &before.inputs[..], &now.inputs[..]),
            ("output", &before.outputs[..], &now.outputs[..]),
        ];
        for (side, before, now) in sides {
            for (slot, (before, now)) in before.iter().zip(now).enumerate() {
                match now {
                    StreamStatus::Failed { reason } if before != now => {
                        problems::note(format!("{side} {slot} doesn't work: {reason}"));
                    }
                    _ => {}
                }
            }
        }
    }

    /// Everything that helps to find out what's wrong, as texts with titles.
    pub fn report(&self) -> Vec<(&'static str, String)> {
        let list = &self.seen.list;
        let named = |ids: &[String]| {
            let all = list.recording.iter().chain(&list.playback).filter(|d| ids.contains(&d.id));
            let names: Vec<&str> = all.map(|d| d.name.as_str()).collect();
            if names.is_empty() {
                "nothing".into()
            } else {
                names.join(", ")
            }
        };
        let device = |d: &DeviceInfo| format!("{}{}\n", d.name, if d.is_default { " (default)" } else { "" });
        let app = |AppInfo { exe, plays_on, listens_to, .. }: &AppInfo| {
            format!("{exe} plays on {} and listens to {}\n", named(plays_on), named(listens_to))
        };
        vec![
            ("Playback devices", list.playback.iter().map(device).collect()),
            ("Recording devices", list.recording.iter().map(device).collect()),
            ("Apps with sound", list.apps.iter().map(app).collect()),
            ("Cables", format!("{:#?}", self.cables)),
            ("What works", format!("{:#?}", self.status())),
            ("What other apps use", format!("{:#?}", Guide::new(&self.settings, &self.seen))),
            ("Settings", self.settings.to_json()),
        ]
    }

    fn status(&self) -> Status {
        self.engine.as_ref().map(Engine::status).unwrap_or_default()
    }

    fn other_mic(&self) -> MicSource {
        match self.settings.source {
            MicSource::Main => MicSource::Backup,
            MicSource::Backup => MicSource::Main,
        }
    }

    /// Voicemod's microphone stays in Windows after Voicemod closes and only goes
    /// silent, so the app itself has to be checked too.
    fn is_gone(&self, mic: MicSource) -> bool {
        let Some(device) = self.settings.mics.get(mic) else { return false };
        let status = &self.status().inputs[mic as usize];
        matches!(status, StreamStatus::Missing | StreamStatus::Failed { .. })
            || (device.is_voicemod() && !self.voicemod_open)
    }
}

/// Each cable goes to the output it's made for.
fn use_cables(cables: &[Cable], mut apply: impl FnMut(Action)) {
    for &cable in cables {
        if let Some(ends) = find(cable) {
            apply(Action::SetOutput { slot: cable.slot(), device: Some(ends.playback) });
        }
    }
}
