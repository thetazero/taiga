//! Works out what version of the game this is, for `net`: players can only play together with the same one.

use std::path::{Path, PathBuf};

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

fn main() {
    println!("cargo:rerun-if-changed=src");
    let mut all = Vec::new();
    sources(Path::new("src"), &mut all);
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
    let name = release.unwrap_or_else(|| format!("dev-{:08x}", hash >> 32));
    println!("cargo:rustc-env=TAIGA_VERSION_NAME={name}");
}
