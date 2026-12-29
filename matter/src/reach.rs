//! How far each block reaches sideways with nothing under it.

use crate::Block;
use crate::block::Table;
use std::sync::LazyLock;

/// How many steps sideways each can be from what has something under it: rock and what's built of it, and whole logs, then
/// other wood, and all that's soft, like earth.
const STRONG: u8 = 8;
const LIGHT: u8 = 6;
const SOFT: u8 = 3;
/// How far any reaches at most.
pub const REACH: i32 = STRONG as i32;

impl Block {
    /// Whether it holds up what's on it, and has to be held up itself.
    #[inline]
    pub fn holds(self) -> bool {
        self.reach().is_some()
    }

    /// How many steps sideways it can be from a block that has something under it. It's `None` for what doesn't have to be
    /// held up.
    #[inline]
    pub fn reach(self) -> Option<u8> {
        // It's asked all the time.
        static REACHES: LazyLock<Table<Option<u8>>> = LazyLock::new(|| Block::table(Block::find_reach));
        REACHES[self as usize]
    }

    fn find_reach(self) -> Option<u8> {
        use Block::*;
        let holds = (self.is_solid() && self != Mound) || self.is_opened() || self.in_fence();
        // Magic holds those up.
        let holds = holds && !self.is_heart();
        holds.then(|| match self.in_spruce() {
            // It's loose, but one can dig a tunnel through it.
            Snow => 1,
            _ if self.is_thatch() => LIGHT,
            // As the whole block.
            _ if self.is_stairs() => self.whole().find_reach().unwrap_or(0),
            StoneSlab | StoneTopSlab | StoneWall | StoneBricks | CrackedStoneBricks | RockSalt | CoalSeam => STRONG,
            _ if self.is_stone() || self.is_ore() || self.is_spring() => STRONG,
            _ if self.is_log() && !self.is_thin_log() => STRONG,
            Slab | TopSlab | ShingleSlab | ShingleTopSlab | ClayBricks | ClaySlab | ClayTopSlab | ClayWall => LIGHT,
            _ if self.is_planks() || self.is_shingles() || self.is_log() || self.is_leaves() => LIGHT,
            _ => SOFT,
        })
    }

    /// Whether one that's beside it can hold it. Only leaves hold on to leaves.
    pub fn holds_on_to(self, other: Self) -> bool {
        self.is_leaves() || !other.is_leaves()
    }
}

impl Block {
    /// Whether it stops what falls. Only snow doesn't, unless it's been made into a block to build with.
    pub fn stops_falling(self) -> bool {
        self.is_solid() && self != Block::Snow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_soft_reaches_less() {
        let reach = |block: Block| block.reach().unwrap();
        assert!(reach(Block::Dirt) < reach(Block::Planks) && reach(Block::Planks) < reach(Block::Stone));
        assert_eq!(reach(Block::Stairs), reach(Block::Planks));
        for block in [Block::Air, Block::Water, Block::Shrub, Block::Snow2] {
            assert_eq!(block.reach(), None, "{block:?}");
        }
        assert!(Block::ALL.iter().all(|b| b.reach().is_none_or(|r| i32::from(r) <= REACH)));
    }
}
