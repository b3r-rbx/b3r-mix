//! The volume Windows plays an app at, and how to take it out again.
//!
//! Games, Discord and music play straight to the headphones, so they get there
//! without any delay. b3r Mix sets how loud, with the volume Windows has for every
//! app. The sound Windows hands over for the stream already has that volume in it,
//! so it is undone there. Windows counts with fractions, so nothing gets lost.

use crate::{db_to_gain, gain_to_db, Frame, SAMPLE_RATE};
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// As quiet as an app gets. Really silent sound couldn't be brought back.
pub const QUIETEST: f32 = 0.0003;
/// How often the volume moves while it is on its way.
pub const STEP: Duration = Duration::from_millis(10);
/// How far it moves each time. In small steps, a moment of doubt about when Windows
/// made one of them can't be heard.
const STEP_DB: f32 = 2.0;
/// No app plays this far over full scale.
const TOO_LOUD: f32 = 1.5;
const KEEP: Duration = Duration::from_millis(500);

/// The next volume on the way to `target`.
pub fn toward(now: f32, target: f32) -> f32 {
    let target = target.max(QUIETEST);
    let way = gain_to_db(target) - gain_to_db(now);
    if way.abs() <= STEP_DB {
        target
    } else {
        now * db_to_gain(STEP_DB.copysign(way))
    }
}

/// What the volume was over the last moments.
#[derive(Default)]
pub struct Track(Mutex<VecDeque<(Instant, f32)>>);

impl Track {
    fn lock(&self) -> MutexGuard<'_, VecDeque<(Instant, f32)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, at: Instant, level: f32) {
        let mut points = self.lock();
        while points.len() > 1 && points[1].0 + KEEP < at {
            points.pop_front();
        }
        points.push_back((at, level));
    }

    /// Brings `frames` back to full volume. The last of them was played at `end`.
    pub fn undo(&self, frames: &mut [Frame], end: Instant) {
        self.raise(frames, end);
        // Only happens when an app suddenly plays at another volume, until b3r Mix has
        // set it right.
        let peak = crate::peak(frames);
        if peak > TOO_LOUD {
            frames.iter_mut().flatten().for_each(|s| *s /= peak);
        }
    }

    /// Windows hands over 10 ms at a time and only changes the volume in between, so
    /// one volume fits all of `frames`.
    fn raise(&self, frames: &mut [Frame], end: Instant) {
        let points = self.lock();
        let half = Duration::from_secs_f64(frames.len() as f64 / SAMPLE_RATE as f64 / 2.0);
        let gain = 1.0 / at(&points, end.checked_sub(half).unwrap_or(end));
        frames.iter_mut().flatten().for_each(|s| *s *= gain);
    }
}

/// The volume at some moment.
fn at(points: &VecDeque<(Instant, f32)>, time: Instant) -> f32 {
    let after = points.partition_point(|(t, _)| *t <= time);
    match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
        (Some((_, level)), _) => level,
        (None, Some((_, level))) => *level,
        (None, None) => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(1);

    #[test]
    fn a_volume_moves_in_small_steps_and_arrives() {
        let mut level = 1.0;
        let mut steps = 0;
        while level != QUIETEST {
            let next = toward(level, 0.0);
            assert!(next < level && gain_to_db(level / next) < STEP_DB + 0.01);
            level = next;
            steps += 1;
        }
        assert!(STEP * steps < Duration::from_millis(500), "took {steps} steps");
        assert_eq!(toward(0.5, 0.49), 0.49);
    }

    /// What Windows hands over while a full tone is turned down, and up again later.
    fn undone(late: Duration) -> Vec<f32> {
        let track = Track::default();
        let begin = Instant::now();
        let mut level = 1.0;
        track.push(begin, level);
        let mut levels = vec![level];
        for step in 1..100u32 {
            level = toward(level, if step < 50 { 0.001 } else { 1.0 });
            levels.push(level);
        }
        let mut heard = Vec::new();
        for (step, level) in levels.iter().enumerate().skip(1) {
            let now = begin + STEP * step as u32;
            // What was played since the last step.
            let mut frames = [[levels[step - 1] * 0.5; 2]; 480];
            track.undo(&mut frames, now - late);
            heard.extend(frames.map(|f| f[0]));
            track.push(now, *level);
        }
        heard
    }

    #[test]
    fn turning_an_app_down_does_not_change_the_other_mixes() {
        let heard = undone(Duration::ZERO);
        let off = heard.iter().map(|s| gain_to_db(s / 0.5).abs()).fold(0.0, f32::max);
        assert!(off < 0.01, "{off} dB off at the most");
    }

    #[test]
    fn being_a_little_wrong_about_the_time_is_no_disaster() {
        let heard = undone(Duration::from_millis(8));
        let off = heard.iter().map(|s| gain_to_db(s / 0.5).abs()).fold(0.0, f32::max);
        assert!(off < 2.1, "{off} dB off at the most");
    }

    #[test]
    fn a_sudden_full_volume_never_becomes_a_bang() {
        let track = Track::default();
        track.push(Instant::now(), QUIETEST);
        let mut frames = [[0.5; 2]; 480];
        track.undo(&mut frames, Instant::now() + START);
        assert!(frames.iter().all(|f| f[0] <= 1.0));
    }
}
