//! Where the game keeps what's the player's: their worlds, their settings and who they are. It's one folder for each user
//! of a computer, so every version of the game has the same, wherever it's unpacked.
//!
//! Earlier versions kept those next to the program. What's found there is copied, and stays as it is.

use crate::worlds;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Says which worlds were brought already, so that they don't come back once they're deleted.
const BROUGHT: &str = "brought.txt";

/// Where this system keeps what belongs to whoever uses it, and not to one copy of a program, if it says so.
pub fn folder() -> Option<PathBuf> {
    folder_on(std::env::consts::OS, |name| std::env::var_os(name))
}

fn folder_on(system: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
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

/// Have the program be in that folder, with the worlds of earlier versions in it too. Returns where those versions are.
/// If there can't be such a folder, it's where the program is, or where it was started from.
pub fn go_there() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    let own = exe.as_deref().and_then(Path::parent);
    let started = std::env::current_dir().ok();
    let downloads = std::env::home_dir().map(|home| home.join("Downloads"));
    let earlier = earlier(own, started.as_deref(), downloads.as_deref());

    let go = |folder: &Path| std::fs::create_dir_all(folder).and_then(|()| std::env::set_current_dir(folder));
    if let Some(folder) = folder() {
        match go(&folder) {
            Ok(()) => {
                bring(&earlier, &folder);
                return earlier;
            }
            Err(error) => eprintln!("Couldn't go to {}: {error}", folder.display()),
        }
    }
    if let Some(own) = own.filter(|own| own.join(worlds::FOLDER).is_dir())
        && let Err(error) = go(own)
    {
        eprintln!("Couldn't go to {}: {error}", own.display());
    }
    earlier
}

/// Where earlier versions may have kept things: where this one is and was started from, and wherever the game is unpacked
/// near it or among the downloads.
fn earlier(own: Option<&Path>, started: Option<&Path>, downloads: Option<&Path>) -> Vec<PathBuf> {
    let inside = |folder: &Path| -> Vec<PathBuf> {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        files.map(|file| file.path()).filter(|path| path.is_dir()).collect()
    };
    let is_game = |folder: &PathBuf| ["taiga", "taiga.exe"].iter().any(|name| folder.join(name).is_file());
    let is_named_so = |folder: &&PathBuf| folder.file_name().is_some_and(|n| n.to_string_lossy().starts_with("taiga"));

    // Windows unpacks `taiga-1.2.3` into another `taiga-1.2.3`, so look one further out, and in.
    let around = own.into_iter().flat_map(|own| own.ancestors().skip(1).take(2)).chain(downloads);
    let mut found: Vec<PathBuf> = own.into_iter().chain(started).map(Path::to_path_buf).collect();
    for folder in around {
        let near = inside(folder);
        let further: Vec<_> = near.iter().filter(is_named_so).flat_map(|folder| inside(folder)).collect();
        found.extend(near.into_iter().chain(further).filter(is_game));
    }
    let mut seen = HashSet::new();
    let whole = found.into_iter().filter_map(|folder| folder.canonicalize().ok());
    whole.filter(|folder| seen.insert(folder.clone())).collect()
}

/// Copy the worlds of earlier versions that weren't yet.
fn bring(earlier: &[PathBuf], kept: &Path) {
    let itself = kept.canonicalize().ok();
    let record = kept.join(BROUGHT);
    let mut brought = std::fs::read_to_string(&record).unwrap_or_default();
    let mut found: Vec<_> = earlier
        .iter()
        .filter(|folder| Some(*folder) != itself.as_ref())
        .flat_map(|folder| worlds::list(&folder.join(worlds::FOLDER)))
        // Others aren't worlds, or are being played. Those are for the next time.
        .filter(|world| world.day.is_some())
        .filter(|world| !brought.lines().any(|line| line == world.path.to_string_lossy()))
        .collect();
    // The last played first: it gets to keep its name.
    found.sort_by_key(|world| std::cmp::Reverse(world.changed));
    for world in found {
        if let Err(error) = worlds::bring(&world, &kept.join(worlds::FOLDER)) {
            eprintln!("Couldn't copy {}: {error}", world.path.display());
            continue;
        }
        brought += &format!("{}\n", world.path.to_string_lossy());
        if let Err(error) = std::fs::write(&record, &brought) {
            eprintln!("Couldn't write {}: {error}", record.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_outside_of_the_game() {
        let folder = |system, vars: &[(&str, &str)]| {
            let var = |name: &str| vars.iter().find(|(n, _)| *n == name).map(|(_, value)| value.into());
            folder_on(system, var)
        };
        let home = ("HOME", "/home/me");
        let is = |path: &str| Some(PathBuf::from(path));
        assert_eq!(folder("windows", &[("APPDATA", "/Roaming")]), is("/Roaming/taiga"));
        assert_eq!(folder("macos", &[home]), is("/home/me/Library/Application Support/taiga"));
        assert_eq!(folder("linux", &[home]), is("/home/me/.local/share/taiga"));
        assert_eq!(folder("linux", &[home, ("XDG_DATA_HOME", "")]), is("/home/me/.local/share/taiga"));
        assert_eq!(folder("linux", &[home, ("XDG_DATA_HOME", "/data")]), is("/data/taiga"));
        assert_eq!(folder("linux", &[]), None);
    }

    fn temporary(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("taiga-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder.canonicalize().unwrap()
    }

    #[test]
    fn earlier_versions_are_found() {
        let folder = temporary("earlier");
        let game = |path: &str, program: &str| {
            let game = folder.join(path);
            std::fs::create_dir_all(&game).unwrap();
            std::fs::write(game.join(program), "").unwrap();
            game
        };
        let own = game("games/taiga-0.6.0-windows/taiga-0.6.0-windows", "taiga.exe");
        let nested = game("games/taiga-0.5.0-windows/taiga-0.5.0-windows", "taiga.exe");
        let renamed = game("games/my game", "taiga.exe");
        let downloaded = game("Downloads/taiga-0.4.0-linux", "taiga");
        game("Downloads/other", "other");
        let found = earlier(Some(&own), Some(&folder), Some(&folder.join("Downloads")));
        let all = [own, folder.clone(), nested, renamed, downloaded];
        assert_eq!(found.iter().collect::<HashSet<_>>(), all.iter().collect());
        assert_eq!(found.len(), all.len());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn worlds_of_earlier_versions_are_brought_once() {
        let folder = temporary("brought");
        // As text, as those are quick to make.
        let world = |version: &str, name: &str, seed: u32, day: u64| {
            let file = folder.join(version).join("saves").join(name).with_extension("txt");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, format!("taiga 1\nseed {seed}\ntime {}\nend\n", day * 960)).unwrap();
            let changed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 1_000_000);
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(changed).unwrap();
            file
        };
        // One was moved along and played on, and another only has the same name.
        world("0.4.0", "Home", 1, 2);
        let played = world("0.5.0", "Home", 1, 8);
        std::fs::write(played.with_extension("land"), "land").unwrap();
        std::fs::write(played.with_extension("json"), "rules").unwrap();
        world("0.3.0", "Home", 2, 5);
        std::fs::write(folder.join("0.3.0/saves/notes.txt"), "not a world").unwrap();

        let kept = folder.join("kept");
        std::fs::create_dir(&kept).unwrap();
        let versions = ["0.3.0", "0.4.0", "0.5.0", "kept"].map(|version| folder.join(version));
        let bring = || {
            bring(&versions, &kept);
            let worlds = worlds::list(&kept.join("saves"));
            worlds.into_iter().map(|world| (world.name, world.day.unwrap())).collect::<Vec<_>>()
        };
        let [first, second] = [("Home".to_string(), 9), ("Home (2)".to_string(), 6)];
        assert_eq!(bring(), [first.clone(), second.clone()]);
        assert_eq!(std::fs::read_to_string(kept.join("saves/Home.land")).unwrap(), "land");
        assert_eq!(std::fs::read_to_string(kept.join("saves/Home.json")).unwrap(), "rules");
        assert!(played.exists());

        // A deleted one stays away, and one that's new in an earlier version still comes.
        std::fs::remove_file(kept.join("saves/Home (2).txt")).unwrap();
        assert_eq!(bring(), std::slice::from_ref(&first));
        world("0.4.0", "Camp", 3, 1);
        assert_eq!(bring(), [first, ("Camp".to_string(), 2)]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
