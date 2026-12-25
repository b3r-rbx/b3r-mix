//! Brings settings from older versions up to date, before anything reads them.

use super::{Hotkey, Input, Job, Mics, Settings, CHAT, GAME, MIC, MUSIC, REPLAY};
use crate::dsp::eq::from_three;
use serde_json::{json, Map, Value};

pub fn is_older(saved: &Value) -> bool {
    // There were always the same three presets, by name.
    saved["presets"].is_object()
}

pub fn bring_up_to_date(mut saved: Value) -> Value {
    if is_older(&saved) {
        add_browser(&mut saved);
        add_replay(&mut saved);
        saved = free_the_channels(saved);
    }
    for mic in ["main", "backup"] {
        if let Some(eq) = saved.pointer_mut(&format!("/effects/{mic}/eq")) {
            add_bands(eq);
        }
    }
    saved
}

/// Adds what versions before 1.1 have to find, in case someone goes back to one.
pub fn also_for_older(settings: &mut Value) {
    for mic in ["main", "backup"] {
        let eq = &mut settings["effects"][mic]["eq"];
        for (name, band) in [("bassDb", 1), ("middleDb", 4), ("trebleDb", 7)] {
            eq[name] = eq["bands"][band].clone();
        }
    }
}

/// Until version 1.1 the equalizer had three sliders.
fn add_bands(eq: &mut Value) {
    if eq["bands"].is_array() {
        return;
    }
    let db = |name: &str| eq[name].as_i64().map(|db| db.clamp(-12, 12) as i8);
    match (db("bassDb"), db("middleDb"), db("trebleDb")) {
        // Nobody ever used it, so it can start with what is usual now.
        (Some(-2), Some(0), Some(3)) if eq["on"] == false => {}
        (Some(bass), Some(middle), Some(treble)) => {
            eq["bands"] = json!(from_three([bass, middle, treble]));
        }
        _ => {}
    }
}

const SCENES: [&str; 4] = ["/live", "/presets/gaming", "/presets/streaming", "/presets/brb"];
/// Where the two mics and then the channels were in the list of inputs.
const GAME_INPUT: usize = GAME + 1;
const BROWSER_INPUT: usize = 5;

/// Up to version 0.2 browsers were part of the game channel. Now that they have their own,
/// they go on sounding the way they did.
fn add_browser(saved: &mut Value) {
    let like_game = |rows: Option<&mut Value>| {
        if let Some(Value::Array(rows)) = rows.filter(|rows| rows.as_array().is_some_and(|r| r.len() == 4)) {
            rows.push(rows[GAME].clone());
        }
    };
    for scene in SCENES {
        like_game(saved.pointer_mut(&format!("{scene}/mix")));
    }
    like_game(saved.pointer_mut("/muted"));
    if let Some(Value::Array(inputs)) = saved.pointer_mut("/devices/inputs") {
        if inputs.len() == BROWSER_INPUT {
            let heard = inputs[GAME_INPUT]["kind"] == "others";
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
        *mic = json!("Ctrl+Alt+KeyV");
    }
}

/// Until version 1.0 the channels and presets were always the same ones, and each preset
/// had its own voice effects.
fn free_the_channels(mut saved: Value) -> Value {
    let input = |slot: usize| saved["devices"]["inputs"][slot].clone();
    let mic = |slot| match input(slot) {
        mut mic if mic["kind"] == "recording" => {
            mic.as_object_mut().map(|mic| mic.remove("kind"));
            mic
        }
        _ => Value::Null,
    };
    let usual = Settings::default();
    // Version 0.1 left them all empty at first.
    let is_set = |slot| input(slot)["kind"].as_str().is_some_and(|kind| kind != "none");
    let any_set = (GAME_INPUT..=BROWSER_INPUT).any(is_set);
    let channels: Vec<Value> = ["Game", "Discord", "Music", "Browser"]
        .iter()
        .zip(&usual.channels)
        .map(|(name, channel)| {
            let from = match channel.id + 1 {
                _ if !any_set => json!(channel.from),
                slot if is_set(slot) => input(slot),
                _ => json!(Input::None),
            };
            json!({ "id": channel.id, "name": name, "from": from })
        })
        .collect();
    let mix = |scene: &str| -> Value {
        let rows = saved.pointer(&format!("{scene}/mix")).and_then(Value::as_array);
        rows.into_iter().flatten().enumerate().map(|(id, row)| (id.to_string(), row.clone())).collect()
    };
    let [live, presets @ ..] = SCENES;
    let names = [("gaming", "Gaming"), ("streaming", "Streaming"), ("brb", "Be Right Back")];
    let all: Vec<Value> = names
        .iter()
        .zip(presets)
        .zip(1..)
        .map(|(((_, name), scene), id)| json!({ "id": id, "name": name, "mix": mix(scene) }))
        .collect();
    let preset = names.iter().position(|(id, _)| saved["preset"] == **id).map_or(2, |n| n + 1);
    let muted = saved["muted"].as_array().cloned().unwrap_or_default();
    let muted: Vec<usize> = (0..muted.len()).filter(|channel| muted[*channel] == true).collect();
    let hotkeys: Vec<Hotkey> =
        [("mic", Job::Mute { channel: MIC }), ("discord", Job::Mute { channel: CHAT }), ("backup", Job::Mic)]
            .into_iter()
            .filter_map(|(name, job)| Some(Hotkey { job, keys: saved["hotkeys"][name].as_str()?.into() }))
            .filter(|hotkey| !hotkey.keys.is_empty())
            .collect();

    let mut new = Map::from_iter([
        ("ready".to_string(), json!(true)),
        ("mics".into(), json!({ "main": mic(0), "backup": mic(1) })),
        ("source".into(), json!(if saved["source"] == "backup" { "backup" } else { "main" })),
        ("channels".into(), json!(channels)),
        ("presets".into(), json!(all)),
        ("preset".into(), json!(preset)),
        ("live".into(), mix(live)),
        ("muted".into(), json!(muted)),
        ("hotkeys".into(), json!(hotkeys)),
    ]);
    if let Some(clean) = saved.pointer("/live/clean") {
        let effects = |old: &str, usual| clean.get(old).cloned().unwrap_or_else(|| json!(usual));
        let Mics { main, backup } = usual.effects;
        new.insert(
            "effects".into(),
            json!({ "main": effects("voicemod", main), "backup": effects("backup", backup) }),
        );
    }
    if saved["duck"].is_object() {
        saved["duck"]["channels"] = json!([MUSIC]);
        new.insert("duck".into(), saved["duck"].take());
    }
    if saved["devices"]["outputs"].is_array() {
        new.insert("outputs".into(), saved["devices"]["outputs"].take());
    }
    if saved["ignored"].is_array() {
        new.insert("ignored".into(), saved["ignored"].take());
    }
    Value::Object(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Cell, DeviceRef, Duck, MicSource, BROWSER, HEADPHONES, MIXES, OUTPUTS, STREAM, VOICE,
    };

    /// Written by version 0.4.0.
    const OLD: &str = include_str!("settings-0.4.json");

    #[test]
    fn settings_from_version_0_4_survive() {
        let s = Settings::from_json(OLD).unwrap();
        assert!(s.ready, "there's no need for the first setup");
        let mic = |mic: &Option<DeviceRef>| mic.as_ref().map(|mic| mic.name.clone()).unwrap();
        assert_eq!(mic(&s.mics.main), "Microphone (Voicemod Virtual Audio Device (WDM))");
        assert_eq!(mic(&s.mics.backup), "Headset Microphone (Arctis 7 Chat)");
        assert_eq!(s.source, MicSource::Main);

        let channels: Vec<_> = s.channels.iter().map(|c| (c.id, c.name.as_str(), &c.from)).collect();
        let app = |exe| Input::app(exe, "");
        assert_eq!(
            channels,
            [
                (GAME, "Game", &Input::Others),
                (CHAT, "Discord", &app("Discord.exe")),
                (MUSIC, "Music", &app("Spotify.exe")),
                (BROWSER, "Browser", &Input::Browsers),
            ]
        );
        let presets: Vec<_> = s.presets.iter().map(|p| (p.id, p.name.as_str())).collect();
        assert_eq!(presets, [(1, "Gaming"), (2, "Streaming"), (3, "Be Right Back")]);
        assert_eq!(s.saved().name, "Streaming");
        assert!(s.changed());
        assert_eq!(s.live[&MUSIC][HEADPHONES], Cell { on: true, vol: 25 });
        assert_eq!(s.live[&MUSIC][VOICE], Cell { on: true, vol: 25 });
        assert_eq!(s.saved().mix[&MUSIC][HEADPHONES], Cell { on: true, vol: 45 });
        assert_eq!(s.presets[0].mix, Settings::default().presets[0].mix);

        let on = |e: &crate::model::Cleanup| [e.noise.on, e.gate.on, e.eq.on, e.comp.on];
        assert_eq!(on(&s.effects.main), [true, true, false, true]);
        assert_eq!(on(&s.effects.backup), [true, false, false, false]);
        assert!(s.skips_sounds(), "this one is new");
        assert_eq!(s.muted, [CHAT].into());
        assert_eq!(s.duck, Duck { on: true, to: 50, channels: [MUSIC].into() });
        let hotkeys: Vec<_> = s.hotkeys.iter().map(|h| (h.job, h.keys.as_str())).collect();
        let mute = |channel| Job::Mute { channel };
        assert_eq!(hotkeys, [(mute(MIC), "Ctrl+Alt+KeyV"), (mute(CHAT), "Ctrl+Alt+KeyD")]);
        let outputs = s.outputs().map(|device| device.unwrap().name);
        assert_eq!(outputs[HEADPHONES], "Headphones (Arctis 7 Game)");
        assert_eq!(outputs[REPLAY], "b3r Mix Replay (b3r Mix Replay)");
        assert_eq!(s.ignored, ["app obs".to_string()].into());

        assert_eq!(Settings::from_json(&s.to_json()).unwrap(), s, "and stay after that");
    }

    #[test]
    fn settings_from_before_the_cable_for_replays_still_work() {
        let mut old: Value = serde_json::from_str(OLD).unwrap();
        old["devices"]["outputs"].as_array_mut().unwrap().pop();
        old["ignored"] = json!(["app obs", "echo nvidia 3 2"]);
        old["hotkeys"]["mic"] = json!("Ctrl+Alt+KeyM");
        let mut wanted = Settings::from_json(OLD).unwrap();
        wanted.outputs[REPLAY] = None;
        assert_eq!(Settings::from_json(&old.to_string()).unwrap(), wanted);
    }

    #[test]
    fn settings_from_before_the_browser_channel_still_work() {
        let mut old: Value = serde_json::from_str(OLD).unwrap();
        old["live"]["mix"][GAME][STREAM] = json!({ "on": true, "vol": 33 });
        old["muted"][GAME] = json!(true);
        old["devices"]["inputs"].as_array_mut().unwrap().pop();
        old["muted"].as_array_mut().unwrap().pop();
        for scene in SCENES {
            let scene = old.pointer_mut(scene).unwrap();
            scene["mix"].as_array_mut().unwrap().pop();
            for mic in ["voicemod", "backup"] {
                scene["clean"][mic].as_object_mut().unwrap().remove("eq");
            }
        }

        let new = Settings::from_json(&old.to_string()).unwrap();
        assert_eq!(new.live[&BROWSER], new.live[&GAME]);
        assert_eq!(new.live[&BROWSER][STREAM], Cell { on: true, vol: 33 });
        assert_eq!(new.muted, [GAME, CHAT, BROWSER].into());
        assert_eq!(new.channel(BROWSER).unwrap().from, Input::Browsers);
        assert_eq!(new.effects, Settings::from_json(OLD).unwrap().effects);
    }

    #[test]
    fn effects_from_before_the_eight_bands_still_work() {
        let mut old: Value = serde_json::from_str(&Settings::default().to_json()).unwrap();
        old["effects"]["main"] = json!({
            "noise": { "on": true, "strength": 70 },
            "gate": { "on": true, "thresholdDb": -40, "releaseMs": 300 },
            "eq": { "on": true, "lowCutHz": 90, "bassDb": 0, "middleDb": 0, "trebleDb": 6 },
            "comp": { "on": true, "amount": 30, "boostDb": 7 },
            "skipSounds": false,
        });
        for name in ["profiles", "profile", "talk"] {
            old.as_object_mut().unwrap().remove(name);
        }
        let new = Settings::from_json(&old.to_string()).unwrap();
        let usual = Settings::default();
        let e = new.effects.main;
        assert_eq!((e.noise.strength, e.gate.threshold_db, e.gate.release_ms), (70, -40, 300));
        assert_eq!((e.gate.attack_ms, e.gate.hold_ms), (2, 120), "these were always the same");
        assert_eq!((e.eq.on, e.eq.low_cut_hz), (true, 90));
        assert!(e.eq.bands[..4].iter().all(|db| db.abs() <= 1) && e.eq.bands[7] >= 5, "{:?}", e.eq.bands);
        assert_eq!((e.comp.amount, e.comp.boost_db, e.comp.attack_ms, e.comp.release_ms), (30, 7, 5, 140));
        assert!(!e.pop.on && !e.ess.on && !e.auto.on && !e.skip_sounds, "nothing new starts by itself");
        let saved: Value = serde_json::from_str(&new.to_json()).unwrap();
        let eq = &saved["effects"]["main"]["eq"];
        assert!(eq["bassDb"].is_i64() && eq["middleDb"].is_i64() && eq["trebleDb"].is_i64(), "the way back");
        assert_eq!(Settings::from_json(&new.to_json()).unwrap(), new);
        assert_eq!((new.talk, new.profiles, new.presets), (usual.talk, usual.profiles, usual.presets));
    }

    #[test]
    fn half_a_file_from_an_older_version_does_no_harm() {
        let little = Settings::from_json(r#"{ "presets": {}, "preset": "gaming" }"#).unwrap();
        assert_eq!(little.preset, 1);
        assert_eq!(little.live.len(), 5, "every channel has volumes");
        assert!(little.live.values().all(|row| row.len() == MIXES));
        assert_eq!(little.outputs().len(), OUTPUTS);
        assert_eq!(little.channel(GAME).unwrap().from, Input::Others);
    }
}
