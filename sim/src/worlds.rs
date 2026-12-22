//! The saved worlds: a file each, named after the world.

use crate::save::old_day;
use crate::{Originals, Rules, Sim, Snapshot, Store};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

pub const FOLDER: &str = "saves";
/// Of the files.
pub const EXTENSION: &str = "taiga";
/// Of worlds from when they were saved as text, and of the land of those.
const OLD: &str = "txt";
const OLD_LAND: &str = "land";
/// In that folder: worlds as they were before another release of the game opened them.
const BEFORE: &str = "before";
/// Which release this is, like 0.5.0. Builds that aren't one have the last one before them, and a plus: 0.5.0+.
pub const RELEASE: &str = env!("TAIGA_PLAYED_ON");

pub struct Saved {
    pub path: PathBuf,
    pub name: String,
    /// The day it has got to, as `Sim::day`, unless the file doesn't say.
    pub day: Option<u32>,
    pub changed: Option<SystemTime>,
    /// What it was last played on, as `RELEASE`, unless the file doesn't say.
    pub release: Option<String>,
}

impl Saved {
    /// Whether it was last played on this release.
    pub fn is_of_this_release(&self) -> bool {
        self.release.as_deref() == Some(RELEASE)
    }
}

/// What to call what a world was last played on.
pub fn release_name(release: Option<&str>) -> String {
    match release.map(|release| (release, release.strip_suffix('+'))) {
        None => "an older version".into(),
        Some((_, Some(""))) => "a build that isn't a release".into(),
        Some((_, Some(last))) => format!("a build after {last}"),
        Some((release, None)) => format!("version {release}"),
    }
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
                return Saved { path, name, day, changed, release: None };
            }
            // It says when it was saved, as looking at it may count as changing the file.
            let summary = Store::summary(&path).ok();
            let saved = summary.as_ref().map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s.saved_at));
            let day = summary.as_ref().map(|s| s.day);
            let release = summary.map(|s| s.release).filter(|release| !release.is_empty());
            Saved { path, name, day, changed: saved.or(changed), release }
        })
        .collect();
    worlds.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.name.cmp(&b.name)));
    worlds
}

/// Copy a world of an earlier version into this folder, unless it's there already and was played since. Another world of
/// the same name doesn't get lost for that: this one gets a number.
pub(crate) fn bring(world: &Saved, folder: &Path) -> Result<(), String> {
    let Saved { path, name, changed, .. } = world;
    let seed = seed(path)?;
    let numbered = format!("{name} (");
    let is_same = |kept: &Saved| {
        (kept.name == *name || kept.name.starts_with(&numbered))
            && kept.changed >= *changed
            && self::seed(&kept.path) == Ok(seed)
    };
    if list(folder).iter().any(is_same) {
        return Ok(());
    }
    copy(world, folder, name)
}

/// Keep a copy of a world as it is, before another release than it was last played on opens it. It isn't listed with the
/// others.
pub fn keep(world: &Saved) -> Result<(), String> {
    let folder = world.path.parent().expect("it's in a folder").join(BEFORE);
    let seed = seed(&world.path)?;
    let name = format!("{} ({})", world.name, release_name(world.release.as_deref()));
    // If it couldn't be opened after that, it's there already.
    let is_same = |kept: &Saved| {
        kept.name.starts_with(&name) && kept.changed == world.changed && self::seed(&kept.path) == Ok(seed)
    };
    if list(&folder).iter().any(is_same) {
        return Ok(());
    }
    copy(world, &folder, &name)
}

/// Copy a world, and what's with it, into this folder. If there's one of that name, it gets a number.
fn copy(world: &Saved, folder: &Path, name: &str) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    let Saved { path, changed, .. } = world;
    let mut names = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} ({n})")));
    let to = names.find_map(|name| Some(file(folder, &name)).filter(|to| !is_taken(to)));
    let to = to.expect("there's always another number");

    std::fs::create_dir_all(folder).map_err(text)?;
    for with in [Rules::file(path), path.with_extension(OLD_LAND)] {
        if with.exists() {
            std::fs::copy(&with, to.with_extension(with.extension().expect("it has one"))).map_err(text)?;
        }
    }
    // It's only there once it's complete.
    let unfinished = to.with_extension("unfinished");
    if is(path, OLD) {
        std::fs::copy(path, &unfinished).map_err(text)?;
        if let Some(changed) = changed {
            // Nothing else says when it was played.
            let file = std::fs::File::options().write(true).open(&unfinished).map_err(text)?;
            file.set_modified(*changed).map_err(text)?;
        }
        return std::fs::rename(unfinished, to.with_extension(OLD)).map_err(text);
    }
    Store::copy(path, &unfinished)?;
    std::fs::rename(unfinished, to).map_err(text)
}

/// The seed of the world in this file.
fn seed(path: &Path) -> Result<u32, String> {
    if !is(path, OLD) {
        return Store::seed(path);
    }
    let save = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let seed = save.lines().find_map(|line| line.strip_prefix("seed ")?.parse().ok());
    seed.ok_or("it doesn't say its seed".into())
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
    let (mut sim, _) = read_waiting(path, None, load_radius)?;
    let mut saver = if is(path, OLD) {
        let path = path.with_extension(EXTENSION);
        if path.exists() {
            return Err(format!("it's in {} now", path.display()));
        }
        Saver::new(path, None)
    } else {
        Saver::new(path.into(), Some(Store::open(path)?))
    };
    sim.populations.keep_beside(path);
    if saver.everything {
        saver.finish(&mut sim)?;
    }
    if !Rules::file(path).exists() {
        // So that they can be changed there.
        sim.rules.write(path)?;
    }
    Ok((sim, saver))
}

/// Load a world without changing it, for tools: also where the player is.
pub fn read(path: &Path, load_radius: i32) -> Result<Sim, String> {
    read_on(path, None, load_radius).map(|(sim, _)| sim)
}

/// The same, for `house`: with how its land was generated, as far as that's known. An older save may have that. If there's
/// `land`, it's that instead.
pub fn read_on(path: &Path, land: Option<Originals>, load_radius: i32) -> Result<(Sim, Originals), String> {
    let (mut sim, originals) = read_waiting(path, land, load_radius)?;
    sim.prepare_here();
    Ok((sim, originals))
}

/// The same, but the player is yet to arrive.
fn read_waiting(path: &Path, land: Option<Originals>, load_radius: i32) -> Result<(Sim, Originals), String> {
    let rules = Rules::read(path)?;
    let (mut sim, originals) = read_save(path, land, load_radius)?;
    sim.rules = rules.unwrap_or(sim.rules);
    Ok((sim, originals))
}

fn read_save(path: &Path, land: Option<Originals>, load_radius: i32) -> Result<(Sim, Originals), String> {
    if !is(path, OLD) {
        let (save, own) = Store::load(path)?;
        let originals = land.unwrap_or(own);
        let (sim, unclear) = Sim::load_noting(&save, load_radius, None, Some(&originals))?;
        unclear.iter().for_each(|what| eprintln!("left out of the save, as it isn't in the game any more: {what}"));
        return Ok((sim, originals));
    }
    let save = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let is_its = |land: &Originals| save.lines().any(|l| l == format!("seed {}", land.seed));
    let land = match land {
        Some(land) => Some(land),
        None => old_land(path)?.filter(is_its),
    };
    let (sim, unclear) = Sim::load_old(&save, load_radius, land.as_ref())?;
    if !unclear.is_empty() {
        eprintln!("left out {} lines of the save that don't make sense any more:", unclear.len());
        unclear.iter().take(20).for_each(|line| eprintln!("  {line}"));
    }
    let originals = land.unwrap_or_else(|| Originals::new(sim.world.seed()));
    Ok((sim, originals))
}

/// How the land was generated of a world that was saved as text, if that's there.
fn old_land(path: &Path) -> Result<Option<Originals>, String> {
    match std::fs::read(path.with_extension(OLD_LAND)) {
        Ok(file) => Ok(Some(Originals::load_old(&file).map_err(|error| format!("the land: {error}"))?)),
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
        let seed = |w: &Saved| read(&w.path, 2).unwrap().world.seed();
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
        let sim = read(&path, 2).unwrap();
        assert!(sim.world.land.has(far) && !sim.world.find(|b| b == Block::Planks).is_empty());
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
    fn a_world_is_copied_unless_it_is_there() {
        let (earlier, kept) = (folder("copied-from"), folder("copied-to"));
        let path = earlier.join("Home.taiga");
        let (_, saver) = create(&path, 7);
        // It's being played.
        assert!(list(&earlier)[0].day.is_none());
        drop(saver);
        for _ in 0..2 {
            bring(&list(&earlier)[0], &kept).unwrap();
            let worlds = list(&kept);
            assert!(worlds.len() == 1 && worlds[0].name == "Home");
            assert_eq!(seed(&worlds[0].path), Ok(7));
        }
        assert!(path.exists());
        [earlier, kept].iter().for_each(|folder| std::fs::remove_dir_all(folder).unwrap());
    }

    #[test]
    fn a_world_is_kept_as_it_was() {
        let folder = folder("kept-before");
        let path = folder.join("Home.taiga");
        drop(create(&path, 7));
        let saved = || list(&folder).remove(0);
        assert!(saved().is_of_this_release());
        let world = Saved { release: Some("0.5.0".into()), ..saved() };
        assert!(!world.is_of_this_release());
        let before = std::fs::read(&path).unwrap();
        // Trying again doesn't need another.
        (0..2).for_each(|_| keep(&world).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // It's not among the worlds to play.
        assert_eq!(list(&folder).len(), 1);
        let kept = list(&folder.join(BEFORE));
        assert!(kept.len() == 1 && kept[0].name == "Home (version 0.5.0)");
        assert_eq!(std::fs::read(&kept[0].path).unwrap(), before);
        // One that was played since does.
        keep(&Saved { changed: Some(SystemTime::UNIX_EPOCH), ..world }).unwrap();
        assert_eq!(list(&folder.join(BEFORE)).len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn worlds_of_other_releases_are_told_apart() {
        let names = [None, Some("0.5.0"), Some("0.5.0+"), Some("+")].map(release_name);
        let told = ["an older version", "version 0.5.0", "a build after 0.5.0", "a build that isn't a release"];
        assert_eq!(names, told);
        assert!(!RELEASE.is_empty());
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
        assert!(read(&path, 2).unwrap().world.find(|b| b == Block::Planks).len() == 1);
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
        // Those are of an older version.
        assert!(!list(&folder)[0].is_of_this_release());
        keep(&list(&folder)[0]).unwrap();
        let kept = folder.join(BEFORE).join("World 1 (an older version).txt");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), text);
        drop(open(&path, 2).unwrap());
        let worlds = list(&folder);
        assert!(worlds.len() == 1 && is(&worlds[0].path, EXTENSION) && worlds[0].day == Some(2));
        let sim = read(&worlds[0].path, 2).unwrap();
        assert!(!sim.world.find(|b| b == Block::Planks).is_empty());
        assert_eq!(sim.inventory.count(crate::Item::Stick), 3);
        // It's still there, and doesn't replace what's been played since.
        assert!(path.exists() && open(&path, 2).is_err());
        assert!(!unused(&folder).ends_with("World 1.taiga"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
