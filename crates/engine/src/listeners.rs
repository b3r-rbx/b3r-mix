//! Looks after the channels that listen to apps: finds the apps, takes in their sound,
//! and sets how loud they are in the headphones.

use crate::apps::{self, Process, Share};
use crate::backend::{self, Session, Sessions};
use crate::engine::{lock, spawn, Shared, StreamStatus, Worker};
use crate::level::{self, Track, GENTLE_DB, QUICK_DB, QUIETEST, STEP};
use crate::mixer::volume_gain;
use crate::model::{Input, Settings, HEADPHONES, INPUTS, STREAM, VOICE};
use crate::programs::Program;
use crate::ring::Ring;
use crate::soundboard::Soundboard;
use crate::{Frame, SAMPLE_RATE};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often to look for apps that were opened or closed.
const LOOK: Duration = Duration::from_millis(300);
/// Sound from before an app got its volume is still on its way for this long.
const SETTLE: Duration = Duration::from_millis(150);
/// How much is left of the apps while a test is played back.
const HUSH: f32 = 0.06;
/// An app that gave nothing for this long isn't just between two sounds.
const QUIET: u32 = SAMPLE_RATE;
/// Longer than sound needs to get here.
const DOUBT: Duration = Duration::from_millis(250);

/// One app that is listened to.
struct Listener {
    ring: Arc<Ring>,
    worker: Worker,
    /// Frames of nothing at all since its last sound.
    silence: Arc<AtomicU32>,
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
        let mut inputs: [Input; INPUTS] = Default::default();
        let mut players = Players::default();
        let mut recorders = Recorders::default();
        let mut soundboard = Soundboard::default();
        let mut looked = None::<Instant>;
        let mut stopping = Vec::new();

        while !shared.stopped() {
            let settings = lock(&shared.settings).clone();
            let changed = std::mem::replace(&mut inputs, settings.inputs()) != inputs;
            if changed || news.swap(false, Ordering::Relaxed) || looked.is_none_or(|t| t.elapsed() > LOOK) {
                looked = Some(Instant::now());
                let now = sessions.list();
                let processes = backend::processes();
                soundboard.follow(&now, &processes);
                let others = channels.iter().zip(&inputs).filter(|(_, input)| **input == Input::Others);
                let quiet: Vec<u32> = others.flat_map(|(channel, _)| channel.quiet()).collect();
                let recorders = recorders.update(&now, &processes, &quiet);
                let mut players = players.update(now.iter().map(|s| s.pid), &processes);
                players.retain(|pid| !recorders.contains(pid));
                let mut shares = apps::divide(&processes, &players, &inputs, std::process::id());
                for share in shares.iter_mut().flatten() {
                    share.members.retain(|pid| !recorders.contains(pid));
                }
                for (slot, channel) in channels.iter_mut().enumerate() {
                    if channel.listeners.is_empty() {
                        // Nobody hears it move.
                        channel.level = wanted(slot, &settings, &shared).max(QUIETEST);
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

            let paused = settings.skips_sounds() && soundboard.plays();
            shared.pause_effects.store(paused, Ordering::Relaxed);
            for (slot, channel) in channels.iter_mut().enumerate() {
                let step = if heard_elsewhere(slot, &settings) { GENTLE_DB } else { QUICK_DB };
                let next = level::toward(channel.level, wanted(slot, &settings, &shared), step);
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

/// The processes that played sound since they were started. Many apps open their sound
/// again for every beep, and by staying with them b3r Mix doesn't miss the start of it.
#[derive(Default)]
struct Players(BTreeMap<u32, String>);

impl Players {
    /// Returns all of them, those that play `now` first.
    fn update(&mut self, now: impl Iterator<Item = u32>, processes: &[Process]) -> Vec<u32> {
        let now: BTreeSet<u32> = now.collect();
        // Windows uses the numbers of closed processes again.
        self.0.retain(|pid, exe| processes.iter().any(|p| p.pid == *pid && p.exe == *exe));
        let new = processes.iter().filter(|p| now.contains(&p.pid));
        self.0.extend(new.map(|p| (p.pid, p.exe.clone())));
        let earlier = self.0.keys().filter(|pid| !now.contains(pid));
        now.iter().chain(earlier).copied().collect()
    }
}

/// Programs that record what plays on a device, for replays. In Windows they look like
/// apps that play there, but their volume is the one they record with, so it has to stay.
/// Their own sound isn't missed, because they have none: the meter in Windows shows what
/// they record, while listening to them gives nothing.
#[derive(Default)]
struct Recorders {
    suspects: HashMap<u32, Instant>,
    known: HashSet<u32>,
}

impl Recorders {
    /// `quiet` are the apps that are listened to but gave nothing for a while. Returns all
    /// processes to stay away from.
    fn update(&mut self, sessions: &[Session], processes: &[Process], quiet: &[u32]) -> HashSet<u32> {
        let families: Vec<HashSet<u32>> = quiet.iter().map(|root| apps::tree(processes, *root)).collect();
        // An app that someone turned off in Windows shows sound and gives none, too.
        let is_off = |s: &Session| s.is_muted() || s.volume() == Some(0.0);
        let is_quiet = |s: &Session| families.iter().any(|family| family.contains(&s.pid));
        let odd = |s: &&Session| is_quiet(s) && s.peak() > 0.0 && !is_off(s);
        let odd: HashSet<u32> = sessions.iter().filter(odd).map(|s| s.pid).collect();
        self.suspects.retain(|pid, _| odd.contains(pid));
        for pid in odd {
            if self.suspects.entry(pid).or_insert_with(Instant::now).elapsed() > DOUBT {
                self.known.insert(pid);
            }
        }
        self.known.retain(|pid| processes.iter().any(|p| p.pid == *pid));
        let nvidia = processes.iter().filter(|p| Program::of(&p.exe) == Some(Program::Nvidia));
        nvidia.map(|p| p.pid).chain(self.known.iter().copied()).collect()
    }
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

/// Whether the stream or friends get this sound too.
fn heard_elsewhere(slot: usize, settings: &Settings) -> bool {
    let heard = |channel| [STREAM, VOICE].iter().any(|mix| settings.volume(channel, *mix).is_some());
    channel_of(slot).is_some_and(heard)
}

/// How loud a channel should be in the headphones right now.
fn wanted(slot: usize, settings: &Settings, shared: &Shared) -> f32 {
    let hush = if shared.hush.load(Ordering::Relaxed) { HUSH } else { 1.0 };
    hush * chosen(slot, settings, shared.duck_gain())
}

/// How loud the person wants a channel to be in the headphones.
fn chosen(slot: usize, settings: &Settings, duck_gain: f32) -> f32 {
    let Some(channel) = channel_of(slot) else { return 1.0 };
    let gain = settings.volume(channel, HEADPHONES).map_or(0.0, volume_gain);
    if settings.duck.channels.contains(&channel) {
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
            let (ring, silence) = (Arc::new(Ring::default()), Arc::new(AtomicU32::new(0)));
            let (to, track, from) = (ring.clone(), self.track.clone(), Instant::now() + SETTLE);
            let nothing = silence.clone();
            let worker = Worker::start(None, move |run| {
                backend::listen(pid, run, |frames, mixed| {
                    count_silence(&nothing, frames);
                    if mixed < from {
                        frames.fill([0.0; 2]);
                    }
                    track.undo(frames, mixed);
                    to.push(frames);
                })
            });
            self.listeners.insert(pid, Listener { ring, worker, silence });
        }
        true
    }

    fn quiet(&self) -> impl Iterator<Item = u32> + '_ {
        let quiet = |l: &Listener| l.silence.load(Ordering::Relaxed) > QUIET;
        self.listeners.iter().filter(move |(_, listener)| quiet(listener)).map(|(pid, _)| *pid)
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

fn count_silence(silence: &AtomicU32, frames: &[Frame]) {
    if frames.iter().flatten().all(|s| *s == 0.0) {
        let before = silence.load(Ordering::Relaxed);
        silence.store(before.saturating_add(frames.len() as u32), Ordering::Relaxed);
    } else {
        silence.store(0, Ordering::Relaxed);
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
    use crate::model::{row, BROWSER, CHAT, GAME, MUSIC};

    const GAME_SLOT: usize = GAME + 1;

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
    fn an_app_that_stopped_playing_is_remembered_until_it_closes() {
        let process = |pid, exe: &str| Process { pid, parent: 1, exe: exe.into() };
        let (chat, game) = (process(5, "chat.exe"), process(9, "game.exe"));
        let mut players = Players::default();
        let open = [chat, game.clone()];
        assert_eq!(players.update([5].into_iter(), &open), [5]);
        assert_eq!(players.update([9].into_iter(), &open), [9, 5], "the one that plays now comes first");
        let reused = [process(5, "other.exe"), game];
        assert_eq!(players.update([].into_iter(), &reused), [9]);
    }

    #[test]
    fn a_recorder_shows_sound_but_has_none() {
        let process = |pid, exe: &str| Process { pid, parent: 1, exe: exe.into() };
        let open = [process(5, "recorder.exe"), process(6, "game.exe"), process(7, "nvcontainer.exe")];
        let shows = |pid, peak| {
            let session = Session { pid, peak, ..Session::default() };
            session.set_volume(1.0);
            session
        };
        let mut recorders = Recorders::default();
        let both = [shows(5, 0.1), shows(6, 0.1)];
        assert_eq!(recorders.update(&both, &open, &[5, 6]), [7].into(), "they can have just started");
        std::thread::sleep(DOUBT + Duration::from_millis(10));
        assert_eq!(recorders.update(&both, &open, &[5]), [5, 7].into(), "the game was heard by now");
        assert_eq!(recorders.update(&[shows(5, 0.0)], &open, &[]), [5, 7].into(), "also in a quiet moment");
        assert!(recorders.update(&[], &open[1..2], &[]).is_empty(), "both are closed");

        // Somebody only turned these down in the volume mixer.
        let off = [Session { muted: true, ..shows(5, 0.1) }, shows(6, 0.1)];
        off[1].set_volume(0.0);
        for _ in 0..2 {
            assert!(recorders.update(&off, &open[..2], &[5, 6]).is_empty());
            std::thread::sleep(DOUBT + Duration::from_millis(10));
        }
    }

    #[test]
    fn silence_is_counted_until_the_next_sound() {
        let silence = AtomicU32::new(0);
        count_silence(&silence, &[[0.0; 2]; 480]);
        count_silence(&silence, &[[0.0; 2]; 480]);
        assert_eq!(silence.load(Ordering::Relaxed), 960);
        count_silence(&silence, &[[0.0, 1e-9], [0.0; 2]]);
        assert_eq!(silence.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn the_headphones_column_decides_how_loud_an_app_plays() {
        let mut settings = Settings::default();
        settings.live.extend([(GAME, row(50, 0, 0)), (MUSIC, row(100, 0, 0)), (BROWSER, row(10, 0, 0))]);
        settings.muted.insert(CHAT);
        let each: Vec<f32> = (0..7).map(|slot| chosen(slot, &settings, 0.1)).collect();
        assert_eq!(each, [1.0, 1.0, 0.25, 0.0, 0.1, volume_gain(10), 0.0], "the last one is empty");
    }
}
