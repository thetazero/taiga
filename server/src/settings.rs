//! How a server is run: a small JSON file next to its world, which is read when it starts. What's allowed in the world is in
//! another, that goes with it: see `Rules`.

use crate::ask;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use taiga_say::say;
use taiga_sim::{
    Advancements, LONGEST_PASSWORD, MOST_PUBLIC, Opening, PORT, Rules, fits_password, keep_secret, metrics,
};

/// Not `server.json`: that's where the rules of a world called Server are, on systems where case doesn't matter.
const FILE: &str = "taiga-server.json";

#[derive(PartialEq, Debug, Serialize, Deserialize)]
// What's left out is as it is by default, so files from before there was a setting still work. But what isn't known is
// probably a typo.
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// What others need to join. Without one, anyone can.
    #[serde(deserialize_with = "password")]
    pub password: Option<String>,
    /// The file that says who can, from the folder that this is in. Without one, it's anyone.
    pub whitelist: Option<PathBuf>,
    pub port: u16,
    /// The port to tell how it's doing at.
    pub metrics_port: u16,
    /// The port that `taiga-server animals` and `where` ask at, only from this machine.
    pub ask_port: u16,
    /// How many can play at once. Without one, there's no limit.
    pub max_players: Option<NonZeroUsize>,
    /// How many waypoints that everyone sees each of them can have.
    pub public_waypoints: u32,
    /// The file with the advancements that can be earned, from the folder that this is in. Without one, it's those that come with the
    /// game.
    pub advancements: Option<PathBuf>,
    /// Nobody gets in before this. Without it, it's open at once.
    pub opens: Option<Opening>,
}

/// Have nobody else who uses this computer read this file.
#[cfg(unix)]
fn hide(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let permissions = std::fs::metadata(file)?.permissions();
    if permissions.mode() & 0o077 == 0 {
        return Ok(());
    }
    std::fs::set_permissions(file, PermissionsExt::from_mode(0o600))
}

/// The folders of others can't be read there anyway.
#[cfg(not(unix))]
fn hide(_: &Path) -> std::io::Result<()> {
    Ok(())
}

/// What's wrong with one isn't said with what it is, which would end up in the log.
fn password<'a, D: Deserializer<'a>>(from: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(from).map_err(|_| D::Error::custom("the password has to be in quotes"))
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            password: None,
            whitelist: None,
            port: PORT,
            metrics_port: metrics::PORT,
            ask_port: ask::PORT,
            max_players: None,
            public_waypoints: MOST_PUBLIC,
            advancements: None,
            opens: None,
        }
    }
}

impl Settings {
    /// Where those of a server that runs the world in this file are. A world whose rules would be there can't be run.
    pub fn file(world: &Path) -> Result<PathBuf, String> {
        if Rules::file(world).file_name().is_some_and(|rules| rules.eq_ignore_ascii_case(FILE)) {
            return Err(format!("{} needs another name: {FILE} is for the server's settings", world.display()));
        }
        Ok(world.with_file_name(FILE))
    }

    /// Another file, if the one that runs the world in this file says so.
    pub fn named(file: PathBuf, world: &Path) -> Result<PathBuf, String> {
        let lower = |path: &Path| std::path::absolute(path).map(|path| path.to_string_lossy().to_lowercase());
        if lower(&file).ok() == lower(&Rules::file(world)).ok() {
            return Err(format!(
                "{} is for what's allowed in that world, not for the server's settings",
                file.display()
            ));
        }
        // It would be open to everyone, if they only mistyped it.
        if !file.exists() {
            return Err(format!("there's no {}. Make it, or copy {FILE}", file.display()));
        }
        Ok(file)
    }

    /// Those in this file. If it isn't there, it's written, so that it shows what can be set. Nobody else who uses this computer
    /// may read it, if there's a password in it.
    pub fn load(file: &Path) -> Result<Self, String> {
        let wrong = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
        match std::fs::read_to_string(file) {
            // Some editors on Windows put that at the start.
            Ok(text) => {
                let settings: Self =
                    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| wrong(&error))?;
                if settings.password.is_some()
                    && let Err(error) = hide(file)
                {
                    say!("Others who use this computer may be able to read {}: {error}", file.display());
                }
                Ok(settings)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let settings = Self::default();
                let text = serde_json::to_string_pretty(&settings).expect("it can all be written") + "\n";
                let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
                folder.and_then(|()| keep_secret(file, &text)).map_err(|error| wrong(&error))?;
                Ok(settings)
            }
            Err(error) => Err(wrong(&error)),
        }
    }

    /// With what a container is given instead, if it is. A password that's empty is still one, which is then refused, so that
    /// forgetting it doesn't let everyone in.
    pub fn given(self, password: Option<String>, whitelist: Option<String>) -> Self {
        let whitelist = whitelist.filter(|file| !file.is_empty()).map(PathBuf::from);
        Self { password: password.or(self.password), whitelist: whitelist.or(self.whitelist), ..self }
    }

    /// Where the whitelist is, if the settings are in this file. It's better to know that something's wrong with that or the
    /// password before a new world is made.
    pub fn check(&self, file: &Path) -> Result<Option<PathBuf>, String> {
        if self.password.as_ref().is_some_and(|password| !fits_password(password)) {
            return Err(format!("a password needs 1 to {LONGEST_PASSWORD} letters, digits or the like"));
        }
        let whitelist = self.whitelist.as_ref().map(|whitelist| file.with_file_name("").join(whitelist));
        if let Some(whitelist) = &whitelist {
            std::fs::File::open(whitelist)
                .map_err(|error| format!("couldn't read the whitelist {}: {error}", whitelist.display()))?;
        }
        Ok(whitelist)
    }

    /// The advancements to play with, if the settings are in this file.
    pub fn advancements(&self, file: &Path) -> Result<Advancements, String> {
        let own = self.advancements.as_ref().map(|own| Advancements::load(&file.with_file_name("").join(own)));
        own.unwrap_or_else(|| Ok(Advancements::default()))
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
        let written = std::fs::read_to_string(&file).unwrap();
        for setting in [
            "password",
            "whitelist",
            "port",
            "metrics_port",
            "ask_port",
            "max_players",
            "public_waypoints",
            "advancements",
            "opens",
        ] {
            assert!(written.contains(&format!("\"{setting}\": ")), "{setting}");
        }
        assert_eq!(Settings::load(&file), Ok(Settings::default()));
        std::fs::write(&file, "\u{feff}{\"max_players\": 8}").unwrap();
        assert_eq!(Settings::load(&file), Ok(Settings { max_players: NonZeroUsize::new(8), ..Settings::default() }));
        let time = "2026-12-31T18:00:00Z";
        std::fs::write(&file, format!("{{\"opens\": \"{time}\"}}")).unwrap();
        assert_eq!(Settings::load(&file), Ok(Settings { opens: Opening::parse(time), ..Settings::default() }));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_read_the_password() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("taiga-server-hidden-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(FILE);
        let mode = || std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        Settings::load(&file).unwrap();
        assert_eq!(mode(), 0o600);
        // As it was written before there were passwords in it.
        std::fs::write(&file, r#"{"password": "owl"}"#).unwrap();
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o644)).unwrap();
        Settings::load(&file).unwrap();
        assert_eq!(mode(), 0o600);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn another_file_has_to_be_there_and_not_be_the_rules() {
        let folder = std::env::temp_dir().join(format!("taiga-server-named-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let world = folder.join("Ours.taiga");
        for name in ["Ours.json", "ours.json", "other.json"] {
            std::fs::write(folder.join(name), "{}").unwrap();
        }
        let named = |name: &str| Settings::named(folder.join(name), &world);
        assert!(["Ours.json", "ours.json", "typo.json"].iter().all(|name| named(name).is_err()));
        assert_eq!(named("other.json"), Ok(folder.join("other.json")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_world_cannot_have_its_rules_where_the_settings_are() {
        for world in ["saves/taiga-server.taiga", "Taiga-Server.taiga"] {
            assert!(Settings::file(Path::new(world)).is_err(), "{world}");
        }
    }

    #[test]
    fn a_container_can_be_given_a_password_and_a_whitelist() {
        let settings = |password: Option<&str>, whitelist: Option<&str>| Settings {
            password: password.map(String::from),
            whitelist: whitelist.map(PathBuf::from),
            ..Settings::default()
        };
        let given = |password: Option<&str>, whitelist: Option<&str>| {
            settings(Some("owl"), Some("a.txt")).given(password.map(String::from), whitelist.map(String::from))
        };
        assert_eq!(given(None, None), settings(Some("owl"), Some("a.txt")));
        assert_eq!(given(Some("elk"), Some("b.txt")), settings(Some("elk"), Some("b.txt")));
        assert_eq!(given(None, Some("")), settings(Some("owl"), Some("a.txt")));
        assert!(given(Some(""), None).check(Path::new("taiga-server.json")).is_err());
    }

    #[test]
    fn a_whitelist_is_next_to_the_settings() {
        let folder = std::env::temp_dir().join(format!("taiga-server-whitelist-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, whitelist) = (folder.join(FILE), folder.join("friends.txt"));
        let check = |name: &Path| Settings { whitelist: Some(name.into()), ..Settings::default() }.check(&file);
        assert!(check(Path::new("friends.txt")).is_err());
        std::fs::write(&whitelist, "").unwrap();
        assert_eq!(check(Path::new("friends.txt")), Ok(Some(whitelist.clone())));
        assert_eq!(check(&whitelist), Ok(Some(whitelist)));
        assert_eq!(Settings::default().check(&file), Ok(None));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn advancements_are_next_to_the_settings_or_those_of_the_game() {
        let folder = std::env::temp_dir().join(format!("taiga-server-advancements-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let own = |name: &str| Settings { advancements: Some(name.into()), ..Settings::default() };
        let read = |settings: &Settings| settings.advancements(&folder.join(FILE));
        assert_eq!(read(&Settings::default()), Ok(Advancements::default()));
        std::fs::write(folder.join("none.json"), r#"{"lines": []}"#).unwrap();
        std::fs::write(folder.join("wrong.json"), "{}").unwrap();
        assert!(read(&own("none.json")).unwrap().lines().is_empty());
        assert!(["wrong.json", "typo.json"].iter().all(|name| read(&own(name)).unwrap_err().contains(name)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn settings_that_make_no_sense_are_refused() {
        let read = |text: &str| serde_json::from_str::<Settings>(text);
        let error = read(r#"{"password": 12345678}"#).unwrap_err().to_string();
        assert!(error.contains("in quotes") && !error.contains("12345678"), "{error}");
        assert_eq!(read(r#"{"password": "owl"}"#).unwrap().password.as_deref(), Some("owl"));
        assert_eq!(read("{}").unwrap(), Settings::default());
        for wrong in [
            "",
            r#"{"max_players": 0}"#,
            r#"{"max_players": "8"}"#,
            r#"{"max_player": 8}"#,
            r#"{"public_waypoints": -1}"#,
            r#"{"opens": "18:00"}"#,
            r#"{"port": 70000}"#,
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
