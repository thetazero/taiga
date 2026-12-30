//! Why wild animals on loaded land appear and are gone: a count of each, by kind, since the world was loaded. The game does
//! nothing with it. It's there to tell what becomes of them, and that none are lost: those there now are always as many
//! more than at first as came in, less those that went.

use crate::animals::{Animal, Kind};
use crate::hash::HashMap;
use crate::populations::is_number;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Why {
    /// They were numbers on land that loaded.
    Loaded,
    /// They came from land that isn't loaded.
    Arrived,
    Born,
    Hatched,
    /// They were on the way to getting tame.
    Strayed,
    /// Their land isn't loaded anymore.
    Unloaded,
    /// They went to land that isn't loaded.
    Left,
    Starved,
    Aged,
    Froze,
    /// Another animal caught and ate them.
    Eaten,
    /// They died of anything else, as by a player.
    Killed,
    Tamed,
    /// What becomes of eggs, which aren't among the animals until they've `Hatched`.
    Laid,
    /// They were on land that loaded.
    Found,
    /// Their land isn't loaded anymore, so they're gone: nothing has grown in them that would count.
    Counted,
    /// They got too cold.
    Spoiled,
    /// Someone took them, or their nest broke.
    Taken,
}

impl Why {
    pub const ALL: [Self; 18] = [
        Self::Loaded,
        Self::Arrived,
        Self::Born,
        Self::Hatched,
        Self::Strayed,
        Self::Unloaded,
        Self::Left,
        Self::Starved,
        Self::Aged,
        Self::Froze,
        Self::Eaten,
        Self::Killed,
        Self::Tamed,
        Self::Laid,
        Self::Found,
        Self::Counted,
        Self::Spoiled,
        Self::Taken,
    ];

    /// How many more animals there are for each, and how many more eggs.
    fn adds(self) -> (i64, i64) {
        match self {
            Self::Loaded | Self::Arrived | Self::Born | Self::Strayed => (1, 0),
            Self::Hatched => (1, -1),
            Self::Unloaded | Self::Left | Self::Tamed => (-1, 0),
            Self::Starved | Self::Aged | Self::Froze | Self::Eaten | Self::Killed => (-1, 0),
            Self::Laid => (0, 1),
            Self::Found => (0, 1),
            Self::Counted | Self::Spoiled | Self::Taken => (0, -1),
        }
    }

    /// Why an animal is dead, if it just died. If it wasn't dead already before it got colder, that's why.
    pub(crate) fn died(animal: &Animal, was_dead: bool) -> Option<Self> {
        if !animal.is_dead() || animal.dead_for > 0.0 {
            return None;
        }
        Some(if !was_dead {
            Self::Froze
        } else if animal.eaten {
            Self::Eaten
        } else if animal.died_of.is_some() {
            Self::Killed
        } else if animal.life.is_over(animal.kind) {
            Self::Aged
        } else if animal.food <= 0.0 {
            Self::Starved
        } else {
            Self::Killed
        })
    }
}

#[derive(Clone, Default, Debug)]
pub struct Tally(HashMap<(Kind, Why), u32>);

impl Tally {
    pub(crate) fn note(&mut self, kind: Kind, why: Why) {
        self.note_some(kind, why, 1);
    }

    pub(crate) fn note_some(&mut self, kind: Kind, why: Why, count: usize) {
        if is_number(kind) && count > 0 {
            *self.0.entry((kind, why)).or_default() += count as u32;
        }
    }

    /// Note one that just died, if it was wild, and nobody had begun to tame it.
    pub(crate) fn note_death(&mut self, animal: &Animal, why: Why) {
        if !animal.life.is_kept() {
            self.note(animal.kind, why);
        }
    }

    pub fn count(&self, kind: Kind, why: Why) -> u32 {
        self.0.get(&(kind, why)).copied().unwrap_or(0)
    }

    /// How many more wild animals of a kind there are by all that than at first, and how many more eggs.
    pub fn adds_up_to(&self, kind: Kind) -> (i64, i64) {
        let all = Why::ALL.into_iter().map(|why| (why.adds(), i64::from(self.count(kind, why))));
        all.fold((0, 0), |sum, (adds, count)| (sum.0 + adds.0 * count, sum.1 + adds.1 * count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::KILLED_BY_PLAYER;
    use crate::young::Life;
    use glam::Vec3;

    #[test]
    fn it_adds_up() {
        let mut tally = Tally::default();
        tally.note_some(Kind::Jay, Why::Loaded, 5);
        tally.note_some(Kind::Jay, Why::Laid, 3);
        for why in [Why::Hatched, Why::Spoiled, Why::Starved, Why::Left] {
            tally.note(Kind::Jay, why);
        }
        tally.note(Kind::Robin, Why::Loaded);
        tally.note(Kind::IceDragon, Why::Hatched);
        assert_eq!(tally.adds_up_to(Kind::Jay), (4, 1));
        assert_eq!(tally.adds_up_to(Kind::IceDragon), (0, 0), "they're never numbers");
    }

    #[test]
    fn what_they_died_of() {
        let dead = |food: f32, eaten: bool, life: Life| {
            let mut hare = Animal::at(Kind::Hare, Vec3::ZERO);
            (hare.health, hare.food, hare.eaten, hare.life) = (0.0, food, eaten, life);
            hare
        };
        let died = |food: f32, eaten: bool, life: Life| Why::died(&dead(food, eaten, life), true).unwrap();
        let (grown, old) = (Life::default(), Life::aged(Kind::Hare.species().lives));
        assert_eq!(died(0.5, false, grown), Why::Killed);
        assert_eq!(died(0.0, false, grown), Why::Starved);
        assert_eq!(died(0.0, true, grown), Why::Eaten);
        assert_eq!(died(0.5, false, old), Why::Aged);
        let mut shot = dead(0.0, false, old);
        assert_eq!(Why::died(&shot, false), Some(Why::Froze));
        shot.died_of = Some((KILLED_BY_PLAYER, None));
        assert_eq!(Why::died(&shot, true), Some(Why::Killed), "however old and hungry it was");
        shot.dead_for = 1.0;
        assert_eq!(Why::died(&shot, true), None, "it's not news anymore");
    }
}
