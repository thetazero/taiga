//! Saplings, and what trees, bushes and clover grow on and through.

use crate::Block;

impl Block {
    pub fn is_sapling(self) -> bool {
        use Block::*;
        matches!(self, SpruceSapling | BirchSapling | PineSapling | LarchSapling)
    }

    /// What soil a sapling grows well on, in words. How well each really does is in `worldgen/src/soil.rs`, which tests this.
    pub fn likes(self) -> Option<&'static str> {
        Some(match self {
            Block::SpruceSapling => "likes deep dirt or dark earth",
            Block::BirchSapling => "likes dark earth",
            Block::PineSapling => "likes dry sand or dirt",
            Block::LarchSapling => "likes damp dirt or dark earth",
            _ => return None,
        })
    }

    /// Whether it can only be planted where there's enough soil for its roots.
    pub fn has_to_root(self) -> bool {
        self.is_sapling() || self.regrows()
    }

    /// Whether trees, bushes and clover grow on it.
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
