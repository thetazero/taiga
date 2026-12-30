//! Leaves with cones on them.

use crate::Block;

impl Block {
    /// Whether it's leaves, or twigs, with cones on them.
    pub fn has_cones(self) -> bool {
        matches!(self, Block::SpruceCones | Block::PineCones | Block::LarchCones | Block::LarchTwigCones)
    }

    /// The same leaves without any. Anything else is as it is.
    pub fn without_cones(self) -> Self {
        match self {
            Block::SpruceCones => Block::SpruceLeaves,
            Block::PineCones => Block::PineLeaves,
            Block::LarchCones => Block::LarchLeaves,
            Block::LarchTwigCones => Block::LarchTwigs,
            other => other,
        }
    }

    /// The other way around, if cones grow on it.
    pub fn with_cones(self) -> Option<Self> {
        match self {
            Block::SpruceLeaves => Some(Block::SpruceCones),
            Block::PineLeaves => Some(Block::PineCones),
            Block::LarchLeaves => Some(Block::LarchCones),
            Block::LarchTwigs => Some(Block::LarchTwigCones),
            _ => None,
        }
    }

    /// How many cones there are to eat, on a tree or in a hoard, if any.
    pub fn cone_count(self) -> Option<u8> {
        if self.has_cones() { Some(1) } else { self.cones() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Block; 4] = [Block::SpruceCones, Block::PineCones, Block::LarchCones, Block::LarchTwigCones];

    #[test]
    fn leaves_with_cones_are_leaves_like_any_other() {
        for block in ALL {
            assert_eq!(block.without_cones().with_cones(), Some(block));
            let same = |is: fn(Block) -> bool| is(block) == is(block.without_cones());
            assert!(block.is_leaves() && same(Block::is_solid) && same(Block::stops_rain) && same(Block::is_shed));
            assert!(!block.lit_differently(block.without_cones()), "{block:?}");
        }
        assert_eq!(Block::LarchTwigCones.in_leaf(), Block::LarchCones, "winter doesn't take them");
        assert_eq!(Block::BirchLeaves.with_cones(), None);
    }
}
