//! The sign on the screen that says whether others can hear you, for when a game covers
//! b3r Mix. This decides when there is one and paints it. The app puts it on the screen.

use crate::model::{Settings, When, MIC};
use std::time::{Duration, Instant};

/// How long the sign for an open mic stays after the mic was closed.
const NEWS: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Nobody hears you.
    Closed,
    /// Others hear you.
    Open,
}

/// Decides which sign there is. An open mic is the usual thing, so it only shows for a
/// moment, except with push to talk, where it's the other way round.
#[derive(Default)]
pub struct Watcher {
    closed: bool,
    opened: Option<Instant>,
}

impl Watcher {
    /// `open` is whether the key lets others hear the mic.
    pub fn look(&mut self, settings: &Settings, open: bool, now: Instant) -> Option<Face> {
        let muted = settings.muted.contains(&MIC);
        let when = if settings.talk.needs_key() { settings.talk.when } else { When::Always };
        let closed = muted || (when == When::Unheld && !open);
        if std::mem::replace(&mut self.closed, closed) && !closed {
            self.opened = Some(now);
        }
        if !settings.ready || !settings.sign.on {
            None
        } else if closed {
            Some(Face::Closed)
        } else if when == When::Held {
            open.then_some(Face::Open)
        } else {
            self.opened.filter(|at| now.duration_since(*at) < NEWS).map(|_| Face::Open)
        }
    }
}

type Point = (f32, f32);
type Color = [f32; 3];

const DARK: Color = [27.0, 29.0, 32.0];
const RED: Color = [255.0, 92.0, 92.0];
const GREEN: Color = [79.0, 208.0, 138.0];

/// How wide and high the sign is at the usual size of things in Windows.
pub const SIZE: u32 = 44;
/// The sign is drawn on a square with this many steps, and the mic on 24 in its middle.
const STEPS: f32 = 40.0;
const EDGE: f32 = 8.0;

/// How far a point is from a line between two others.
fn from_line((x, y): Point, (ax, ay): Point, (bx, by): Point) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let along = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - ax - along * dx).hypot(y - ay - along * dy)
}

/// How far a point is from the outside of the mic. Below zero it's inside. The mic is the
/// same as on the screens of b3r Mix, only filled.
fn from_mic(at: Point) -> f32 {
    let (x, y) = at;
    let head = from_line(at, (12.0, 6.0), (12.0, 12.0)) - 3.4;
    let ends = (x - 5.0).hypot(y - 11.0).min((x - 19.0).hypot(y - 11.0));
    let bow = if y > 11.0 { ((x - 12.0).hypot(y - 11.0) - 7.0).abs() } else { ends };
    let foot = from_line(at, (12.0, 18.0), (12.0, 21.0));
    head.min(bow.min(foot) - 1.0)
}

/// The picture for a square of `size` pixels, line by line from the top. Each pixel has its
/// blue, green, red and how solid it is, already multiplied, as Windows wants it.
pub fn paint(face: Face, size: u32) -> Vec<u8> {
    let scale = STEPS / size as f32;
    let mut picture = Vec::with_capacity((size * size * 4) as usize);
    for n in 0..size * size {
        let at = (((n % size) as f32 + 0.5) * scale, ((n / size) as f32 + 0.5) * scale);
        // A pixel on an edge gets as much of a shape as is inside of it.
        let cover = |distance: f32| (0.5 - distance / scale).clamp(0.0, 1.0);

        let half = STEPS / 2.0;
        let (x, y) = ((at.0 - half).abs() - half + 10.0, (at.1 - half).abs() - half + 10.0);
        let square = x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - 10.0;

        let at = (at.0 - EDGE, at.1 - EDGE);
        let mut color = DARK;
        let mut add = |new: Color, part: f32| {
            color = std::array::from_fn(|c| color[c] + (new[c] - color[c]) * part);
        };
        match face {
            Face::Open => add(GREEN, cover(from_mic(at))),
            Face::Closed => {
                let slash = from_line(at, (3.5, 3.0), (20.5, 21.0));
                add(RED, cover(from_mic(at)));
                add(DARK, cover(slash - 2.8));
                add(RED, cover(slash - 1.1));
            }
        }
        let solid = cover(square) * 0.92;
        let [red, green, blue] = color.map(|part| (part * solid).round() as u8);
        picture.extend([blue, green, red, (255.0 * solid).round() as u8]);
    }
    picture
}

/// Puts a red dot into the lower right corner of a picture, for the icon next to the clock.
/// Each pixel has its red, green, blue and how solid it is.
pub fn add_dot(picture: &mut [u8], width: u32) {
    let height = (picture.len() / 4) as u32 / width.max(1);
    let radius = width as f32 * 0.24;
    let middle = (width as f32 - radius, height as f32 - radius);
    for (n, pixel) in picture.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((n as u32 % width) as f32 + 0.5, (n as u32 / width) as f32 + 0.5);
        let distance = (x - middle.0).hypot(y - middle.1);
        let part = (0.5 - (distance - radius)).clamp(0.0, 1.0);
        // It also covers what is see-through.
        let there = f32::from(pixel[3]) / 255.0 * (1.0 - part);
        let solid = part + there;
        if part > 0.0 {
            for (old, new) in pixel.iter_mut().zip(RED) {
                *old = ((new * part + f32::from(*old) * there) / solid).round() as u8;
            }
            pixel[3] = (255.0 * solid).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Sign, Talk};

    fn settings() -> Settings {
        let mut settings = Settings::default();
        settings.apply(Action::FinishSetup);
        settings
    }

    #[test]
    fn a_muted_mic_has_a_sign_until_it_opens() {
        let (mut s, mut watcher, start) = (settings(), Watcher::default(), Instant::now());
        assert_eq!(watcher.look(&s, true, start), None, "an open mic is nothing new");
        s.apply(Action::ToggleMute { channel: MIC });
        for later in [0, 1, 3600] {
            assert_eq!(watcher.look(&s, true, start + Duration::from_secs(later)), Some(Face::Closed));
        }
        s.apply(Action::ToggleMute { channel: MIC });
        let opened = start + Duration::from_secs(4000);
        assert_eq!(watcher.look(&s, true, opened), Some(Face::Open));
        assert_eq!(watcher.look(&s, true, opened + NEWS / 2), Some(Face::Open));
        assert_eq!(watcher.look(&s, true, opened + NEWS), None);
    }

    #[test]
    fn with_a_key_the_sign_follows_it() {
        let (mut s, mut watcher, now) = (settings(), Watcher::default(), Instant::now());
        let talk = |when, key: &str| Talk { when, key: key.into(), ..Talk::default() };
        s.talk = talk(When::Held, "KeyV");
        assert_eq!(watcher.look(&s, false, now), None, "a closed mic is the usual thing here");
        assert_eq!(watcher.look(&s, true, now), Some(Face::Open));
        assert_eq!(watcher.look(&s, false, now), None);
        s.muted.insert(MIC);
        assert_eq!(watcher.look(&s, true, now), Some(Face::Closed), "the key doesn't help");
        s.muted.clear();
        assert_eq!(watcher.look(&s, false, now), None, "nobody hears you before you press it");

        s.talk = talk(When::Unheld, "KeyV");
        assert_eq!(watcher.look(&s, false, now), Some(Face::Closed));
        assert_eq!(watcher.look(&s, true, now), Some(Face::Open));

        let mut watcher = Watcher::default();
        s.talk = talk(When::Held, "");
        assert_eq!(watcher.look(&s, true, now), None, "without a key it's always open");
    }

    #[test]
    fn there_is_no_sign_for_those_who_do_not_want_it() {
        let (mut watcher, now) = (Watcher::default(), Instant::now());
        let mut s = Settings::default();
        s.apply(Action::ToggleMute { channel: MIC });
        assert_eq!(watcher.look(&s, true, now), None, "not before the setup is done");
        s.apply(Action::FinishSetup);
        assert_eq!(watcher.look(&s, true, now), Some(Face::Closed));
        s.apply(Action::SetSign { sign: Sign { on: false, ..Sign::default() } });
        assert_eq!(watcher.look(&s, true, now), None);
    }

    #[test]
    fn the_signs_look_different_at_every_size() {
        for size in [SIZE, 55, 66, 88] {
            let [closed, open] = [Face::Closed, Face::Open].map(|face| paint(face, size));
            assert_eq!((closed.len(), open.len()), ((size * size * 4) as usize, closed.len()));
            assert_eq!((closed[3], open[3]), (0, 0), "the corners are round");
            // How much of it is mostly this color.
            let count = |picture: &[u8], strong: usize| {
                picture.chunks(4).filter(|p| (0..3).all(|c| c == strong || p[strong] > p[c] + 60)).count()
                    as u32
            };
            let enough = size * size / 25;
            assert!(count(&closed, 2) > enough && count(&closed, 1) == 0, "red");
            assert!(count(&open, 1) > enough && count(&open, 2) == 0, "green");
            for pixel in closed.chunks(4).chain(open.chunks(4)) {
                assert!(pixel[..3].iter().all(|part| *part <= pixel[3]), "already multiplied");
            }
        }
    }

    #[test]
    fn the_dot_covers_only_its_corner() {
        let before: Vec<u8> = [10, 20, 30, 0].repeat(32 * 32);
        let mut after = before.clone();
        add_dot(&mut after, 32);
        let pixel = |x: usize, y: usize| after[(y * 32 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(24, 24), [255, 92, 92, 255]);
        assert_eq!(after[..4 * 32 * 15], before[..4 * 32 * 15]);
        assert_eq!(pixel(31, 31), [10, 20, 30, 0], "it is round");
    }
}
