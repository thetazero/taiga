//! How a server is run: a small JSON file next to its world, which is read when it starts. What's allowed in the world is in
//! another, that goes with it: see `Rules`.

use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use taiga_sim::{Opening, Rules};

/// Not `server.json`: that's where the rules of a world called Server are, on systems where case doesn't matter.
const FILE: &str = "taiga-server.json";

#[derive(PartialEq, Debug, Default, Serialize, Deserialize)]
// What's left out is as it is by default, so files from before there was a setting still work. But what isn't known is
// probably a typo.
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// How many can play at once. Without one, there's no limit.
    pub max_players: Option<NonZeroUsize>,
    /// Nobody gets in before this. Without it, it's open at once.
    pub opens: Option<Opening>,
}

impl Settings {
    /// Where those of a server that runs the world in this file are. A world whose rules would be there can't be run.
    pub fn file(world: &Path) -> Result<PathBuf, String> {
        if Rules::file(world).file_name().is_some_and(|rules| rules.eq_ignore_ascii_case(FILE)) {
            return Err(format!("{} needs another name: {FILE} is for the server's settings", world.display()));
        }
        Ok(world.with_file_name(FILE))
    }

    /// Those in this file. If it isn't there, it's written, so that it shows what can be set.
    pub fn load(file: &Path) -> Result<Self, String> {
        let wrong = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
        match std::fs::read_to_string(file) {
            // Some editors on Windows put that at the start.
            Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| wrong(&error)),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let settings = Self::default();
                let text = serde_json::to_string_pretty(&settings).expect("it can all be written") + "\n";
                let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
                folder.and_then(|()| std::fs::write(file, text)).map_err(|error| wrong(&error))?;
                Ok(settings)
            }
            Err(error) => Err(wrong(&error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_written_once_and_then_read() {
        let folder = std::env::temp_dir().join(format!("taiga-server-settings-{}", std::process::id()));
        let file = Settings::file(&folder.join("Server.taiga")).unwrap();
        assert_eq!(Settings::load(&file), Ok(Settings::default()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\n  \"max_players\": null,\n  \"opens\": null\n}\n");
        assert_eq!(Settings::load(&file), Ok(Settings::default()));
        std::fs::write(&file, "\u{feff}{\"max_players\": 8}").unwrap();
        assert_eq!(Settings::load(&file), Ok(Settings { max_players: NonZeroUsize::new(8), opens: None }));
        let time = "2026-12-31T18:00:00Z";
        std::fs::write(&file, format!("{{\"opens\": \"{time}\"}}")).unwrap();
        assert_eq!(Settings::load(&file), Ok(Settings { max_players: None, opens: Opening::parse(time) }));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_world_cannot_have_its_rules_where_the_settings_are() {
        for world in ["saves/taiga-server.taiga", "Taiga-Server.taiga"] {
            assert!(Settings::file(Path::new(world)).is_err(), "{world}");
        }
    }

    #[test]
    fn settings_that_make_no_sense_are_refused() {
        let read = |text: &str| serde_json::from_str::<Settings>(text);
        assert_eq!(read("{}").unwrap(), Settings::default());
        for wrong in
            ["", r#"{"max_players": 0}"#, r#"{"max_players": "8"}"#, r#"{"max_player": 8}"#, r#"{"opens": "18:00"}"#]
        {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
