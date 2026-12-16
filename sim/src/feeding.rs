//! How much food feeds: each has one number, for players and all animals, wherever they get it. It's how much hunger it
//! stills, out of a player's 100. A plant is worth what's harvested from it, and an animal the meat that it gives. How full
//! that makes an animal goes by how much it needs: see `Species::needs`.

use crate::animals::Kind;
use crate::forage::Plant;
use crate::hands::FLOUR_PER_DOUGH;
use crate::torches::BARK;
use crate::young::Life;
use crate::{Berry, Block, Item};

/// How much hay feeds, and grain, which is like the straw it grew on.
const HAY: f32 = 1.5;
/// Grass, reeds, moss, lichen, and the leaves of crops that aren't ripe. Two pieces of hay are cut from grown grass.
const LEAVES: f32 = 2.0 * HAY;
const BIRCH_BARK: f32 = 4.5;
/// The bark and twigs of a tree.
pub(crate) const TREE: f32 = BARK as f32 * BIRCH_BARK;
/// How well fed an animal is that stands for others of its kind.
const USUALLY_FED: f32 = 0.5;
/// How much of what a grown one feeds a young one does that's too small to give any meat.
const YOUNG_FEEDS: f32 = 0.3;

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
            Plant::Berries => Berry::Blueberry.bush(true).harvested(),
        }
    }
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

    /// How much an animal feeds what catches it, given how well fed it was.
    pub(crate) fn worth(self, life: &Life, food: f32) -> f32 {
        let of = |life: &Life| {
            let (meat, count) = self.meat_at(life, food);
            meat.feeds() * count as f32
        };
        let meat = of(life);
        if meat > 0.0 {
            return meat;
        }
        // It's too small for players to get any off it.
        let grown = match self {
            Kind::Jay => 3.0,
            _ if self.is_songbird() => 1.5,
            _ => of(&Life::default()),
        };
        if life.is_young() { YOUNG_FEEDS * grown } else { grown }
    }

    /// How much a grown one usually does.
    pub(crate) fn usually_worth(self) -> f32 {
        self.worth(&Life::default(), USUALLY_FED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::all_drops;
    use crate::{Cure, Meat, Sown};
    use glam::IVec3;

    #[test]
    fn a_plant_feeds_as_much_as_what_is_harvested_from_it() {
        for berry in Berry::ALL {
            assert_eq!(berry.bush(true).worth(), 3.0 * Item::Berries(berry).feeds());
            assert_eq!(berry.bush(true).worth(), Plant::Berries.feeds());
        }
        for block in [Block::Mushroom, Block::CaveFungus, Block::Shrub, Block::Sedge, Block::TallGrass4] {
            let cut = all_drops(block, IVec3::ZERO);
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
    fn prey_feeds_as_much_as_the_meat_it_gives() {
        let game = Item::Meat(Meat::Game, Cure::Raw).feeds();
        let grown = Life::default();
        assert_eq!(Kind::Hare.worth(&grown, 0.5), game);
        assert_eq!(Kind::Deer.worth(&grown, 1.0), 5.0 * game);
        let born = Life { age: 0.0, ..grown };
        for kind in Kind::ALL.into_iter().filter(|k| k.is_hunted()) {
            let [young, grown] = [born, grown].map(|life| kind.worth(&life, 0.5));
            assert!(0.0 < young && young < grown, "{kind:?}: {young}, {grown}");
        }
    }

    #[test]
    fn the_bigger_a_hunter_is_the_less_full_the_same_meat_makes_it() {
        let hunters = [Kind::Rat, Kind::Owl, Kind::Wolf, Kind::Bear, Kind::IceDragon];
        assert!(hunters.map(|kind| kind.filled_by(8.0)).is_sorted_by(|a, b| a > b));
    }
}
