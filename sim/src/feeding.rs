//! How much food feeds, in kcal: each has one number, for players and all animals, wherever they get it. A plant is worth
//! what's harvested from it, and what hunters catch goes by one table for real animals and those that are only numbers:
//! `KINDS`. How full food makes an animal goes by how much it needs, and by its `Species::efficiency`.

use crate::animals::Kind;
use crate::ecology::PECKISH;
use crate::forage::Plant;
use crate::hands::FLOUR_PER_DOUGH;
use crate::regions::kinds::GETS;
use crate::regions::real;
use crate::torches::BARK;
use crate::young::Life;
use crate::{Berry, Block, Bush, Item};

/// How much hay feeds, and grain, which is like the straw it grew on.
const HAY: f32 = 54.0;
/// Grass, reeds, moss, lichen, and the leaves of crops that aren't ripe. Two pieces of hay are cut from grown grass.
const LEAVES: f32 = 2.0 * HAY;
const BIRCH_BARK: f32 = 810.0;
/// The bark and twigs of a tree.
pub(crate) const TREE: f32 = BARK as f32 * BIRCH_BARK;

impl Item {
    /// How many kcal are in it, also if only animals eat it.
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
    /// How many kcal are in one: what's harvested from it.
    pub(crate) fn feeds(self) -> f32 {
        match self {
            Plant::Grass | Plant::Moss => LEAVES,
            Plant::Shrubs => HAY,
            Plant::Mushrooms | Plant::Fungi => Item::Mushroom.feeds(),
            Plant::Berries => Berry::Blueberry.bush(Bush::Ripe).harvested(),
            Plant::Cones => Item::Cone.feeds(),
        }
    }
}

impl Block {
    /// How many kcal are in a plant, for whatever eats it where it grows.
    pub(crate) fn worth(self) -> f32 {
        if let Some(count) = self.cone_count() {
            return f32::from(count) * Item::Cone.feeds();
        }
        let harvested = self.harvested();
        if harvested > 0.0 { harvested } else { Plant::of(self).feeds() }
    }

    /// How many kcal are in what's harvested from a crop or a bush that's ripe.
    fn harvested(self) -> f32 {
        let ripe = self.harvest().filter(|_| self.is_ripe_crop() || self.is_ripe_bush());
        ripe.iter().flatten().map(|(item, count)| item.feeds() * *count as f32).sum()
    }
}

impl Kind {
    /// How many kcal of food it has to eat in a day, if it catches nothing.
    pub(crate) fn must_eat(self) -> f32 {
        real::needs(self) / (self.species().efficiency * GETS)
    }

    /// How much fuller food with so many kcal makes it, 0 to 1: the bigger it is, the less.
    pub(crate) fn filled_by(self, kcal: f32) -> f32 {
        kcal / (self.must_eat() * self.species().endures)
    }

    /// How much fuller a piece of food that it's given makes it, 0 to 1. It eats all of that, where a small one leaves most of
    /// a plant, so that it takes as much to keep one as what a wild one uses up.
    pub(crate) fn filled_by_piece(self, kcal: f32) -> f32 {
        self.filled_by(kcal) / self.uses_up()
    }

    /// How much of food with so many kcal one that's this full eats, 0 to 1: a rat leaves most of a big piece.
    pub(crate) fn eats_of(self, kcal: f32, full: f32) -> f32 {
        ((1.0 - full) / self.filled_by(kcal)).clamp(0.0, 1.0)
    }

    /// How many kcal food with so many counts as for those that are only numbers: as much as it gets from that.
    pub(crate) fn counted(self, kcal: f32) -> f32 {
        kcal * self.species().efficiency * GETS
    }

    /// How likely a plant is gone once one ate from it: as much goes missing as it eats. A small one leaves most of it.
    pub(crate) fn uses_up(self) -> f32 {
        self.species().efficiency.min(1.0)
    }

    /// How much fuller what it caught makes it, with so many kcal.
    pub(crate) fn filled_by_catch(self, kcal: f32) -> f32 {
        kcal / (real::needs(self) * self.species().endures)
    }

    /// How full it gets at most, where 1 is as much as others eat at once. In caves, what's caught is big and hunters need
    /// little, so they live off the biggest until it's gone. Otherwise they'd waste most of it, and hunt far more than far away.
    pub(crate) fn holds(self) -> f32 {
        let biggest = if self.lives_in_caves() { real::biggest_prey(self) } else { 0.0 };
        (PECKISH + self.filled_by_catch(biggest)).max(1.0)
    }

    /// How much an animal is worth to whatever catches it, in kcal: as much as if both were only numbers.
    pub(crate) fn worth(self, life: &Life) -> f32 {
        real::kcal_in(self) * self.counts(life)
    }

    /// How many of its kind it is. The young are only a part of one, but birds were one already as an egg.
    pub(crate) fn counts(self, life: &Life) -> f32 {
        if self.nests().is_some() { 1.0 } else { self.grown(life) }
    }

    /// How much of a grown one it is. Of a dragon, which starts out as big as a bear, how many times one that has just hatched.
    pub(crate) fn grown(self, life: &Life) -> f32 {
        if self == Kind::IceDragon { life.size(self).powi(3) } else { life.grown_up() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sown;
    use crate::eating::Mouthful;
    use crate::hands::all_drops;
    use glam::IVec3;

    #[test]
    fn small_animals_eat_only_some_of_a_big_piece() {
        let rat = 1.0 / Kind::Rat.filled_by(1.0);
        assert!((Kind::Rat.eats_of(10_000.0, 0.0) - rat / 10_000.0).abs() < 1e-5 && rat < 2000.0);
        assert!((Kind::Rat.eats_of(rat, 0.5) - 0.5).abs() < 1e-5);
        assert_eq!([(10.0, 0.0), (rat, 1.0)].map(|(kcal, full)| Kind::Rat.eats_of(kcal, full)), [1.0, 0.0]);
    }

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
    fn food_has_as_many_kcal_for_players_as_for_animals() {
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
    fn hunters_in_caves_waste_nothing_of_what_they_catch() {
        for kind in [Kind::Salamander, Kind::CaveSpider] {
            let mut food = PECKISH;
            let kcal = Kind::Beetle.worth(&Life::default());
            crate::ecology::feast(kind, Mouthful::of(kcal), std::iter::once(&mut food));
            assert!((food - PECKISH - kind.filled_by_catch(kcal)).abs() < 1e-4, "{kind:?} {food}");
        }
        assert_eq!([Kind::Wolf, Kind::Owl, Kind::Bat, Kind::Beetle].map(Kind::holds), [1.0; 4]);
    }

    #[test]
    fn the_bigger_a_hunter_is_the_less_full_the_same_meat_makes_it() {
        let hunters = [Kind::Salamander, Kind::Owl, Kind::Wolf, Kind::Bear, Kind::IceDragon];
        assert!(hunters.map(|kind| kind.filled_by_catch(3600.0)).is_sorted_by(|a, b| a > b));
    }
}
