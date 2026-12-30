//! What blocks do with water that gets to them, and what's kept of a cell with both.

use crate::Block;
use crate::block::Table;
use crate::shape::fills_cell;
use std::sync::LazyLock;

/// How full the topmost block is of water that nothing has happened to.
pub const FULL: f32 = 0.875;
/// How many blocks of water a second a part is: what a small spring gives.
pub const PART: f32 = 0.5;
/// How fast it speeds up, in blocks per second squared, and what holds it back: the more, the shallower it is.
pub const GRAVITY: f32 = 9.0;
pub const DRAG: f32 = 0.03;
pub const THICK: f32 = 0.01;

/// How much water gets over each block of an edge that it stands so far above, in blocks per second.
pub fn spills(depth: f32) -> f32 {
    (GRAVITY * depth).sqrt() * depth
}

/// How much lower water gets for each block that so much of it runs along a bed so deep, in blocks per second for each block
/// across: what holds it back takes that much.
pub fn tilts(flow: f32, depth: f32) -> f32 {
    let speed = flow / depth;
    speed * (THICK + DRAG * speed / depth) / GRAVITY
}
/// Of what's kept of how full a cell is, the lowest bits are that, in sixteenths. Those over them are how frozen the water
/// is that's there along with a block: see `AROUND_BLOCKS`.
const SIXTEENTHS: u8 = 31;
const FROZEN_BITS: u32 = SIXTEENTHS.count_ones();
const AROUND_BLOCKS: [Block; 4] = [Block::Water, Block::ThinIce, Block::Ice, Block::ThickIce];

/// How many sixteenths of a cell are full, by what's kept of it.
pub fn sixteenths(kept: u8) -> u8 {
    kept & SIXTEENTHS
}

/// What there is around the block in a cell, by what's kept of it: water, or some kind of ice.
pub fn around_block(kept: u8) -> Block {
    AROUND_BLOCKS[usize::from(kept >> FROZEN_BITS) % AROUND_BLOCKS.len()]
}

/// What's kept of a cell with this many sixteenths of water in it, and this around the block there.
pub fn kept(sixteenths: u8, around: Block) -> u8 {
    let frozen = AROUND_BLOCKS.iter().position(|&b| b == around).unwrap_or(0);
    sixteenths | (frozen as u8) << FROZEN_BITS
}

/// What a block does with water that gets to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InWater {
    /// Water takes its place, and it breaks into items if it's worth having.
    Breaks,
    /// The cell holds both, and water flows through.
    Holds,
    /// It keeps water out.
    Stops,
}

impl Block {
    pub fn in_water(self) -> InWater {
        // It's asked all the time.
        static IN_WATER: LazyLock<Table<InWater>> = LazyLock::new(|| Block::table(Block::find_in_water));
        IN_WATER[self as usize]
    }

    /// What's new goes by its shape: see `shape::parts`.
    fn find_in_water(self) -> InWater {
        match self {
            _ if self.is_opened()
                || self.is_ladder()
                || self.is_sign()
                || self.is_trophy()
                || self.is_bone_heap()
                || self.ingots().is_some() =>
            {
                InWater::Holds
            }
            Block::Lava => InWater::Stops,
            _ if !self.is_solid() => InWater::Breaks,
            // They're there to be shut.
            _ if self.is_door() || self.is_shut_trapdoor() => InWater::Stops,
            _ if fills_cell(self) => InWater::Stops,
            _ => InWater::Holds,
        }
    }

    /// Whether a cell can have both this and water in it.
    #[inline]
    pub fn holds_water(self) -> bool {
        self.in_water() == InWater::Holds
    }

    /// Water, frozen or not.
    pub fn is_wet(self) -> bool {
        self.is_water() || self.is_ice()
    }

    /// Any ice, even if it's thin.
    pub fn is_frozen(self) -> bool {
        self.is_ice() || self == Block::ThinIce
    }

    /// Whether water goes through it.
    pub fn lets_water_by(self) -> bool {
        self.in_water() != InWater::Stops || self.is_ice()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_break_in_water_or_hold_it_or_stop_it() {
        use Block::*;
        let all = |blocks: &[Block], does: InWater| {
            blocks.iter().for_each(|b| assert_eq!(b.in_water(), does, "{b:?}"));
        };
        all(&[Air, TallGrass3, Torch, LitCampfire, Rails, Rug, Snow3, LooseDirt, Web], InWater::Breaks);
        all(&[Slab, TopSlab, Stairs, UpsideDownStairs, ThatchSlab, Fence, StoneWall, Gate, OpenGate], InWater::Holds);
        all(
            &[ThinSpruceLog, ThinBirchLogX, Ladder, OpenDoor, OpenTrapdoor, Sign, Table, WaterWheel, Flap],
            InWater::Holds,
        );
        all(
            &[Stone, Planks, SpruceLog, SpruceLeaves, Glass, Crate, Snow, Lodge, Door, DoorTop, Trapdoor],
            InWater::Stops,
        );
    }
}
