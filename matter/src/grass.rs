//! Tall grass, at each of its stages, and with snow around it.

use crate::Block;

/// How many stages of growth there are.
pub const STAGES: u8 = 5;
/// The tallest that's only one block.
pub const ONE_BLOCK: u8 = 3;

impl Block {
    /// Tall grass at a stage from 1 up, and what's above it. None at all is air.
    pub fn of_grass(stage: u8) -> (Self, Self) {
        match stage {
            0 => (Block::Air, Block::Air),
            1 => (Block::TallGrass1, Block::Air),
            2 => (Block::TallGrass2, Block::Air),
            3 => (Block::TallGrass3, Block::Air),
            4 => (Block::TallGrass4, Block::TallGrassTop4),
            _ => (Block::TallGrass5, Block::TallGrassTop5),
        }
    }

    /// The stage that it's the lower block of tall grass at. Not flowers.
    pub fn grass_stage(self) -> Option<u8> {
        (1..=STAGES).find(|&stage| Self::of_grass(stage).0 == self)
    }

    pub fn is_tall_grass(self) -> bool {
        self.nth(Block::TallGrass1, Block::TallGrassTop5).is_some()
    }

    /// How many layers of snow lie around it, 1 to 7, if it's snowy grass.
    pub fn snowy_grass(self) -> Option<u8> {
        Some(self.nth(Block::SnowyGrass1, Block::SnowyGrass7)? + 1)
    }

    /// Snowy grass among this many layers of snow: none of it is air, and a full block hides the grass.
    pub fn of_snowy_grass(layers: u8) -> Self {
        match layers {
            0 | 8.. => Block::of_snow(layers),
            n => Block::SnowyGrass1.plus(n - 1),
        }
    }

    /// What it becomes when the first snow falls on it.
    pub fn snowed_on(self) -> Self {
        match self {
            Block::TallGrass3 | Block::TallGrass4 | Block::TallGrass5 => Block::SnowyGrass1,
            _ if self.is_flower() => Block::SnowyGrass1,
            _ => Block::Snow1,
        }
    }

    /// Whether the top of tall grass stands on it.
    pub fn holds_grass_top(self) -> bool {
        self.is_tall_grass() || self.snowy_grass().is_some() || matches!(self.snow(), Some((8, _)))
    }

    /// The upper block of tall grass.
    pub fn is_grass_top(self) -> bool {
        matches!(self, Block::TallGrassTop4 | Block::TallGrassTop5)
    }
}
