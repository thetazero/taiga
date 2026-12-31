//! How much things feed, in kcal: each has one number, for players and all animals, wherever they get it. A plant is worth
//! what's harvested from it.

use crate::fodder::Plant;
use crate::torches::BARK;
use crate::{Berry, Block, Bush, Item};

/// How much hay feeds, and grain, which is like the straw it grew on.
const HAY: f32 = 54.0;
/// Grass, reeds, moss, lichen, and the leaves of crops that aren't ripe. Two pieces of hay are cut from grown grass.
const LEAVES: f32 = 2.0 * HAY;
const BIRCH_BARK: f32 = 810.0;
/// The bark and twigs of a tree.
pub const TREE: f32 = BARK as f32 * BIRCH_BARK;

impl Item {
    /// How many kcal are in it, also if only animals eat it.
    pub fn feeds(self) -> f32 {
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
    pub fn feeds(self) -> f32 {
        match self {
            Plant::Grass | Plant::Moss | Plant::Crops => LEAVES,
            Plant::Shrubs => HAY,
            Plant::Mushrooms | Plant::Fungi => Item::Mushroom.feeds(),
            Plant::Berries => Berry::Blueberry.bush(Bush::Ripe).harvested(),
            Plant::Cones => Item::Cone.feeds(),
        }
    }
}

impl Block {
    /// How many kcal are in a plant, for whatever eats it where it grows.
    pub fn worth(self) -> f32 {
        if let Some(count) = self.cone_count() {
            return f32::from(count) * Item::Cone.feeds();
        }
        let harvested = self.harvested();
        if harvested > 0.0 { harvested } else { Plant::of(self).feeds() }
    }

    /// How many kcal are in what's harvested from a crop, a bush or clover that's ripe.
    fn harvested(self) -> f32 {
        let ripe = self.harvest().filter(|_| self.is_ripe_crop() || self.is_ripe_again());
        ripe.iter().flatten().map(|(item, count)| item.feeds() * *count as f32).sum()
    }
}

/// How much flour dough takes, for one flatbread. A grain gives one.
pub const FLOUR_PER_DOUGH: u32 = 2;
/// How many kcal a player gets from flour once it's bread, or in noodles.
pub const FLOUR_KCAL: f32 = 450.0;

impl Item {
    pub fn is_bait(self) -> bool {
        matches!(self, Item::Berries(_) | Item::DriedBerries(_) | Item::Meat(..))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sown;
    use crate::digging::all_drops;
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
        assert_eq!(Block::Clover.worth(), 18.0 * Item::Fiber.feeds());
        assert!(Item::Fiber.food().is_none());
        // Before it's ripe, or if that's no food, it's like any other plant.
        for block in [Sown::Cabbage.stage(0), Sown::Flax.stage(3)] {
            assert_eq!(block.worth(), 2.0 * Item::Fiber.feeds());
        }
        assert_eq!(TREE, BARK as f32 * Item::BirchBark.feeds());
    }
}
