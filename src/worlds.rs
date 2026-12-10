//! The saved worlds: a file each, named after the world, and another with its land.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use taiga_sim::{Land, Sim};

pub const FOLDER: &str = "saves";
const LAND: &str = "land";

pub struct Saved {
    pub path: PathBuf,
    pub name: String,
    /// The day it has got to, unless the file doesn't say.
    pub day: Option<u32>,
    changed: Option<SystemTime>,
}

#[cfg(test)]
impl Saved {
    pub fn test(name: &str) -> Self {
        Self { path: name.into(), name: name.into(), day: None, changed: None }
    }
}

/// Last played first.
pub fn list(folder: &Path) -> Vec<Saved> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path());
    let mut worlds: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|e| e == "txt") && path.is_file())
        .map(|path| Saved {
            name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            day: std::fs::read_to_string(&path).ok().and_then(|save| taiga_sim::saved_day(&save)),
            changed: path.metadata().and_then(|m| m.modified()).ok(),
            path,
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
    let mut paths = (1..).map(|n| folder.join(format!("World {n}.txt")));
    paths.find(|path| !path.exists()).expect("there's always another number")
}

pub fn load(path: &Path, load_radius: i32) -> Result<Sim, String> {
    let save = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let land = land(path)?.filter(|land| save.lines().any(|l| l == format!("seed {}", land.seed)));
    Sim::load_on(&save, load_radius, land)
}

/// The land of a saved world, if it has any yet.
pub fn land(path: &Path) -> Result<Option<Arc<Land>>, String> {
    match std::fs::read(path.with_extension(LAND)) {
        Ok(file) => Ok(Some(Arc::new(Land::load(&file).map_err(|error| format!("the land: {error}"))?))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Land that's been generated stays as it is, so it's only added to.
fn save_land(path: &Path, land: &Land) -> io::Result<()> {
    let path = path.with_extension(LAND);
    let (new, anew, written) = land.to_write(path.metadata().ok().map(|m| m.len()));
    if anew {
        let unfinished = path.with_extension("unfinished-land");
        std::fs::write(&unfinished, new)?;
        std::fs::rename(unfinished, path)?;
    } else {
        std::fs::OpenOptions::new().append(true).open(path)?.write_all(&new)?;
    }
    land.wrote(written);
    Ok(())
}

pub fn save(path: &Path, sim: &Sim) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().expect("it's in a folder"))?;
    save_land(path, &sim.world.land)?;
    // All or nothing, whatever happens meanwhile.
    let unfinished = path.with_extension("unfinished");
    std::fs::write(&unfinished, sim.save())?;
    std::fs::rename(unfinished, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_are_saved_listed_and_loaded() {
        let folder = std::env::temp_dir().join(format!("taiga-worlds-{}", std::process::id()));
        assert!(list(&folder).is_empty());
        save(&folder.join("world.txt"), &Sim::new(1, 2)).unwrap();
        let path = unused(&folder);
        save(&path, &Sim::new(7, 2)).unwrap();
        assert_ne!(unused(&folder), path);

        let worlds = list(&folder);
        let mut seeds: Vec<_> = worlds.iter().map(|w| (load(&w.path, 2).unwrap().world.seed(), w.day)).collect();
        seeds.sort();
        assert_eq!(seeds, [(1, Some(1)), (7, Some(1))]);

        // Their land is kept, and added to.
        let mut sim = load(&path, 2).unwrap();
        let far = taiga_sim::ChunkPos::new(50, 50);
        assert!(!sim.world.land.has(far));
        sim.world.prepare(50 * 16, 50 * 16);
        save(&path, &sim).unwrap();
        assert!(load(&path, 2).unwrap().world.land.has(far));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
