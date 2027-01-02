//! What the player can set in the menu. It's the same for all worlds.

use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::{Path, PathBuf};
use taiga_say::say;
use taiga_sim::character::Feature;
use taiga_sim::{Character, Key, Me, PlayerId, UNNAMED, kept};

pub const FILE: &str = "settings.txt";
const IDENTITY_FILE: &str = "player.txt";
/// Next to that, as older versions would leave it out when they write that one.
const KEY_FILE: &str = "player.key";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setting {
    Volume,
    Mouse,
    ViewDistance,
    FieldOfView,
    /// How much the view moves as the player runs and lands.
    ViewMovement,
    /// On or off.
    LowGraphics,
    /// The same: which waypoints are on the map.
    YourWaypoints,
    OthersWaypoints,
    /// Whether the map is a torus, as the world is, rather than flat.
    Torus,
}

/// What a setting can be.
struct Range {
    least: i32,
    most: i32,
    step: i32,
    default: i32,
}

impl Setting {
    pub const ALL: [Self; 9] = [
        Self::Volume,
        Self::Mouse,
        Self::ViewDistance,
        Self::FieldOfView,
        Self::ViewMovement,
        Self::LowGraphics,
        Self::YourWaypoints,
        Self::OthersWaypoints,
        Self::Torus,
    ];
    /// Those that are set on the map, rather than in the menu.
    pub const ON_MAP: [Self; 3] = [Self::YourWaypoints, Self::OthersWaypoints, Self::Torus];

    pub fn name(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Mouse => "Mouse sensitivity",
            Self::ViewDistance => "View distance",
            Self::FieldOfView => "Field of view",
            Self::ViewMovement => "View movement",
            Self::LowGraphics => "Low graphics",
            Self::YourWaypoints => "Your waypoints",
            Self::OthersWaypoints => "Others' waypoints",
            Self::Torus => "Torus",
        }
    }

    /// Whether it's only on or off.
    pub fn is_switch(self) -> bool {
        self == Self::LowGraphics || Self::ON_MAP.contains(&self)
    }

    /// Those in the menu.
    pub fn in_menu() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|setting| !Self::ON_MAP.contains(setting))
    }

    fn range(self) -> Range {
        let range = |least, most, step, default| Range { least, most, step, default };
        match self {
            // Percent.
            Self::Volume => range(0, 100, 5, 100),
            Self::ViewMovement => range(0, 100, 10, 100),
            Self::Mouse => range(10, 300, 10, 100),
            // Blocks.
            Self::ViewDistance => range(512, taiga_sim::FAR_VIEW, 256, taiga_sim::FAR_VIEW),
            // Degrees, up and down.
            Self::FieldOfView => range(50, 110, 5, 70),
            Self::LowGraphics | Self::Torus => range(0, 1, 1, 0),
            Self::YourWaypoints | Self::OthersWaypoints => range(0, 1, 1, 1),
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
            Setting::Volume | Setting::Mouse | Setting::ViewMovement => "%",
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

    /// 0 to 1.
    pub fn view_movement(&self) -> f32 {
        self.part(Setting::ViewMovement)
    }

    pub fn low_graphics(&self) -> bool {
        self.is_on(Setting::LowGraphics)
    }

    pub fn is_on(&self, switch: Setting) -> bool {
        self.get(switch) != 0
    }

    /// What's in this file, or by default, if it isn't there yet.
    pub fn load(file: &Path) -> Self {
        Self::read(file).unwrap_or_default()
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

/// Who the player is, what they look like, and which world elsewhere they were in last.
#[derive(Clone, PartialEq, Debug)]
pub struct Identity {
    /// Their things are found by its ID, so nobody else may have the same.
    pub key: Key,
    /// What their things were found by before there were keys. Older versions still go by it.
    pub was: PlayerId,
    pub address: String,
    /// None until they've made one.
    pub character: Option<Character>,
    /// Where that's kept, with the key beside it.
    pub file: PathBuf,
}

impl Identity {
    /// Who plays on this computer, whichever version it is and wherever it's unpacked. If that isn't known yet, it's
    /// someone new.
    pub fn load() -> Self {
        Self::load_from(&identity_file())
    }

    fn load_from(file: &Path) -> Self {
        let key = Key::load(&file.with_file_name(KEY_FILE)).unwrap_or_else(|error| {
            // Saving won't work then, so they won't be anyone else in a world.
            say!("Couldn't load who you are: {error}");
            Key::new().expect("the system has random numbers")
        });
        let new = || PlayerId(RandomState::new().hash_one(0).max(1).into());
        Self::read(file, key.clone()).unwrap_or_else(|| Self {
            key,
            was: new(),
            address: String::new(),
            character: None,
            file: file.into(),
        })
    }

    pub fn me(&self) -> Me {
        Me { id: self.key.id(), was: self.was }
    }

    /// Nobody, if the file isn't there or doesn't say.
    fn read(file: &Path, key: Key) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let find = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(": "));
        let was = u64::from_str_radix(find("Player")?.trim(), 16).ok().map(|was| PlayerId(was.into()))?;
        let character = find("Name").map(|name| {
            let mut character = Character::default();
            character.type_in(name.trim());
            for feature in Feature::ALL {
                character.pick(feature, find(feature.name()).unwrap_or_default().trim());
            }
            character
        });
        let address = find("Address").unwrap_or_default().trim().into();
        (was != UNNAMED).then_some(Self { key, was, address, character, file: file.into() })
    }

    /// What others can know them by. Only once it's saved, or they'd be someone else the next time.
    pub fn id_to_share(&self) -> io::Result<PlayerId> {
        self.id_once_saved(&self.file)
    }

    fn id_once_saved(&self, file: &Path) -> io::Result<PlayerId> {
        self.save_to(file).map(|()| self.key.id())
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&self.file)
    }

    fn save_to(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        self.key.save(&file.with_file_name(KEY_FILE))?;
        // All at once, as there's no other copy: with half a file, they'd be someone new.
        let mut text = format!("Player: {}\nAddress: {}\n", self.was, self.address);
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
    fn players_are_known_again() {
        let folder = std::env::temp_dir().join(format!("taiga-player-{}", std::process::id()));
        let file = folder.join("kept/player.txt");
        // It isn't there yet.
        let new = Identity::load_from(&file);
        let other = Identity::load_from(&file);
        assert!(new.was != UNNAMED && new.was != other.was && new.key != other.key);
        let known = Identity { address: "192.168.1.5".into(), ..new };
        known.save_to(&file).unwrap();
        assert_eq!(Identity::load_from(&file), known);
        // Whoever played before there were keys gets one, and keeps their number.
        std::fs::remove_file(folder.join("kept/player.key")).unwrap();
        let old = Identity::load_from(&file);
        assert!(old.was == known.was && old.key != known.key);
        // A key that can't be read isn't replaced by another.
        std::fs::write(folder.join("kept/player.key"), "nonsense").unwrap();
        assert!(Identity::load_from(&file).save_to(&file).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_shared_id_is_still_theirs_the_next_time() {
        let folder = std::env::temp_dir().join(format!("taiga-shared-{}", std::process::id()));
        let file = folder.join("player.txt");
        // Also for someone who played before there were keys.
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&file, "Player: 0000000000000007\nAddress: \n").unwrap();
        let id = Identity::load_from(&file).id_once_saved(&file).unwrap();
        assert_eq!(Identity::load_from(&file).key.id(), id);
        // One that can't be kept isn't told.
        std::fs::write(folder.join("player.key"), "nonsense").unwrap();
        assert!(Identity::load_from(&file).id_once_saved(&file).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_character_is_kept() {
        let folder = std::env::temp_dir().join(format!("taiga-character-{}", std::process::id()));
        let file = folder.join("player.txt");
        let mut character = Character::default();
        character.type_in("Zoë: 2");
        Feature::ALL.into_iter().for_each(|feature| character.step(feature, 2));
        let key = Key::from_secret([7; 32]);
        // Also without a name, or they'd be asked again.
        for character in [character, Character::default()] {
            let identity = Identity {
                key: key.clone(),
                was: PlayerId(7),
                address: String::new(),
                character: Some(character),
                file: file.clone(),
            };
            identity.save_to(&file).unwrap();
            assert_eq!(Identity::load_from(&file), identity);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn they_are_kept() {
        let file = std::env::temp_dir().join(format!("taiga-settings-{}.txt", std::process::id()));
        assert_eq!(Settings::load(&file), Settings::default());
        let mut settings = Settings::default();
        Setting::ALL
            .into_iter()
            .for_each(|s| if s.is_switch() { settings.switch(s) } else { settings.set_part(s, 0.3) });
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
