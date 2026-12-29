//! Reports of crashes: what went wrong, where, and in which version. Each is a file, so that it's still there after the program
//! has started again.
//!
//! Only a panic leaves one. A program that the system stops, as when there's no memory left, can't write anything.

use crate::ranks::Sorts;
use std::backtrace::Backtrace;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Instant, SystemTime};

pub const FOLDER: &str = "crashes";
/// In that folder: those that the player was told of.
const SEEN: &str = "seen";
const EXTENSION: &str = "txt";
/// How many files are kept in a folder, so that one that crashes again and again doesn't fill the disk.
const KEPT: usize = 20;
/// How many panics of one run are written down. The first says the most: others often are only because of that one.
const MOST: u32 = 10;

static SECRETS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Have no report say this, like a password.
pub fn hide(secret: &str) {
    if !secret.is_empty() {
        SECRETS.lock().unwrap_or_else(PoisonError::into_inner).push(secret.into());
    }
}

/// What a panic said, without any of these.
fn without(secrets: &[String], message: &str) -> String {
    let mut secrets: Vec<_> = secrets.iter().collect();
    // One may be a part of another, as after a wrong try.
    secrets.sort_by_rank(|secret| std::cmp::Reverse(secret.len()));
    secrets.into_iter().fold(message.into(), |message, secret| message.replace(secret, "<hidden>"))
}

/// From now on, have a report in this folder of whatever crashes in this program.
pub fn report_to(folder: PathBuf, program: &'static str) {
    let (began, count, file) = (Instant::now(), AtomicU32::new(0), OnceLock::new());
    std::panic::set_hook(Box::new(move |info| {
        let report = describe(info, program, began);
        // Nothing here may panic, or there'd be no report at all.
        let mut out = io::stderr();
        let _ = writeln!(out, "{report}");
        if count.fetch_add(1, Ordering::Relaxed) >= MOST {
            return;
        }
        let file = file.get_or_init(|| folder.join(format!("{program} {}.{EXTENSION}", now().replace(':', "."))));
        let _ = match write(file, &report) {
            Ok(()) => writeln!(out, "This is also in {}.", file.display()),
            Err(error) => writeln!(out, "Couldn't write this to {}: {error}", file.display()),
        };
    }));
}

fn describe(info: &PanicHookInfo, program: &str, began: Instant) -> String {
    let message = info.payload_as_str().unwrap_or("it didn't say why");
    let message = without(&SECRETS.lock().unwrap_or_else(PoisonError::into_inner), message);
    let at = info.location().map_or("somewhere".into(), ToString::to_string);
    let thread = std::thread::current();
    format!(
        "{program} crashed: {message}\nAt: {at}\nThread: {}\nWhen: {} UTC, {} s after it started\nVersion: {} ({})\n\
         System: {} {}\n\n{}\n",
        thread.name().unwrap_or("unnamed"),
        now(),
        began.elapsed().as_secs(),
        env!("TAIGA_VERSION_NAME"),
        env!("TAIGA_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        Backtrace::force_capture(),
    )
}

/// Put it below what's in the file already.
fn write(file: &Path, report: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
        if !file.exists() {
            prune(folder, KEPT - 1);
        }
    }
    writeln!(OpenOptions::new().create(true).append(true).open(file)?, "{report}")
}

/// The reports in a folder, oldest first.
fn reports(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut files: Vec<_> = files.filter(|file| file.extension().is_some_and(|e| e == EXTENSION)).collect();
    // They're called by when they're from.
    files.sort();
    files
}

/// Only keep this many, the last ones.
fn prune(folder: &Path, count: usize) {
    let files = reports(folder);
    for file in &files[..files.len().saturating_sub(count)] {
        let _ = std::fs::remove_file(file);
    }
}

/// What the last report in this folder says that wasn't taken yet. From then on, all of those count as seen.
pub fn take_new(folder: &Path) -> Option<String> {
    let files = reports(folder);
    let last = std::fs::read_to_string(files.last()?).ok();
    let seen = folder.join(SEEN);
    let _ = std::fs::create_dir_all(&seen);
    for file in &files {
        let _ = std::fs::rename(file, seen.join(file.file_name()?));
    }
    prune(&seen, KEPT);
    last
}

/// What time it is, like 2026-12-25 21:10:01, in UTC.
fn now() -> String {
    date(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs()))
}

/// The same, so many seconds after 1970 began.
fn date(seconds: u64) -> String {
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // In years that begin in March, a leap day is the last of one. 400 of them always have as many days.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = if month < 10 { (year, month + 3) } else { (year + 1, month - 9) };
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("{:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}", era * 400 + year)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("taiga-crash-{name}-{}", std::process::id()))
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(date(0), "1970-01-01 00:00:00");
        assert_eq!(date(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(date(1_798_233_001), "2026-12-25 21:10:01");
        assert_eq!(date(1_798_761_600), "2027-01-01 00:00:00");
    }

    #[test]
    fn no_part_of_a_password_is_left() {
        let secrets = ["long", "long winter"].map(String::from);
        assert_eq!(without(&secrets, "a long winter is long"), "a <hidden> is <hidden>");
    }

    #[test]
    fn a_crash_leaves_a_report_without_the_password() {
        const HERE: &str = "TAIGA_CRASHES_HERE";
        if let Some(folder) = std::env::var_os(HERE) {
            hide("long winter");
            report_to(folder.into(), "taiga");
            panic!("the long winter is over");
        }
        // It's this test again, in a program of its own, as that has to crash.
        let folder = folder("report");
        let test = "crash::tests::a_crash_leaves_a_report_without_the_password";
        let mut program = Command::new(std::env::current_exe().unwrap());
        assert!(!program.args(["--exact", test]).env(HERE, &folder).output().unwrap().status.success());
        let report = take_new(&folder).expect("there's a report");
        assert!(report.starts_with("taiga crashed: the <hidden> is over\nAt: "), "{report}");
        assert!(report.contains("crash.rs:") && report.contains(env!("TAIGA_VERSION_NAME")), "{report}");
        assert!(!report.contains("long winter"), "{report}");
        assert_eq!(take_new(&folder), None, "it's only new once");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_the_last_reports_are_kept() {
        let folder = folder("kept");
        let file = |i: usize| folder.join(format!("taiga {i:02}.txt"));
        (0..KEPT + 3).for_each(|i| write(&file(i), "it broke").unwrap());
        // Another panic of the same run is in the same file.
        write(&file(KEPT + 2), "and again").unwrap();
        assert_eq!(reports(&folder), (3..KEPT + 3).map(file).collect::<Vec<_>>());
        assert_eq!(take_new(&folder).as_deref(), Some("it broke\nand again\n"));
        assert_eq!((reports(&folder).len(), reports(&folder.join(SEEN)).len()), (0, KEPT));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
