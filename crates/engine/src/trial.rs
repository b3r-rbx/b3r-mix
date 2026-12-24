//! Records a few seconds of what others get to hear and plays them back in the
//! headphones, to check it before going live.

use crate::backend;
use crate::engine::{lock, spawn, Shared, StreamStatus, Worker};
use crate::model::{DeviceRef, Input, OutputSlot};
use crate::ring::Ring;
use crate::{frame_peak, gain_to_db, Frame, SAMPLE_RATE};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const LENGTH: usize = 5 * SAMPLE_RATE as usize;
/// The very start can still be a fade, or sound from before.
const SKIP: usize = SAMPLE_RATE as usize / 10;
/// A device that gives nothing for this long won't do it later, either.
const PATIENCE: Duration = Duration::from_secs(3);
/// Apps get quieter during this time, and louder again at the end.
const HUSH: Duration = Duration::from_millis(400);
/// Kept ready for the mixer.
const AHEAD: usize = SAMPLE_RATE as usize / 5;
const TICK: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Silent,
    Quiet,
    Good,
    /// The mix was so loud that it had to be turned down.
    Loud,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Stage {
    /// `done` goes from 0 to 1.
    Recording {
        done: f32,
    },
    Playing {
        done: f32,
        verdict: Verdict,
    },
    Finished {
        verdict: Verdict,
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub mix: OutputSlot,
    #[serde(flatten)]
    pub stage: Stage,
}

pub struct Trial {
    report: Arc<Mutex<Report>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Trial {
    /// `cable` is the end of the mix's cable that other apps listen to. Recording there
    /// also tests the way through Windows. Without one, the mix itself is recorded.
    pub(crate) fn start(shared: Arc<Shared>, mix: OutputSlot, cable: Option<DeviceRef>) -> Self {
        let report = Arc::new(Mutex::new(Report { mix, stage: Stage::Recording { done: 0.0 } }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (report, stop) = (report.clone(), stop.clone());
            spawn("trial", move || {
                let show = |stage| lock(&report).stage = stage;
                let stopped = || stop.load(Ordering::Relaxed) || shared.stopped();
                show(match run(&shared, mix, cable, &show, &stopped) {
                    Ok(verdict) => Stage::Finished { verdict },
                    Err(reason) => Stage::Failed { reason },
                });
            })
        };
        Self { report, stop, thread: Some(thread) }
    }

    pub fn report(&self) -> Report {
        lock(&self.report).clone()
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    shared: &Shared,
    mix: OutputSlot,
    cable: Option<DeviceRef>,
    show: &dyn Fn(Stage),
    stopped: &dyn Fn() -> bool,
) -> Result<Verdict, String> {
    let recorded = record(shared, mix, cable, show, stopped)?;
    let verdict = judge(&recorded);
    if verdict == Verdict::Silent || stopped() {
        return Ok(verdict);
    }
    let played = |done: usize| show(Stage::Playing { done: done as f32 / LENGTH as f32, verdict });
    played(0);
    shared.hush.store(true, Ordering::Relaxed);
    std::thread::sleep(HUSH);
    let mut next = 0;
    while (next < recorded.len() || !shared.playback.is_empty()) && !stopped() {
        let waiting = shared.playback.len();
        let more = (next + AHEAD.saturating_sub(waiting)).min(recorded.len());
        shared.playback.push(&recorded[next..more]);
        next = more;
        played(next.saturating_sub(waiting));
        std::thread::sleep(TICK);
    }
    shared.playback.clear();
    shared.hush.store(false, Ordering::Relaxed);
    Ok(verdict)
}

fn record(
    shared: &Shared,
    mix: OutputSlot,
    cable: Option<DeviceRef>,
    show: &dyn Fn(Stage),
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<Frame>, String> {
    let ring = Arc::new(Ring::default());
    let device = cable.map(|cable| {
        let (input, ring) = (Input::Recording(cable), ring.clone());
        Worker::start(None, move |run| backend::capture(&input, &ring, run))
    });
    if device.is_none() {
        *lock(&shared.tap) = Some((mix as usize, ring.clone()));
    }
    let mut frames = Vec::with_capacity(SKIP + LENGTH + SAMPLE_RATE as usize);
    let mut last = Instant::now();
    let mut result = Ok(());
    while frames.len() < SKIP + LENGTH && !stopped() {
        std::thread::sleep(TICK);
        let before = frames.len();
        ring.pop_into(&mut frames, usize::MAX);
        if frames.len() > before {
            last = Instant::now();
        } else if last.elapsed() > PATIENCE {
            result = Err(match device.as_ref().map(Worker::status) {
                Some(StreamStatus::Failed { reason }) => reason,
                _ => "Windows gave no sound to listen to. Try it again.".into(),
            });
            break;
        }
        let done = frames.len().saturating_sub(SKIP) as f32 / LENGTH as f32;
        show(Stage::Recording { done: done.min(1.0) });
    }
    *lock(&shared.tap) = None;
    if let Some(device) = device {
        let _ = device.stop().join();
    }
    result?;
    frames.truncate(SKIP + LENGTH);
    frames.drain(..SKIP.min(frames.len()));
    // Playing it starts and ends without a click.
    let slope = (SAMPLE_RATE as usize / 100).min(frames.len() / 2);
    for n in 0..slope {
        let gain = n as f32 / slope as f32;
        let end = frames.len() - 1 - n;
        frames[n] = frames[n].map(|s| s * gain);
        frames[end] = frames[end].map(|s| s * gain);
    }
    Ok(frames)
}

/// Quieter than this at its loudest moment is nothing but background noise.
const SILENT_DB: f32 = -52.0;
/// The loud parts of a normal voice are far over this.
const QUIET_DB: f32 = -38.0;
/// Reached only when the limiter works.
const FULL: f32 = 0.93;
/// So many parts at the limit can be heard.
const TOO_MANY: f32 = 0.03;

fn judge(frames: &[Frame]) -> Verdict {
    let pieces = |ms: usize| frames.chunks_exact(SAMPLE_RATE as usize * ms / 1000);
    let peak = |piece: &[Frame]| piece.iter().fold(0.0f32, |peak, f| peak.max(frame_peak(*f)));
    if gain_to_db(peak(frames)) < SILENT_DB {
        return Verdict::Silent;
    }
    let full = pieces(10).filter(|piece| peak(piece) > FULL).count();
    if full as f32 > TOO_MANY * pieces(10).count() as f32 {
        return Verdict::Loud;
    }
    // Pauses don't count, so this looks at the loudest tenth.
    let power =
        |piece: &[Frame]| piece.iter().map(|f| frame_peak(*f).powi(2)).sum::<f32>() / piece.len() as f32;
    let mut loudness: Vec<f32> = pieces(50).map(power).collect();
    loudness.sort_by(f32::total_cmp);
    let loud = loudness.get(loudness.len() * 9 / 10).copied().unwrap_or(0.0).sqrt();
    if gain_to_db(loud) < QUIET_DB {
        Verdict::Quiet
    } else {
        Verdict::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of a voice, half a second of a pause, and so on.
    fn speech(amplitude: f32) -> Vec<Frame> {
        let half = SAMPLE_RATE as usize / 2;
        (0..LENGTH)
            .map(|n| [(n as f32 * 0.03).sin() * if n / half % 2 == 0 { amplitude } else { 0.0005 }; 2])
            .collect()
    }

    #[test]
    fn tells_quiet_good_and_too_loud_apart() {
        assert_eq!(judge(&speech(0.0)), Verdict::Silent);
        assert_eq!(judge(&speech(0.008)), Verdict::Quiet);
        assert_eq!(judge(&speech(0.05)), Verdict::Good);
        assert_eq!(judge(&speech(0.6)), Verdict::Good);
        assert_eq!(judge(&speech(0.98)), Verdict::Loud);
        assert_eq!(judge(&[]), Verdict::Silent);
    }

    #[test]
    fn a_single_loud_moment_is_fine() {
        let mut frames = speech(0.2);
        frames[1000..2000].fill([0.98; 2]);
        assert_eq!(judge(&frames), Verdict::Good);
    }
}
