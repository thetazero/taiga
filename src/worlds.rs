//! The saved worlds: a file each, named after the world.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use taiga_sim::Sim;

pub const FOLDER: &str = "saves";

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

/// Where to save a new world: a name that isn't taken.
pub fn unused(folder: &Path) -> PathBuf {
    let mut paths = (1..).map(|n| folder.join(format!("World {n}.txt")));
    paths.find(|path| !path.exists()).expect("there's always another number")
}

pub fn load(path: &Path, load_radius: i32) -> Result<Sim, String> {
    let save = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    Sim::load(&save, load_radius)
}

pub fn save(path: &Path, sim: &Sim) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().expect("it's in a folder"))?;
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
        // What the game saved its one world as, before there was a menu.
        save(&folder.join("world.txt"), &Sim::new(1, 2)).unwrap();
        let path = unused(&folder);
        save(&path, &Sim::new(7, 2)).unwrap();
        assert_ne!(unused(&folder), path);

        let worlds = list(&folder);
        let mut seeds: Vec<_> = worlds.iter().map(|w| (load(&w.path, 2).unwrap().world.seed(), w.day)).collect();
        seeds.sort();
        assert_eq!(seeds, [(1, Some(1)), (7, Some(1))]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
