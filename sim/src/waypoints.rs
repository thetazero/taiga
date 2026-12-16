//! What the player marks on the map.

use glam::IVec2;
use serde::{Deserialize, Serialize};

/// What a waypoint looks like.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Sign {
    #[default]
    Pin,
    House,
    Fire,
    Tree,
    Berries,
    Fish,
    Paw,
    Mountain,
}

impl Sign {
    pub const ALL: [Sign; 8] =
        [Sign::Pin, Sign::House, Sign::Fire, Sign::Tree, Sign::Berries, Sign::Fish, Sign::Paw, Sign::Mountain];

    pub fn name(self) -> &'static str {
        match self {
            Sign::Pin => "pin",
            Sign::House => "house",
            Sign::Fire => "fire",
            Sign::Tree => "tree",
            Sign::Berries => "berries",
            Sign::Fish => "fish",
            Sign::Paw => "paw",
            Sign::Mountain => "mountain",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Waypoint {
    /// Along x and z.
    pub at: IVec2,
    pub sign: Sign,
    /// May be empty.
    pub name: String,
}

/// The most letters in the name of a waypoint.
pub const MAX_NAME: usize = 24;

impl Waypoint {
    pub fn new(at: IVec2) -> Self {
        Self { at, ..Self::default() }
    }

    pub(crate) fn rename(&mut self, name: &str) {
        self.name = name.chars().take(MAX_NAME).collect();
    }

    /// As in an old save, or from before waypoints had signs and names, just where it is.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(4, ' ');
        let mut number = || parts.next()?.parse().ok();
        let at = IVec2::new(number()?, number()?);
        let sign = parts.next().and_then(Sign::named).unwrap_or_default();
        Some(Self { at, sign, name: parts.next().unwrap_or_default().trim().into() })
    }
}

impl std::fmt::Display for Waypoint {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} {} {}", self.at.x, self.at.y, self.sign.name())?;
        match self.name.trim() {
            "" => Ok(()),
            name => write!(f, " {name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_only_so_long() {
        let mut waypoint = Waypoint::new(IVec2::ZERO);
        for (name, kept) in [("Camp", 4), (&"é".repeat(1000), MAX_NAME)] {
            waypoint.rename(name);
            assert_eq!(waypoint.name.chars().count(), kept);
        }
    }
}
