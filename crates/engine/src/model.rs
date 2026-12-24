//! Everything the person can change, and the rules for changing it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const CHANNELS: usize = 5;
pub const MIXES: usize = 3;
/// One more than there are mixes, because of [`REPLAY`].
pub const OUTPUTS: usize = 4;
/// One more than there are channels, because the mic has two.
pub const INPUTS: usize = 6;

pub const MIC: usize = 0;
pub const GAME: usize = 1;
pub const DISCORD: usize = 2;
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
    pub vol: u8,
}

/// `mix[channel][output]`
pub type Mix = [[Cell; MIXES]; CHANNELS];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresetId {
    Gaming,
    Streaming,
    Brb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MicSource {
    Voicemod,
    Backup,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Noise {
    pub on: bool,
    /// Percent of the noise removal that is mixed in.
    pub strength: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub on: bool,
    /// How loud the mic has to be before it opens.
    pub threshold_db: i8,
    /// How long it takes to close again.
    pub release_ms: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compressor {
    pub on: bool,
    /// Percent, from barely noticeable to very even.
    pub amount: u8,
    pub boost_db: u8,
}

/// Every part is changed by up to 12 dB.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Equalizer {
    pub on: bool,
    /// Takes out everything deeper, such as rumble. 0 is off.
    pub low_cut_hz: u8,
    pub bass_db: i8,
    pub middle_db: i8,
    pub treble_db: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cleanup {
    pub noise: Noise,
    pub gate: Gate,
    pub eq: Equalizer,
    pub comp: Compressor,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self::OFF
    }
}

impl Cleanup {
    /// The values are a good start for when a part is switched on.
    const OFF: Cleanup = Cleanup {
        noise: Noise { on: false, strength: 85 },
        gate: Gate { on: false, threshold_db: -45, release_ms: 250 },
        eq: Equalizer { on: false, low_cut_hz: 80, bass_db: -2, middle_db: 0, treble_db: 3 },
        comp: Compressor { on: false, amount: 50, boost_db: 4 },
    };

    fn limited(mut self) -> Self {
        self.noise.strength = self.noise.strength.min(100);
        self.gate.threshold_db = self.gate.threshold_db.clamp(-70, -10);
        self.gate.release_ms = self.gate.release_ms.clamp(50, 1000);
        self.eq.low_cut_hz = self.eq.low_cut_hz.min(200);
        for db in [&mut self.eq.bass_db, &mut self.eq.middle_db, &mut self.eq.treble_db] {
            *db = (*db).clamp(-12, 12);
        }
        self.comp.amount = self.comp.amount.min(100);
        self.comp.boost_db = self.comp.boost_db.min(18);
        self
    }
}

/// Voicemod and the real mic need different cleanup, so each has its own.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CleanupPair {
    pub voicemod: Cleanup,
    pub backup: Cleanup,
}

impl CleanupPair {
    pub fn get(&self, source: MicSource) -> &Cleanup {
        match source {
            MicSource::Voicemod => &self.voicemod,
            MicSource::Backup => &self.backup,
        }
    }

    fn get_mut(&mut self, source: MicSource) -> &mut Cleanup {
        match source {
            MicSource::Voicemod => &mut self.voicemod,
            MicSource::Backup => &mut self.backup,
        }
    }
}

/// What a preset remembers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub mix: Mix,
    pub clean: CleanupPair,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presets {
    pub gaming: Scene,
    pub streaming: Scene,
    pub brb: Scene,
}

impl Presets {
    pub fn get(&self, id: PresetId) -> &Scene {
        match id {
            PresetId::Gaming => &self.gaming,
            PresetId::Streaming => &self.streaming,
            PresetId::Brb => &self.brb,
        }
    }

    fn get_mut(&mut self, id: PresetId) -> &mut Scene {
        match id {
            PresetId::Gaming => &mut self.gaming,
            PresetId::Streaming => &mut self.streaming,
            PresetId::Brb => &mut self.brb,
        }
    }
}

impl Default for Presets {
    fn default() -> Self {
        const fn c(on: bool, vol: u8) -> Cell {
            Cell { on, vol }
        }
        const ON: bool = true;
        const OFF: bool = false;
        let clean = CleanupPair {
            voicemod: Cleanup::OFF,
            backup: Cleanup { noise: Noise { on: true, ..Cleanup::OFF.noise }, ..Cleanup::OFF },
        };
        let scene = |mix| Scene { mix, clean };
        Self {
            gaming: scene([
                [c(OFF, 50), c(OFF, 90), c(ON, 90)],
                [c(ON, 80), c(OFF, 60), c(OFF, 40)],
                [c(ON, 75), c(OFF, 60), c(OFF, 50)],
                [c(ON, 40), c(OFF, 25), c(OFF, 20)],
                [c(ON, 80), c(OFF, 60), c(OFF, 40)],
            ]),
            streaming: scene([
                [c(OFF, 50), c(ON, 90), c(ON, 90)],
                [c(ON, 80), c(ON, 60), c(OFF, 40)],
                [c(ON, 75), c(ON, 60), c(OFF, 50)],
                [c(ON, 45), c(ON, 25), c(OFF, 20)],
                [c(ON, 80), c(ON, 60), c(OFF, 40)],
            ]),
            brb: scene([
                [c(OFF, 50), c(OFF, 90), c(OFF, 90)],
                [c(ON, 50), c(OFF, 60), c(OFF, 40)],
                [c(ON, 75), c(OFF, 60), c(OFF, 50)],
                [c(ON, 45), c(ON, 70), c(OFF, 20)],
                [c(ON, 50), c(OFF, 60), c(OFF, 40)],
            ]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Duck {
    pub on: bool,
    /// Percent of the music's normal volume.
    pub to: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HotkeyId {
    Mic,
    Discord,
    Backup,
}

/// Shortcuts in the form `Ctrl+Alt+KeyM`. Empty means none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkeys {
    pub mic: String,
    pub discord: String,
    pub backup: String,
}

impl Hotkeys {
    pub const IDS: [HotkeyId; 3] = [HotkeyId::Mic, HotkeyId::Discord, HotkeyId::Backup];

    pub fn get(&self, id: HotkeyId) -> &str {
        match id {
            HotkeyId::Mic => &self.mic,
            HotkeyId::Discord => &self.discord,
            HotkeyId::Backup => &self.backup,
        }
    }

    fn get_mut(&mut self, id: HotkeyId) -> &mut String {
        match id {
            HotkeyId::Mic => &mut self.mic,
            HotkeyId::Discord => &mut self.discord,
            HotkeyId::Backup => &mut self.backup,
        }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self { mic: "Ctrl+Alt+KeyV".into(), discord: "Ctrl+Alt+KeyD".into(), backup: "Ctrl+Alt+KeyB".into() }
    }
}

/// A sound device. The name finds it again if Windows gives it a new id, which
/// happens when a USB device moves to another port.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: String,
    pub name: String,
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
    App { exe: String },
    /// Every web browser that isn't chosen for another channel.
    Browsers,
    /// Every app that isn't chosen for another channel.
    Others,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputSlot {
    Voicemod,
    Backup,
    Game,
    Discord,
    Music,
    Browser,
}

impl InputSlot {
    pub const ALL: [InputSlot; INPUTS] = [
        InputSlot::Voicemod,
        InputSlot::Backup,
        InputSlot::Game,
        InputSlot::Discord,
        InputSlot::Music,
        InputSlot::Browser,
    ];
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Devices {
    /// In the order of [`InputSlot::ALL`].
    pub inputs: [Input; INPUTS],
    /// In the order of [`OutputSlot::ALL`].
    pub outputs: [Option<DeviceRef>; OUTPUTS],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub preset: PresetId,
    pub presets: Presets,
    /// What is in use now, which can differ from the saved preset.
    pub live: Scene,
    pub muted: [bool; CHANNELS],
    pub source: MicSource,
    pub duck: Duck,
    pub hotkeys: Hotkeys,
    pub devices: Devices,
    /// Warnings the person doesn't want to see, by [`crate::guide::Warning::key`].
    pub ignored: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let presets = Presets::default();
        Self {
            preset: PresetId::Streaming,
            live: presets.streaming,
            presets,
            muted: [false; CHANNELS],
            source: MicSource::Voicemod,
            duck: Duck { on: true, to: 35 },
            hotkeys: Hotkeys::default(),
            devices: Devices::default(),
            ignored: BTreeSet::new(),
        }
    }
}

/// One change made on the screen or by a hotkey.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    PickPreset { id: PresetId },
    SavePreset,
    UndoChanges,
    SetCell { channel: usize, output: usize, cell: Cell },
    ToggleMute { channel: usize },
    SetSource { source: MicSource },
    SetCleanup { source: MicSource, cleanup: Cleanup },
    SetDuck { duck: Duck },
    SetHotkey { id: HotkeyId, keys: String },
    SetInput { slot: InputSlot, input: Input },
    SetOutput { slot: OutputSlot, device: Option<DeviceRef> },
    IgnoreWarning { key: String },
}

impl Settings {
    pub fn apply(&mut self, action: Action) {
        match action {
            Action::PickPreset { id } => {
                self.preset = id;
                self.live = *self.presets.get(id);
            }
            Action::SavePreset => *self.presets.get_mut(self.preset) = self.live,
            Action::UndoChanges => self.live = *self.presets.get(self.preset),
            Action::SetCell { channel, output, cell } => {
                if let Some(target) = self.live.mix.get_mut(channel).and_then(|r| r.get_mut(output)) {
                    *target = Cell { on: cell.on, vol: cell.vol.min(100) };
                }
            }
            Action::ToggleMute { channel } => {
                if let Some(muted) = self.muted.get_mut(channel) {
                    *muted = !*muted;
                }
            }
            Action::SetSource { source } => self.source = source,
            Action::SetCleanup { source, cleanup } => {
                *self.live.clean.get_mut(source) = cleanup.limited();
            }
            Action::SetDuck { duck } => {
                self.duck = Duck { on: duck.on, to: duck.to.min(100) };
            }
            Action::SetHotkey { id, keys } => {
                // One shortcut can only do one thing, so the newest use wins.
                for other in Hotkeys::IDS {
                    if self.hotkeys.get(other) == keys {
                        self.hotkeys.get_mut(other).clear();
                    }
                }
                *self.hotkeys.get_mut(id) = keys;
            }
            Action::SetInput { slot, input } => self.devices.inputs[slot as usize] = input,
            Action::SetOutput { slot, device } => self.devices.outputs[slot as usize] = device,
            Action::IgnoreWarning { key } => {
                self.ignored.insert(key);
            }
        }
    }

    /// How loud a sound is in an output. `None` if it isn't in there at all.
    pub fn volume(&self, channel: usize, output: usize) -> Option<u8> {
        let cell = match (channel, output) {
            (MIC, REPLAY) => self.live.mix[MIC][VOICE],
            (_, REPLAY) => return None,
            _ => self.live.mix[channel][output],
        };
        (cell.on && !self.muted[channel]).then_some(cell.vol)
    }

    /// Apps play straight to the headphones, and b3r Mix only sets their volume.
    pub fn plays_itself(&self, channel: usize) -> bool {
        let slot = match channel {
            GAME => InputSlot::Game,
            DISCORD => InputSlot::Discord,
            MUSIC => InputSlot::Music,
            BROWSER => InputSlot::Browser,
            _ => return false,
        };
        matches!(self.devices.inputs[slot as usize], Input::App { .. } | Input::Browsers | Input::Others)
    }

    /// Whether anything differs from the saved preset.
    pub fn changed(&self) -> bool {
        self.live != *self.presets.get(self.preset)
    }

    /// Reads saved settings. Anything unreadable gives an error, never a crash.
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        let mut saved = serde_json::from_str(text)?;
        add_browser(&mut saved);
        add_replay(&mut saved);
        serde_json::from_value(saved)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings always serialize")
    }
}

/// Up to version 0.2 browsers were part of the game channel. Now that they have their own,
/// they go on sounding the way they did.
fn add_browser(saved: &mut Value) {
    let like_game = |rows: Option<&mut Value>| {
        if let Some(Value::Array(rows)) = rows {
            if rows.len() == BROWSER {
                rows.push(rows[GAME].clone());
            }
        }
    };
    for scene in ["/live", "/presets/gaming", "/presets/streaming", "/presets/brb"] {
        like_game(saved.pointer_mut(&format!("{scene}/mix")));
    }
    like_game(saved.pointer_mut("/muted"));
    if let Some(Value::Array(inputs)) = saved.pointer_mut("/devices/inputs") {
        if inputs.len() == InputSlot::Browser as usize {
            let heard = inputs[InputSlot::Game as usize]["kind"] == "others";
            inputs.push(json!({ "kind": if heard { "browsers" } else { "none" } }));
        }
    }
}

/// Version 0.4 brought the cable for replays, so older decisions to ignore a warning about
/// them no longer fit. It also stopped using the shortcut that NVIDIA has for its own mic.
fn add_replay(saved: &mut Value) {
    match saved.pointer_mut("/devices/outputs") {
        Some(Value::Array(outputs)) if outputs.len() == REPLAY => outputs.push(Value::Null),
        _ => return,
    }
    if let Some(Value::Array(ignored)) = saved.get_mut("ignored") {
        ignored.retain(|key| !key.as_str().is_some_and(|key| key.contains("nvidia")));
    }
    if let Some(mic) = saved.pointer_mut("/hotkeys/mic").filter(|mic| *mic == "Ctrl+Alt+KeyM") {
        *mic = json!(Hotkeys::default().mic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_can_be_changed_saved_and_undone() {
        let mut s = Settings::default();
        let louder = Cell { on: true, vol: 70 };
        assert!(!s.changed());

        s.apply(Action::SetCell { channel: MUSIC, output: STREAM, cell: louder });
        assert!(s.changed());
        s.apply(Action::UndoChanges);
        assert!(!s.changed());

        s.apply(Action::SetCell { channel: MUSIC, output: STREAM, cell: louder });
        s.apply(Action::SavePreset);
        s.apply(Action::PickPreset { id: PresetId::Gaming });
        assert!(!s.live.mix[MUSIC][STREAM].on);
        s.apply(Action::PickPreset { id: PresetId::Streaming });
        assert_eq!(s.live.mix[MUSIC][STREAM], louder);
    }

    #[test]
    fn cleanup_is_kept_apart_for_each_mic_and_saved_with_the_preset() {
        let mut s = Settings::default();
        let mut cleanup = s.live.clean.voicemod;
        cleanup.gate = Gate { on: true, threshold_db: -30, release_ms: 5000 };
        s.apply(Action::SetCleanup { source: MicSource::Voicemod, cleanup });

        assert!(s.changed());
        assert_eq!(s.live.clean.voicemod.gate.release_ms, 1000, "kept within range");
        assert!(!s.live.clean.backup.gate.on);
    }

    #[test]
    fn a_shortcut_moves_instead_of_doing_two_things() {
        let mut s = Settings::default();
        let keys = s.hotkeys.mic.clone();
        s.apply(Action::SetHotkey { id: HotkeyId::Discord, keys: keys.clone() });
        assert_eq!(s.hotkeys.discord, keys);
        assert_eq!(s.hotkeys.mic, "");
    }

    #[test]
    fn settings_survive_saving_and_missing_parts_use_defaults() {
        let mut s = Settings::default();
        s.apply(Action::SetInput { slot: InputSlot::Music, input: Input::App { exe: "Spotify.exe".into() } });
        s.apply(Action::SetOutput {
            slot: OutputSlot::Stream,
            device: Some(DeviceRef { id: "x".into(), name: "Cable".into() }),
        });
        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
        assert_eq!(Settings::from_json("{}").unwrap(), Settings::default());
        assert!(Settings::from_json("{ oops").is_err());
    }

    #[test]
    fn settings_from_before_the_browser_channel_still_work() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old["devices"]["inputs"][InputSlot::Game as usize] = json!({ "kind": "others" });
        old["live"]["mix"][GAME][STREAM] = json!({ "on": true, "vol": 33 });
        old["muted"][GAME] = json!(true);
        old["devices"]["inputs"].as_array_mut().unwrap().pop();
        old["muted"].as_array_mut().unwrap().pop();
        for scene in ["/live", "/presets/gaming", "/presets/streaming", "/presets/brb"] {
            let scene = old.pointer_mut(scene).unwrap();
            scene["mix"].as_array_mut().unwrap().pop();
            for mic in ["voicemod", "backup"] {
                scene["clean"][mic].as_object_mut().unwrap().remove("eq");
            }
        }

        let new = Settings::from_json(&old.to_string()).unwrap();
        assert_eq!(new.live.mix[BROWSER], new.live.mix[GAME]);
        assert_eq!(new.live.mix[BROWSER][STREAM], Cell { on: true, vol: 33 });
        assert_eq!(new.muted, [false, true, false, false, true]);
        assert_eq!(new.devices.inputs[InputSlot::Browser as usize], Input::Browsers);
        assert_eq!(new.live.clean, Settings::default().live.clean);
        assert_eq!(new.presets, Settings::default().presets);
    }

    #[test]
    fn settings_from_before_the_cable_for_replays_still_work() {
        let mut s = Settings::default();
        s.apply(Action::SetOutput {
            slot: OutputSlot::Voice,
            device: Some(DeviceRef { id: "x".into(), name: "b3r Mix Voice".into() }),
        });
        s.apply(Action::IgnoreWarning { key: "app discord".into() });
        let mut old = serde_json::to_value(&s).unwrap();
        old["devices"]["outputs"].as_array_mut().unwrap().pop();
        old["ignored"] = json!(["app discord", "echo nvidia 3 2"]);
        old["hotkeys"]["mic"] = json!("Ctrl+Alt+KeyM");
        assert_eq!(Settings::from_json(&old.to_string()).unwrap(), s);

        // Whoever picks it from now on wants it.
        s.apply(Action::SetHotkey { id: HotkeyId::Mic, keys: "Ctrl+Alt+KeyM".into() });
        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s);
    }

    #[test]
    fn bad_channel_numbers_are_ignored() {
        let mut s = Settings::default();
        s.apply(Action::ToggleMute { channel: 9 });
        s.apply(Action::SetCell { channel: 0, output: 7, cell: Cell { on: true, vol: 1 } });
        assert_eq!(s, Settings::default());
    }
}
