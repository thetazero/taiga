//! What the player can set in the menu. It's the same for all worlds.

use crate::far;
use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::{Path, PathBuf};
use taiga_sim::{PlayerId, UNNAMED};

pub const FILE: &str = "settings.txt";
const IDENTITY_FILE: &str = "player.txt";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setting {
    Volume,
    Mouse,
    ViewDistance,
    FieldOfView,
    /// On or off.
    LowGraphics,
}

/// What a setting can be.
struct Range {
    least: i32,
    most: i32,
    step: i32,
    default: i32,
}

impl Setting {
    pub const ALL: [Self; 5] = [Self::Volume, Self::Mouse, Self::ViewDistance, Self::FieldOfView, Self::LowGraphics];

    pub fn name(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Mouse => "Mouse sensitivity",
            Self::ViewDistance => "View distance",
            Self::FieldOfView => "Field of view",
            Self::LowGraphics => "Low graphics",
        }
    }

    /// Whether it's only on or off.
    pub fn is_switch(self) -> bool {
        self == Self::LowGraphics
    }

    fn range(self) -> Range {
        let range = |least, most, step, default| Range { least, most, step, default };
        match self {
            // Percent.
            Self::Volume => range(0, 100, 5, 100),
            Self::Mouse => range(10, 300, 10, 100),
            // Blocks.
            Self::ViewDistance => range(512, far::MAX_DISTANCE as i32, 256, far::MAX_DISTANCE as i32),
            // Degrees, up and down.
            Self::FieldOfView => range(50, 110, 5, 70),
            Self::LowGraphics => range(0, 1, 1, 0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings([i32; Setting::ALL.len()]);

impl Default for Settings {
    fn default() -> Self {
        Self(Setting::ALL.map(|setting| setting.range().default))
    }
}

impl Settings {
    fn get(&self, setting: Setting) -> i32 {
        self.0[setting as usize]
    }

    /// To the nearest that it can be.
    pub fn set(&mut self, setting: Setting, value: f32) {
        let Range { least, most, step, .. } = setting.range();
        let steps = ((value - least as f32) / step as f32).round() as i32;
        self.0[setting as usize] = steps.saturating_mul(step).saturating_add(least).clamp(least, most);
    }

    /// One step up or down.
    pub fn step(&mut self, setting: Setting, by: i32) {
        self.set(setting, (self.get(setting) + by * setting.range().step) as f32);
    }

    /// How far along its slider it is, 0 to 1.
    pub fn part(&self, setting: Setting) -> f32 {
        let Range { least, most, .. } = setting.range();
        (self.get(setting) - least) as f32 / (most - least) as f32
    }

    pub fn set_part(&mut self, setting: Setting, part: f32) {
        let Range { least, most, .. } = setting.range();
        self.set(setting, least as f32 + part * (most - least) as f32);
    }

    /// From off to on, or back.
    pub fn switch(&mut self, setting: Setting) {
        self.set_part(setting, 1.0 - self.part(setting));
    }

    pub fn shown(&self, setting: Setting) -> String {
        if setting.is_switch() {
            return if self.get(setting) == 0 { "Off" } else { "On" }.into();
        }
        let unit = match setting {
            Setting::Volume | Setting::Mouse => "%",
            _ => "",
        };
        format!("{}{unit}", self.get(setting))
    }

    /// How loud everything is, 0 to 1. It's squared, because that's about how it's heard.
    pub fn volume(&self) -> f32 {
        (self.get(Setting::Volume) as f32 / 100.0).powi(2)
    }

    /// How much more than normal the view turns.
    pub fn mouse(&self) -> f32 {
        self.get(Setting::Mouse) as f32 / 100.0
    }

    /// In blocks.
    pub fn view_distance(&self) -> f32 {
        self.get(Setting::ViewDistance) as f32
    }

    /// In degrees.
    pub fn field_of_view(&self) -> f32 {
        self.get(Setting::FieldOfView) as f32
    }

    pub fn low_graphics(&self) -> bool {
        self.get(Setting::LowGraphics) != 0
    }

    /// What isn't in the file, or makes no sense, is as it is by default.
    pub fn load(file: &Path) -> Self {
        let mut settings = Self::default();
        for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
            let Some((name, value)) = line.split_once(": ") else { continue };
            let setting = Setting::ALL.into_iter().find(|s| s.name() == name);
            if let (Some(setting), Ok(value)) = (setting, value.trim().parse::<i32>()) {
                settings.set(setting, value as f32);
            }
        }
        settings
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        let lines = Setting::ALL.map(|s| format!("{}: {}\n", s.name(), self.get(s)));
        std::fs::write(file, lines.concat())
    }
}

/// Who the player is, and which world elsewhere they were in last.
#[derive(Clone, PartialEq, Debug)]
pub struct Identity {
    /// Their things are found by this, so nobody else may have the same.
    pub player: PlayerId,
    pub address: String,
}

impl Identity {
    /// Who plays on this computer, whichever version it is and wherever it's unpacked. If that isn't known yet, it's
    /// whoever played in this folder, where earlier versions kept it, or else someone new.
    pub fn load() -> Self {
        Self::load_from(&identity_file(), Path::new(IDENTITY_FILE))
    }

    fn load_from(file: &Path, earlier: &Path) -> Self {
        let new = || PlayerId(RandomState::new().hash_one(0).max(1));
        let someone_new = || Self { player: new(), address: String::new() };
        Self::read(file).or_else(|| Self::read(earlier)).unwrap_or_else(someone_new)
    }

    /// Nobody, if the file isn't there or doesn't say.
    fn read(file: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let find = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "));
        let player = u64::from_str_radix(find("Player")?.trim(), 16).ok().map(PlayerId)?;
        (player != UNNAMED).then(|| Self { player, address: find("Address").unwrap_or_default().trim().into() })
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&identity_file())
    }

    fn save_to(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // All at once, as there's no other copy: with half a file, they'd be someone new.
        let unfinished = file.with_extension("new");
        std::fs::write(&unfinished, format!("Player: {:016x}\nAddress: {}\n", self.player.0, self.address))?;
        std::fs::rename(unfinished, file)
    }
}

/// In the game's own folder only if there's no better place.
fn identity_file() -> PathBuf {
    let folder = kept_folder(std::env::consts::OS, |name| std::env::var_os(name));
    folder.unwrap_or_default().join(IDENTITY_FILE)
}

/// Where this system keeps what belongs to whoever uses it, and not to one copy of a program.
fn kept_folder(system: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_known_again_in_any_folder() {
        let folder = std::env::temp_dir().join(format!("taiga-player-{}", std::process::id()));
        // Neither is there yet.
        let file = folder.join("kept/player.txt");
        let [earlier, none] = ["0.4.0/player.txt", "0.6.0/player.txt"].map(|file| folder.join(file));
        let new = Identity::load_from(&file, &none);
        assert!(new.player != UNNAMED && new.player != Identity::load_from(&file, &none).player);

        // From an earlier version, they go on as who they were, and then don't need that file anymore.
        let old = Identity { player: PlayerId(7), address: "192.168.1.5".into() };
        old.save_to(&earlier).unwrap();
        let identity = Identity::load_from(&file, &earlier);
        assert_eq!(identity, old);
        identity.save_to(&file).unwrap();
        assert_eq!(Identity::load_from(&file, &none), old);

        // A file that's left somewhere doesn't make them someone else.
        new.save_to(&earlier).unwrap();
        assert_eq!(Identity::load_from(&file, &earlier), old);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn who_they_are_is_kept_outside_of_the_game() {
        let folder = |system, vars: &[(&str, &str)]| {
            let var = |name: &str| vars.iter().find(|(n, _)| *n == name).map(|(_, value)| value.into());
            kept_folder(system, var)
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

    #[test]
    fn they_are_kept() {
        let file = std::env::temp_dir().join(format!("taiga-settings-{}.txt", std::process::id()));
        assert_eq!(Settings::load(&file), Settings::default());
        let mut settings = Settings::default();
        Setting::ALL.into_iter().for_each(|s| settings.set_part(s, if s.is_switch() { 1.0 } else { 0.3 }));
        assert_ne!(settings, Settings::default());
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), settings);
        std::fs::write(&file, "Volume: 1000000000\nField of view: wide\nnonsense").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn they_stay_in_range() {
        for setting in Setting::ALL {
            let mut settings = Settings::default();
            for (by, end) in [(-1, 0.0), (1, 1.0)] {
                (0..100).for_each(|_| settings.step(setting, by));
                assert_eq!(settings.part(setting), end);
            }
            let Range { least, default, step, .. } = setting.range();
            assert_eq!((default - least) % step, 0);
        }
    }
}
