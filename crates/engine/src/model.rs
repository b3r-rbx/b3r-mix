//! What the person can change, and the rules for changing it.

mod older;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most channels there can be, the mic included.
pub const CHANNELS: usize = 16;
/// One more than there are channels, because the mic can have two.
pub const INPUTS: usize = CHANNELS + 1;
pub const MIXES: usize = 3;
/// One more than there are mixes, because of [`REPLAY`].
pub const OUTPUTS: usize = 4;

/// The channel that is always there.
pub const MIC: usize = 0;
/// The ones that the first start suggests. They had the same numbers before version 1.0,
/// when nobody could add any.
pub const GAME: usize = 1;
pub const CHAT: usize = 2;
pub const MUSIC: usize = 3;
pub const BROWSER: usize = 4;

pub const HEADPHONES: usize = 0;
pub const STREAM: usize = 1;
/// What friends hear, in Discord or in a game.
pub const VOICE: usize = 2;
/// Your voice as friends hear it, and nothing else. For programs that record everything
/// you hear by themselves, such as NVIDIA. With another sound in it they'd have that twice.
pub const REPLAY: usize = 3;

/// One sound going to one place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub on: bool,
    /// How loud, from 0 to 100.
    pub vol: u8,
}

/// One sound in every mix.
pub type Row = [Cell; MIXES];
/// Every sound in every mix, by the number of the channel.
pub type Mix = BTreeMap<usize, Row>;

pub(crate) const fn row(headphones: i8, stream: i8, voice: i8) -> Row {
    /// Below zero it's off, and this loud once it's switched on.
    const fn cell(volume: i8) -> Cell {
        Cell { on: volume > 0, vol: volume.unsigned_abs() }
    }
    [cell(headphones), cell(stream), cell(voice)]
}

/// A new channel is only for you until the person wants others to hear it.
const NEW: Row = row(80, -60, -40);

/// A sound with volumes of its own. The mic isn't one of these, because it's always there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// Its place in the mixer, from 1 on. It never changes.
    pub id: usize,
    pub name: String,
    pub from: Input,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: u32,
    pub name: String,
    pub mix: Mix,
}

const LONGEST_CHANNEL_NAME: usize = 14;
const LONGEST_PRESET_NAME: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Noise {
    pub on: bool,
    /// Percent, from nothing to all of the noise.
    pub strength: u8,
    /// Whether breaths count as noise, too.
    pub breaths: bool,
}

/// Against the thump of a "p" or "b" that blows into the mic.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pop {
    pub on: bool,
    /// Percent, from the worst thumps to all of them.
    pub strength: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Gate {
    pub on: bool,
    /// How loud the mic has to be before it opens.
    pub threshold_db: i8,
    /// How long it takes to open, to stay open after a word, and to close again.
    pub attack_ms: u8,
    pub hold_ms: u16,
    pub release_ms: u16,
}

/// Against sharp "s" and "sh" sounds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ess {
    pub on: bool,
    /// Percent, from the sharpest ones to all of them.
    pub strength: u8,
    /// Everything higher gets softer.
    pub from_hz: u16,
}

/// How many bands the equalizer has.
pub const BANDS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Equalizer {
    pub on: bool,
    /// Takes out everything deeper, such as rumble. 0 is off.
    pub low_cut_hz: u8,
    /// From deep to high, each changed by up to 12 dB.
    pub bands: [i8; BANDS],
}

/// Keeps the voice equally loud all the time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Auto {
    pub on: bool,
    pub loudness_db: i8,
    /// A quiet voice gets louder by up to this much.
    pub most_db: u8,
    /// How long it takes to follow a voice.
    pub seconds: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Compressor {
    pub on: bool,
    /// Percent, from barely noticeable to very even.
    pub amount: u8,
    pub boost_db: u8,
    /// How fast it turns down what's loud, and lets go again.
    pub attack_ms: u8,
    pub release_ms: u16,
}

/// The voice effects, in the order the voice goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Cleanup {
    pub noise: Noise,
    pub pop: Pop,
    pub gate: Gate,
    pub ess: Ess,
    pub eq: Equalizer,
    pub auto: Auto,
    pub comp: Compressor,
    /// Whether they pause while Voicemod plays a sound into its mic.
    pub skip_sounds: bool,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self::OFF
    }
}

/// A part is the way it is in [`Cleanup::OFF`] if nobody changed it.
macro_rules! usual {
    ($($part:ident: $kind:ty),*) => {
        $(impl Default for $kind {
            fn default() -> Self {
                Cleanup::OFF.$part
            }
        })*
    };
}
usual!(noise: Noise, pop: Pop, gate: Gate, ess: Ess, eq: Equalizer, auto: Auto, comp: Compressor);

impl Cleanup {
    /// The values are a good start for when a part is switched on.
    const OFF: Cleanup = Cleanup {
        noise: Noise { on: false, strength: 85, breaths: true },
        pop: Pop { on: false, strength: 60 },
        gate: Gate { on: false, threshold_db: -45, attack_ms: 2, hold_ms: 120, release_ms: 250 },
        ess: Ess { on: false, strength: 50, from_hz: 5000 },
        eq: Equalizer { on: false, low_cut_hz: 80, bands: [-3, -2, -3, -1, 0, 2, 4, 3] },
        auto: Auto { on: false, loudness_db: -20, most_db: 15, seconds: 3 },
        comp: Compressor { on: false, amount: 50, boost_db: 4, attack_ms: 5, release_ms: 140 },
        skip_sounds: true,
    };

    pub(crate) fn limited(mut self) -> Self {
        self.noise.strength = self.noise.strength.min(100);
        self.gate.threshold_db = self.gate.threshold_db.clamp(-70, -10);
        self.gate.attack_ms = self.gate.attack_ms.clamp(1, 50);
        self.gate.hold_ms = self.gate.hold_ms.min(1000);
        self.gate.release_ms = self.gate.release_ms.clamp(50, 1000);
        self.pop.strength = self.pop.strength.min(100);
        self.ess.strength = self.ess.strength.min(100);
        self.ess.from_hz = self.ess.from_hz.clamp(3000, 9000);
        self.eq.low_cut_hz = self.eq.low_cut_hz.min(200);
        self.eq.bands = self.eq.bands.map(|db| db.clamp(-12, 12));
        self.auto.loudness_db = self.auto.loudness_db.clamp(-30, -10);
        self.auto.most_db = self.auto.most_db.min(30);
        self.auto.seconds = self.auto.seconds.clamp(1, 10);
        self.comp.amount = self.comp.amount.min(100);
        self.comp.boost_db = self.comp.boost_db.min(18);
        self.comp.attack_ms = self.comp.attack_ms.clamp(1, 50);
        self.comp.release_ms = self.comp.release_ms.clamp(20, 1000);
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MicSource {
    #[default]
    Main,
    Backup,
}

/// One of something for each mic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mics<T: Default> {
    pub main: T,
    pub backup: T,
}

impl<T: Default> Mics<T> {
    pub fn get(&self, mic: MicSource) -> &T {
        match mic {
            MicSource::Main => &self.main,
            MicSource::Backup => &self.backup,
        }
    }

    fn get_mut(&mut self, mic: MicSource) -> &mut T {
        match mic {
            MicSource::Main => &mut self.main,
            MicSource::Backup => &mut self.backup,
        }
    }

    fn swap(&mut self) {
        std::mem::swap(&mut self.main, &mut self.backup);
    }
}

/// The voice effects under a name, to switch between them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: u32,
    pub name: String,
    pub effects: Cleanup,
}

/// When others hear the mic, if it isn't muted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    #[default]
    Always,
    /// Push to talk.
    Held,
    /// Push to mute.
    Unheld,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Talk {
    pub when: When,
    /// One key such as `KeyV`, or a mouse button such as `Mouse4`. Empty until there is one.
    pub key: String,
    /// How long the mic stays open after the key, so that no word is cut off.
    pub hold_ms: u16,
}

impl Default for Talk {
    fn default() -> Self {
        Self { when: When::Always, key: String::new(), hold_ms: 200 }
    }
}

impl Talk {
    /// Whether the key counts.
    pub fn needs_key(&self) -> bool {
        self.when != When::Always && !self.key.is_empty()
    }
}

/// What b3r Mix does without its window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    /// Whether it goes on when its window closes. `None` until the person was asked.
    pub stay: Option<bool>,
    /// Whether Windows starts it, without the window.
    pub start: bool,
}

/// A corner of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

/// How the person knows in the middle of a game whether others can hear them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sign {
    /// Whether there is a sign on the screen.
    pub on: bool,
    pub corner: Corner,
    /// Whether a shortcut that mutes the mic also makes a sound, which only you hear.
    pub sound: bool,
}

impl Default for Sign {
    fn default() -> Self {
        Self { on: true, corner: Corner::default(), sound: true }
    }
}

/// Lowers other sounds while you talk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Duck {
    pub on: bool,
    /// Percent of the normal volume.
    pub to: u8,
    /// The channels that get lower.
    pub channels: BTreeSet<usize>,
}

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "does", rename_all = "lowercase")]
pub enum Job {
    Mute {
        channel: usize,
    },
    /// Goes from one mic to the other.
    Mic,
    Preset {
        id: u32,
    },
    /// Uses the voice effects of a [`Profile`] for the mic in use.
    Voice {
        id: u32,
    },
}

/// Keys have the form `Ctrl+Alt+KeyV`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    #[serde(flatten)]
    pub job: Job,
    pub keys: String,
}

/// A sound device. The name finds it again if Windows gives it a new id, which
/// happens when a USB device moves to another port.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: String,
    pub name: String,
}

impl DeviceRef {
    pub fn is_voicemod(&self) -> bool {
        is_voicemod(&self.name)
    }
}

/// Whether Voicemod made the device with this name.
pub fn is_voicemod(device: &str) -> bool {
    device.to_lowercase().contains("voicemod")
}

/// Where a channel's sound comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Input {
    #[default]
    None,
    /// A mic or the recording side of a virtual cable.
    Recording(DeviceRef),
    /// Whatever plays on a playback device.
    Playback(DeviceRef),
    /// One app and everything it starts, such as `Discord.exe`.
    App {
        exe: String,
        /// What people call it, if that's known.
        #[serde(default)]
        name: String,
    },
    /// Every web browser that isn't chosen for another channel.
    Browsers,
    /// Every app that isn't chosen for another channel.
    Others,
}

impl Input {
    pub fn app(exe: &str, name: &str) -> Self {
        Input::App { exe: exe.into(), name: name.into() }
    }

    /// Whether it plays straight to the headphones, so that b3r Mix only sets its volume.
    pub fn plays_itself(&self) -> bool {
        matches!(self, Input::App { .. } | Input::Browsers | Input::Others)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputSlot {
    Headphones,
    Stream,
    Voice,
    Replay,
}

impl OutputSlot {
    pub const ALL: [OutputSlot; OUTPUTS] =
        [OutputSlot::Headphones, OutputSlot::Stream, OutputSlot::Voice, OutputSlot::Replay];
}

/// What the person uses b3r Mix for, by the output it takes. What they don't need stays
/// out of sight. You always hear a mix of your own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Uses {
    pub stream: bool,
    pub voice: bool,
    pub replay: bool,
}

impl Default for Uses {
    fn default() -> Self {
        Self { stream: true, voice: true, replay: true }
    }
}

impl Uses {
    pub fn has(&self, output: usize) -> bool {
        match output {
            STREAM => self.stream,
            VOICE => self.voice,
            REPLAY => self.replay,
            _ => true,
        }
    }
}

/// A channel that was just removed, with everything it takes to bring it back.
#[derive(Clone, Debug, PartialEq)]
struct Removed {
    channel: Channel,
    place: usize,
    live: Row,
    presets: BTreeMap<u32, Row>,
    muted: bool,
    ducked: bool,
    hotkeys: Vec<Hotkey>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether the person went through the setup, or skipped it. Until then b3r Mix leaves
    /// all apps alone.
    pub ready: bool,
    pub uses: Uses,
    pub mics: Mics<Option<DeviceRef>>,
    pub source: MicSource,
    pub effects: Mics<Cleanup>,
    pub profiles: Vec<Profile>,
    /// The profile that a mic uses. It changes along with the effects of that mic.
    pub profile: Mics<Option<u32>>,
    pub talk: Talk,
    pub channels: Vec<Channel>,
    /// There's always at least one.
    pub presets: Vec<Preset>,
    pub preset: u32,
    /// What is in use now, which can differ from the saved preset.
    pub live: Mix,
    pub muted: BTreeSet<usize>,
    pub duck: Duck,
    pub hotkeys: Vec<Hotkey>,
    pub background: Background,
    pub sign: Sign,
    /// In the order of [`OutputSlot::ALL`].
    pub outputs: [Option<DeviceRef>; OUTPUTS],
    /// Warnings the person doesn't want to see, by [`crate::guide::Warning::key`].
    pub ignored: BTreeSet<String>,
    #[serde(skip)]
    removed: Option<Removed>,
}

const STREAMING: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        let channel = |id, name: &str, from| Channel { id, name: name.into(), from };
        let preset = |id, name: &str, rows: [Row; 5]| Preset {
            id,
            name: name.into(),
            mix: rows.into_iter().enumerate().collect(),
        };
        // The mic, the game, voice chat, music and the browser.
        let streaming =
            [row(-50, 90, 90), row(80, 60, -40), row(75, 60, -50), row(45, 25, -20), row(80, 60, -40)];
        let presets = vec![
            preset(
                1,
                "Gaming",
                [
                    row(-50, -90, 90),
                    row(80, -60, -40),
                    row(75, -60, -50),
                    row(40, -25, -20),
                    row(80, -60, -40),
                ],
            ),
            preset(STREAMING, "Streaming", streaming),
            preset(
                3,
                "Be Right Back",
                [
                    row(-50, -90, -90),
                    row(50, -60, -40),
                    row(75, -60, -50),
                    row(45, 70, -20),
                    row(50, -60, -40),
                ],
            ),
        ];
        let hotkey = |job, keys: &str| Hotkey { job, keys: keys.into() };
        Self {
            ready: false,
            uses: Uses::default(),
            mics: Mics::default(),
            source: MicSource::Main,
            effects: Mics {
                main: Cleanup::OFF,
                backup: Cleanup { noise: Noise { on: true, ..Cleanup::OFF.noise }, ..Cleanup::OFF },
            },
            profiles: Vec::new(),
            profile: Mics::default(),
            talk: Talk::default(),
            channels: vec![
                channel(GAME, "Game", Input::Others),
                channel(CHAT, "Chat", Input::app("Discord.exe", "Discord")),
                channel(MUSIC, "Music", Input::app("Spotify.exe", "Spotify")),
                channel(BROWSER, "Browser", Input::Browsers),
            ],
            presets,
            preset: STREAMING,
            live: streaming.into_iter().enumerate().collect(),
            muted: BTreeSet::new(),
            duck: Duck { on: true, to: 35, channels: [MUSIC].into() },
            hotkeys: vec![
                hotkey(Job::Mute { channel: MIC }, "Ctrl+Alt+KeyV"),
                hotkey(Job::Mute { channel: CHAT }, "Ctrl+Alt+KeyD"),
                hotkey(Job::Mic, "Ctrl+Alt+KeyB"),
            ],
            background: Background::default(),
            sign: Sign::default(),
            outputs: Default::default(),
            ignored: BTreeSet::new(),
            removed: None,
        }
    }
}

/// One change made on the screen or by a hotkey.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    PickPreset {
        id: u32,
    },
    SavePreset,
    UndoChanges,
    /// Saves what is in use now as a new one.
    AddPreset {
        name: String,
    },
    RenamePreset {
        id: u32,
        name: String,
    },
    RemovePreset {
        id: u32,
    },

    SetCell {
        channel: usize,
        output: usize,
        cell: Cell,
    },
    ToggleMute {
        channel: usize,
    },
    AddChannel {
        name: String,
        from: Input,
        /// The usual channel that it takes after, if there is one.
        #[serde(default)]
        like: Option<usize>,
    },
    RenameChannel {
        id: usize,
        name: String,
    },
    SetFrom {
        id: usize,
        from: Input,
    },
    RemoveChannel {
        id: usize,
    },
    BringBack,
    /// Closes the offer to bring a channel back.
    LetGo,

    SetMic {
        mic: MicSource,
        device: Option<DeviceRef>,
    },
    UseMic {
        mic: MicSource,
    },
    SetEffects {
        mic: MicSource,
        effects: Cleanup,
    },
    /// Keeps the effects of the mic in use as a new profile.
    AddProfile {
        name: String,
    },
    PickProfile {
        id: u32,
    },
    RenameProfile {
        id: u32,
        name: String,
    },
    RemoveProfile {
        id: u32,
    },
    SetTalk {
        talk: Talk,
    },
    SetDuck {
        duck: Duck,
    },

    SetOutput {
        slot: OutputSlot,
        device: Option<DeviceRef>,
    },
    SetUse {
        slot: OutputSlot,
        on: bool,
    },
    /// Empty keys take the shortcut away.
    SetHotkey {
        job: Job,
        keys: String,
    },
    SetBackground {
        background: Background,
    },
    SetSign {
        sign: Sign,
    },
    IgnoreWarning {
        key: String,
    },
    FinishSetup,
}

impl Settings {
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::PickPreset { id } => {
                if let Some(preset) = self.presets.iter().find(|p| p.id == id) {
                    self.live = preset.mix.clone();
                    self.preset = id;
                }
            }
            Action::SavePreset => {
                let live = self.live.clone();
                self.saved_mut().mix = live;
            }
            Action::UndoChanges => self.live = self.saved().mix.clone(),
            Action::AddPreset { name } => {
                let id = self.presets.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                self.presets.push(Preset {
                    id,
                    name: shortened(&name, LONGEST_PRESET_NAME),
                    mix: self.live.clone(),
                });
                self.preset = id;
            }
            Action::RenamePreset { id, name } => {
                if let Some(preset) = self.presets.iter_mut().find(|p| p.id == id) {
                    preset.name = shortened(&name, LONGEST_PRESET_NAME);
                }
            }
            Action::RemovePreset { id } => {
                if self.presets.len() > 1 {
                    self.presets.retain(|p| p.id != id);
                    self.hotkeys.retain(|h| h.job != Job::Preset { id });
                    if self.preset == id {
                        self.apply(Action::PickPreset { id: self.presets[0].id });
                    }
                }
            }

            Action::SetCell { channel, output, cell } => {
                if let Some(target) = self.live.get_mut(&channel).and_then(|row| row.get_mut(output)) {
                    *target = Cell { on: cell.on, vol: cell.vol.min(100) };
                }
            }
            Action::ToggleMute { channel } => {
                if self.has(channel) && !self.muted.remove(&channel) {
                    self.muted.insert(channel);
                }
            }
            Action::AddChannel { name, from, like } => self.add_channel(&name, from, like),
            Action::RenameChannel { id, name } => {
                if let Some(channel) = self.channels.iter_mut().find(|c| c.id == id) {
                    channel.name = shortened(&name, LONGEST_CHANNEL_NAME);
                }
            }
            Action::SetFrom { id, from } => {
                if let Some(channel) = self.channels.iter_mut().find(|c| c.id == id) {
                    channel.from = from;
                }
            }
            Action::RemoveChannel { id } => self.remove_channel(id),
            Action::BringBack => self.bring_back(),
            Action::LetGo => self.removed = None,

            Action::SetMic { mic, device } => self.set_mic(mic, device),
            Action::UseMic { mic } => {
                if mic == MicSource::Main || self.mics.backup.is_some() {
                    self.source = mic;
                }
            }
            Action::SetEffects { mic, effects } => {
                let effects = effects.limited();
                *self.effects.get_mut(mic) = effects;
                let Some(id) = *self.profile.get(mic) else { return };
                if let Some(profile) = self.profiles.iter_mut().find(|p| p.id == id) {
                    profile.effects = effects;
                }
                // The other mic can use the same one.
                for mic in [MicSource::Main, MicSource::Backup] {
                    if *self.profile.get(mic) == Some(id) {
                        *self.effects.get_mut(mic) = effects;
                    }
                }
            }
            Action::AddProfile { name } => {
                let id = self.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                let effects = *self.effects.get(self.source);
                self.profiles.push(Profile { id, name: shortened(&name, LONGEST_PRESET_NAME), effects });
                *self.profile.get_mut(self.source) = Some(id);
            }
            Action::PickProfile { id } => {
                if let Some(profile) = self.profiles.iter().find(|p| p.id == id) {
                    *self.effects.get_mut(self.source) = profile.effects;
                    *self.profile.get_mut(self.source) = Some(id);
                }
            }
            Action::RenameProfile { id, name } => {
                if let Some(profile) = self.profiles.iter_mut().find(|p| p.id == id) {
                    profile.name = shortened(&name, LONGEST_PRESET_NAME);
                }
            }
            // The mics go on sounding the way they do.
            Action::RemoveProfile { id } => {
                self.profiles.retain(|p| p.id != id);
                self.hotkeys.retain(|h| h.job != Job::Voice { id });
                self.forget_missing_profiles();
            }
            Action::SetTalk { talk } => self.talk = Talk { hold_ms: talk.hold_ms.min(1000), ..talk },
            Action::SetDuck { duck } => {
                let mut channels = duck.channels;
                channels.retain(|id| *id != MIC && self.has(*id));
                self.duck = Duck { on: duck.on, to: duck.to.min(100), channels };
            }

            Action::SetOutput { slot, device } => self.outputs[slot as usize] = device,
            Action::SetUse { slot, on } => match slot {
                OutputSlot::Headphones => {}
                OutputSlot::Stream => self.uses.stream = on,
                OutputSlot::Voice => self.uses.voice = on,
                OutputSlot::Replay => self.uses.replay = on,
            },
            Action::SetHotkey { job, keys } => {
                let known = self.hotkeys.iter().position(|h| h.job == job);
                match known {
                    Some(n) if keys.is_empty() => drop(self.hotkeys.remove(n)),
                    Some(n) => self.hotkeys[n].keys = keys,
                    None if !keys.is_empty() && self.can_do(job) => {
                        self.hotkeys.push(Hotkey { job, keys });
                    }
                    None => {}
                }
            }
            Action::SetBackground { background } => self.background = background,
            Action::SetSign { sign } => self.sign = sign,
            Action::IgnoreWarning { key } => {
                self.ignored.insert(key);
            }
            Action::FinishSetup => {
                self.ready = true;
                self.removed = None;
            }
        }
    }

    fn add_channel(&mut self, name: &str, from: Input, like: Option<usize>) {
        let Some(id) = (1..CHANNELS).find(|id| !self.has(*id)) else { return };
        let usual = Settings::default();
        // Later on, a new one is something of its own.
        let like = like.filter(|_| !self.ready);
        let row = |preset: u32| {
            let preset = usual.presets.iter().find(|p| p.id == preset);
            like.zip(preset).and_then(|(like, preset)| preset.mix.get(&like).copied()).unwrap_or(NEW)
        };
        self.live.insert(id, row(self.preset));
        for preset in &mut self.presets {
            preset.mix.insert(id, row(preset.id));
        }
        if like.is_some_and(|like| usual.duck.channels.contains(&like)) {
            self.duck.channels.insert(id);
        }
        let shortcut =
            usual.hotkeys.iter().find(|h| Some(h.job) == like.map(|channel| Job::Mute { channel }));
        if let Some(Hotkey { keys, .. }) =
            shortcut.filter(|new| self.hotkeys.iter().all(|h| h.keys != new.keys))
        {
            self.hotkeys.push(Hotkey { job: Job::Mute { channel: id }, keys: keys.clone() });
        }
        self.channels.push(Channel { id, name: shortened(name, LONGEST_CHANNEL_NAME), from });
        // It could have the number that the last one had.
        self.removed = None;
    }

    fn remove_channel(&mut self, id: usize) {
        let Some(place) = self.channels.iter().position(|c| c.id == id) else { return };
        let is_its = |h: &Hotkey| h.job == Job::Mute { channel: id };
        self.removed = Some(Removed {
            channel: self.channels.remove(place),
            place,
            live: self.live.remove(&id).unwrap_or(NEW),
            presets: self.presets.iter_mut().filter_map(|p| Some((p.id, p.mix.remove(&id)?))).collect(),
            muted: self.muted.remove(&id),
            ducked: self.duck.channels.remove(&id),
            hotkeys: self.hotkeys.iter().filter(|h| is_its(h)).cloned().collect(),
        });
        self.hotkeys.retain(|h| !is_its(h));
    }

    fn bring_back(&mut self) {
        let Some(removed) = self.removed.take() else { return };
        let id = removed.channel.id;
        self.channels.insert(removed.place.min(self.channels.len()), removed.channel);
        self.live.insert(id, removed.live);
        for preset in &mut self.presets {
            // A preset that was made since then has no other volumes for it.
            preset.mix.insert(id, removed.presets.get(&preset.id).copied().unwrap_or(removed.live));
        }
        if removed.muted {
            self.muted.insert(id);
        }
        if removed.ducked {
            self.duck.channels.insert(id);
        }
        self.hotkeys.extend(removed.hotkeys);
    }

    /// The same device can't be both mics, so they trade places when it would. The effects
    /// were made for the device, so they go along.
    fn set_mic(&mut self, mic: MicSource, device: Option<DeviceRef>) {
        let other = match mic {
            MicSource::Main => MicSource::Backup,
            MicSource::Backup => MicSource::Main,
        };
        if device.is_some() && self.mics.get(other) == &device {
            self.mics.swap();
            self.effects.swap();
            self.profile.swap();
        }
        *self.mics.get_mut(mic) = device;
        if self.mics.backup.is_none() {
            self.source = MicSource::Main;
        }
    }

    fn forget_missing_profiles(&mut self) {
        for mic in [&mut self.profile.main, &mut self.profile.backup] {
            *mic = mic.filter(|id| self.profiles.iter().any(|p| p.id == *id));
        }
    }

    pub fn has(&self, channel: usize) -> bool {
        channel == MIC || self.channel(channel).is_some()
    }

    pub fn channel(&self, id: usize) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    /// The channel that was just removed, for as long as it can be brought back.
    pub fn removed(&self) -> Option<&Channel> {
        self.removed.as_ref().map(|removed| &removed.channel)
    }

    /// The preset in use, the way it was saved.
    pub fn saved(&self) -> &Preset {
        self.presets.iter().find(|p| p.id == self.preset).unwrap_or(&self.presets[0])
    }

    fn saved_mut(&mut self) -> &mut Preset {
        let place = self.presets.iter().position(|p| p.id == self.preset).unwrap_or(0);
        &mut self.presets[place]
    }

    /// Whether anything differs from the saved preset.
    pub fn changed(&self) -> bool {
        self.live != self.saved().mix
    }

    /// Whether a shortcut has something to do at the moment.
    pub fn can_do(&self, job: Job) -> bool {
        match job {
            Job::Mute { channel } => self.has(channel),
            Job::Mic => self.mics.backup.is_some(),
            Job::Preset { id } => self.presets.iter().any(|p| p.id == id),
            Job::Voice { id } => self.profiles.iter().any(|p| p.id == id),
        }
    }

    /// Where the sound comes from: both mics, and then every channel by its number.
    pub fn inputs(&self) -> [Input; INPUTS] {
        let mut inputs: [Input; INPUTS] = Default::default();
        for (input, mic) in inputs.iter_mut().zip([&self.mics.main, &self.mics.backup]) {
            *input = mic.clone().map_or(Input::None, Input::Recording);
        }
        for channel in self.channels.iter().filter(|_| self.ready) {
            inputs[channel.id + 1] = channel.from.clone();
        }
        inputs
    }

    /// The devices to play on. What isn't needed goes nowhere.
    pub fn outputs(&self) -> [Option<DeviceRef>; OUTPUTS] {
        std::array::from_fn(|output| self.outputs[output].clone().filter(|_| self.uses.has(output)))
    }

    /// How loud a sound is in an output. `None` if it isn't in there at all.
    pub fn volume(&self, channel: usize, output: usize) -> Option<u8> {
        if !self.uses.has(output) || self.muted.contains(&channel) {
            return None;
        }
        let mix = match (channel, output) {
            // Then nobody can see how loud friends would hear you.
            (MIC, REPLAY) if !self.uses.voice => return Some(100),
            (MIC, REPLAY) => VOICE,
            (_, REPLAY) => return None,
            _ => output,
        };
        let cell = self.live.get(&channel)?[mix];
        cell.on.then_some(cell.vol)
    }

    /// Whether the voice effects pause while there is a sound of Voicemod in the mic in use.
    pub fn skips_sounds(&self) -> bool {
        let mic = self.mics.get(self.source).as_ref();
        mic.is_some_and(DeviceRef::is_voicemod) && self.effects.get(self.source).skip_sounds
    }

    /// Whether b3r Mix only sets how loud this channel is in the headphones.
    pub fn plays_itself(&self, channel: usize) -> bool {
        self.channel(channel).is_some_and(|c| c.from.plays_itself())
    }

    /// Reads saved settings. Anything unreadable gives an error, never a crash.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let saved = older::bring_up_to_date(serde_json::from_str(text)?);
        serde_json::from_value::<Self>(saved).map(Self::tidied)
    }

    /// Whether these settings are from a version before 1.0.
    pub fn is_older(text: &str) -> bool {
        serde_json::from_str(text).is_ok_and(|saved| older::is_older(&saved))
    }

    pub fn to_json(&self) -> String {
        let mut saved = serde_json::to_value(self).expect("settings always serialize");
        older::also_for_older(&mut saved);
        serde_json::to_string_pretty(&saved).expect("settings always serialize")
    }

    /// Whatever the file says, everything here fits together after.
    fn tidied(mut self) -> Self {
        let mut ids = BTreeSet::new();
        self.channels.retain(|c| (1..CHANNELS).contains(&c.id) && ids.insert(c.id));
        ids.insert(MIC);
        let mut known = BTreeSet::new();
        self.presets.retain(|p| known.insert(p.id));
        if self.presets.is_empty() {
            self.presets.push(Preset { id: 1, name: "My mix".into(), mix: self.live.clone() });
        }
        if !known.contains(&self.preset) {
            self.preset = self.presets[0].id;
        }
        for mix in self.presets.iter_mut().map(|p| &mut p.mix).chain([&mut self.live]) {
            mix.retain(|id, _| ids.contains(id));
            for id in &ids {
                mix.entry(*id).or_insert(NEW);
            }
        }
        self.muted.retain(|id| ids.contains(id));
        self.duck.channels.retain(|id| *id != MIC && ids.contains(id));
        if self.mics.backup.is_none() {
            self.source = MicSource::Main;
        }
        let mut voices = BTreeSet::new();
        self.profiles.retain(|p| voices.insert(p.id));
        self.forget_missing_profiles();
        let is_known = |h: &Hotkey| match h.job {
            Job::Mute { channel } => ids.contains(&channel),
            Job::Preset { id } => known.contains(&id),
            Job::Voice { id } => voices.contains(&id),
            Job::Mic => true,
        };
        self.hotkeys.retain(is_known);
        self
    }
}

fn shortened(name: &str, longest: usize) -> String {
    name.chars().take(longest).collect()
}

/// Apps are known by their file alone.
pub fn same_source(a: &Input, b: &Input) -> bool {
    match (a, b) {
        (Input::App { exe: a, .. }, Input::App { exe: b, .. }) => a.eq_ignore_ascii_case(b),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str) -> DeviceRef {
        DeviceRef { id: format!("id of {name}"), name: name.into() }
    }

    /// After the first setup.
    fn settings() -> Settings {
        Settings { ready: true, ..Settings::default() }
    }

    #[test]
    fn presets_can_be_changed_saved_and_undone() {
        let mut s = settings();
        let louder = Cell { on: true, vol: 70 };
        assert!(!s.changed());

        s.apply(Action::SetCell { channel: MUSIC, output: STREAM, cell: louder });
        assert!(s.changed());
        s.apply(Action::UndoChanges);
        assert!(!s.changed());

        s.apply(Action::SetCell { channel: MUSIC, output: STREAM, cell: louder });
        s.apply(Action::SavePreset);
        s.apply(Action::PickPreset { id: 1 });
        assert!(!s.live[&MUSIC][STREAM].on);
        s.apply(Action::PickPreset { id: STREAMING });
        assert_eq!(s.live[&MUSIC][STREAM], louder);
    }

    #[test]
    fn presets_can_be_added_named_and_deleted_down_to_the_last() {
        let mut s = settings();
        s.apply(Action::SetCell { channel: GAME, output: STREAM, cell: Cell { on: false, vol: 1 } });
        s.apply(Action::AddPreset { name: "Horror games with friends".into() });
        assert_eq!((s.preset, s.saved().name.as_str(), s.changed()), (4, "Horror games with ", false));
        s.apply(Action::RenamePreset { id: 4, name: "Horror".into() });
        s.apply(Action::SetHotkey { job: Job::Preset { id: 4 }, keys: "Ctrl+Alt+KeyH".into() });
        assert!(s.can_do(Job::Preset { id: 4 }));

        for id in [4, 1, 3, STREAMING] {
            s.apply(Action::RemovePreset { id });
        }
        assert_eq!(s.presets.len(), 1);
        assert_eq!((s.preset, s.saved().id), (STREAMING, STREAMING));
        assert!(!s.hotkeys.iter().any(|h| h.job == Job::Preset { id: 4 }));
    }

    #[test]
    fn settings_from_before_the_background_get_the_usual() {
        let mut saved = serde_json::to_value(settings()).unwrap();
        for new in ["background", "sign"] {
            saved.as_object_mut().unwrap().remove(new);
        }
        let mut s = Settings::from_json(&saved.to_string()).unwrap();
        assert_eq!(s, settings());
        assert_eq!(s.background, Background { stay: None, start: false }, "nothing before the person knows");

        let sign = Sign { on: true, corner: Corner::TopLeft, sound: false };
        s.apply(Action::SetSign { sign });
        s.apply(Action::SetBackground { background: Background { stay: Some(true), start: true } });
        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
        assert!(s.to_json().contains("\"topLeft\""), "the name that the screen uses");
    }

    #[test]
    fn a_profile_follows_the_effects_of_the_mics_that_use_it() {
        let mut s = settings();
        s.mics.backup = Some(device("other mic"));
        let with = |strength| Cleanup {
            noise: Noise { on: true, strength, ..Cleanup::OFF.noise },
            ..Cleanup::default()
        };
        let set =
            |s: &mut Settings, mic, strength| s.apply(Action::SetEffects { mic, effects: with(strength) });
        set(&mut s, MicSource::Main, 10);
        s.apply(Action::AddProfile { name: "Night".into() });
        set(&mut s, MicSource::Main, 20);
        s.apply(Action::AddProfile { name: "Loud".into() });
        set(&mut s, MicSource::Main, 30);
        assert_eq!(s.profiles.iter().map(|p| p.effects.noise.strength).collect::<Vec<_>>(), [20, 30]);

        // The backup mic has its own, until it uses the same one.
        s.apply(Action::UseMic { mic: MicSource::Backup });
        set(&mut s, MicSource::Backup, 40);
        assert_eq!(s.effects.main, with(30));
        s.apply(Action::PickProfile { id: 2 });
        assert_eq!(s.effects.backup, with(30));
        set(&mut s, MicSource::Backup, 50);
        assert_eq!((s.effects.main, s.profiles[1].effects), (with(50), with(50)));

        s.apply(Action::SetHotkey { job: Job::Voice { id: 2 }, keys: "Ctrl+Alt+KeyN".into() });
        assert!(s.can_do(Job::Voice { id: 2 }));
        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
        s.apply(Action::RemoveProfile { id: 2 });
        assert_eq!((s.profile.main, s.profile.backup), (None, None));
        assert_eq!(s.effects.main, with(50), "the sound stays");
        assert!(!s.hotkeys.iter().any(|h| h.job == Job::Voice { id: 2 }));
        s.apply(Action::PickProfile { id: 2 });
        assert_eq!(s.profile.backup, None, "there is no such profile");
    }

    #[test]
    fn push_to_talk_needs_a_key() {
        let mut s = settings();
        let talk = |when, key: &str| Talk { when, key: key.into(), hold_ms: 5000 };
        s.apply(Action::SetTalk { talk: talk(When::Held, "") });
        assert!(!s.talk.needs_key());
        s.apply(Action::SetTalk { talk: talk(When::Held, "KeyV") });
        assert!(s.talk.needs_key() && s.talk.hold_ms == 1000);
        s.apply(Action::SetTalk { talk: talk(When::Always, "KeyV") });
        assert!(!s.talk.needs_key());
    }

    #[test]
    fn a_new_channel_is_only_for_you() {
        let mut s = settings();
        let game = Input::app("valorant.exe", "VALORANT");
        let name = "A name that is too long".into();
        s.apply(Action::AddChannel { name, from: game.clone(), like: Some(MUSIC) });
        let new = s.channel(5).unwrap().clone();
        assert_eq!((new.name.as_str(), &new.from), ("A name that is", &game));
        assert!(!s.changed(), "every preset has it now");
        assert_eq!(s.volume(5, HEADPHONES), Some(80));
        assert_eq!((s.volume(5, STREAM), s.volume(5, VOICE), s.volume(5, REPLAY)), (None, None, None));
        assert_eq!(s.inputs()[6], game);
        assert!(s.plays_itself(5) && !s.plays_itself(MIC));

        for _ in 0..20 {
            s.apply(Action::AddChannel { name: "More".into(), from: Input::None, like: None });
        }
        assert_eq!(s.channels.len(), CHANNELS - 1);
    }

    #[test]
    fn a_removed_channel_comes_back_the_way_it_was() {
        let mut s = settings();
        s.apply(Action::ToggleMute { channel: MUSIC });
        s.apply(Action::SetHotkey { job: Job::Mute { channel: MUSIC }, keys: "F9".into() });
        let before = s.clone();
        s.apply(Action::RemoveChannel { id: MUSIC });
        assert_eq!(s.removed().unwrap().name, "Music");
        assert_eq!(s.channels.len(), 3);
        assert!(!s.changed() && !s.live.contains_key(&MUSIC) && s.duck.channels.is_empty());
        assert!(!s.muted.contains(&MUSIC) && !s.can_do(Job::Mute { channel: MUSIC }));

        // What changed in the meantime stays.
        s.apply(Action::SetCell { channel: GAME, output: VOICE, cell: Cell { on: true, vol: 5 } });
        s.apply(Action::BringBack);
        assert_eq!(s.live[&GAME][VOICE], Cell { on: true, vol: 5 });
        s.apply(Action::UndoChanges);
        assert_eq!(s, before);

        // A new one can have its number.
        s.apply(Action::RemoveChannel { id: MUSIC });
        s.apply(Action::AddChannel { name: "New".into(), from: Input::None, like: None });
        assert_eq!((s.channel(MUSIC).unwrap().name.as_str(), s.removed()), ("New", None));
    }

    #[test]
    fn channels_from_the_setup_are_like_the_usual_ones() {
        let mut s = Settings::default();
        let before = s.clone();
        assert_eq!(s.inputs()[GAME + 1], Input::None, "no app is touched before that is done");
        for id in [CHAT, MUSIC, BROWSER] {
            s.apply(Action::RemoveChannel { id });
        }
        for Channel { id, name, from } in before.channels[1..].iter().cloned() {
            s.apply(Action::AddChannel { name, from, like: Some(id) });
        }
        s.hotkeys.swap(1, 2);
        assert_eq!(s, before);

        let teamspeak = Input::app("TeamSpeak.exe", "TeamSpeak");
        s.apply(Action::AddChannel { name: "TeamSpeak".into(), from: teamspeak, like: Some(CHAT) });
        assert_eq!(s.live[&5], s.live[&CHAT]);
        assert_eq!(s.hotkeys, before.hotkeys, "the shortcut of that one is taken");

        s.apply(Action::RemoveChannel { id: 5 });
        s.apply(Action::FinishSetup);
        assert_eq!(s.inputs()[GAME + 1], Input::Others);
        assert_eq!(s.removed(), None, "nobody has to undo a choice from the setup");
    }

    #[test]
    fn a_mic_is_never_both() {
        let mut s = settings();
        s.apply(Action::SetMic { mic: MicSource::Main, device: Some(device("Voicemod")) });
        s.apply(Action::UseMic { mic: MicSource::Backup });
        assert_eq!(s.source, MicSource::Main, "there is no other one yet");
        assert!(!s.can_do(Job::Mic));
        s.apply(Action::SetMic { mic: MicSource::Backup, device: Some(device("USB mic")) });
        s.apply(Action::UseMic { mic: MicSource::Backup });
        let effects = s.effects;
        s.apply(Action::SetMic { mic: MicSource::Main, device: Some(device("USB mic")) });
        assert_eq!(s.mics, Mics { main: Some(device("USB mic")), backup: Some(device("Voicemod")) });
        assert_eq!((s.effects.main, s.effects.backup), (effects.backup, effects.main));
        s.apply(Action::SetMic { mic: MicSource::Backup, device: None });
        assert_eq!(s.source, MicSource::Main);
    }

    #[test]
    fn effects_are_kept_apart_for_each_mic() {
        let mut s = settings();
        let mut effects = s.effects.main;
        effects.gate = Gate { on: true, threshold_db: -30, release_ms: 5000, ..Gate::default() };
        s.apply(Action::SetEffects { mic: MicSource::Main, effects });
        assert!(!s.changed(), "they don't belong to a preset");
        assert_eq!(s.effects.main.gate.release_ms, 1000, "kept within range");
        assert!(!s.effects.backup.gate.on);
    }

    #[test]
    fn effects_only_pause_for_the_sounds_of_voicemod() {
        let mut s = settings();
        assert!(!s.skips_sounds());
        let voicemod = device("Microphone (Voicemod Virtual Audio Device (WDM))");
        s.apply(Action::SetMic { mic: MicSource::Main, device: Some(voicemod) });
        s.apply(Action::SetMic { mic: MicSource::Backup, device: Some(device("USB mic")) });
        assert!(s.skips_sounds());
        s.apply(Action::UseMic { mic: MicSource::Backup });
        assert!(!s.skips_sounds());
        s.apply(Action::UseMic { mic: MicSource::Main });
        let effects = Cleanup { skip_sounds: false, ..s.effects.main };
        s.apply(Action::SetEffects { mic: MicSource::Main, effects });
        assert!(!s.skips_sounds(), "somebody wants them on everything");
    }

    #[test]
    fn what_is_not_needed_goes_nowhere() {
        let mut s = settings();
        for slot in OutputSlot::ALL {
            s.apply(Action::SetOutput { slot, device: Some(device("Cable")) });
        }
        s.apply(Action::SetUse { slot: OutputSlot::Stream, on: false });
        assert_eq!(s.outputs().map(|device| device.is_some()), [true, false, true, true]);
        assert_eq!((s.volume(GAME, STREAM), s.volume(GAME, HEADPHONES)), (None, Some(80)));

        assert_eq!(s.volume(MIC, REPLAY), Some(90), "as loud as for friends");
        s.apply(Action::SetCell { channel: MIC, output: VOICE, cell: Cell { on: false, vol: 20 } });
        assert_eq!(s.volume(MIC, REPLAY), None);
        s.apply(Action::SetUse { slot: OutputSlot::Voice, on: false });
        assert_eq!(s.volume(MIC, REPLAY), Some(100), "nobody could turn it on again");
        s.apply(Action::ToggleMute { channel: MIC });
        assert_eq!(s.volume(MIC, REPLAY), None);
    }

    #[test]
    fn hotkeys_come_and_go() {
        let mut s = settings();
        let game = Job::Mute { channel: GAME };
        s.apply(Action::SetHotkey { job: game, keys: "F8".into() });
        s.apply(Action::SetHotkey { job: Job::Mute { channel: 9 }, keys: "F9".into() });
        assert_eq!(s.hotkeys.len(), 4);
        s.apply(Action::SetHotkey { job: game, keys: "F7".into() });
        assert_eq!(s.hotkeys[3], Hotkey { job: game, keys: "F7".into() });
        s.apply(Action::SetHotkey { job: game, keys: String::new() });
        assert_eq!(s.hotkeys, Settings::default().hotkeys);
    }

    #[test]
    fn settings_survive_saving_and_missing_parts_use_defaults() {
        let mut s = settings();
        let from = Input::Recording(device("Line in"));
        s.apply(Action::AddChannel { name: "Karaoke".into(), from, like: None });
        s.apply(Action::SetFrom { id: MUSIC, from: Input::app("vlc.exe", "VLC") });
        s.apply(Action::SetOutput { slot: OutputSlot::Stream, device: Some(device("Cable")) });
        s.apply(Action::SetHotkey { job: Job::Preset { id: 1 }, keys: "F5".into() });
        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
        assert_eq!(Settings::from_json("{}").unwrap(), Settings::default());
        assert!(Settings::from_json("{ oops").is_err());
    }

    #[test]
    fn a_file_that_makes_no_sense_is_put_right() {
        let mut odd = serde_json::to_value(settings()).unwrap();
        odd["channels"][1]["id"] = 1.into();
        odd["channels"][2]["id"] = 99.into();
        odd["preset"] = 7.into();
        odd["presets"] = serde_json::json!([]);
        odd["muted"] = serde_json::json!([4, 3]);
        let s = Settings::from_json(&odd.to_string()).unwrap();
        assert_eq!(s.channels.iter().map(|c| c.id).collect::<Vec<_>>(), [GAME, BROWSER]);
        assert_eq!((s.preset, s.presets.len(), s.changed()), (1, 1, false));
        assert_eq!(s.live.keys().copied().collect::<Vec<_>>(), [MIC, GAME, BROWSER]);
        assert_eq!(s.muted, [BROWSER].into());
        assert_eq!(s.hotkeys.len(), 2, "one was for chat");
    }

    #[test]
    fn wrong_numbers_are_ignored() {
        let mut s = settings();
        s.apply(Action::ToggleMute { channel: 9 });
        s.apply(Action::SetCell { channel: 0, output: 7, cell: Cell { on: true, vol: 1 } });
        s.apply(Action::SetCell { channel: 12, output: 0, cell: Cell { on: true, vol: 1 } });
        s.apply(Action::RemoveChannel { id: MIC });
        s.apply(Action::PickPreset { id: 12 });
        s.apply(Action::BringBack);
        assert_eq!(s, settings());
    }
}
