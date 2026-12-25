//! Tall grass. A sprout comes up by chance, see `wild`, and gets higher by a stage at a time. There's nothing else to know
//! of it than its blocks.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, all_columns};
use crate::flowers::flower;
use crate::noise::{noise_over, place_hash01};
use crate::{Block, World};
use glam::IVec3;

/// How many stages of growth there are.
pub const STAGES: u8 = 5;
/// The tallest that's only one block.
pub(crate) const ONE_BLOCK: u8 = 3;
/// How many warm days it takes on average until it's that high, by stage. It's also how long grass takes to spread by a block.
pub const STAGE_DAYS: f32 = 0.2;
/// The same for those above. So it's of all heights for most of a summer.
const HIGHER_DAYS: f32 = 8.0 / 3.0;

impl Block {
    /// Tall grass at a stage from 1 up, and what's above it. None at all is air.
    pub(crate) fn of_grass(stage: u8) -> (Self, Self) {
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
    pub(crate) fn grass_stage(self) -> Option<u8> {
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
    pub(crate) fn of_snowy_grass(layers: u8) -> Self {
        match layers {
            0 | 8.. => Block::of_snow(layers),
            n => Block::SnowyGrass1.plus(n - 1),
        }
    }

    /// What it becomes when the first snow falls on it.
    pub(crate) fn snowed_on(self) -> Self {
        match self {
            Block::TallGrass3 | Block::TallGrass4 | Block::TallGrass5 => Block::SnowyGrass1,
            _ if self.is_flower() => Block::SnowyGrass1,
            _ => Block::Snow1,
        }
    }

    /// Whether the top of tall grass stands on it.
    fn holds_grass_top(self) -> bool {
        self.is_tall_grass() || self.snowy_grass().is_some() || matches!(self.snow(), Some((8, _)))
    }

    /// The upper block of tall grass.
    pub fn is_grass_top(self) -> bool {
        matches!(self, Block::TallGrassTop4 | Block::TallGrassTop5)
    }
}

/// Whether snow takes tall grass that so many layers lie around, and lay before: once it's a full block, or melts.
pub(crate) fn goes_in_snow(before: u8, now: u8) -> bool {
    now >= 8 || (now == 0 && before > 0)
}

/// How much of the ground tall grass grows on around here, if that's grassy: in some, it's dense.
pub(crate) fn density(seed: u32, x: i32, z: i32) -> f32 {
    (0.35 + 0.8 * noise_over(seed ^ 0x6A, x as f32, z as f32, 20.0)).clamp(0.05, 0.85)
}

/// How many warm days it takes on average to get from this stage to the next.
pub(crate) fn days_to_next(stage: u8) -> f32 {
    if stage < ONE_BLOCK { STAGE_DAYS } else { HIGHER_DAYS }
}

/// How much of the grass grows right under leaves in new land.
pub(crate) const UNDER_LEAVES: f32 = 0.5;

/// A chunk that was just generated gets tall grass, some of every stage, and flowers.
pub(crate) fn sow(seed: u32, pos: ChunkPos, chunk: &mut Chunk) {
    for (x, z) in all_columns() {
        let (at_x, at_z) = (pos.x * SIZE + x, pos.z * SIZE + z);
        // Under trees, too, but less of it.
        let top = chunk.top(x, z);
        let lets_by = |y: i32| chunk.get(x, y, z).is_leaves() || !chunk.get(x, y, z).is_solid();
        let y = (1..=top).rev().find(|&y| !lets_by(y)).unwrap_or(0);
        let share = density(seed, at_x, at_z) * if y == top { 1.0 } else { UNDER_LEAVES };
        let is_free = |y: i32| y < HEIGHT && chunk.get(x, y, z) == Block::Air;
        if !chunk.get(x, y, z).is_grassy() || !is_free(y + 1) || place_hash01(seed ^ 0x6B, at_x, at_z) >= share {
            continue;
        }
        let stage = 1 + (place_hash01(seed ^ 0x6E, at_x, at_z) * f32::from(STAGES)) as u8;
        let stage = if is_free(y + 2) { stage } else { stage.min(ONE_BLOCK) };
        let (block, top) = flower(seed, 0, at_x, at_z).map_or(Block::of_grass(stage), |f| (f, Block::Air));
        chunk.set(x, y + 1, z, block);
        if top != Block::Air {
            chunk.set(x, y + 2, z, top);
        }
    }
}

impl World {
    /// The top of tall grass goes when what's under it does.
    pub(crate) fn drop_grass_top(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        if !self.at(p).is_some_and(Block::holds_grass_top) && self.at(above).is_some_and(Block::is_grass_top) {
            self.put(above, Block::Air);
        }
    }
}
