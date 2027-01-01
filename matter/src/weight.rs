//! What each block and each item weighs. The weight of planks is 1. Whether a block stays up has nothing to do with that: see
//! `reach`.

use crate::block::Table;
use crate::pots::WATER_WEIGHS;
use crate::{Block, Item, RECIPES};
use std::sync::LazyLock;

/// The weight of a layer of snow. That of planks is 1.
pub const LAYER: f32 = 0.1;
/// The weight of a block of ice. As water weighs 1, it floats.
pub const ICE_WEIGHS: f32 = 0.9;

impl Block {
    /// It's 0 for what doesn't have to be held.
    pub fn weight(self) -> f32 {
        // It's asked all the time.
        static WEIGHTS: LazyLock<Table<f32>> = LazyLock::new(|| Block::table(Block::find_weight));
        WEIGHTS[self as usize]
    }

    fn find_weight(self) -> f32 {
        if !self.holds() {
            0.0
        } else if self.is_made() {
            // Each half of those.
            let blocks = if self.is_door() || self.bed().is_some() { 2.0 } else { 1.0 };
            Item::Block(self).weight() / blocks
        } else {
            self.own_weight()
        }
    }

    /// Whether it weighs what it was made of does.
    fn is_made(self) -> bool {
        use Block::*;
        let is_built = self.is_thatch() || self.is_stairs() || self.is_slab() || self.is_fence();
        let opens = self.is_door() || self.trapdoor().is_some() || self.forge_door().is_some();
        let works = self.turner().is_some() || self.engine().is_some() || self.has_slots() || self.is_beehive();
        let other = matches!(
            self.in_spruce(),
            StoneWall
                | ClayWall
                | PackedSnow
                | Cast
                | Retort
                | Pot
                | PotOfWater
                | Mill
                | Window
                | Crate
                | Chest
                | StoneChest
                | IronBoundChest
                | OldChest
                | StoneCrate
                | IronBoundCrate
                | Bellows
                | Rack
                | OpenGate
                | Flap
        );
        is_built || opens || works || other || self.is_chair() || self.bed().is_some()
    }

    /// The weight of a block that isn't made of other things. It's 0 for what doesn't have to be held.
    pub fn own_weight(self) -> f32 {
        use Block::*;
        match self {
            _ if !self.holds() => 0.0,
            _ if self.is_stone() || self.is_spring() || self.is_ore() => 2.6,
            StoneBricks | CrackedStoneBricks => 2.6,
            ClayBricks => 1.8,
            RockSalt => 2.2,
            CoalSeam => 1.3,
            Gravel => 1.8,
            _ if self.is_planks() || self.is_shingles() => 1.0,
            Snow => 8.0 * LAYER,
            _ if self.is_any_ice() => ICE_WEIGHS * f32::from(self.ice_layers().unwrap_or(8)) / 8.0,
            Lodge | Branches => 0.6,
            Stump | PineRoots | LarchRoots => 0.4,
            // As much as the planks that they're cut up into.
            _ if self.is_thin_log() => 2.0,
            _ if self.is_log() => 4.0,
            _ if self.is_leaves() => 0.05,
            Glass | PaleLantern => 0.5,
            _ if let Some((_, count)) = self.ingots() => INGOT * f32::from(count),
            // All of what an engine weighs is in the block with its axle.
            EnginePart => 0.1,
            // Dirt, sand and clay, and what grows on them.
            _ => 1.6,
        }
    }
}

const INGOT: f32 = 0.2;

/// What wood, stone and reeds are cut up into, rather than put together from. They have weights of their own, which
/// everything that's made of them adds up from. So does salted food, which weighs no more than before: the salt draws out
/// water.
fn is_material(item: Item) -> bool {
    matches!(item, Item::Stick | Item::Rock | Item::Fiber)
        || matches!(item, Item::Meat(..) | Item::SaltedMushroom | Item::Sauerkraut)
        || matches!(item, Item::Block(block) if block.is_planks())
}

impl Item {
    /// The weight of one: that of its parts, if it has any.
    pub fn weight(self) -> f32 {
        if let Some(weight) = self.parts_weigh() {
            return weight;
        }
        match self {
            // However it's put.
            Item::Block(block) if block.as_carried() != block => Item::Block(block.as_carried()).weight(),
            // As much as an ingot, which makes a spear too.
            Item::Block(Block::DragonTooth) => INGOT,
            // Firing it changes nothing.
            Item::Block(Block::Pot) => Item::UnfiredPot.weight(),
            Item::Block(Block::PotOfWater) => Item::UnfiredPot.weight() + WATER_WEIGHS,
            Item::Block(block) => match (block.own_weight(), block.snow()) {
                (_, Some((layers, _))) => f32::from(layers) * LAYER,
                // Small plants and the like.
                (0.0, None) => 0.05,
                (weight, None) => weight,
            },
            Item::Rock => 0.3,
            Item::MinersHelmet => INGOT + Item::Block(Block::PaleLantern).weight() / 2.0,
            // Half of a block.
            Item::Coal => 0.65,
            // As a nugget makes an ingot.
            Item::Nugget(_) | Item::Ingot(_) => INGOT,
            Item::Fur | Item::Wool | Item::Fat | Item::Bone | Item::Reeds => 0.1,
            Item::Meat(meat, cure) => meat.weight(cure),
            Item::Rawhide | Item::Leather | Item::Salt | Item::Flatbread | Item::Rotten => 0.05,
            Item::Dough | Item::Honey | Item::Cheese => 0.05,
            Item::Milk(vessel) => vessel.empty().weight() + WATER_WEIGHS * vessel.potfuls() as f32,
            Item::Cabbage | Item::Sauerkraut | Item::WeakPotion => 0.1,
            Item::Turnip | Item::RoastTurnip => 0.05,
            Item::Stick | Item::Charcoal => 0.05,
            Item::Berries(_)
            | Item::Mushroom
            | Item::SmokedMushroom
            | Item::SaltedMushroom
            | Item::Grain
            | Item::Cone => 0.02,
            Item::Flour => 0.02,
            Item::Wax => 0.02,
            Item::Noodles(of, noodles) => noodles.weight(of),
            Item::Egg(of) | Item::RoastEgg(of) => of.weight(),
            Item::Feather
            | Item::DriedMushroom
            | Item::DriedBerries(_)
            | Item::Flax
            | Item::TurnipSeeds
            | Item::CabbageSeeds
            | Item::FlaxSeeds
            | Item::DriedGrain
            | Item::Fiber
            | Item::BirchBark => 0.01,
            // `parts_weigh` knows the rest.
            _ => unreachable!("{self:?} isn't made of anything, and has no weight"),
        }
    }

    /// The weight of what it's made of, if it's put together from other things.
    fn parts_weigh(self) -> Option<f32> {
        let recipe = RECIPES.iter().find(|r| r.makes.0 == self && !is_material(self))?;
        let parts: f32 = recipe.needs.iter().map(|(need, n)| need.items()[0].weight() * *n as f32).sum();
        Some(parts / recipe.makes.1 as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Need;

    #[test]
    fn logs_weigh_what_their_planks_do() {
        let is_planks = |item: Item| matches!(item, Item::Block(block) if block.is_planks());
        for recipe in RECIPES.iter().filter(|r| is_planks(r.makes.0)) {
            let planks = recipe.makes.0;
            for log in recipe.needs[0].0.items() {
                assert_eq!(log.weight(), planks.weight() * recipe.makes.1 as f32, "{log:?}");
            }
        }
    }

    #[test]
    fn everything_has_a_weight() {
        for item in Item::all().filter(|&i| i != Item::Block(Block::Air)) {
            assert!(item.weight() > 0.0, "{item:?}");
        }
    }

    #[test]
    fn it_weighs_the_same_put_down() {
        let parts = |block: Block| if block.is_door() || block.bed().is_some() { 2.0 } else { 1.0 };
        for &block in Block::ALL.iter().filter(|b| b.holds() && b.snow().is_none()) {
            let item = Item::Block(block.as_carried());
            assert!((block.weight() * parts(block) - item.weight()).abs() < 0.001, "{block:?}");
        }
    }

    #[test]
    fn what_is_made_weighs_what_its_parts_do() {
        for recipe in RECIPES.iter().filter(|r| !is_material(r.makes.0)) {
            let (item, count) = recipe.makes;
            for i in 0..recipe.needs.iter().map(|(need, _)| need.items().len()).max().unwrap() {
                let part = |need: &Need| need.items()[i.min(need.items().len() - 1)].weight();
                let parts: f32 = recipe.needs.iter().map(|(need, n)| part(need) * *n as f32).sum();
                assert!((item.weight() * count as f32 - parts).abs() < 0.001, "{item:?}");
            }
        }
        // 4 planks, 6 sticks and 6 fiber.
        assert!((Item::Sled.weight() - 4.36).abs() < 0.001);
    }
}
