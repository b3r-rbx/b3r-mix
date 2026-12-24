//! Reads a [`Ring`] at a steady pace, even though the other side runs on a
//! different device's clock.
//!
//! No two sound devices agree on how long a second is. Left alone, the queue
//! between them would slowly run dry or grow. The puller watches how much is left
//! over and plays very slightly faster or slower to hold it steady. The change is
//! at most half a percent, which can't be heard.

use crate::dsp::resample::{interpolate, TAPS};
use crate::ring::Ring;
use crate::{Frame, SAMPLE_RATE};
use std::sync::Arc;

const MS: usize = SAMPLE_RATE as usize / 1000;
/// Spare sound kept after each read, to cover threads waking up late.
const START_MARGIN: usize = 3 * MS;
const MAX_MARGIN: usize = 24 * MS;
/// Added each time the spare sound turned out to be too little.
const MARGIN_STEP: usize = 3 * MS;
/// Windows devices usually deliver and ask for this much at a time.
const PACKET: usize = 10 * MS;
/// More than this over the margin is dropped at once instead of worked off.
const TOO_MUCH: usize = 60 * MS;
/// Sound that returns this soon after running out means the margin was too small.
/// After longer gaps, the app or cable had just stopped playing.
const HICCUP: usize = 100 * MS;
const MAX_SPEED_CHANGE: f64 = 0.005;
/// Seconds in which most of a difference is worked off.
const SETTLE_SECONDS: f64 = 4.0;
const WINDOW: usize = SAMPLE_RATE as usize / 4;
const FADE: f32 = 1.0 / (4 * MS) as f32;

pub struct Puller {
    ring: Arc<Ring>,
    input: Vec<Frame>,
    offset: f64,
    speed: f64,
    margin: usize,
    running: bool,
    fade: f32,
    last: Frame,
    silent_for: usize,
    window_left: usize,
    window_min: usize,
    /// Frames to leave out, as soon as the sound has faded down for it.
    skip: usize,
}

impl Puller {
    pub fn new(ring: Arc<Ring>) -> Self {
        Self {
            ring,
            input: Vec::with_capacity(4096),
            offset: 0.0,
            speed: 1.0,
            margin: START_MARGIN,
            running: false,
            fade: 0.0,
            last: [0.0; 2],
            silent_for: usize::MAX / 2,
            window_left: WINDOW,
            window_min: usize::MAX,
            skip: 0,
        }
    }

    /// Fills `out`, with silence when there is nothing to play.
    pub fn pull(&mut self, out: &mut [Frame]) {
        if !self.running && !self.try_start(out.len()) {
            self.silent_for = self.silent_for.saturating_add(out.len());
            self.fade_away(out);
            return;
        }

        let needed = (self.offset + out.len() as f64 * self.speed) as usize + TAPS;
        let missing = needed.saturating_sub(self.input.len());
        self.ring.pop_into(&mut self.input, missing);

        let mut at = 0;
        for i in 0..out.len() {
            if at + TAPS > self.input.len() {
                self.stop();
                self.fade_away(&mut out[i..]);
                return;
            }
            let frame = interpolate(&self.input[at..], self.offset);
            let step = if self.skip > 0 { -FADE } else { FADE };
            self.fade = (self.fade + step).clamp(0.0, 1.0);
            self.last = frame.map(|s| s * self.fade);
            out[i] = self.last;
            self.offset += self.speed;
            let whole = self.offset as usize;
            self.offset -= whole as f64;
            at += whole;
        }
        self.input.drain(..at);
        if self.skip > 0 && self.fade == 0.0 {
            self.ring.discard(self.skip);
            self.skip = 0;
            self.restart_window();
        }
        self.steer(out.len());
    }

    fn try_start(&mut self, wanted: usize) -> bool {
        let waiting = self.ring.len();
        // Reading and refilling happen in steps, and the bigger step has to fit.
        let enough = wanted.max(PACKET) + self.margin + TAPS;
        if waiting < enough {
            return false;
        }
        if self.silent_for < HICCUP {
            self.margin = (self.margin + MARGIN_STEP).min(MAX_MARGIN);
        }
        self.ring.discard(waiting - enough);
        self.running = true;
        self.silent_for = 0;
        self.speed = 1.0;
        self.offset = 0.0;
        self.input.clear();
        self.restart_window();
        true
    }

    fn stop(&mut self) {
        self.running = false;
        self.silent_for = 0;
        self.input.clear();
        self.fade = 0.0;
        self.skip = 0;
    }

    /// Ends on a short slope, because stopping dead would click.
    fn fade_away(&mut self, out: &mut [Frame]) {
        for frame in out {
            self.last = self.last.map(|s| if s.abs() < 1e-5 { 0.0 } else { s * 0.97 });
            *frame = self.last;
        }
    }

    fn steer(&mut self, pulled: usize) {
        self.window_min = self.window_min.min(self.ring.len());
        self.window_left = self.window_left.saturating_sub(pulled);
        if self.window_left > 0 {
            return;
        }
        let spare = self.window_min;
        self.restart_window();
        if spare > self.margin + TOO_MUCH {
            self.skip = spare - self.margin;
            self.speed = 1.0;
            return;
        }
        let excess = spare as f64 - self.margin as f64;
        let change = excess / (SAMPLE_RATE as f64 * SETTLE_SECONDS);
        let target = 1.0 + change.clamp(-MAX_SPEED_CHANGE, MAX_SPEED_CHANGE);
        self.speed += (target - self.speed) * 0.5;
    }

    fn restart_window(&mut self) {
        self.window_left = WINDOW;
        self.window_min = usize::MAX;
    }

    #[cfg(test)]
    fn spare(&self) -> usize {
        self.ring.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BLOCK;

    /// Feeds a sine from a device whose clock is off by `drift`, delivering 10 ms
    /// at a time, and returns everything that was pulled in 5 ms steps.
    fn run(drift: f64, seconds: usize) -> (Vec<Frame>, usize) {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::new(ring.clone());
        let mut out = Vec::new();
        let mut produced = 0usize;
        let step = 2.0 * std::f64::consts::PI * 1000.0 / SAMPLE_RATE as f64;
        for block in 0..seconds * SAMPLE_RATE as usize / BLOCK {
            let due = (block * BLOCK) as f64 * (1.0 + drift);
            while (produced + 480) as f64 <= due {
                let packet: Vec<Frame> = (produced..produced + 480)
                    .map(|n| {
                        let s = (n as f64 * step).sin() as f32 * 0.5;
                        [s, -s]
                    })
                    .collect();
                ring.push(&packet);
                produced += 480;
            }
            let mut pulled = [[0.0; 2]; BLOCK];
            puller.pull(&mut pulled);
            out.extend(pulled);
        }
        (out, puller.spare())
    }

    /// The biggest jump between neighbours. For the test sine it is about 0.066.
    fn roughest(frames: &[Frame]) -> f32 {
        frames.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn stays_smooth_when_the_clocks_disagree() {
        for drift in [0.0, 0.0002, -0.0002, 0.001, -0.001] {
            let (out, spare) = run(drift, 60);
            let steady = &out[SAMPLE_RATE as usize..];
            assert!(roughest(steady) < 0.07, "click at drift {drift}: {}", roughest(steady));
            let loudest = steady.iter().fold(0.0f32, |p, f| p.max(f[0]));
            assert!((loudest - 0.5).abs() < 0.01, "level changed to {loudest}");
            assert!(spare < 25 * MS, "{spare} frames piled up at drift {drift}");
        }
    }

    #[test]
    fn gives_silence_without_clicks_when_the_sound_stops() {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::new(ring.clone());
        ring.push(&[[0.5, 0.5]; 2400]);
        let mut out = vec![[0.0; 2]; 9600];
        for block in out.chunks_mut(BLOCK) {
            puller.pull(block);
        }
        assert!(out.iter().any(|f| f[0] > 0.49));
        assert!(roughest(&out) < 0.02);
        assert_eq!(out[9599], [0.0, 0.0]);
    }

    #[test]
    fn catches_up_after_a_long_stall() {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::new(ring.clone());
        let mut out = [[0.0; 2]; BLOCK];
        ring.push(&[[0.1, 0.1]; 1440]);
        puller.pull(&mut out);
        ring.push(&[[0.1, 0.1]; 20_000]);
        for _ in 0..200 {
            ring.push(&[[0.1, 0.1]; BLOCK]);
            puller.pull(&mut out);
        }
        assert!(ring.len() < 20 * MS, "{} frames still waiting", ring.len());
    }

    #[test]
    fn keeps_the_wait_short_from_the_start() {
        for (packet, pull) in [(480, 240), (240, 480)] {
            let ring = Arc::new(Ring::default());
            let mut puller = Puller::new(ring.clone());
            let mut out = vec![[0.0; 2]; pull];
            let (mut most, mut silent) = (0, 0);
            for n in 0..48_000 / 240 {
                if n * 240 % packet == 0 {
                    ring.push(&vec![[0.5, 0.5]; packet]);
                }
                if n * 240 % pull == 0 {
                    puller.pull(&mut out);
                    if n > 10 {
                        most = most.max(ring.len());
                        silent += out.iter().filter(|f| f[0] < 0.4).count();
                    }
                }
            }
            assert!(most <= 9 * MS, "{most} frames wait after a read");
            assert_eq!(silent, 0);
        }
    }
}
