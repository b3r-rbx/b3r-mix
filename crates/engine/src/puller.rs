//! Reads a [`Ring`] at a steady pace, even though the other side runs on a
//! different device's clock.
//!
//! No two sound devices agree on how long a second is. Left alone, the queue
//! between them would slowly run dry or grow. The puller watches how much is left
//! over and plays very slightly faster or slower to hold it steady. The change is
//! at most half a percent, which can't be heard.
//!
//! Sound also arrives late now and then, when the PC is busy. Some spare sound covers
//! that. It adds delay, so a voice keeps only as much as was needed lately.

use crate::dsp::resample::{interpolate, TAPS};
use crate::ring::Ring;
use crate::{Frame, SAMPLE_RATE};
use std::sync::Arc;

const MS: usize = SAMPLE_RATE as usize / 1000;
/// Spare sound kept after each read, to cover threads waking up late. This much should be
/// enough for nearly every PC.
const SAFE_MARGIN: usize = 12 * MS;
/// Going any lower would save too little time to be worth a gap in a voice.
const LEAST_MARGIN: usize = 6 * MS;
const MAX_MARGIN: usize = 24 * MS;
/// Kept on top of the longest wait so far.
const SAFETY: usize = 2 * MS;
/// How much less spare sound is kept with every quarter second, once it isn't needed.
const MARGIN_STEP: usize = MS / 4;
/// Devices often deliver in fits and starts at first. That says nothing about later.
const WARM_UP: usize = SAMPLE_RATE as usize;
/// How many quarter seconds count for what this PC needs, which is five minutes at first.
/// Doubles each time that the spare sound was too little.
const FIRST_PATIENCE: usize = 4 * 300;
const MOST_PATIENCE: usize = 8 * FIRST_PATIENCE;
/// Windows devices usually deliver and ask for this much at a time.
const PACKET: usize = 10 * MS;
/// More than this over the margin is dropped at once instead of worked off.
const TOO_MUCH: usize = 60 * MS;
/// Sound that returns this soon after running out means the margin was too small.
/// After longer gaps, the app or cable had just stopped playing.
const HICCUP: usize = 100 * MS;
const MAX_SPEED_CHANGE: f64 = 0.005;
/// Clocks don't differ by more than this.
const MAX_DRIFT: f64 = 0.002;
/// Seconds in which most of a difference is worked off.
const SETTLE_SECONDS: f64 = 4.0;
/// A bigger difference has another reason than the clocks.
const DRIFTED: f64 = 0.005;
const WINDOW: usize = SAMPLE_RATE as usize / 4;
const FADE: f32 = 1.0 / (4 * MS) as f32;

pub struct Puller {
    ring: Arc<Ring>,
    /// Taken out of the queue already, and used next.
    input: Vec<Frame>,
    offset: f64,
    speed: f64,
    /// How much faster than this one the clock of the other side runs.
    drift: f64,
    margin: usize,
    least_margin: usize,
    /// The longest wait in this period, and in the one before.
    waits: [usize; 2],
    /// Quarter seconds since this period began, and how many of them it has.
    age: usize,
    patience: usize,
    warm_up: usize,
    /// What is left after each read when nothing is late.
    usual: f64,
    /// How late the sound was that is missing now.
    late: usize,
    running: bool,
    fade: f32,
    last: Frame,
    silent_for: usize,
    window_left: usize,
    window_min: usize,
    /// Frames to leave out, as soon as the sound has faded down for it.
    skip: usize,
    /// What the device had after it was fed the last time.
    fed: usize,
}

impl Puller {
    /// For sound that can take a moment longer, so that nobody hears when the PC is busy.
    pub fn steady(ring: Arc<Ring>) -> Self {
        Self::new(ring, SAFE_MARGIN)
    }

    /// For voices. Keeps less spare sound, as soon as it's known that this PC is fast enough.
    pub fn quick(ring: Arc<Ring>) -> Self {
        Self::new(ring, LEAST_MARGIN)
    }

    fn new(ring: Arc<Ring>, least_margin: usize) -> Self {
        Self {
            ring,
            input: Vec::with_capacity(4096),
            offset: 0.0,
            speed: 1.0,
            drift: 0.0,
            margin: SAFE_MARGIN,
            least_margin,
            // Keeps the safe margin for one period.
            waits: [0, SAFE_MARGIN - SAFETY],
            age: 0,
            patience: FIRST_PATIENCE,
            warm_up: 0,
            usual: 0.0,
            late: 0,
            running: false,
            fade: 0.0,
            last: [0.0; 2],
            silent_for: usize::MAX / 2,
            window_left: WINDOW,
            window_min: usize::MAX,
            skip: 0,
            fed: 0,
        }
    }

    /// Hands over everything there is to a device that takes `step` frames at a time, still
    /// has `left` and has room for `room` more. That way, one bit of spare sound covers this
    /// queue and the one of the device.
    pub fn feed(&mut self, out: &mut Vec<Frame>, left: usize, step: usize, room: usize) {
        out.clear();
        self.ring.pop_into(&mut self.input, usize::MAX);
        // Devices take whole steps. If nothing is left of a part of one, there was too little.
        self.late = if left == 0 { self.fed.next_multiple_of(step) - self.fed } else { 0 };
        if !self.running || self.late > 0 {
            if self.running {
                self.learn();
            } else {
                self.warm_up = WARM_UP;
            }
            self.begin();
            let waiting = left + self.input.len();
            let enough = step + self.margin + TAPS;
            self.input.drain(..waiting.saturating_sub(enough).min(self.input.len()));
            out.resize(enough.saturating_sub(waiting).min(room), [0.0; 2]);
        }
        let mut at = 0;
        while out.len() < room {
            let Some(frame) = self.next(&mut at) else { break };
            out.push(frame);
        }
        self.input.drain(..at);
        self.fed = left + out.len();
        self.go_on(out.len(), (self.fed + self.input.len()).saturating_sub(step + TAPS));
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
            let Some(frame) = self.next(&mut at) else {
                self.late = out.len() - i;
                self.stop();
                self.fade_away(&mut out[i..]);
                return;
            };
            out[i] = frame;
        }
        self.input.drain(..at);
        self.go_on(out.len(), self.ring.len());
    }

    /// The next frame of the sound, if there is enough input for it after `at`.
    fn next(&mut self, at: &mut usize) -> Option<Frame> {
        let input = self.input.get(*at..*at + TAPS)?;
        let step = if self.skip > 0 { -FADE } else { FADE };
        self.fade = (self.fade + step).clamp(0.0, 1.0);
        self.last = interpolate(input, self.offset).map(|s| s * self.fade);
        self.offset += self.speed;
        let whole = self.offset as usize;
        self.offset -= whole as f64;
        *at += whole;
        Some(self.last)
    }

    /// After every part of the sound, with `spare` left.
    fn go_on(&mut self, pulled: usize, spare: usize) {
        self.warm_up = self.warm_up.saturating_sub(pulled);
        if self.skip > 0 && self.fade == 0.0 {
            let here = self.skip.min(self.input.len());
            self.input.drain(..here);
            self.ring.discard(self.skip - here);
            self.skip = 0;
            self.restart_window();
        } else {
            self.steer(pulled, spare);
        }
    }

    fn try_start(&mut self, wanted: usize) -> bool {
        let waiting = self.ring.len();
        // Reading and refilling happen in steps, and the bigger step has to fit.
        let enough = wanted.max(PACKET) + self.margin + TAPS;
        if waiting < enough {
            if waiting == 0 {
                self.late = self.late.saturating_add(wanted);
            }
            return false;
        }
        if self.silent_for >= HICCUP {
            self.warm_up = WARM_UP;
        } else {
            self.learn();
        }
        self.ring.discard(waiting - enough);
        self.input.clear();
        self.begin();
        true
    }

    /// Keeps more spare sound from now on, because it was too little.
    fn learn(&mut self) {
        if self.warm_up == 0 {
            self.waits[0] = self.waits[0].max(self.margin + self.late);
            self.margin = self.enough();
            self.patience = (self.patience * 2).min(MOST_PATIENCE);
        }
    }

    /// The margin that would have covered every wait lately.
    fn enough(&self) -> usize {
        (self.waits[0].max(self.waits[1]) + SAFETY).clamp(self.least_margin, MAX_MARGIN)
    }

    /// Finds out how long the sound had to be waited for, from what was left at least in a
    /// quarter second, and keeps no more spare sound than that takes.
    fn adapt(&mut self, spare: usize) {
        self.usual -= (self.speed - 1.0 - self.drift) * WINDOW as f64;
        let wait = self.usual - spare as f64;
        // Goes along with whatever lasts.
        self.usual -= if wait > 0.0 { wait / 4.0 } else { wait };
        if self.warm_up > 0 {
            return;
        }
        self.waits[0] = self.waits[0].max(wait.max(0.0) as usize);
        self.margin = self.margin.saturating_sub(MARGIN_STEP).max(self.enough());
        self.age += 1;
        if self.age >= self.patience {
            self.waits = [0, self.waits[0]];
            self.age = 0;
        }
    }

    fn begin(&mut self) {
        self.running = true;
        self.silent_for = 0;
        self.speed = 1.0 + self.drift;
        self.offset = 0.0;
        self.fade = 0.0;
        self.skip = 0;
        self.usual = 0.0;
        self.restart_window();
    }

    fn stop(&mut self) {
        self.running = false;
        self.silent_for = 0;
        self.input.clear();
    }

    /// Ends on a short slope, because stopping dead would click.
    fn fade_away(&mut self, out: &mut [Frame]) {
        for frame in out {
            self.last = self.last.map(|s| if s.abs() < 1e-5 { 0.0 } else { s * 0.97 });
            *frame = self.last;
        }
    }

    fn steer(&mut self, pulled: usize, spare: usize) {
        self.window_min = self.window_min.min(spare);
        self.window_left = self.window_left.saturating_sub(pulled);
        if self.window_left > 0 {
            return;
        }
        let spare = self.window_min;
        self.restart_window();
        self.adapt(spare);
        if spare > self.margin + TOO_MUCH {
            self.skip = spare - self.margin;
            self.usual = self.margin as f64;
            self.speed = 1.0 + self.drift;
            return;
        }
        let second = SAMPLE_RATE as f64;
        let excess = (spare as f64 - self.margin as f64) / second;
        if excess.abs() < DRIFTED {
            let more = excess * (WINDOW as f64 / second) / (2.0 * SETTLE_SECONDS).powi(2);
            self.drift = (self.drift + more).clamp(-MAX_DRIFT, MAX_DRIFT);
        }
        let change = self.drift + excess / SETTLE_SECONDS;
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
    use std::collections::VecDeque;

    /// Milliseconds until a voice waits less, on a PC that is never late.
    const KNOWN: usize = FIRST_PATIENCE * 250 + 20_000;

    /// Feeds a sine from a device whose clock is off by `drift`, delivering 10 ms
    /// at a time, and returns everything that was pulled in blocks.
    fn run(drift: f64, seconds: usize) -> (Vec<Frame>, usize) {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::quick(ring.clone());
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
        let mut puller = Puller::quick(ring.clone());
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
        let mut puller = Puller::quick(ring.clone());
        deliver(&mut puller, &ring, 0, 5_000, |_| 0);
        ring.push(&[[0.5; 2]; 20_000]);
        deliver(&mut puller, &ring, 5_000, 8_000, |_| 0);
        assert!(ring.len() < 23 * MS, "{} frames still waiting", ring.len());
        assert_eq!(puller.margin, SAFE_MARGIN, "nothing had to be waited for");
    }

    /// Delivers 10 ms at a time, each of them as many ms late as `late` says, and returns
    /// how much of the sound was missing and how much was left over in the end.
    fn deliver(
        puller: &mut Puller,
        ring: &Ring,
        from: usize,
        to: usize,
        late: impl Fn(usize) -> usize,
    ) -> usize {
        let mut out = [[0.0; 2]; BLOCK];
        let mut missing = 0;
        let mut due: Vec<usize> = (from..to).step_by(10).map(|ms| (ms + late(ms)) * MS).collect();
        due.reverse();
        for now in (from * MS..to * MS).step_by(BLOCK) {
            while due.last().is_some_and(|due| *due <= now) {
                due.pop();
                ring.push(&[[0.5; 2]; PACKET]);
            }
            puller.pull(&mut out);
            missing += out.iter().filter(|f| f[0] < 0.4).count();
        }
        due.iter().for_each(|_| ring.push(&[[0.5; 2]; PACKET]));
        missing
    }

    /// Plays a sine on a device that takes 10 ms at a time, usually once in every step.
    /// Returns what could be heard, and how much waits in the device in the end.
    fn play(drift: f64, steps: usize, takes: impl Fn(usize) -> usize) -> (Vec<Frame>, usize) {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::quick(ring.clone());
        let pitch = 2.0 * std::f64::consts::PI * 1000.0 / SAMPLE_RATE as f64;
        let made = |step: usize| ((step * PACKET) as f64 * (1.0 + drift)) as usize / BLOCK * BLOCK;
        let sine = |n: usize| [(n as f64 * pitch).sin() as f32 * 0.5; 2];
        let (mut device, mut heard, mut more) = (VecDeque::new(), Vec::new(), Vec::new());
        for step in 0..steps {
            ring.push(&(made(step)..made(step + 1)).map(sine).collect::<Vec<Frame>>());
            for _ in 0..takes(step) * PACKET {
                heard.push(device.pop_front().unwrap_or([0.0; 2]));
            }
            if takes(step) > 0 {
                puller.feed(&mut more, device.len(), PACKET, 50 * MS - device.len());
                device.extend(&more);
            }
        }
        (heard, device.len())
    }

    #[test]
    fn a_device_never_waits_and_neither_does_the_sound() {
        for drift in [0.0, 0.0001, -0.0001, 0.0005, -0.0005] {
            let (heard, waiting) = play(drift, KNOWN / 10, |_| 1);
            let steady = &heard[SAMPLE_RATE as usize..];
            assert!(roughest(steady) < 0.07, "click at drift {drift}: {}", roughest(steady));
            assert!(waiting < 19 * MS, "{waiting} frames wait in the device at drift {drift}");
        }
    }

    #[test]
    fn a_device_that_stalls_only_runs_dry_when_that_is_new() {
        let clicks = |part: &[Frame]| part.windows(2).filter(|w| (w[1][0] - w[0][0]).abs() > 0.07).count();
        // Every two seconds it's late, and catches up.
        let once = |step: usize| [1, 0, 2][(step % 200).saturating_sub(197)];
        let twice = |step: usize| [1, 0, 0, 3][(step % 200).saturating_sub(196)];

        let (heard, waiting) = play(0.0, 3000, once);
        assert_eq!(clicks(&heard[PACKET * 10..]), 0, "there is enough for that from the start");
        assert!(waiting < 26 * MS, "{waiting} frames wait in the device");

        let (heard, waiting) = play(0.0, 3000, twice);
        let (start, later) = heard.split_at(3 * SAMPLE_RATE as usize);
        assert!(clicks(start) > 0, "a surprise at first");
        assert_eq!(clicks(later), 0);
        assert!(waiting < 36 * MS, "{waiting} frames wait in the device");
    }

    #[test]
    fn a_rough_start_does_not_add_delay() {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::quick(ring.clone());
        let start = deliver(&mut puller, &ring, 0, 800, |ms| if ms % 20 == 0 { 27 } else { 7 });
        assert!(start > 20 * MS, "that is rough");
        assert!(deliver(&mut puller, &ring, 800, KNOWN, |_| 0) < 20 * MS);
        assert_eq!(puller.margin, LEAST_MARGIN);
        assert!(ring.len() < 15 * MS, "{} frames wait", ring.len());
    }

    #[test]
    fn nothing_is_missing_on_a_busy_pc() {
        // One packet in a hundred is up to 10 ms late, the others up to 1 ms.
        let busy = |ms: usize| match (ms as u32).wrapping_mul(2_654_435_761) >> 22 {
            late @ 0..10 => late as usize + 1,
            other => other as usize % 2,
        };
        for puller in [Puller::quick, Puller::steady] {
            let ring = Arc::new(Ring::default());
            let mut puller = puller(ring.clone());
            deliver(&mut puller, &ring, 0, 50, busy);
            assert_eq!(deliver(&mut puller, &ring, 50, 2 * KNOWN, busy), 0);
        }
    }

    #[test]
    fn learns_from_a_late_packet_and_forgets_it_in_the_end() {
        let ring = Arc::new(Ring::default());
        let mut puller = Puller::quick(ring.clone());
        let sometimes = |ms: usize| if ms % 20_000 == 10_000 { 15 } else { 0 };
        deliver(&mut puller, &ring, 0, 5_000, |_| 0);
        assert!(deliver(&mut puller, &ring, 5_000, 20_000, sometimes) > 0, "too late for the start");
        let later = 2 * KNOWN;
        assert_eq!(deliver(&mut puller, &ring, 20_000, later, sometimes), 0, "known by now");
        assert_eq!(deliver(&mut puller, &ring, later, later + 4 * KNOWN, |_| 0), 0);
        assert_eq!(puller.margin, LEAST_MARGIN);
        assert!(ring.len() < 15 * MS, "{} frames wait", ring.len());
    }

    #[test]
    fn a_voice_waits_less_once_the_pc_is_known() {
        for (packet, pull) in [(480, BLOCK), (BLOCK, 480)] {
            for (puller, most) in [(Puller::quick as fn(_) -> _, 15 * MS), (Puller::steady, 21 * MS)] {
                let ring = Arc::new(Ring::default());
                let mut puller = puller(ring.clone());
                let mut out = vec![[0.0; 2]; pull];
                for at in (0..KNOWN * MS).step_by(BLOCK) {
                    if at % packet == 0 {
                        ring.push(&vec![[0.5; 2]; packet]);
                    }
                    if at % pull == 0 {
                        puller.pull(&mut out);
                        assert!(at < 1000 * MS || out.iter().all(|f| f[0] > 0.4), "a gap");
                        let waiting = ring.len();
                        assert!(at < (KNOWN - 1000) * MS || waiting < most, "{waiting} frames wait");
                    }
                }
            }
        }
    }
}
