//! The kinds of plants that animals eat.

use crate::Block;

impl Block {
    /// Ground that animals eat.
    pub fn is_grazed(self) -> bool {
        matches!(self, Block::Moss | Block::Lichen | Block::SandyLichen | Block::BogMoss)
    }

    /// What grows on the ground that animals eat, besides tall grass.
    pub fn is_browsed(self) -> bool {
        self.is_ripe_again()
            || matches!(self, Block::Mushroom | Block::CaveFungus | Block::Shrub | Block::Sedge | Block::Reeds)
            || self.cones().is_some()
    }

    /// The ground that's left of moss or lichen when that's eaten.
    pub fn when_grazed(self) -> Option<Block> {
        match self {
            Block::Moss | Block::Lichen => Some(Block::Needles),
            Block::SandyLichen => Some(Block::Sand),
            Block::BogMoss => Some(Block::Peat),
            _ => None,
        }
    }
}

/// The kinds of plants that animals eat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plant {
    /// And reeds and clover.
    Grass,
    Berries,
    /// And lichen.
    Moss,
    /// And sedge.
    Shrubs,
    Mushrooms,
    /// Those in caves.
    Fungi,
    /// On trees, and in the hoards of squirrels.
    Cones,
    /// What a player sowed.
    Crops,
}

/// How many kinds the land grows.
pub const PLANTS: usize = 7;

impl Plant {
    /// Those that the land grows.
    pub const ALL: [Plant; PLANTS] =
        [Plant::Grass, Plant::Berries, Plant::Moss, Plant::Shrubs, Plant::Mushrooms, Plant::Fungi, Plant::Cones];

    /// Which of them a block is that animals eat.
    pub fn of(block: Block) -> Self {
        match block {
            _ if block.is_ripe_bush() => Plant::Berries,
            _ if block.is_grazed() => Plant::Moss,
            Block::Shrub | Block::Sedge => Plant::Shrubs,
            Block::Mushroom => Plant::Mushrooms,
            Block::CaveFungus => Plant::Fungi,
            _ if block.cone_count().is_some() => Plant::Cones,
            _ if block.is_crop() => Plant::Crops,
            _ => Plant::Grass,
        }
    }
}
