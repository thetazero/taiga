//! What the player can set in the menu. It's the same for all worlds.

use crate::far;
use std::cmp::Reverse;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::{Path, PathBuf};
use taiga_sim::character::Feature;
use taiga_sim::{Character, PlayerId, UNNAMED, kept};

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

    /// What's in this file. If it isn't there yet, it's what was set last in one of these folders, where earlier versions
    /// kept it. That's then in this file too, so that it no longer matters what's there.
    pub fn load(file: &Path, earlier: &[PathBuf]) -> Self {
        if file.exists() {
            return Self::read(file).unwrap_or_default();
        }
        let Some(settings) = last(earlier, FILE, Self::read) else { return Self::default() };
        if let Err(error) = settings.save(file) {
            eprintln!("Couldn't save the settings: {error}");
        }
        settings
    }

    /// What isn't in the file, or makes no sense, is as it is by default. None if nothing in it does.
    fn read(file: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut settings = None;
        for line in text.lines() {
            let Some((name, value)) = line.split_once(": ") else { continue };
            let setting = Setting::ALL.into_iter().find(|s| s.name() == name);
            if let (Some(setting), Ok(value)) = (setting, value.trim().parse::<i32>()) {
                settings.get_or_insert_with(Self::default).set(setting, value as f32);
            }
        }
        settings
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        let lines = Setting::ALL.map(|s| format!("{}: {}\n", s.name(), self.get(s)));
        std::fs::write(file, lines.concat())
    }
}

/// What's in the file of this name that was changed last, of those in these folders that make sense.
fn last<T>(folders: &[PathBuf], name: &str, read: impl Fn(&Path) -> Option<T>) -> Option<T> {
    let mut files: Vec<_> = folders.iter().map(|folder| folder.join(name)).collect();
    files.sort_by_key(|file| Reverse(file.metadata().and_then(|about| about.modified()).ok()));
    files.iter().find_map(|file| read(file))
}

/// Who the player is, what they look like, and which world elsewhere they were in last.
#[derive(Clone, PartialEq, Debug)]
pub struct Identity {
    /// Their things are found by this, so nobody else may have the same.
    pub player: PlayerId,
    pub address: String,
    /// None until they've made one.
    pub character: Option<Character>,
}

impl Identity {
    /// Who plays on this computer, whichever version it is and wherever it's unpacked. If that isn't known yet, it's
    /// whoever played last in one of these folders, where earlier versions kept it, or else someone new.
    pub fn load(earlier: &[PathBuf]) -> Self {
        Self::load_from(&identity_file(), earlier)
    }

    fn load_from(file: &Path, earlier: &[PathBuf]) -> Self {
        let new = || PlayerId(RandomState::new().hash_one(0).max(1));
        let someone_new = || Self { player: new(), address: String::new(), character: None };
        Self::read(file).or_else(|| last(earlier, IDENTITY_FILE, Self::read)).unwrap_or_else(someone_new)
    }

    /// Nobody, if the file isn't there or doesn't say.
    fn read(file: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let find = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "));
        let player = u64::from_str_radix(find("Player")?.trim(), 16).ok().map(PlayerId)?;
        let character = find("Name").map(|name| {
            let mut character = Character::default();
            character.type_in(name.trim());
            for feature in Feature::ALL {
                character.pick(feature, find(feature.name()).unwrap_or_default().trim());
            }
            character
        });
        let address = find("Address").unwrap_or_default().trim().into();
        (player != UNNAMED).then_some(Self { player, address, character })
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&identity_file())
    }

    fn save_to(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // All at once, as there's no other copy: with half a file, they'd be someone new.
        let mut text = format!("Player: {:016x}\nAddress: {}\n", self.player.0, self.address);
        if let Some(character) = &self.character {
            text += &format!("Name: {}\n", character.name);
            Feature::ALL.iter().for_each(|&f| text += &format!("{}: {}\n", f.name(), character.shown(f)));
        }
        let unfinished = file.with_extension("new");
        std::fs::write(&unfinished, text)?;
        std::fs::rename(unfinished, file)
    }
}

/// Someone who looks like nobody in particular, for the player to go on from.
pub fn new_look(character: &mut Character) {
    for feature in Feature::ALL {
        let random = RandomState::new().hash_one(0);
        character.step(feature, (random % 1000) as i32);
    }
}

/// In the game's own folder only if there's no better place.
fn identity_file() -> PathBuf {
    kept::folder().unwrap_or_default().join(IDENTITY_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_known_again_in_any_folder() {
        let folder = std::env::temp_dir().join(format!("taiga-player-{}", std::process::id()));
        // Neither is there yet.
        let file = folder.join("kept/player.txt");
        let earlier = [folder.join("0.4.0")];
        let new = Identity::load_from(&file, &[]);
        assert!(new.player != UNNAMED && new.player != Identity::load_from(&file, &earlier).player);

        // From an earlier version, they go on as who they were, and then don't need that file anymore.
        let old = Identity { player: PlayerId(7), address: "192.168.1.5".into(), character: None };
        old.save_to(&earlier[0].join(IDENTITY_FILE)).unwrap();
        let identity = Identity::load_from(&file, &earlier);
        assert_eq!(identity, old);
        identity.save_to(&file).unwrap();
        assert_eq!(Identity::load_from(&file, &[]), old);

        // A file that's left somewhere doesn't make them someone else.
        new.save_to(&earlier[0].join(IDENTITY_FILE)).unwrap();
        assert_eq!(Identity::load_from(&file, &earlier), old);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_character_is_kept() {
        let folder = std::env::temp_dir().join(format!("taiga-character-{}", std::process::id()));
        let file = folder.join("player.txt");
        let mut character = Character::default();
        character.type_in("Zoë: 2");
        Feature::ALL.into_iter().for_each(|feature| character.step(feature, 2));
        // Also without a name, or they'd be asked again.
        for character in [character, Character::default()] {
            let identity = Identity { player: PlayerId(7), address: String::new(), character: Some(character) };
            identity.save_to(&file).unwrap();
            assert_eq!(Identity::load_from(&file, &[]), identity);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn they_are_kept() {
        let file = std::env::temp_dir().join(format!("taiga-settings-{}.txt", std::process::id()));
        assert_eq!(Settings::load(&file, &[]), Settings::default());
        let mut settings = Settings::default();
        Setting::ALL.into_iter().for_each(|s| settings.set_part(s, if s.is_switch() { 1.0 } else { 0.3 }));
        assert_ne!(settings, Settings::default());
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file, &[]), settings);
        std::fs::write(&file, "Volume: 1000000000\nField of view: wide\nnonsense").unwrap();
        assert_eq!(Settings::load(&file, &[]), Settings::default());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn they_are_those_of_the_version_before() {
        let folder = std::env::temp_dir().join(format!("taiga-settings-before-{}", std::process::id()));
        let earlier = ["0.3.0", "0.4.0", "0.5.0"].map(|version| folder.join(version));
        let with_volume = |volume| {
            let mut settings = Settings::default();
            settings.set(Setting::Volume, volume);
            settings
        };
        for (i, (version, volume)) in earlier.iter().zip([20.0, 40.0, 60.0]).enumerate() {
            std::fs::create_dir_all(version).unwrap();
            let file = version.join(FILE);
            with_volume(volume).save(&file).unwrap();
            if i == 2 {
                std::fs::write(&file, "of another program").unwrap();
            }
            let changed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 * (i as u64 + 1));
            std::fs::File::options().write(true).open(&file).unwrap().set_modified(changed).unwrap();
        }
        let file = folder.join(FILE);
        assert_eq!(Settings::load(&file, &earlier), with_volume(40.0));
        // From then on, only the new file counts.
        with_volume(80.0).save(&earlier[0].join(FILE)).unwrap();
        assert_eq!(Settings::load(&file, &earlier), with_volume(40.0));
        std::fs::remove_dir_all(folder).unwrap();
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
