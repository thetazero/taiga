//! What the player marks on the map.

use crate::Sim;
use crate::chat::called;
use crate::players::Person;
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
    /// Whether everyone sees it.
    pub public: bool,
}

/// A public waypoint of someone else.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Theirs {
    /// What they're called.
    pub by: String,
    pub waypoint: Waypoint,
}

/// How many public ones each player can have, unless a server's settings say otherwise.
pub const MOST_PUBLIC: u32 = 10;

/// The most letters in the name of a waypoint.
pub const MAX_NAME: usize = 24;

impl Waypoint {
    pub fn new(at: IVec2) -> Self {
        Self { at, ..Self::default() }
    }

    pub(crate) fn rename(&mut self, name: &str) {
        self.name = name.chars().take(MAX_NAME).collect();
    }
}

/// Those of a player's waypoints that everyone sees. They may have made more public back when they could have more.
fn seen_by_all(waypoints: &[Waypoint], most: u32) -> impl Iterator<Item = &Waypoint> {
    waypoints.iter().filter(|w| w.public).take(most as usize)
}

impl Sim {
    pub fn public_waypoints(&self) -> usize {
        self.entities.me.waypoints.iter().filter(|w| w.public).count()
    }

    pub fn can_have_more_public(&self) -> bool {
        self.public_waypoints() < self.most_public as usize
    }

    pub(crate) fn add_waypoint(&mut self, waypoint: &Waypoint) {
        let mut added = Waypoint { name: String::new(), public: false, ..*waypoint };
        added.rename(&waypoint.name);
        self.entities.me.waypoints.push(added);
    }

    pub(crate) fn set_public(&mut self, i: usize, public: bool) {
        if !public || self.can_have_more_public() {
            self.entities.me.waypoints.get_mut(i).into_iter().for_each(|w| w.public = public);
        }
    }

    /// Those of everyone else that the player sees, with who placed them, also if they aren't here now.
    pub(crate) fn waypoints_of_others<'a>(&'a self) -> Vec<(&'a str, &'a Waypoint)> {
        let mut all: Vec<_> = self.entities.me.others().chain(&self.away).filter(|p| !p.waypoints.is_empty()).collect();
        // They come and go.
        all.sort_unstable_by_key(|p| p.id.0);
        let most = self.most_public;
        let seen = |p: &'a Person| seen_by_all(&p.waypoints, most).map(|w| (called(&p.character), w));
        all.into_iter().flat_map(seen).collect()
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

    #[test]
    fn others_see_who_placed_a_public_one_also_without_a_name() {
        let mut sim = crate::made::sim(1, 1);
        for (id, name) in [(7, "Ida"), (8, "")] {
            let mut person = Person::new(crate::PlayerId(id), sim.entities.me.player.pos);
            person.character.name = name.into();
            let public = Waypoint { public: true, ..Waypoint::new(IVec2::ZERO) };
            person.waypoints = vec![public, Waypoint::new(IVec2::ONE)];
            sim.away.push(person);
        }
        let seen = sim.waypoints_of_others();
        assert_eq!(
            seen.iter().map(|(by, w)| (*by, w.at)).collect::<Vec<_>>(),
            [("Ida", IVec2::ZERO), ("Someone", IVec2::ZERO)]
        );
    }

    #[test]
    fn only_so_many_can_be_public() {
        let mut sim = crate::made::sim(1, 1);
        assert_eq!(sim.most_public, MOST_PUBLIC);
        sim.most_public = 2;
        // They all start as private.
        (0..4).for_each(|x| sim.add_waypoint(&Waypoint { public: true, ..Waypoint::new(IVec2::new(x, 0)) }));
        assert_eq!(sim.public_waypoints(), 0);
        let public = |sim: &Sim| sim.entities.me.waypoints.iter().map(|w| w.public).collect::<Vec<_>>();
        (0..4).for_each(|i| sim.set_public(i, true));
        assert_eq!(public(&sim), [true, true, false, false]);
        sim.set_public(0, false);
        sim.set_public(3, true);
        sim.set_public(9, true);
        assert_eq!(public(&sim), [false, true, false, true]);
        // A server can have fewer from then on.
        assert_eq!(seen_by_all(&sim.entities.me.waypoints, 1).map(|w| w.at.x).collect::<Vec<_>>(), [1]);
        assert_eq!(seen_by_all(&sim.entities.me.waypoints, 0).count(), 0);
    }
}
