//! The saved worlds: a file each, named after the world.

use crate::background;
use crate::store::{Shelf, tell_left_out};
use crate::{Rules, Save, Sim, Snapshot, Store};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

pub const FOLDER: &str = "saves";
/// Of the files.
pub const EXTENSION: &str = "taiga";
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

/// What the world in this file is called.
pub fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Last played first.
pub fn list(folder: &Path) -> Vec<Saved> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut worlds: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|e| e == EXTENSION) && path.is_file())
        .map(|path| {
            let name = name(&path);
            let changed = path.metadata().and_then(|m| m.modified()).ok();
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

/// Keep a copy of a world as it is, before another release than it was last played on opens it. It isn't listed with the
/// others.
pub fn keep(world: &Saved) -> Result<(), String> {
    let folder = world.path.parent().expect("it's in a folder").join(BEFORE);
    let seed = Store::seed(&world.path)?;
    let name = format!("{} ({})", world.name, release_name(world.release.as_deref()));
    // If it couldn't be opened after that, it's there already.
    let is_same = |kept: &Saved| {
        kept.name.starts_with(&name) && kept.changed == world.changed && Store::seed(&kept.path) == Ok(seed)
    };
    if list(&folder).iter().any(is_same) {
        return Ok(());
    }
    copy(world, &folder, &name)
}

/// Copy a world, and what's with it, into this folder. If there's one of that name, it gets a number.
fn copy(world: &Saved, folder: &Path, name: &str) -> Result<(), String> {
    let text = |error: std::io::Error| error.to_string();
    let path = &world.path;
    let mut names = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} ({n})")));
    let to = names.find_map(|name| Some(file(folder, &name)).filter(|to| !to.exists()));
    let to = to.expect("there's always another number");

    std::fs::create_dir_all(folder).map_err(text)?;
    let rules = Rules::file(path);
    if rules.exists() {
        std::fs::copy(rules, Rules::file(&to)).map_err(text)?;
    }
    // It's only there once it's complete.
    let unfinished = to.with_extension("unfinished");
    Store::copy(path, &unfinished)?;
    std::fs::rename(unfinished, to).map_err(text)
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
    paths.find(|path| !path.exists()).expect("there's always another number")
}

/// Where to save a new world of this name, if there can be one.
pub fn named(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let path = file(folder, name);
    if name.is_empty() || !name.chars().all(fits_name) || is_device(name) {
        return Err(format!("A world can't be called {name}"));
    }
    if path.exists() {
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

/// Load a world, to play it and save it.
pub fn open(path: &Path, load_radius: i32) -> Result<(Sim, Saver), String> {
    let save = Store::load_but_chunks(path)?;
    let store = Store::open(path)?;
    let mut sim = load_waiting(path, &save, store.shelf().clone(), load_radius)?;
    let saver = Saver::new(path.into(), Some(store));
    sim.populations.keep_beside(path);
    if !Rules::file(path).exists() {
        // So that they can be changed there.
        sim.rules.write(path)?;
    }
    Ok((sim, saver))
}

/// Load a world without changing it, for tools: also where the player is. Nobody can save it while it's in use.
pub fn read(path: &Path, load_radius: i32) -> Result<Sim, String> {
    let save = Store::load_but_chunks(path)?;
    let mut sim = load_waiting(path, &save, Shelf::read_only(path)?, load_radius)?;
    sim.prepare_here();
    Ok(sim)
}

/// Only its chunks that someone can see are ever read. The player is yet to arrive.
fn load_waiting(path: &Path, save: &Save, shelf: Arc<Shelf>, load_radius: i32) -> Result<Sim, String> {
    let rules = Rules::read(path)?;
    let (mut sim, unclear) = Sim::load_noting(save, load_radius, None, Some(shelf))?;
    background::give_back_memory();
    sim.world.land.plan_ahead();
    unclear.iter().for_each(|what| tell_left_out(what));
    sim.rules = rules.unwrap_or(sim.rules);
    Ok(sim)
}

/// Saves a world, in the background.
pub struct Saver {
    /// What the world is called.
    pub name: String,
    /// Until it's dropped.
    jobs: Option<Sender<Snapshot>>,
    done: Receiver<Result<Arc<Shelf>, String>>,
    /// The file, once there's one.
    shelf: Option<Arc<Shelf>>,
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
        let shelf = store.as_ref().map(|store| store.shelf().clone());
        let name = name(&path);
        let thread = crate::background::spawn("saver", move || {
            for snapshot in todo {
                let saved = write(&path, &mut store, &snapshot);
                // So that the game no longer has to copy what it changes.
                drop(snapshot);
                if finished.send(saved).is_err() {
                    break;
                }
            }
        });
        Self { name, jobs: Some(jobs), done, shelf, thread: Some(thread), busy: false, again: false, everything }
    }

    /// Save the world as it is now. If it's still saving, it does that right after.
    pub fn start(&mut self, sim: &mut Sim) {
        if self.busy {
            self.again = true;
            return;
        }
        let mut snapshot = sim.snapshot(self.everything);
        if self.shelf.is_none() {
            // What isn't in memory comes from where it was until now.
            (snapshot.anew, snapshot.rest) = (true, sim.world.chunks.shelf().cloned());
        }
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
        let saved = self.finished(saved, sim);
        if std::mem::take(&mut self.again) {
            self.start(sim);
        }
        Some(saved)
    }

    /// Save, and wait until that's done.
    pub fn finish(&mut self, sim: &mut Sim) -> Result<(), String> {
        if self.busy {
            let saved = self.wait();
            // If that failed, the next one makes up for it.
            let _ = self.finished(saved, sim);
        }
        self.again = false;
        self.start(sim);
        let saved = self.wait();
        self.finished(saved, sim)?;
        // Nobody may play on, and then no ticks do that.
        if self.is_of(sim) {
            sim.let_go_of_chunks();
        }
        Ok(())
    }

    fn wait(&self) -> Result<Arc<Shelf>, String> {
        self.done.recv().unwrap_or_else(|_| Err(GONE.into()))
    }

    /// Whether this is the file that a world's chunks are read from. A copy of the world may be saved elsewhere.
    fn is_of(&self, sim: &Sim) -> bool {
        self.shelf.as_ref().is_some_and(|shelf| sim.world.chunks.shelf().is_some_and(|of| Arc::ptr_eq(of, shelf)))
    }

    /// Once chunks are in the world's file, they needn't be in memory any more.
    fn finished(&mut self, saved: Result<Arc<Shelf>, String>, sim: &mut Sim) -> Result<(), String> {
        self.busy = false;
        self.everything |= saved.is_err();
        let shelf = saved?;
        let chunks = &sim.world.chunks;
        if chunks.shelf().is_none() {
            chunks.keep_on(shelf.clone());
        }
        self.shelf = Some(shelf);
        if self.is_of(sim) {
            sim.world.saving.clear();
            sim.populations.squares_are_saved();
        }
        Ok(())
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

fn write(path: &Path, store: &mut Option<Store>, snapshot: &Snapshot) -> Result<Arc<Shelf>, String> {
    if store.is_none() && !path.exists() {
        std::fs::create_dir_all(path.parent().expect("it's in a folder")).map_err(|error| error.to_string())?;
        return Ok(store.insert(Store::create(path, snapshot)?).shelf().clone());
    }
    if store.is_none() {
        *store = Some(Store::open(path)?);
    }
    let store = store.as_mut().expect("it was just opened");
    store.write(snapshot)?;
    Ok(store.shelf().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::caves::Holes;
    use crate::ways::Seen;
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
        assert!(sim.world.exists(far) && !sim.world.find(|b| b == Block::Planks).is_empty());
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
        // One without such a file gets one.
        (sim.rules.hardcore, sim.rules.advancements) = (true, true);
        saver.finish(&mut sim).unwrap();
        drop(saver);
        let old = Rules { cheats: false, hardcore: true, advancements: true };
        assert_eq!((opened(), Rules::read(&path)), (Ok(old), Ok(Some(old))));

        let new = Rules { cheats: true, ..Rules::default() };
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
        let (mut sim, mut saver) = (Sim::new(1, 2), Saver::new(path.clone(), None));
        // Something is in the way.
        std::fs::create_dir_all(&path).unwrap();
        sim.world.set(glam::IVec3::new(3, 100, 3), Block::Planks);
        assert!(saver.finish(&mut sim).is_err());
        std::fs::remove_dir(&path).unwrap();
        saver.finish(&mut sim).unwrap();
        drop(saver);
        assert!(read(&path, 2).unwrap().world.find(|b| b == Block::Planks).len() == 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_nobody_sees_is_only_in_the_file_and_comes_back_as_it_was() {
        let folder = folder("let-go");
        let path = folder.join("world.taiga");
        let (mut sim, mut saver) = create(&path, 1);
        let (here, far) = (ChunkPos::of_block(0, 0), ChunkPos::new(50, 50));
        let at = glam::IVec3::new(805, 100, 805);
        let away = |sim: &mut Sim| (0..3).for_each(|_| sim.stream());
        sim.world.prepare(at.x, at.z);
        sim.world.set(at, Block::Planks);
        away(&mut sim);
        let everything = sim.save().chunks;

        // Until it's saved, it stays.
        sim.let_go_of_chunks();
        assert!(sim.world.chunks.has(&far) && sim.world.knows_trees_by(far));
        saver.finish(&mut sim).unwrap();
        let is_there = |sim: &Sim| (sim.world.chunks.has(&far), sim.world.land.has(far), sim.world.exists(far));
        assert_eq!(is_there(&sim), (false, false, true));
        assert!(!sim.world.knows_trees_by(far));
        assert!(sim.world.chunks.in_memory().all(|pos| pos.is_within(here, 10)));
        assert!(sim.save().chunks == everything);
        // It can still be looked at.
        assert_eq!((sim.world.known_block(at), sim.world.chunks.has(&far)), (Some(Block::Planks), false));

        // Another file gets it too, and so does the one that it's in, if something else changes there.
        let copy = folder.join("copy.taiga");
        Saver::new(copy.clone(), None).finish(&mut sim).unwrap();
        let copied = Shelf::read_only(&copy).unwrap();
        let is_same = |(&(x, z), chunk)| copied.chunk(ChunkPos::new(x, z)).unwrap().as_ref() == Some(chunk);
        assert!(everything.iter().all(is_same));
        let up = at + glam::IVec3::Y;
        sim.world.set(up, Block::Stone);
        sim.let_go_of_chunks();
        assert!(sim.world.chunks.has(&far), "that isn't saved yet");
        away(&mut sim);
        saver.finish(&mut sim).unwrap();
        assert!(!sim.world.chunks.has(&far));
        sim.world.prepare(at.x, at.z);
        assert_eq!([at, up].map(|p| sim.world.at(p)), [Some(Block::Planks), Some(Block::Stone)]);
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn known_land_is_seen_from_afar_without_its_blocks() {
        const FAR: i32 = 12;
        let folder = folder("afar");
        let path = folder.join("world.taiga");
        let (mut sim, mut saver) = create(&path, 1);
        let center = sim.centers()[0];
        let see = |sim: &mut Sim| {
            sim.world.see_far(FAR);
            while !(sim.world.is_settled() && sim.world.chunks.has_far()) {
                sim.stream();
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        see(&mut sim);
        let at = ChunkPos::new(center.x + FAR - 1, center.z);
        let (x, z) = (at.x * 16 + 8, at.z * 16 + 8);
        sim.world.set(glam::IVec3::new(x, 300, z), Block::Planks);
        sim.world.survey(usize::MAX);
        let looks = |sim: &Sim| {
            let columns = center.within(FAR).into_iter().map(|pos| (pos.x * 16 + 8, pos.z * 16 + 8));
            columns.map(|(x, z)| (sim.world.land.seen(x, z), sim.world.land.tree_in(x, z))).collect::<Vec<_>>()
        };
        let before = looks(&sim);
        saver.finish(&mut sim).unwrap();
        // It let go of the blocks, but they still see it.
        assert!(sim.world.land.has(at) && !sim.world.chunks.has(&at));
        drop((sim, saver));

        let (mut sim, saver) = open(&path, 2).unwrap();
        see(&mut sim);
        assert!(looks(&sim) == before);
        assert!(sim.world.land.has(at) && !sim.world.chunks.has(&at));
        assert_eq!(sim.world.known_block(glam::IVec3::new(x, 300, z)), Some(Block::Planks));
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn caves_that_were_dug_on_land_that_is_only_in_the_file_are_found() {
        let folder = folder("caves");
        let (mut sim, mut saver) = create(&folder.join("world.taiga"), 1);
        let middle = glam::IVec3::new(808, 20, 808);
        let far = ChunkPos::of_block(middle.x, middle.z);
        for (x, z) in (-16..=16).step_by(16).flat_map(|x| (-16..=16).step_by(16).map(move |z| (x, z))) {
            sim.world.prepare(middle.x + x, middle.z + z);
        }
        let hall = crate::body::cells_between(middle - glam::IVec3::new(4, 0, 4), middle + glam::IVec3::new(4, 3, 4));
        hall.for_each(|p| sim.world.set(p, Block::Air));
        let caves = |sim: &Sim| {
            let mut holes = Holes::default();
            Seen::of(&sim.world.chunks).change_holes(1, &mut holes);
            holes.floor_at(far)
        };
        let before = caves(&sim);
        assert!(before >= 81, "{before}");
        (0..3).for_each(|_| sim.stream());
        saver.finish(&mut sim).unwrap();
        sim.let_go_of_chunks();
        assert!(!sim.world.chunks.has(&far));
        assert_eq!(caves(&sim), before);
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn rivers_go_on_into_new_land_as_they_do_in_land_that_is_only_in_the_file() {
        let folder = folder("rivers-go-on");
        let (mut sim, mut saver) = create(&folder.join("world.taiga"), 1);
        let known = ChunkPos::new(40, 40);
        sim.world.make_chunk(known);
        let crossing = |flow: f32| crate::currents::Crossing { along: 3, y: 60, flow };
        sim.world.borders.or_default(known)[0] = vec![crossing(5.0)];
        saver.finish(&mut sim).unwrap();
        sim.let_go_of_chunks();
        assert!(!sim.world.chunks.has(&known));
        let new = crate::currents::beside(known, 0);
        sim.world.make_chunk(new);
        assert_eq!(sim.world.borders.get(&new).unwrap()[1], [crossing(-5.0)]);
        assert!(!sim.world.chunks.has(&known), "all of it was read for that");
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_chunk_is_only_here_until_it_is_written_as_it_is_now() {
        let folder = folder("only-here");
        let (mut sim, mut saver) = create(&folder.join("world.taiga"), 1);
        let (pos, at) = (ChunkPos::of_block(0, 0), glam::IVec3::new(3, 100, 3));
        let wait = |saver: &mut Saver, sim: &mut Sim| {
            while saver.poll(sim).is_none() {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        assert!(!sim.world.is_only_here(&pos));
        sim.world.set(at, Block::Planks);
        sim.world.survey(usize::MAX);
        assert!(sim.world.is_only_here(&pos));
        saver.start(&mut sim);
        assert!(sim.world.is_only_here(&pos), "that isn't done yet");
        wait(&mut saver, &mut sim);
        assert!(!sim.world.is_only_here(&pos));
        // Water changed one, so that's looked at from afar later, from memory.
        let watered = ChunkPos::of_block(0, 20);
        assert!(!sim.world.is_only_here(&watered));
        sim.world.flow.busy = true;
        sim.world.flow.put_off_survey(watered);
        sim.world.flow.busy = false;
        assert!(sim.world.is_only_here(&watered));
        // It changes again while it's being written.
        sim.world.set(at, Block::Stone);
        saver.start(&mut sim);
        sim.world.set(at, Block::Planks);
        sim.world.survey(usize::MAX);
        wait(&mut saver, &mut sim);
        assert!(sim.world.is_only_here(&pos));
        drop((sim, saver));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn worlds_of_versions_that_are_too_old_say_so_and_stay_as_they_are() {
        let folder = folder("too-old");
        let path = folder.join("Home.taiga");
        let mut sim = Sim::new(1, 1);
        let mut snapshot = sim.snapshot(true);
        snapshot.state.version = 3;
        std::fs::create_dir_all(&folder).unwrap();
        drop(Store::create(&path, &snapshot).unwrap());
        let before = std::fs::read(&path).unwrap();
        assert!(Store::check(&path).unwrap_err().contains("older version"));
        assert!(open(&path, 1).err().unwrap().contains("older version"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // It's still listed, and nothing was put next to it.
        assert_eq!((list(&folder).len(), std::fs::read_dir(&folder).unwrap().count()), (1, 1));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
