//! Remembers what went wrong, and puts it into a report that people can send along with a
//! question. Nothing is sent anywhere by itself.

use std::fmt::{Display, Write as _};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// More than anyone reads, and too little to matter on a disk.
const LARGEST: u64 = 100_000;

static FILE: OnceLock<PathBuf> = OnceLock::new();
static WRITING: Mutex<()> = Mutex::new(());

/// Writes everything from now on into this file, crashes included.
pub fn keep_in(file: PathBuf) {
    // One older file is enough to see how it began.
    if fs::metadata(&file).is_ok_and(|about| about.len() > LARGEST) {
        let _ = fs::rename(&file, older(&file));
    }
    let _ = FILE.set(file);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note(info);
        usual(info);
    }));
}

fn older(file: &Path) -> PathBuf {
    file.with_extension("old.txt")
}

pub fn note(what: impl Display) {
    let Some(file) = FILE.get() else { return };
    let _one_at_a_time = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = file.parent().map(fs::create_dir_all);
    if let Ok(mut out) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(out, "{}  {what}", stamp(SystemTime::now()));
    }
}

/// The report, with a title and a text for each part.
pub fn report(parts: &[(&str, String)]) -> String {
    let mut text = format!(
        "b3r Mix problem report\r\nVersion {}, {}\r\nIt lists devices, settings and errors, and has no sound in it.\r\n",
        env!("CARGO_PKG_VERSION"),
        stamp(SystemTime::now()),
    );
    let noted = FILE.get().map(|file| {
        let read = |file: &Path| fs::read_to_string(file).unwrap_or_default();
        read(&older(file)) + &read(file)
    });
    let noted = noted.filter(|noted| !noted.is_empty()).unwrap_or_else(|| "None".into());
    let parts = parts.iter().map(|(title, part)| (*title, part.as_str()));
    for (title, part) in parts.chain([("Errors", noted.as_str())]) {
        let _ = write!(text, "\r\n{title}\r\n{}\r\n", "-".repeat(title.len()));
        part.lines().for_each(|line| text += &format!("{line}\r\n"));
    }
    text
}

/// Such as "2026-12-25 03:04:05 UTC".
fn stamp(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // Counts from the first of March, so that the day a leap year adds comes last.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn knows_the_date() {
        let at = |seconds| stamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(at(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(at(1_709_251_199), "2024-02-29 23:59:59 UTC");
        assert_eq!(at(1_798_144_445), "2026-12-24 20:34:05 UTC");
    }

    #[test]
    fn a_report_has_everything_in_it() {
        let file = std::env::temp_dir().join(format!("b3r-mix-problems-{}/problems.txt", std::process::id()));
        note("too early, so nobody keeps it");
        assert!(report(&[]).contains("\r\nErrors\r\n------\r\nNone\r\n"));
        keep_in(file.clone());
        note("the cable is gone");
        let text = report(&[("Devices", "a mic\nheadphones".into())]);
        assert!(text.contains("\r\nDevices\r\n-------\r\na mic\r\nheadphones\r\n"), "{text}");
        assert!(text.contains(" UTC  the cable is gone\r\n"), "{text}");
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }
}
