//! Leaves that drop in autumn, and the twigs that they are until spring.

use crate::Block;

/// Leaves, and the twigs that they are in winter.
pub const SHED: [(Block, Block); 3] = [
    (Block::BirchLeaves, Block::BirchTwigs),
    (Block::LarchLeaves, Block::LarchTwigs),
    (Block::LarchCones, Block::LarchTwigCones),
];

impl Block {
    /// Leaves that are gone in winter, but for the twigs, or those twigs.
    pub fn is_shed(self) -> bool {
        SHED.iter().any(|(leaves, twigs)| self == *leaves || self == *twigs)
    }

    /// Whether it's what's left of leaves in winter. Rain and snow fall through.
    pub fn is_twigs(self) -> bool {
        SHED.iter().any(|(_, twigs)| self == *twigs)
    }

    /// The leaves that twigs have in summer. Anything else is as it is.
    pub fn in_leaf(self) -> Self {
        SHED.iter().find(|(_, twigs)| self == *twigs).map_or(self, |(leaves, _)| *leaves)
    }

    /// The other way around.
    pub fn without_leaves(self) -> Self {
        SHED.iter().find(|(leaves, _)| self == *leaves).map_or(self, |(_, twigs)| *twigs)
    }
}
