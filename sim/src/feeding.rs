//! How much food feeds: each has one number, for players and all animals, wherever they get it. It's how much hunger it
//! stills, out of a player's 100. A plant is worth what's harvested from it. How full that makes an animal goes by how much it
//! needs: see `Species::needs`.
//!
//! What hunters catch is counted in kcal instead, by one table for real animals and those that are only numbers: `KINDS`.

use crate::animals::Kind;
use crate::forage::Plant;
use crate::hands::FLOUR_PER_DOUGH;
use crate::regions::real;
use crate::torches::BARK;
use crate::young::Life;
use crate::{Berry, Block, Bush, Item};

/// How much hay feeds, and grain, which is like the straw it grew on.
const HAY: f32 = 0.9;
/// Grass, reeds, moss, lichen, and the leaves of crops that aren't ripe. Two pieces of hay are cut from grown grass.
const LEAVES: f32 = 2.0 * HAY;
const BIRCH_BARK: f32 = 13.5;
/// The bark and twigs of a tree.
pub(crate) const TREE: f32 = BARK as f32 * BIRCH_BARK;

impl Item {
    /// How much hunger it stills, also if only animals eat it.
    pub(crate) fn feeds(self) -> f32 {
        self.food().unwrap_or(match self {
            Item::Fiber | Item::Grain | Item::DriedGrain | Item::Flour => HAY,
            Item::Dough => FLOUR_PER_DOUGH as f32 * HAY,
            Item::BirchBark => BIRCH_BARK,
            _ => 0.0,
        })
    }
}

impl Plant {
    /// How much one feeds: what's harvested from it.
    pub(crate) fn feeds(self) -> f32 {
        match self {
            Plant::Grass | Plant::Moss => LEAVES,
            Plant::Shrubs => HAY,
            Plant::Mushrooms | Plant::Fungi => Item::Mushroom.feeds(),
            Plant::Berries => Berry::Blueberry.bush(Bush::Ripe).harvested(),
        }
    }
}

/// How many kcal are in plants that feed this much, wherever they grow, to all animals: as many as they have for deer, which
/// live on them.
pub(crate) fn plant_kcal(feeds: f32) -> f32 {
    real::kcal(Kind::Deer, feeds)
}

impl Block {
    /// How much a plant feeds whatever eats it where it grows.
    pub(crate) fn worth(self) -> f32 {
        let harvested = self.harvested();
        if harvested > 0.0 { harvested } else { Plant::of(self).feeds() }
    }

    /// How much what's harvested from a crop or a bush that's ripe feeds.
    fn harvested(self) -> f32 {
        let ripe = self.harvest().filter(|_| self.is_ripe_crop() || self.is_ripe_bush());
        ripe.iter().flatten().map(|(item, count)| item.feeds() * *count as f32).sum()
    }
}

impl Kind {
    /// How much fuller something to eat makes it, 0 to 1: the bigger it is, the less.
    pub(crate) fn filled_by(self, feeds: f32) -> f32 {
        feeds / (self.species().needs * self.species().endures)
    }

    /// How likely a plant is gone once one ate from it: as much goes missing as it eats. A small one leaves most of it.
    pub(crate) fn uses_up(self) -> f32 {
        (real::kcal(self, 1.0) / plant_kcal(1.0)).min(1.0)
    }

    /// How much fuller what it caught makes it, which is worth this much.
    pub(crate) fn filled_by_catch(self, kcal: f32) -> f32 {
        kcal / (real::needs(self) * self.species().endures)
    }

    /// How much an animal is worth to whatever catches it, in kcal: as much as if both were only numbers.
    pub(crate) fn worth(self, life: &Life) -> f32 {
        real::kcal_in(self) * self.counts(life)
    }

    /// How many of its kind it is. The young are only a part of one, but birds were one already as an egg.
    pub(crate) fn counts(self, life: &Life) -> f32 {
        if self.nests().is_some() { 1.0 } else { life.grown_up() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sown;
    use crate::hands::all_drops;
    use glam::IVec3;

    #[test]
    fn a_plant_feeds_as_much_as_what_is_harvested_from_it() {
        for berry in Berry::ALL {
            assert_eq!(berry.bush(Bush::Ripe).worth(), 3.0 * Item::Berries(berry).feeds());
            assert_eq!(berry.bush(Bush::Ripe).worth(), Plant::Berries.feeds());
        }
        for block in [Block::Mushroom, Block::CaveFungus, Block::Shrub, Block::Sedge, Block::TallGrass4] {
            let cut = all_drops(block, IVec3::ZERO, 0);
            let cut: f32 = cut.iter().map(|(item, count)| item.feeds() * *count as f32).sum();
            assert_eq!(block.worth(), cut, "{block:?}");
        }
        assert_eq!(Sown::Turnip.stage(3).worth(), Item::Turnip.feeds());
        assert_eq!(Sown::Cabbage.stage(3).worth(), Item::Cabbage.feeds());
        assert_eq!(Sown::Barley.stage(3).worth(), 3.0 * Item::Grain.feeds() + 2.0 * Item::Fiber.feeds());
        // Before it's ripe, or if that's no food, it's like any other plant.
        for block in [Sown::Cabbage.stage(0), Sown::Flax.stage(3)] {
            assert_eq!(block.worth(), 2.0 * Item::Fiber.feeds());
        }
        assert_eq!(TREE, BARK as f32 * Item::BirchBark.feeds());
    }

    #[test]
    fn food_stills_as_much_hunger_for_players_as_for_animals() {
        for item in Item::all() {
            assert!(item.food().is_none_or(|food| food == item.feeds()), "{item:?}");
            let is_eaten = item.keeps().is_some() || Kind::Deer.likes(item) || item.is_bait();
            assert!(!is_eaten || item.feeds() > 0.0, "{item:?}");
        }
    }

    #[test]
    fn whatever_is_hunted_is_worth_something_and_its_young_less() {
        let grown = Life::default();
        let half = Life { age: grown.age / 2.0, ..grown };
        for kind in Kind::ALL.into_iter().filter(|k| k.is_hunted()) {
            let [young, grown] = [half, grown].map(|life| kind.worth(&life));
            let of_it = if kind.nests().is_some() { 1.0 } else { 0.5 };
            assert!(grown > 0.0 && (young / grown - of_it).abs() < 1e-4, "{kind:?}: {young}, {grown}");
        }
    }

    #[test]
    fn small_animals_use_up_fewer_plants_than_big_ones() {
        let uses = [Kind::Beetle, Kind::Hare, Kind::Rat, Kind::Deer, Kind::Bear].map(Kind::uses_up);
        assert!(0.0 < uses[0] && uses.is_sorted() && uses[2] < 0.5 && uses[3] == 1.0, "{uses:?}");
    }

    #[test]
    fn a_dragon_lives_on_a_deer_for_over_two_days() {
        let days =
            Kind::IceDragon.filled_by_catch(Kind::Deer.worth(&Life::default())) * Kind::IceDragon.species().endures;
        assert!((2.0..3.0).contains(&days), "{days}");
    }

    #[test]
    fn the_bigger_a_hunter_is_the_less_full_the_same_meat_makes_it() {
        let hunters = [Kind::Salamander, Kind::Owl, Kind::Wolf, Kind::Bear, Kind::IceDragon];
        assert!(hunters.map(|kind| kind.filled_by_catch(3600.0)).is_sorted_by(|a, b| a > b));
    }
}
