//! What each block weighs. Whether it stays up has nothing to do with that: see `reach`.

use crate::Block;
use crate::block::Table;
use crate::item::Item;
use std::sync::LazyLock;

/// The weight of a layer of snow. That of planks is 1.
pub(crate) const LAYER: f32 = 0.1;
/// The weight of a block of ice. As water weighs 1, it floats.
pub(crate) const ICE_WEIGHS: f32 = 0.9;

impl Block {
    /// It's 0 for what doesn't have to be held.
    pub(crate) fn weight(self) -> f32 {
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
        let opens = self.is_door() || self.trapdoor().is_some();
        let works = self.turner().is_some() || self.engine().is_some() || self.has_slots() || self.is_beehive();
        let other = matches!(
            self.in_spruce(),
            StoneWall
                | ClayWall
                | PackedSnow
                | Cast
                | Pot
                | Mill
                | Window
                | Crate
                | Chest
                | StoneChest
                | StoneCrate
                | Bellows
                | Rack
                | OpenGate
                | Flap
        );
        is_built || opens || works || other || self.is_chair() || self.bed().is_some()
    }

    /// The weight of a block that isn't made of other things. It's 0 for what doesn't have to be held.
    pub(crate) fn own_weight(self) -> f32 {
        use Block::*;
        match self {
            _ if !self.holds() => 0.0,
            _ if self.is_stone() || self.is_spring() || self.is_ore() => 2.6,
            StoneBricks => 2.6,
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
            Glass => 0.5,
            // All of what an engine weighs is in the block with its axle.
            EnginePart => 0.1,
            // Dirt, sand and clay, and what grows on them.
            _ => 1.6,
        }
    }
}
