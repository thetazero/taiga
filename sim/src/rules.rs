//! What's allowed in a world. It's picked when that's made, and changed in a small JSON file next to it, which goes before
//! what's in the save. That one only says what a world without such a file goes by.

use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
// Better to say so than to go by something else than what was meant.
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// Whether anyone can spectate.
    pub cheats: bool,
    /// Whether whoever dies is out for a while: see `hardcore`.
    pub hardcore: bool,
    /// Whether there are `advancements`. Files from before this rule leave it out.
    #[serde(default)]
    pub advancements: bool,
}

impl Rules {
    /// Where those of the world in this file are.
    pub fn file(world: &Path) -> PathBuf {
        world.with_extension("json")
    }

    /// Those of the world in this file, if they're there.
    pub fn read(world: &Path) -> Result<Option<Self>, String> {
        let file = Self::file(world);
        let wrong = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
        match std::fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).map(Some).map_err(|error| wrong(&error)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(wrong(&error)),
        }
    }

    /// Have those of the world in this file be these.
    pub fn write(&self, world: &Path) -> Result<(), String> {
        let file = Self::file(world);
        let text = serde_json::to_string_pretty(self).expect("it's only switches") + "\n";
        let folder = file.parent().expect("it's in a folder");
        let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&file, text));
        written.map_err(|error| format!("{}: {error}", file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_read_as_they_were_written_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("taiga-rules-{}", std::process::id()));
        let world = folder.join("v1.2.taiga");
        assert_eq!(Rules::read(&world), Ok(None));
        let rules = Rules { cheats: true, hardcore: false, advancements: true };
        rules.write(&world).unwrap();
        assert_eq!(Rules::read(&world), Ok(Some(rules)));
        let file = folder.join("v1.2.json");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "{\n  \"cheats\": true,\n  \"hardcore\": false,\n  \"advancements\": true\n}\n"
        );
        std::fs::write(&file, r#"{"cheats": true, "hardcore": false}"#).unwrap();
        assert_eq!(Rules::read(&world), Ok(Some(Rules { advancements: false, ..rules })));
        for wrong in ["", r#"{"cheats": true}"#, r#"{"cheats": "yes", "hardcore": false}"#, r#"{"cheat": true}"#] {
            std::fs::write(&file, wrong).unwrap();
            assert!(Rules::read(&world).unwrap_err().contains("v1.2.json"), "{wrong}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
