//! The launcher updates itself without ever changing the one that was downloaded: that one starts the newest there is, and
//! whichever is running starts a newer one as soon as it has got it. So a Mac only has to be told once to trust it, and there's always one that works to go back to.
//!
//! Whoever downloaded the launcher keeps that one for good. So what's here has to work with every launcher to come:
//!
//! - Newer ones are in `launchers`, in a folder with the name of their version. See `store`.
//! - They're started with `TAIGA_LAUNCHER_UP`, and make a file of that name once they work: see `Up`.
//! - One that ends before that, not because it was closed, or that takes too long, is broken, and so is one that can't be
//!   started. Then it's the one before's turn. Only once another works is a broken one never tried again, with a file
//!   called `broken` in its folder, as it may be the computer that nothing works on.

use crate::store::{Kind, Store};
use crate::version::Version;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const UP: &str = "TAIGA_LAUNCHER_UP";
/// How long it may take until it works, on a slow computer.
pub const TOO_LONG: Duration = Duration::from_secs(40);
const LOOKS: Duration = Duration::from_millis(20);

/// This launcher's version. None if it isn't a release, which never updates itself.
pub fn own() -> Option<Version> {
    option_env!("TAIGA_LAUNCHER_RELEASE")?.parse().ok()
}

/// What to do once this launcher works.
#[derive(Default)]
pub struct Up {
    /// Tells the launcher that started this one.
    file: Option<PathBuf>,
    /// Those that turned out not to work.
    broken: Vec<PathBuf>,
}

impl Up {
    /// The one in this folder turned out not to work. It only counts with the next `tell`.
    pub fn is_broken(&mut self, folder: PathBuf) {
        self.broken.push(folder);
    }

    /// It works. Only the first time does anything, but for those found broken since.
    pub fn tell(&mut self) {
        for folder in self.broken.drain(..) {
            let _ = std::fs::write(folder.join("broken"), "");
        }
        if let Some(file) = self.file.take() {
            let _ = std::fs::write(file, "");
        }
    }
}

/// Start the newest launcher that works, if that isn't this one. None if it did, and otherwise what this one has to do.
pub fn newest(store: &Store) -> Option<Up> {
    if let Some(file) = std::env::var_os(UP) {
        return Some(Up { file: Some(file.into()), broken: Vec::new() });
    }
    let Some(own) = own() else { return Some(Up::default()) };
    newer_than(store, own, TOO_LONG)
}

fn newer_than(store: &Store, own: Version, too_long: Duration) -> Option<Up> {
    let mut up = Up::default();
    let signal = signal(store);
    for version in store.installed(Kind::Launcher).into_iter().filter(|version| *version > own) {
        let folder = store.folder(Kind::Launcher, version);
        if folder.join("broken").exists() {
            continue;
        }
        if works(&store.program(Kind::Launcher, version), &signal, too_long, &AtomicBool::new(false)) {
            up.tell();
            return None;
        }
        up.broken.push(folder);
    }
    Some(up)
}

/// Start this newer launcher in place of the one that's running. Returns whether it works, and so whether this one can go.
/// Once `is_closed`, it's stopped if it doesn't work yet.
pub fn replace(store: &Store, version: Version, is_closed: &AtomicBool) -> bool {
    works(&store.program(Kind::Launcher, version), &signal(store), TOO_LONG, is_closed)
}

/// The file that a launcher started by this one makes once it works.
fn signal(store: &Store) -> PathBuf {
    store.0.join(format!("up-{}", std::process::id()))
}

/// Start a launcher, and wait until it's known whether it works.
fn works(program: &Path, signal: &Path, too_long: Duration, is_closed: &AtomicBool) -> bool {
    // One may be left from a launcher that was closed while it waited, and had the same number.
    let _ = std::fs::remove_file(signal);
    let works = comes_up(program, signal, too_long, is_closed);
    let _ = std::fs::remove_file(signal);
    works
}

fn comes_up(program: &Path, signal: &Path, too_long: Duration, is_closed: &AtomicBool) -> bool {
    let Ok(mut launcher) = Command::new(program).args(std::env::args_os().skip(1)).env(UP, signal).spawn() else {
        return false;
    };
    let started = Instant::now();
    while started.elapsed() < too_long && !is_closed.load(Ordering::Relaxed) {
        if signal.exists() {
            return true;
        }
        match launcher.try_wait() {
            Ok(None) => std::thread::sleep(LOOKS),
            // Closed right away, or it did, but was quicker than this.
            Ok(Some(status)) => return status.success() || signal.exists(),
            Err(_) => return false,
        }
    }
    let _ = launcher.kill();
    let _ = launcher.wait();
    false
}

/// Throw away launchers that are older than this one, but for the last that works, to go back to.
pub fn tidy(store: &Store, own: Version) {
    let older = store.installed(Kind::Launcher).into_iter().filter(|version| *version < own);
    let mut works = older.filter(|&version| {
        let is_broken = store.folder(Kind::Launcher, version).join("broken").exists();
        if is_broken {
            let _ = store.remove(Kind::Launcher, version);
        }
        !is_broken
    });
    works.next();
    for version in works {
        let _ = store.remove(Kind::Launcher, version);
    }
}

/// Start the game. Returns once it's known that it started.
pub fn play(program: &Path) -> Result<(), String> {
    let mut game = Command::new(program);
    if let Some(folder) = program.parent() {
        game.current_dir(folder);
    }
    let mut game = game.env_remove(UP).spawn().map_err(|error| format!("The game doesn't start: {error}"))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        match game.try_wait() {
            Ok(None) => std::thread::sleep(LOOKS),
            Ok(Some(status)) if !status.success() => return Err(format!("The game stopped right away ({status})")),
            _ => break,
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::store::tests::Temporary;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// One at a time: while a program starts, it has all files open that others are just writing, and Linux doesn't start
    /// a program that is being written.
    fn alone() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Have there be a launcher of this version, which is this script.
    fn put(store: &Store, version: &str, script: &str) {
        let program = store.program(Kind::Launcher, version.parse().unwrap());
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, format!("#!/bin/sh\necho {version} >> '{}/ran'\n{script}\n", store.0.display()))
            .unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn ran(store: &Store) -> String {
        let ran = std::fs::read_to_string(store.0.join("ran")).unwrap_or_default();
        let _ = std::fs::remove_file(store.0.join("ran"));
        ran.replace('\n', " ")
    }

    const WORKS: &str = "touch \"$TAIGA_LAUNCHER_UP\"";
    const SOON: Duration = Duration::from_millis(500);

    #[test]
    fn a_broken_update_goes_back_to_the_one_before() {
        let _alone = alone();
        let temporary = Temporary::new();
        let store = &temporary.0;
        let own = "1.0.0".parse().unwrap();
        put(store, "0.9.0", WORKS);
        put(store, "1.1.0", WORKS);
        put(store, "1.2.0", "exit 101");
        put(store, "1.3.0", "exec sleep 5");
        assert!(newer_than(store, own, SOON).is_none());
        assert_eq!(ran(store), "1.3.0 1.2.0 1.1.0 ");
        // It isn't tried again, but the next one is.
        assert!(newer_than(store, own, SOON).is_none());
        assert_eq!(ran(store), "1.1.0 ");
        put(store, "1.4.0", WORKS);
        assert!(newer_than(store, own, SOON).is_none());
        assert_eq!(ran(store), "1.4.0 ");
    }

    #[test]
    fn updates_are_only_broken_if_another_works() {
        let _alone = alone();
        let temporary = Temporary::new();
        let store = &temporary.0;
        put(store, "1.1.0", "exit 101");
        for _ in 0..2 {
            // This one may not work here either, and never tells.
            assert!(newer_than(store, "1.0.0".parse().unwrap(), SOON).is_some());
            assert_eq!(ran(store), "1.1.0 ");
        }
        newer_than(store, "1.0.0".parse().unwrap(), SOON).unwrap().tell();
        ran(store);
        assert!(newer_than(store, "1.0.0".parse().unwrap(), SOON).is_some());
        assert_eq!(ran(store), "");
    }

    #[test]
    fn a_signal_that_was_left_does_not_count() {
        let _alone = alone();
        let temporary = Temporary::new();
        let store = &temporary.0;
        put(store, "1.1.0", "exit 101");
        put(store, "1.2.0", WORKS);
        std::fs::write(signal(store), "").unwrap();
        let is_closed = AtomicBool::new(false);
        assert!(!replace(store, "1.1.0".parse().unwrap(), &is_closed));
        assert!(replace(store, "1.2.0".parse().unwrap(), &is_closed));
        assert!(!signal(store).exists());
    }

    #[test]
    fn one_that_is_starting_stops_when_this_one_is_closed() {
        let _alone = alone();
        let temporary = Temporary::new();
        put(&temporary.0, "1.1.0", "exec sleep 5");
        let started = Instant::now();
        assert!(!replace(&temporary.0, "1.1.0".parse().unwrap(), &AtomicBool::new(true)));
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn closing_it_right_away_does_not_mean_that_it_is_broken() {
        let _alone = alone();
        let temporary = Temporary::new();
        put(&temporary.0, "1.1.0", "exit 0");
        assert!(newer_than(&temporary.0, "1.0.0".parse().unwrap(), SOON).is_none());
    }

    #[test]
    fn the_last_one_that_works_is_kept() {
        let _alone = alone();
        let temporary = Temporary::new();
        let store = &temporary.0;
        ["1.1.0", "1.2.0", "1.3.0", "1.4.0", "1.5.0"].iter().for_each(|version| put(store, version, WORKS));
        std::fs::write(store.folder(Kind::Launcher, "1.3.0".parse().unwrap()).join("broken"), "").unwrap();
        tidy(store, "1.4.0".parse().unwrap());
        let left: Vec<_> = store.installed(Kind::Launcher).iter().map(Version::to_string).collect();
        assert_eq!(left, ["1.5.0", "1.4.0", "1.2.0"]);
    }
}
