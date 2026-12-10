//! Flowers: some of the grass in clearings blooms, from spring until autumn. They grow as grass does, see `grass`.

use crate::climate::{Season, season, withers};
use crate::noise::{noise_over, place_hash01, smoothstep};
use crate::{Block, World};

/// How likely grass is to bloom in the middle of a patch of flowers, and between patches.
const RICH: f32 = 0.5;
const SPARSE: f32 = 0.02;

pub const FLOWERS: [Block; 3] = [Block::Fireweed, Block::Buttercup, Block::Harebell];

impl Block {
    pub fn is_flower(self) -> bool {
        FLOWERS.contains(&self)
    }
}

/// The flower that the grass in a column is, if it's one that blooms.
pub(crate) fn flower(seed: u32, x: i32, z: i32) -> Option<Block> {
    let noise = |salt: u32, across: f32| noise_over(seed ^ salt, x as f32, z as f32, across);
    let chance = SPARSE + (RICH - SPARSE) * smoothstep(0.0, 0.4, noise(0xF10, 16.0));
    // A patch is mostly of one kind.
    let kind = noise(0xF11, 40.0) + 0.5 * (place_hash01(seed ^ 0xF12, x, z) - 0.5);
    let kind = if kind < -0.15 { 0 } else { 1 + usize::from(kind > 0.15) };
    (place_hash01(seed ^ 0xF13, x, z) < chance).then_some(FLOWERS[kind])
}

/// Whether flowers bloom at a time and a z.
pub(crate) fn bloom(time: f64, z: f32) -> bool {
    !withers(z) || matches!(season(time), Season::Spring | Season::LateSummer)
}

impl World {
    /// What full-grown grass in a column looks like now, if it blooms.
    pub(crate) fn blooming(&self, x: i32, z: i32) -> Option<Block> {
        if bloom(self.time, z as f32) { flower(self.seed(), x, z) } else { None }
    }
}
