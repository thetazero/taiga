//! Works out what version of the game this is, for `net`: players can only play together with the same one.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What decides how a world goes on, and what's sent to players: this crate, and those of ours that it's built on. Not
/// `metrics`, which only counts.
const SOURCES: [&str; 7] =
    ["src", "../chunks/src", "../climate/src", "../entities/src", "../matter/src", "../paths/src", "../worldgen/src"];

fn sources(folder: &Path, all: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("there are sources").flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, all);
        } else if path.extension().is_some_and(|e| e == "rs") {
            all.push(path);
        }
    }
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok().filter(|output| output.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
}

/// The last release that this build has all of, like 0.5.0, if that's known.
fn last_release() -> Option<String> {
    let tags = Path::new(&git(&["rev-parse", "--git-common-dir"])?).join("refs/tags");
    // If it isn't there, that would build it anew every time.
    if tags.exists() {
        println!("cargo:rerun-if-changed={}", tags.display());
    }
    let tag = git(&["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*"])?;
    tag.strip_prefix('v').map(str::to_string)
}

fn main() {
    let mut all = Vec::new();
    for folder in SOURCES {
        println!("cargo:rerun-if-changed={folder}");
        sources(Path::new(folder), &mut all);
    }
    all.sort();
    // FNV-1a, which is the same everywhere.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for path in all {
        // Windows may check them out with other line ends.
        let bytes = std::fs::read(&path).expect("it can be read").into_iter().filter(|b| *b != b'\r');
        bytes.for_each(|b| hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    }
    println!("cargo:rustc-env=TAIGA_VERSION={hash}");
    // What to call it. Only a release has a number.
    println!("cargo:rerun-if-env-changed=TAIGA_RELEASE");
    let release = std::env::var("TAIGA_RELEASE").ok().filter(|release| !release.is_empty());
    // What `worlds` knows it by. All builds between two releases are the same to it.
    let played_on = release.clone().unwrap_or_else(|| format!("{}+", last_release().unwrap_or_default()));
    println!("cargo:rustc-env=TAIGA_PLAYED_ON={played_on}");
    let name = release.unwrap_or_else(|| format!("dev-{:08x}", hash >> 32));
    println!("cargo:rustc-env=TAIGA_VERSION_NAME={name}");
}
