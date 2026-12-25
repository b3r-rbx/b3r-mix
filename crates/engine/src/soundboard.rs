//! Pauses the voice effects while Voicemod plays a sound of its soundboard.
//!
//! In its mic nothing tells that sound from the voice any more. But Voicemod plays it to the
//! person at the same time, and nothing else, as long as “Hear myself” is off in there.

use crate::apps::{self, Process};
use crate::backend::{self, Session};
use crate::engine::{lock, spawn, Shared};
use crate::level::STEP;
use crate::model::is_voicemod;
use crate::programs::Program;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Nobody hears anything below this (-60 dB).
const QUIETEST: f32 = 0.001;
/// Longer than a break within a sound, and than its end takes to get here through the mic.
const HOLD: Duration = Duration::from_millis(400);

/// Has a thread of its own, because a look at everything that is open can take longer than
/// the start of a sound needs to get here.
pub struct Soundboard {
    news: Sender<Vec<Session>>,
    thread: JoinHandle<()>,
}

impl Soundboard {
    pub fn start(shared: Arc<Shared>) -> Self {
        let (news, latest) = mpsc::channel();
        let thread = spawn("soundboard", move || {
            backend::prepare_audio_thread();
            let mut sounds = Sounds::default();
            loop {
                match latest.try_recv() {
                    Ok(sessions) => sounds.sessions = sessions,
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => break,
                }
                let paused = sounds.play() && lock(&shared.settings).skips_sounds();
                shared.pause_effects.store(paused, Ordering::Relaxed);
                std::thread::sleep(STEP);
            }
        });
        Self { news, thread }
    }

    /// Picks out what matters of everything that is open now.
    pub fn follow(&self, sessions: &[Session], processes: &[Process]) {
        let _ = self.news.send(of_voicemod(sessions, processes));
    }

    pub fn stop(self) {
        drop(self.news);
        let _ = self.thread.join();
    }
}

/// What Voicemod plays to the person.
fn of_voicemod(sessions: &[Session], processes: &[Process]) -> Vec<Session> {
    let own = apps::belonging_to(processes, |program| program == Program::Voicemod);
    // It also plays into its own mic, and that has the voice in it.
    let is_for_you = |s: &&Session| own.contains(&s.pid) && !is_voicemod(&s.device);
    sessions.iter().filter(is_for_you).cloned().collect()
}

#[derive(Default)]
struct Sounds {
    sessions: Vec<Session>,
    heard: Option<Instant>,
}

impl Sounds {
    /// Whether there's one now, or was one just before.
    fn play(&mut self) -> bool {
        if self.sessions.iter().any(|s| s.peak() > QUIETEST) {
            self.heard = Some(Instant::now());
        }
        self.heard.is_some_and(|heard| heard.elapsed() < HOLD)
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    const HEADPHONES: &str = "Headphones (Arctis 7 Game)";

    fn plays(pid: u32, device: &str, peak: f32) -> bool {
        let process = |pid, parent, exe: &str| Process { pid, parent, exe: exe.into() };
        let processes = [
            process(1, 0, "explorer.exe"),
            process(5, 1, "VoicemodV3.exe"),
            process(6, 5, "helper.exe"),
            process(7, 5, "chrome.exe"),
            process(8, 1, "game.exe"),
        ];
        let session = Session { pid, device: device.into(), peak, ..Session::default() };
        Sounds { sessions: of_voicemod(&[session], &processes), heard: None }.play()
    }

    #[test]
    fn only_what_voicemod_plays_to_you_is_a_sound() {
        assert!(plays(5, HEADPHONES, 0.1));
        assert!(plays(6, HEADPHONES, 0.1), "it can have more than one program");
        assert!(!plays(5, HEADPHONES, 0.0));
        assert!(!plays(5, HEADPHONES, 0.0005), "as good as nothing");
        assert!(!plays(5, "Speakers (Voicemod Virtual Audio Device (WDM))", 0.1), "that's its mic");
        assert!(!plays(7, HEADPHONES, 0.1), "a browser that it opened");
        assert!(!plays(8, HEADPHONES, 0.1));
    }

    #[test]
    fn a_sound_lasts_a_little_longer() {
        let session = |peak| vec![Session { peak, ..Session::default() }];
        let mut sounds = Sounds { sessions: session(0.1), heard: None };
        assert!(sounds.play());
        sounds.sessions = session(0.0);
        assert!(sounds.play(), "it can be a short break");
        std::thread::sleep(HOLD);
        assert!(!sounds.play());
    }
}
