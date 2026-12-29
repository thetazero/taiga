//! Where the game keeps what's the player's: their worlds, their settings and who they are. It's one folder for each user
//! of a computer, so every version of the game has the same, wherever it's unpacked.

use crate::worlds;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use taiga_say::say;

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

/// Have the program be in that folder. If there can't be such a folder, it's where the program is, or where it was started
/// from.
pub fn go_there() {
    let go = |folder: &Path| std::fs::create_dir_all(folder).and_then(|()| std::env::set_current_dir(folder));
    if let Some(folder) = folder() {
        match go(&folder) {
            Ok(()) => return,
            Err(error) => say!("Couldn't go to {}: {error}", folder.display()),
        }
    }
    let exe = std::env::current_exe().ok();
    if let Some(own) = exe.as_deref().and_then(Path::parent).filter(|own| own.join(worlds::FOLDER).is_dir())
        && let Err(error) = go(own)
    {
        say!("Couldn't go to {}: {error}", own.display());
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
}
