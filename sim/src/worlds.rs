//! The saved worlds: a file each, named after the world.

use crate::save::old_day;
use crate::{Land, Rules, Sim, Snapshot, Store};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

pub const FOLDER: &str = "saves";
/// Of the files.
pub const EXTENSION: &str = "taiga";
/// Of worlds from when they were saved as text, and of the land of those.
const OLD: &str = "txt";
const OLD_LAND: &str = "land";

pub struct Saved {
    pub path: PathBuf,
    pub name: String,
    /// The day it has got to, as `Sim::day`, unless the file doesn't say.
    pub day: Option<u32>,
    pub changed: Option<SystemTime>,
}

/// Opened from a file manager, a program may start anywhere. Have it be where its worlds are.
pub fn go_to_own_folder() {
    if let Some(folder) = std::env::current_exe().ok().as_deref().and_then(own_folder)
        && let Err(error) = std::env::set_current_dir(folder)
    {
        eprintln!("Couldn't go to {}: {error}", folder.display());
    }
}

/// Where the program is, if its worlds are there too, as in a download. Otherwise they're where it's started from.
fn own_folder(exe: &Path) -> Option<&Path> {
    exe.parent().filter(|folder| folder.join(FOLDER).is_dir())
}

fn is(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e == extension)
}

/// What the world in this file is called.
pub fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Last played first.
pub fn list(folder: &Path) -> Vec<Saved> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    // Old ones stay when they're loaded, but from then on there's a new one.
    let is_old = |path: &Path| is(path, OLD) && !path.with_extension(EXTENSION).exists();
    let mut worlds: Vec<_> = files
        .filter(|path| (is(path, EXTENSION) || is_old(path)) && path.is_file())
        .map(|path| {
            let name = name(&path);
            let changed = path.metadata().and_then(|m| m.modified()).ok();
            if is(&path, OLD) {
                let day = std::fs::read_to_string(&path).ok().and_then(|save| old_day(&save));
                return Saved { path, name, day, changed };
            }
            // It says when it was saved, as looking at it may count as changing the file.
            let summary = Store::summary(&path).ok();
            let saved = summary.as_ref().map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s.saved_at));
            Saved { path, name, day: summary.map(|s| s.day), changed: saved.or(changed) }
        })
        .collect();
    worlds.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
    worlds
}

/// A seed for a new world.
pub fn new_seed() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    // Each `RandomState` is different.
    RandomState::new().hash_one(0) as u32
}

/// Where to save a new world: a name that isn't taken.
pub fn unused(folder: &Path) -> PathBuf {
    let mut paths = (1..).map(|n| file(folder, &format!("World {n}")));
    paths.find(|path| !is_taken(path)).expect("there's always another number")
}

/// Where to save a new world of this name, if there can be one.
pub fn named(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let path = file(folder, name);
    if name.is_empty() || !name.chars().all(fits_name) || is_device(name) {
        return Err(format!("A world can't be called {name}"));
    }
    if is_taken(&path) {
        return Err(format!("There's already a world called {name}"));
    }
    Ok(path)
}

/// Whether this can be in the name of a world, and so of a file, on any system.
pub fn fits_name(c: char) -> bool {
    !c.is_control() && !r#"/\:*?"<>|"#.contains(c)
}

/// Whether Windows takes a file of this name for a device, whatever its extension.
fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_port = |port| name.strip_prefix(port).is_some_and(|n| n.len() == 1 && n != "0");
    ["CON", "PRN", "AUX", "NUL"].contains(&name.as_str()) || is_port("COM") || is_port("LPT")
}

fn file(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}.{EXTENSION}"))
}

fn is_taken(path: &Path) -> bool {
    path.exists() || path.with_extension(OLD).exists()
}

/// Load a world, to play it and save it. One that was saved as text is saved anew.
pub fn open(path: &Path, load_radius: i32) -> Result<(Sim, Saver), String> {
    let mut sim = read(path, None, load_radius)?;
    let mut saver = if is(path, OLD) {
        let path = path.with_extension(EXTENSION);
        if path.exists() {
            return Err(format!("it's in {} now", path.display()));
        }
        Saver::new(path, None)
    } else {
        Saver::new(path.into(), Some(Store::open(path)?))
    };
    if saver.everything {
        saver.finish(&mut sim)?;
    }
    if !Rules::file(path).exists() {
        // So that they can be changed there.
        sim.rules.write(path)?;
    }
    Ok((sim, saver))
}

/// Load a world without changing it, on other land than its own if there's any.
pub fn read(path: &Path, land: Option<Arc<Land>>, load_radius: i32) -> Result<Sim, String> {
    let rules = Rules::read(path)?;
    let mut sim = read_save(path, land, load_radius)?;
    sim.rules = rules.unwrap_or(sim.rules);
    Ok(sim)
}

fn read_save(path: &Path, land: Option<Arc<Land>>, load_radius: i32) -> Result<Sim, String> {
    if !is(path, OLD) {
        let (save, own) = Store::load(path)?;
        return Sim::load_on(&save, load_radius, Some(land.unwrap_or_else(|| Arc::new(own))));
    }
    let save = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let is_its = |land: &Arc<Land>| save.lines().any(|l| l == format!("seed {}", land.seed));
    let land = match land {
        Some(land) => Some(land),
        None => old_land(path)?.filter(is_its),
    };
    let (sim, unclear) = Sim::load_old(&save, load_radius, land)?;
    if !unclear.is_empty() {
        eprintln!("left out {} lines of the save that don't make sense any more:", unclear.len());
        unclear.iter().take(20).for_each(|line| eprintln!("  {line}"));
    }
    Ok(sim)
}

/// The land of a world that was saved as text, if it has any.
fn old_land(path: &Path) -> Result<Option<Arc<Land>>, String> {
    match std::fs::read(path.with_extension(OLD_LAND)) {
        Ok(file) => Ok(Some(Arc::new(Land::load_old(&file).map_err(|error| format!("the land: {error}"))?))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Saves a world, in the background.
pub struct Saver {
    /// What the world is called.
    pub name: String,
    /// Until it's dropped.
    jobs: Option<Sender<Snapshot>>,
    done: Receiver<Result<(), String>>,
    thread: Option<JoinHandle<()>>,
    /// Whether it's saving, and whether to do that again once it's done.
    busy: bool,
    again: bool,
    /// Whether the next save has to be of everything, as there's none yet or the last one failed.
    everything: bool,
}

impl Saver {
    /// `store` is the file, if there is one yet.
    pub fn new(path: PathBuf, mut store: Option<Store>) -> Self {
        let (jobs, todo) = channel::<Snapshot>();
        let (finished, done) = channel();
        let everything = store.is_none();
        let name = name(&path);
        let thread = crate::background::spawn("saver", move || {
            for snapshot in todo {
                let saved = write(&path, &mut store, &snapshot);
                if saved.is_err() {
                    // It may not work any more.
                    store = None;
                }
                // So that the game no longer has to copy what it changes.
                drop(snapshot);
                if finished.send(saved).is_err() {
                    break;
                }
            }
        });
        Self { name, jobs: Some(jobs), done, thread: Some(thread), busy: false, again: false, everything }
    }

    /// Save the world as it is now. If it's still saving, it does that right after.
    pub fn start(&mut self, sim: &mut Sim) {
        if self.busy {
            self.again = true;
            return;
        }
        let snapshot = sim.snapshot(self.everything);
        self.everything = false;
        // If that thread is gone, `poll` says so.
        let _ = self.jobs.as_ref().expect("it isn't dropped yet").send(snapshot);
        self.busy = true;
    }

    /// How a save went, if one has just finished.
    pub fn poll(&mut self, sim: &mut Sim) -> Option<Result<(), String>> {
        if !self.busy {
            return None;
        }
        let saved = match self.done.try_recv() {
            Ok(saved) => saved,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(GONE.into()),
        };
        self.finished(&saved);
        if std::mem::take(&mut self.again) {
            self.start(sim);
        }
        Some(saved)
    }

    /// Save, and wait until that's done.
    pub fn finish(&mut self, sim: &mut Sim) -> Result<(), String> {
        if self.busy {
            let saved = self.wait();
            self.finished(&saved);
        }
        self.again = false;
        self.start(sim);
        let saved = self.wait();
        self.finished(&saved);
        saved
    }

    fn wait(&self) -> Result<(), String> {
        self.done.recv().unwrap_or_else(|_| Err(GONE.into()))
    }

    fn finished(&mut self, saved: &Result<(), String>) {
        self.busy = false;
        self.everything |= saved.is_err();
    }
}

const GONE: &str = "something went wrong before, so it can't be any more";

impl Drop for Saver {
    /// Lets it finish, so that the file can be opened again.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn write(path: &Path, store: &mut Option<Store>, snapshot: &Snapshot) -> Result<(), String> {
    if let Some(store) = store {
        return store.write(snapshot);
    }
    if path.exists() {
        return store.insert(Store::open(path)?).write(snapshot);
    }
    std::fs::create_dir_all(path.parent().expect("it's in a folder")).map_err(|error| error.to_string())?;
    *store = Some(Store::create(path, snapshot)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, ChunkPos};

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("taiga-{name}-{}", std::process::id()))
    }

    fn create(path: &Path, seed: u32) -> (Sim, Saver) {
        let (mut sim, mut saver) = (Sim::new(seed, 2), Saver::new(path.into(), None));
        saver.finish(&mut sim).unwrap();
        (sim, saver)
    }

    #[test]
    fn worlds_are_saved_listed_and_loaded() {
        let folder = folder("worlds");
        assert!(list(&folder).is_empty());
        drop(create(&folder.join("world.taiga"), 1));
        let path = unused(&folder);
        drop(create(&path, 7));
        assert_ne!(unused(&folder), path);

        let worlds = list(&folder);
        let seed = |w: &Saved| read(&w.path, None, 2).unwrap().world.seed();
        let mut seeds: Vec<_> = worlds.iter().map(|w| (seed(w), w.day)).collect();
        seeds.sort();
        assert_eq!(seeds, [(1, Some(1)), (7, Some(1))]);

        // Their land is kept, and added to. Saving again before that's done is fine.
        let (mut sim, mut saver) = open(&path, 2).unwrap();
        let far = ChunkPos::new(50, 50);
        assert!(!sim.world.land.has(far));
        saver.start(&mut sim);
        sim.world.prepare(50 * 16, 50 * 16);
        sim.world.set(glam::IVec3::new(800, 100, 800), Block::Planks);
        saver.start(&mut sim);
        while saver.busy {
            if let Some(saved) = saver.poll(&mut sim) {
                saved.unwrap();
            }
        }
        // Nobody else can save it meanwhile.
        assert!(open(&path, 2).is_err());
        drop(saver);
        let sim = read(&path, None, 2).unwrap();
        assert!(sim.world.land.has(far) && sim.world.changes().any(|(_, b)| b == Block::Planks));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn worlds_go_by_the_name_they_are_given() {
        let folder = folder("named");
        for given in ["Long winter", "v1.2", "Зима"] {
            let path = named(&folder, given).unwrap();
            let (mut sim, mut saver) = create(&path, 1);
            saver.finish(&mut sim).unwrap();
            assert_eq!(saver.name, given);
            assert!(list(&folder).iter().any(|w| w.name == given));
            // It's not saved over.
            assert!(named(&folder, given).is_err());
        }
        for wrong in ["", "../away", "a:b", "con", "COM1.x"] {
            assert!(named(&folder, wrong).is_err(), "{wrong}");
        }
        assert!(named(&folder, "Console").is_ok() && named(&folder, "Com").is_ok());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn rules_are_changed_next_to_the_world() {
        let folder = folder("changed-rules");
        let path = folder.join("world.taiga");
        let (mut sim, mut saver) = create(&path, 1);
        let opened = || open(&path, 2).map(|(sim, _)| sim.rules);
        // One from before there were such files gets one.
        sim.rules.hardcore = true;
        saver.finish(&mut sim).unwrap();
        drop(saver);
        let old = Rules { cheats: false, hardcore: true };
        assert_eq!((opened(), Rules::read(&path)), (Ok(old), Ok(Some(old))));

        let new = Rules { cheats: true, hardcore: false };
        new.write(&path).unwrap();
        assert_eq!(opened(), Ok(new));
        std::fs::write(Rules::file(&path), "cheats please").unwrap();
        assert!(opened().is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_save_that_failed_is_made_up_for() {
        let folder = folder("failed");
        let path = folder.join("world.taiga");
        let (mut sim, saver) = create(&path, 1);
        drop(saver);
        let mut saver = Saver::new(path.clone(), None);
        (saver.everything, sim.time) = (false, sim.time + 1.0);
        // Something is in the way.
        std::fs::rename(&path, folder.join("elsewhere")).unwrap();
        std::fs::create_dir(&path).unwrap();
        sim.world.set(glam::IVec3::new(3, 100, 3), Block::Planks);
        assert!(saver.finish(&mut sim).is_err());
        std::fs::remove_dir(&path).unwrap();
        saver.finish(&mut sim).unwrap();
        drop(saver);
        assert!(read(&path, None, 2).unwrap().world.changes().any(|(_, b)| b == Block::Planks));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn worlds_that_were_saved_as_text_are_saved_anew() {
        let folder = folder("old");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("World 1.txt");
        let text = "taiga 1\nseed 5\ntime 1000\nplayer 8 90 8 0 0\nslot 0 3 stick\nblock 3 100 3 planks\nend\n";
        std::fs::write(&path, text).unwrap();
        assert_eq!(list(&folder)[0].day, Some(2));
        drop(open(&path, 2).unwrap());
        let worlds = list(&folder);
        assert!(worlds.len() == 1 && is(&worlds[0].path, EXTENSION) && worlds[0].day == Some(2));
        let sim = read(&worlds[0].path, None, 2).unwrap();
        assert!(sim.world.changes().any(|(_, b)| b == Block::Planks));
        assert_eq!(sim.inventory.count(crate::Item::Stick), 3);
        // It's still there, and doesn't replace what's been played since.
        assert!(path.exists() && open(&path, 2).is_err());
        assert!(!unused(&folder).ends_with("World 1.taiga"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_download_has_its_worlds_next_to_it() {
        let folder = std::env::temp_dir().join(format!("taiga-download-{}", std::process::id()));
        let exe = folder.join("taiga");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(own_folder(&exe), None);
        std::fs::create_dir(folder.join(FOLDER)).unwrap();
        assert_eq!(own_folder(&exe), Some(&*folder));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
