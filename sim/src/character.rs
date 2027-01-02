//! What a player is called and looks like, as they chose. It goes with them from world to world, so worlds don't save
//! what they look like, and only what they're called, for their public waypoints: their client says it whenever they come, or
//! change it.

use serde::{Deserialize, Serialize};

/// The most letters in the name of a player, or an animal.
pub const LONGEST_NAME: usize = 16;

/// Something that can be chosen, one of a few.
trait Choice {
    fn name(&self) -> &'static str;
    /// Take the one of this name, if there is one.
    fn pick(&mut self, name: &str);
    /// Take one that's this many further on, around and around.
    fn step(&mut self, by: i32);
}

macro_rules! choices {
    ($($(#[$about:meta])* $kind:ident { $($(#[$one:meta])* $name:ident: $text:literal,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
        pub enum $kind {
            $($(#[$one])* $name,)*
        }

        impl $kind {
            pub const ALL: &[Self] = &[$(Self::$name),*];
        }

        impl Choice for $kind {
            fn name(&self) -> &'static str {
                match self {
                    $(Self::$name => $text,)*
                }
            }

            fn pick(&mut self, name: &str) {
                *self = Self::ALL.iter().copied().find(|c| c.name() == name).unwrap_or(*self);
            }

            fn step(&mut self, by: i32) {
                *self = Self::ALL[(*self as i32 + by).rem_euclid(Self::ALL.len() as i32) as usize];
            }
        }
    )*};
}

choices! {
    Skin {
        Pale: "Pale",
        #[default]
        Light: "Light",
        Tan: "Tan",
        Brown: "Brown",
        Dark: "Dark",
        Deep: "Deep",
    }
    Hair {
        Bald: "None",
        Cropped: "Cropped",
        #[default]
        Short: "Short",
        Tied: "Tied",
        Long: "Long",
    }
    /// Also of the beard.
    HairColor {
        #[default]
        Black: "Black",
        Brown: "Brown",
        Red: "Red",
        Blond: "Blond",
        Gray: "Gray",
        White: "White",
    }
    Beard {
        #[default]
        Shaven: "None",
        Mustache: "Mustache",
        Short: "Short",
        Long: "Long",
    }
    /// Of what's worn under real clothes.
    Dye {
        #[default]
        Gray: "Gray",
        White: "White",
        Ochre: "Ochre",
        Red: "Red",
        Green: "Green",
        Blue: "Blue",
        Brown: "Brown",
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Character {
    /// Empty if they didn't choose one.
    pub name: String,
    pub skin: Skin,
    pub hair: Hair,
    pub hair_color: HairColor,
    pub beard: Beard,
    pub shirt: Dye,
    pub trousers: Dye,
}

/// What can be chosen of a character, besides the name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feature {
    Skin,
    Hair,
    HairColor,
    Beard,
    Shirt,
    Trousers,
}

impl Feature {
    pub const ALL: [Self; 6] = [Self::Skin, Self::Hair, Self::HairColor, Self::Beard, Self::Shirt, Self::Trousers];

    pub fn name(self) -> &'static str {
        match self {
            Self::Skin => "Skin",
            Self::Hair => "Hair",
            Self::HairColor => "Hair color",
            Self::Beard => "Beard",
            Self::Shirt => "Shirt",
            Self::Trousers => "Trousers",
        }
    }
}

impl Character {
    fn feature(&self, feature: Feature) -> &dyn Choice {
        match feature {
            Feature::Skin => &self.skin,
            Feature::Hair => &self.hair,
            Feature::HairColor => &self.hair_color,
            Feature::Beard => &self.beard,
            Feature::Shirt => &self.shirt,
            Feature::Trousers => &self.trousers,
        }
    }

    fn feature_mut(&mut self, feature: Feature) -> &mut dyn Choice {
        match feature {
            Feature::Skin => &mut self.skin,
            Feature::Hair => &mut self.hair,
            Feature::HairColor => &mut self.hair_color,
            Feature::Beard => &mut self.beard,
            Feature::Shirt => &mut self.shirt,
            Feature::Trousers => &mut self.trousers,
        }
    }

    /// What's chosen of this, in a word.
    pub fn shown(&self, feature: Feature) -> &'static str {
        self.feature(feature).name()
    }

    /// Choose by that word. One that isn't known changes nothing.
    pub fn pick(&mut self, feature: Feature, name: &str) {
        self.feature_mut(feature).pick(name);
    }

    /// Choose what's this many further on, around and around.
    pub fn step(&mut self, feature: Feature, by: i32) {
        self.feature_mut(feature).step(by);
    }

    /// Add to the name what can be in one, and fits.
    pub fn type_in(&mut self, text: &str) {
        type_name(&mut self.name, text);
    }

    /// Whether they have a name, which others can know them by.
    pub fn is_named(&self) -> bool {
        !checked_name(&self.name).is_empty()
    }

    /// As it may be in a world, whatever their client says.
    pub(crate) fn checked(&self) -> Self {
        Self { name: checked_name(&self.name), ..*self }
    }
}

/// Add to a name, of a player or an animal, what can be in one, and fits.
pub fn type_name(name: &mut String, text: &str) {
    type_up_to(LONGEST_NAME, name, text);
}

/// Add to something of at most so many letters what can be in it, and fits.
pub(crate) fn type_up_to(longest: usize, typed: &mut String, text: &str) {
    let room = longest.saturating_sub(typed.chars().count());
    typed.extend(text.chars().filter(|&c| fits_name(c)).take(room));
}

/// A name as it may be in a world, whatever a client says.
pub(crate) fn checked_name(name: &str) -> String {
    checked_up_to(LONGEST_NAME, name)
}

/// The same for anything of at most so many letters.
pub(crate) fn checked_up_to(longest: usize, text: &str) -> String {
    let mut checked = String::new();
    type_up_to(longest, &mut checked, text.trim());
    checked.truncate(checked.trim_end().len());
    checked
}

/// Only what there are letters for.
pub(crate) fn fits_name(c: char) -> bool {
    !c.is_control() && c < '\u{100}'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Sim, made};

    #[test]
    fn features_go_around_and_are_known_by_name() {
        for feature in Feature::ALL {
            let mut character = Character::default();
            let mut names = vec![character.shown(feature)];
            loop {
                character.step(feature, 1);
                if character == Character::default() {
                    break;
                }
                names.push(character.shown(feature));
                let mut picked = Character::default();
                picked.pick(feature, character.shown(feature));
                assert_eq!(picked, character);
            }
            assert!(names.len() > 3);
            character.step(feature, -1);
            assert_eq!(Some(&character.shown(feature)), names.last());
            character.pick(feature, "Plaid");
            assert_eq!(Some(&character.shown(feature)), names.last());
        }
    }

    #[test]
    fn names_are_checked() {
        let named = |name: &str| Character { name: name.into(), ..Character::default() }.checked().name;
        assert_eq!(named("  Zoë of the\nNorth "), "Zoë of theNorth");
        assert_eq!(named("雪"), "");
        let is_named = |name: &str| Character { name: name.into(), ..Character::default() }.is_named();
        assert_eq!(["", "  ", " Zoë"].map(is_named), [false, false, true]);
        assert_eq!(named(&"é".repeat(1000)).chars().count(), LONGEST_NAME);
    }

    #[test]
    fn others_see_a_character_that_changes() {
        let mut sim: Sim = made::sim(1, 2);
        let friend = crate::PlayerId(5);
        sim.join(friend);
        let ada = Character { name: "Ada".into(), hair: Hair::Long, ..Character::default() };
        for name in ["Ada", "Ida"] {
            let character = Character { name: name.into(), ..ada.clone() };
            sim.as_player(friend, |sim| sim.act(&Action::Become(character.clone())));
            // As their client is told.
            let told = sim.looks().remove(0).person();
            assert_eq!(told.character, character);
            assert_eq!(sim.entities.me.character, Character::default());
        }
    }
}
