//! What the launcher keeps on this computer: versions of the game and of itself, and what it last heard from GitHub, so that
//! it works offline.
//!
//! In `launcher`, in the game's folder:
//!
//! - `games/0.8.0`: that version of the game, as it was unpacked.
//! - `launchers/1.1.0`: a newer launcher. See `start`.
//! - `application`: the launcher that's among the computer's applications. See `applications`.
//! - `releases.json`, `pictures` and `settings.json`.
//!
//! What's still being downloaded is in a folder that starts with a dot, and only gets its name once all of it is there.

use crate::releases::{Asset, Listed, SYSTEM};
use crate::version::Version;
use crate::web;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// The most that a picture may be, in bytes.
const BIGGEST_PICTURE: u64 = 30 << 20;
/// A download that's been left for this long is one that never ended.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug)]
pub struct Store(pub PathBuf);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Game,
    Launcher,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Whether release candidates are shown.
    pub candidates: bool,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Self::Game => "games",
            Self::Launcher => "launchers",
        }
    }

    /// The program in what's been unpacked.
    fn program(self, version: Version) -> PathBuf {
        let end = if cfg!(windows) { ".exe" } else { "" };
        match self {
            Self::Game => format!("taiga-{version}-{SYSTEM}/taiga{end}").into(),
            Self::Launcher if cfg!(target_os = "macos") => "Taiga Launcher.app/Contents/MacOS/taiga-launcher".into(),
            Self::Launcher => format!("taiga-launcher{end}").into(),
        }
    }
}

/// Where the game keeps what's the player's, too. As in `sim/src/kept.rs`: the launcher has nothing else of the game's code.
fn game_folder(system: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name| var(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let folder = match system {
        "windows" => var("APPDATA"),
        "macos" => var("HOME").map(|home| home.join("Library/Application Support")),
        _ => var("XDG_DATA_HOME")
            .filter(|folder| folder.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".local/share"))),
    };
    folder.map(|folder| folder.join("taiga"))
}

impl Store {
    /// The one of whoever uses this computer, if the system says where that is.
    pub fn own() -> Option<Self> {
        Some(Self(game_folder(std::env::consts::OS, |name| std::env::var_os(name))?.join("launcher")))
    }

    pub fn folder(&self, kind: Kind, version: Version) -> PathBuf {
        self.0.join(kind.folder()).join(version.to_string())
    }

    pub fn program(&self, kind: Kind, version: Version) -> PathBuf {
        self.folder(kind, version).join(kind.program(version))
    }

    /// Newest first.
    pub fn installed(&self, kind: Kind) -> Vec<Version> {
        let folders = fs::read_dir(self.0.join(kind.folder())).into_iter().flatten().flatten();
        let mut all: Vec<Version> = folders.filter_map(|folder| folder.file_name().to_str()?.parse().ok()).collect();
        all.sort_by(|a, b| b.cmp(a));
        all
    }

    /// Download a version, check that it's what GitHub has, and unpack it. `tell` is told how many bytes there are so far.
    pub fn install(&self, kind: Kind, version: Version, asset: &Asset, tell: impl FnMut(u64)) -> Result<(), String> {
        let to = self.folder(kind, version);
        if to.exists() {
            return Ok(());
        }
        let place = self.0.join(kind.folder());
        self.sweep(&place);
        let part = place.join(unfinished());
        let got = self.get(kind, version, asset, &part, tell).and_then(|()| {
            // Another launcher may have been quicker.
            fs::rename(part.join("unpacked"), &to)
                .or_else(|error| if to.exists() { Ok(()) } else { Err(couldnt_write(error)) })
        });
        let _ = fs::remove_dir_all(&part);
        got
    }

    fn get(
        &self,
        kind: Kind,
        version: Version,
        asset: &Asset,
        part: &Path,
        tell: impl FnMut(u64),
    ) -> Result<(), String> {
        // Nothing is unpacked, let alone run, that can't be checked.
        let sum = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:"));
        let sum = sum.ok_or("GitHub doesn't say how to check that download")?;
        let unpacked = part.join("unpacked");
        fs::create_dir_all(&unpacked).map_err(couldnt_write)?;
        let file = part.join("download");
        let mut to = Summed { to: File::create(&file).map_err(couldnt_write)?, sum: Sha256::new(), size: 0, tell };
        web::get(&asset.browser_download_url, asset.size, &mut to)?;
        if to.size != asset.size || !is_sum(&to.sum.finalize(), sum) {
            return Err("The download isn't what's on GitHub, so it was thrown away. Try again".into());
        }
        unpack(&asset.name, &file, &unpacked).map_err(|error| format!("Couldn't unpack it: {error}"))?;
        let is_there = unpacked.join(kind.program(version)).is_file();
        is_there.then_some(()).ok_or_else(|| "There's no program in that download".into())
    }

    /// Throw away downloads that never ended. Not those that may be another launcher's.
    fn sweep(&self, place: &Path) {
        for folder in fs::read_dir(place).into_iter().flatten().flatten() {
            let changed = folder.metadata().and_then(|about| about.modified());
            let is_old = changed.is_ok_and(|at| at.elapsed().is_ok_and(|passed| passed > ABANDONED));
            if is_old && folder.file_name().to_string_lossy().starts_with('.') {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }

    pub fn remove(&self, kind: Kind, version: Version) -> Result<(), String> {
        // At once, so that what's left of it isn't taken for all of it.
        let gone = self.0.join(kind.folder()).join(unfinished());
        fs::rename(self.folder(kind, version), &gone).map_err(|error| format!("Couldn't remove it: {error}"))?;
        let _ = fs::remove_dir_all(gone);
        Ok(())
    }

    /// What GitHub had when it was last asked.
    pub fn releases(&self) -> Vec<Listed> {
        self.read("releases.json").unwrap_or_default()
    }

    pub fn keep_releases(&self, all: &[Listed]) -> io::Result<()> {
        self.keep("releases.json", &serde_json::to_vec(all)?)
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json").unwrap_or_default()
    }

    pub fn keep_settings(&self, settings: &Settings) -> io::Result<()> {
        self.keep("settings.json", &serde_json::to_vec(settings)?)
    }

    /// A picture of a release, from the web only the first time.
    pub fn picture(&self, at: &str) -> Result<image::RgbaImage, String> {
        let name = format!("pictures/{}", hex(&Sha256::digest(at)));
        let open = |bytes: &[u8]| image::load_from_memory(bytes).map(|picture| picture.into_rgba8());
        if let Some(picture) = fs::read(self.0.join(&name)).ok().and_then(|bytes| open(&bytes).ok()) {
            return Ok(picture);
        }
        let mut bytes = Vec::new();
        web::get(at, BIGGEST_PICTURE, &mut bytes)?;
        let picture = open(&bytes).map_err(|error| error.to_string())?;
        // It's only slower without.
        let _ = self.keep(&name, &bytes);
        Ok(picture)
    }

    fn read<T: for<'a> Deserialize<'a>>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&fs::read(self.0.join(name)).ok()?).ok()
    }

    /// All at once, so that there's never half a file.
    pub fn keep(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.keep_by(name, |part| fs::write(part, bytes))
    }

    /// A copy of this file, which can be run if that one can.
    pub fn keep_copy(&self, name: &str, of: &Path) -> io::Result<()> {
        self.keep_by(name, |part| fs::copy(of, part).map(drop))
    }

    fn keep_by(&self, name: &str, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        let file = self.0.join(name);
        let folder = file.parent().expect("it's in the store");
        fs::create_dir_all(folder)?;
        let part = folder.join(unfinished());
        let kept = write(&part).and_then(|()| fs::rename(&part, file));
        if kept.is_err() {
            let _ = fs::remove_file(part);
        }
        kept
    }
}

fn couldnt_write(error: io::Error) -> String {
    format!("Couldn't save it: {error}")
}

/// A name that nothing else has.
fn unfinished() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!(".{now}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_sum(sum: &[u8], told: &str) -> bool {
    hex(sum).eq_ignore_ascii_case(told)
}

/// Writes a file, and works out its sum on the way.
struct Summed<F> {
    to: File,
    sum: Sha256,
    size: u64,
    tell: F,
}

impl<F: FnMut(u64)> io::Write for Summed<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.to.write(bytes)?;
        self.sum.update(&bytes[..count]);
        self.size += count as u64;
        (self.tell)(self.size);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// Neither kind of archive can write outside of `to`.
fn unpack(name: &str, file: &Path, to: &Path) -> Result<(), String> {
    let archive = File::open(file).map_err(|error| error.to_string())?;
    if name.ends_with(".zip") {
        let mut archive = zip::ZipArchive::new(archive).map_err(|error| error.to_string())?;
        archive.extract(to).map_err(|error| error.to_string())
    } else if name.ends_with(".tar.gz") {
        tar::Archive::new(flate2::read::GzDecoder::new(archive)).unpack(to).map_err(|error| error.to_string())
    } else if name.ends_with(".exe") {
        fs::rename(file, to.join("taiga-launcher.exe")).map_err(|error| error.to_string())
    } else {
        Err(format!("{name} isn't an archive"))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// A store of its own, gone after the test.
    pub struct Temporary(pub Store);

    impl Temporary {
        pub fn new() -> Self {
            Self(Store(std::env::temp_dir().join(format!("taiga-launcher{}", unfinished()))))
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.0);
        }
    }

    /// A download with this file in it, and what GitHub says of it.
    fn download(path: &str) -> (Vec<u8>, Asset) {
        let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut header = tar::Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o755);
        archive.append_data(&mut header, path, &b"taiga"[..]).unwrap();
        let bytes = archive.into_inner().unwrap().finish().unwrap();
        let digest = Some(format!("sha256:{}", hex(&Sha256::digest(&bytes))));
        let asset = Asset {
            name: "taiga.tar.gz".into(),
            size: bytes.len() as u64,
            digest,
            browser_download_url: web::tests::serve(bytes.clone()),
        };
        (bytes, asset)
    }

    #[test]
    fn it_is_in_the_folder_of_the_game() {
        let on = |system| game_folder(system, |name| Some(format!("/{name}").into())).unwrap();
        assert_eq!(on("windows"), Path::new("/APPDATA/taiga"));
        assert_eq!(on("macos"), Path::new("/HOME/Library/Application Support/taiga"));
        assert_eq!(on("linux"), Path::new("/XDG_DATA_HOME/taiga"));
        assert_eq!(game_folder("linux", |_| None), None);
    }

    #[test]
    fn versions_are_installed_next_to_each_other() {
        let temporary = Temporary::new();
        let store = &temporary.0;
        for version in ["0.8.0-rc.9", "0.8.0"].map(|v| v.parse().unwrap()) {
            let (bytes, asset) = download(Kind::Game.program(version).to_str().unwrap());
            let mut last = 0;
            store.install(Kind::Game, version, &asset, |size| last = size).unwrap();
            assert_eq!(last, bytes.len() as u64);
            assert_eq!(fs::read(store.program(Kind::Game, version)).unwrap(), b"taiga");
        }
        let all = store.installed(Kind::Game);
        assert_eq!(all.iter().map(Version::to_string).collect::<Vec<_>>(), ["0.8.0", "0.8.0-rc.9"]);
        store.remove(Kind::Game, all[0]).unwrap();
        assert_eq!(store.installed(Kind::Game), all[1..]);
        // Nothing is left of the downloads.
        assert_eq!(fs::read_dir(store.0.join("games")).unwrap().count(), 1);
    }

    #[test]
    fn what_is_not_as_on_github_is_thrown_away() {
        let temporary = Temporary::new();
        let store = &temporary.0;
        let version = "0.8.0".parse().unwrap();
        let (_, good) = download(Kind::Game.program(version).to_str().unwrap());
        let other = Some(format!("sha256:{}", "0".repeat(64)));
        for digest in [other, Some("md5:1".into()), None] {
            assert!(store.install(Kind::Game, version, &Asset { digest, ..good.clone() }, |_| {}).is_err());
        }
        assert!(store.install(Kind::Game, version, &Asset { size: good.size - 1, ..good.clone() }, |_| {}).is_err());
        // The right file, but not with the game in it.
        assert!(store.install(Kind::Game, version, &download("readme.txt").1, |_| {}).is_err());
        assert!(fs::read_dir(store.0.join("games")).unwrap().next().is_none());
    }

    #[test]
    fn archives_cannot_write_elsewhere() {
        let temporary = Temporary::new();
        let folder = temporary.0.0.join("to");
        fs::create_dir_all(&folder).unwrap();
        let file = temporary.0.0.join("a.zip");
        let mut zip = zip::ZipWriter::new(File::create(&file).unwrap());
        zip.start_file("../outside", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"taiga").unwrap();
        zip.finish().unwrap();
        let _ = unpack("a.zip", &file, &folder);
        assert!(!temporary.0.0.join("outside").exists());
    }

    #[test]
    fn what_is_kept_is_there_again() {
        let temporary = Temporary::new();
        let store = &temporary.0;
        assert_eq!(store.settings(), Settings::default());
        store.keep_settings(&Settings { candidates: true }).unwrap();
        assert!(store.settings().candidates);
        fs::write(store.0.join("settings.json"), "nonsense").unwrap();
        assert_eq!(store.settings(), Settings::default());
        assert_eq!(store.releases(), []);
    }
}
