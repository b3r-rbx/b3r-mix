//! Looks after the channels that listen to apps: finds the apps, takes in their sound,
//! and sets how loud they are in the headphones.

use crate::apps::{self, Share};
use crate::backend::{self, Session, Sessions};
use crate::engine::{lock, spawn, Shared, StreamStatus, Worker};
use crate::level::{self, Track, GENTLE_DB, QUICK_DB, QUIETEST, STEP};
use crate::mixer::{volume_gain, INPUTS};
use crate::model::{Settings, HEADPHONES, MIXES, MUSIC};
use crate::ring::Ring;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often to look for apps that were opened or closed.
const LOOK: Duration = Duration::from_millis(300);
/// Sound from before an app got its volume is still on its way for this long.
const SETTLE: Duration = Duration::from_millis(150);

/// One app that is listened to.
struct Listener {
    ring: Arc<Ring>,
    worker: Worker,
}

struct Channel {
    level: f32,
    track: Arc<Track>,
    listeners: BTreeMap<u32, Listener>,
}

impl Default for Channel {
    fn default() -> Self {
        Self { level: 1.0, track: Arc::default(), listeners: BTreeMap::new() }
    }
}

pub type Statuses = Mutex<[Option<StreamStatus>; INPUTS]>;

/// `file` remembers the volumes to put back if b3r Mix gets no chance to do it.
pub fn start(shared: Arc<Shared>, statuses: Arc<Statuses>, file: PathBuf) -> JoinHandle<()> {
    spawn("listeners", move || {
        backend::prepare_audio_thread();
        let news = Arc::new(AtomicBool::new(false));
        let mut sessions = loop {
            match Sessions::new(news.clone()) {
                Ok(sessions) => break sessions,
                Err(_) if shared.stopped() => return,
                Err(_) => std::thread::sleep(LOOK),
            }
        };
        let mut volumes = Volumes::load(file);
        let mut channels: [Channel; INPUTS] = Default::default();
        let mut inputs = Default::default();
        let mut looked = None::<Instant>;
        let mut stopping = Vec::new();

        while !shared.stopped() {
            let settings = lock(&shared.settings).clone();
            let changed = inputs != settings.devices.inputs;
            if changed || news.swap(false, Ordering::Relaxed) || looked.is_none_or(|t| t.elapsed() > LOOK) {
                looked = Some(Instant::now());
                inputs = settings.devices.inputs.clone();
                let now = sessions.list();
                let playing: HashSet<u32> = now.iter().map(|s| s.pid).collect();
                let shares = apps::divide(&backend::processes(), &playing, &inputs, std::process::id());
                for (slot, channel) in channels.iter_mut().enumerate() {
                    if channel.listeners.is_empty() {
                        // Nobody hears it move.
                        channel.level = wanted(slot, &settings, shared.duck_gain()).max(QUIETEST);
                    }
                }
                let levels = std::array::from_fn(|slot| channels[slot].level);
                volumes.share_out(now, &shares, &levels);
                for (slot, (channel, share)) in channels.iter_mut().zip(&shares).enumerate() {
                    if channel.listen(share.as_ref(), &mut stopping) {
                        let rings = channel.listeners.values().map(|l| l.ring.clone()).collect();
                        *lock(&shared.apps[slot]) = Arc::new(rings);
                    }
                }
                *lock(&statuses) = std::array::from_fn(|slot| {
                    shares[slot].as_ref().map(|share| channels[slot].status(share))
                });
                stopping.retain(|thread: &JoinHandle<()>| !thread.is_finished());
            }

            for (slot, channel) in channels.iter_mut().enumerate() {
                let step = if heard_elsewhere(slot, &settings) { GENTLE_DB } else { QUICK_DB };
                let next = level::toward(channel.level, wanted(slot, &settings, shared.duck_gain()), step);
                if next != channel.level {
                    channel.level = next;
                    volumes.set(slot, next);
                    channel.track.push(Instant::now(), next);
                }
            }
            std::thread::sleep(STEP);
        }

        for channel in &mut channels {
            channel.listen(None, &mut stopping);
        }
        volumes.put_back();
        for thread in stopping {
            let _ = thread.join();
        }
    })
}

/// For the apps that are open. The others can't be reached until they are.
pub fn put_back(file: PathBuf) {
    if !file.exists() {
        return;
    }
    let done = spawn("volumes", move || {
        backend::prepare_audio_thread();
        let mut volumes = Volumes::load(file);
        let Ok(mut sessions) = Sessions::new(Arc::default()) else { return };
        let ours = sessions.list().into_iter().filter(|s| volumes.before.contains_key(&s.app));
        volumes.held = ours.map(|session| Held { session, slot: None, set: 0.0 }).collect();
        volumes.put_back();
    });
    let _ = done.join();
}

/// The channel an input that can be an app belongs to. Both mics share the first one,
/// and neither is an app that plays to you.
fn channel_of(slot: usize) -> Option<usize> {
    slot.checked_sub(1).filter(|channel| *channel > 0)
}

/// Whether the stream or Discord gets this sound too.
fn heard_elsewhere(slot: usize, settings: &Settings) -> bool {
    channel_of(slot).is_some_and(|channel| {
        let on = |mix: usize| mix != HEADPHONES && settings.live.mix[channel][mix].on;
        !settings.muted[channel] && (0..MIXES).any(on)
    })
}

/// How loud a channel should be in the headphones.
fn wanted(slot: usize, settings: &Settings, duck_gain: f32) -> f32 {
    let Some(channel) = channel_of(slot) else { return 1.0 };
    let cell = settings.live.mix[channel][HEADPHONES];
    let gain = if cell.on && !settings.muted[channel] { volume_gain(cell.vol) } else { 0.0 };
    if channel == MUSIC {
        gain * duck_gain
    } else {
        gain
    }
}

impl Channel {
    /// Listens to these apps from now on. Returns whether anything changed.
    fn listen(&mut self, share: Option<&Share>, stopping: &mut Vec<JoinHandle<()>>) -> bool {
        let roots = share.map(|s| s.roots.as_slice()).unwrap_or_default();
        let gone: Vec<u32> = self.listeners.keys().copied().filter(|pid| !roots.contains(pid)).collect();
        let new: Vec<u32> = roots.iter().copied().filter(|pid| !self.listeners.contains_key(pid)).collect();
        if gone.is_empty() && new.is_empty() {
            return false;
        }
        for pid in gone {
            stopping.extend(self.listeners.remove(&pid).map(|l| l.worker.stop()));
        }
        if self.listeners.is_empty() {
            self.track.push(Instant::now(), self.level);
        }
        for pid in new {
            let ring = Arc::new(Ring::default());
            let (to, track, from) = (ring.clone(), self.track.clone(), Instant::now() + SETTLE);
            let worker = Worker::start(None, move |run| {
                backend::listen(pid, run, |frames, mixed| {
                    if mixed < from {
                        frames.fill([0.0; 2]);
                    }
                    track.undo(frames, mixed);
                    to.push(frames);
                })
            });
            self.listeners.insert(pid, Listener { ring, worker });
        }
        true
    }

    fn status(&self, share: &Share) -> StreamStatus {
        if !share.open {
            return StreamStatus::Missing;
        }
        let each: Vec<StreamStatus> = self.listeners.values().map(|l| l.worker.status()).collect();
        let failed = each.iter().find(|s| matches!(s, StreamStatus::Failed { .. }));
        match failed {
            Some(failed) if !each.contains(&StreamStatus::Running) => failed.clone(),
            _ => StreamStatus::Running,
        }
    }
}

/// An app whose volume b3r Mix is in charge of for now.
struct Held {
    session: Session,
    /// `None` after the app closed. It is kept, because Windows remembers the volume
    /// for next time, and that has to be the person's own.
    slot: Option<usize>,
    set: f32,
}

/// Every volume b3r Mix changed, and what each one was before.
struct Volumes {
    held: Vec<Held>,
    /// By [`Session::app`].
    before: HashMap<String, f32>,
    file: PathBuf,
}

impl Volumes {
    fn load(file: PathBuf) -> Self {
        let before = fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok());
        Self { held: Vec::new(), before: before.unwrap_or_default(), file }
    }

    fn save(&self) {
        if self.before.is_empty() {
            let _ = fs::remove_file(&self.file);
        } else if let Ok(text) = serde_json::to_string_pretty(&self.before) {
            let _ = self.file.parent().map(fs::create_dir_all);
            let _ = fs::write(&self.file, text);
        }
    }

    /// Gives every app the volume of its channel, on top of the one it had itself.
    fn share_out(&mut self, now: Vec<Session>, shares: &[Option<Share>; INPUTS], levels: &[f32; INPUTS]) {
        let mut remember = false;
        let home = |pid| shares.iter().position(|s| s.as_ref().is_some_and(|s| s.members.contains(&pid)));

        // Apps that left their channel get their own volume back.
        self.held.retain_mut(|held| {
            let open = now.iter().find(|s| s.id == held.session.id);
            let Some(session) = open else {
                held.slot = None;
                // Once it's open again, the new one takes care of it.
                return !now.iter().any(|s| s.app == held.session.app);
            };
            if home(session.pid).is_some() {
                return true;
            }
            if let Some(before) = self.before.remove(&held.session.app) {
                remember = true;
                held.session.set_volume(before);
            }
            false
        });

        for session in now {
            let Some(slot) = home(session.pid) else { continue };
            let Some(volume) = session.volume() else { continue };
            let known = self.held.iter().position(|h| h.session.id == session.id);
            if let Some(held) = known.map(|i| &self.held[i]) {
                let someone_else = (volume - held.set).abs() > 0.001 * held.set;
                // Moved in the volume mixer of Windows, or by the app itself.
                if someone_else && levels[slot] > 0.01 {
                    self.before.insert(session.app.clone(), (volume / levels[slot]).min(1.0));
                    remember = true;
                } else if !someone_else && held.slot == Some(slot) {
                    continue;
                }
            }
            let own = *self.before.entry(session.app.clone()).or_insert_with(|| {
                remember = true;
                volume
            });
            let set = own * levels[slot];
            // Saved first, so the old volume is never lost.
            if std::mem::take(&mut remember) {
                self.save();
            }
            session.set_volume(set);
            if let Some(known) = known {
                self.held.swap_remove(known);
            }
            self.held.push(Held { session, slot: Some(slot), set });
        }
        if remember {
            self.save();
        }
    }

    fn set(&mut self, slot: usize, level: f32) {
        for held in self.held.iter_mut().filter(|h| h.slot == Some(slot)) {
            held.set = self.before.get(&held.session.app).copied().unwrap_or(1.0) * level;
            held.session.set_volume(held.set);
        }
    }

    /// Leaves every app as it was.
    fn put_back(&mut self) {
        for held in &self.held {
            if let Some(before) = self.before.get(&held.session.app) {
                held.session.set_volume(*before);
            }
        }
        let done: HashSet<&String> = self.held.iter().map(|h| &h.session.app).collect();
        self.before.retain(|app, _| !done.contains(app));
        self.save();
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use crate::model::{Cell, DISCORD, GAME};

    const GAME_SLOT: usize = 2;

    fn session(pid: u32, app: &str, id: &str, volume: f32) -> Session {
        let session = Session { pid, app: app.into(), id: id.into(), ..Session::default() };
        session.set_volume(volume);
        session
    }

    fn game_with(pids: &[u32]) -> [Option<Share>; INPUTS] {
        let mut shares: [Option<Share>; INPUTS] = Default::default();
        shares[GAME_SLOT] =
            Some(Share { open: true, members: pids.iter().copied().collect(), ..Share::default() });
        shares
    }

    fn file(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!("b3r-mix-volumes-{name}-{}.json", std::process::id()));
        let _ = fs::remove_file(&file);
        file
    }

    const HALF: [f32; INPUTS] = [0.5; INPUTS];

    #[test]
    fn apps_get_their_own_volume_back() {
        let file = file("back");
        let mut volumes = Volumes::load(file.clone());
        let (game, other) = (session(1, "game", "game 1", 0.8), session(2, "other", "other 1", 1.0));
        volumes.share_out(vec![game.clone(), other.clone()], &game_with(&[1]), &HALF);
        assert_eq!((game.volume(), other.volume()), (Some(0.4), Some(1.0)));
        assert!(file.exists(), "in case b3r Mix gets no chance to put it back");

        volumes.set(GAME_SLOT, 0.25);
        assert_eq!(game.volume(), Some(0.2));
        volumes.put_back();
        assert_eq!(game.volume(), Some(0.8));
        assert!(!file.exists());
    }

    #[test]
    fn a_closed_app_gets_its_volume_back_for_next_time() {
        let mut volumes = Volumes::load(file("closed"));
        let game = session(1, "game", "game 1", 0.8);
        volumes.share_out(vec![game.clone()], &game_with(&[1]), &HALF);
        volumes.share_out(vec![], &game_with(&[]), &HALF);
        assert_eq!(game.volume(), Some(0.4), "so it isn't loud for a moment when it's opened again");
        volumes.put_back();
        assert_eq!(game.volume(), Some(0.8));
    }

    #[test]
    fn a_reopened_app_keeps_its_first_volume() {
        let mut volumes = Volumes::load(file("reopened"));
        volumes.share_out(vec![session(1, "game", "game 1", 0.8)], &game_with(&[1]), &HALF);
        volumes.share_out(vec![], &game_with(&[]), &HALF);
        // Windows opens it at the volume it had last.
        let again = session(5, "game", "game 2", 0.4);
        volumes.share_out(vec![again.clone()], &game_with(&[5]), &HALF);
        assert_eq!(again.volume(), Some(0.4));
        volumes.put_back();
        assert_eq!(again.volume(), Some(0.8));
    }

    #[test]
    fn volumes_survive_a_crash() {
        let file = file("crash");
        let mut crashed = Volumes::load(file.clone());
        crashed.share_out(vec![session(1, "game", "game 1", 0.8)], &game_with(&[1]), &[QUIETEST; INPUTS]);
        drop(crashed);

        let mut volumes = Volumes::load(file.clone());
        let game = session(1, "game", "game 1", 0.8 * QUIETEST);
        volumes.share_out(vec![game.clone()], &game_with(&[1]), &HALF);
        assert_eq!(game.volume(), Some(0.4));
        volumes.put_back();
        assert_eq!(game.volume(), Some(0.8));
        assert!(!file.exists());
    }

    #[test]
    fn a_change_in_the_windows_volume_mixer_counts() {
        let mut volumes = Volumes::load(file("mixer"));
        let game = session(1, "game", "game 1", 1.0);
        volumes.share_out(vec![game.clone()], &game_with(&[1]), &HALF);
        game.set_volume(0.1);
        volumes.share_out(vec![game.clone()], &game_with(&[1]), &HALF);
        assert_eq!(game.volume(), Some(0.1));
        volumes.set(GAME_SLOT, 1.0);
        assert_eq!(game.volume(), Some(0.2), "a fifth of what it was");
        volumes.put_back();
        assert_eq!(game.volume(), Some(0.2));
    }

    #[test]
    fn an_app_that_leaves_its_channel_gets_its_volume_back() {
        let mut volumes = Volumes::load(file("leaves"));
        let game = session(1, "game", "game 1", 0.8);
        volumes.share_out(vec![game.clone()], &game_with(&[1]), &HALF);
        volumes.share_out(vec![game.clone()], &game_with(&[]), &HALF);
        assert_eq!(game.volume(), Some(0.8));
    }

    #[test]
    fn the_headphones_column_decides_how_loud_an_app_plays() {
        let mut settings = Settings::default();
        settings.live.mix[GAME][HEADPHONES] = Cell { on: true, vol: 50 };
        settings.live.mix[MUSIC][HEADPHONES] = Cell { on: true, vol: 100 };
        settings.muted[DISCORD] = true;
        let each: [f32; INPUTS] = std::array::from_fn(|slot| wanted(slot, &settings, 0.1));
        assert_eq!(each, [1.0, 1.0, 0.25, 0.0, 0.1]);
    }
}
