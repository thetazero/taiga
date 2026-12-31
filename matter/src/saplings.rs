//! Saplings, and what trees and bushes grow on and through.

use crate::Block;

impl Block {
    pub fn is_sapling(self) -> bool {
        use Block::*;
        matches!(self, SpruceSapling | BirchSapling | PineSapling | LarchSapling)
    }

    /// Whether it can only be planted where there's enough soil for its roots.
    pub fn has_to_root(self) -> bool {
        self.is_sapling() || self.is_bush()
    }

    /// Whether trees and bushes grow on it.
    pub fn is_soil(self) -> bool {
        use Block::*;
        self.earth().is_some() || matches!(self, BogMoss | Peat)
    }

    /// Whether there may be roots in it, under soil.
    pub fn has_roots(self) -> bool {
        self.is_soil() || self.is_rock() || matches!(self, Block::Gravel | Block::BlackSand | Block::Mud | Block::Clay)
    }

    /// Whether a tree's block can take the place of another.
    pub fn grows_over(self, old: Block) -> bool {
        if self.is_leaves() { old.has_room() } else { old.can_be_crushed() || old.is_leaves() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trunks_break_what_is_worth_having() {
        for (old, log, leaves) in [
            (Block::Shrub, true, true),
            (Block::LooseDirt, true, true),
            (Block::CopperNugget, true, false),
            (Block::WildFlax, true, false),
            (Block::Planks, false, false),
        ] {
            let over = [Block::SpruceLog, Block::SpruceLeaves].map(|b| b.grows_over(old));
            assert_eq!(over, [log, leaves], "{old:?}");
        }
    }
}
