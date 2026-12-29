//! Reeds: two blocks high, in stands along banks and shores, and by the pools of bogs. They're generated, eaten and come
//! up by their lower block, and the upper one follows it.

use crate::Block;
use crate::chunk::{Chunk, HEIGHT};
use crate::noise::smoothstep;

/// Whether reeds grow on some ground so high above the water, if that's near.
pub fn root_in(ground: Block, above_water: i32) -> bool {
    use Block::{BogMoss, Clay, Grass, LushGrass, Moss, Mud, Needles};
    let soft = matches!(ground, Mud | Clay | BogMoss | Grass | LushGrass | Moss | Needles);
    soft && (0..=1).contains(&above_water)
}

/// How likely they are in a column by water. `stand` is noise: most shores are in between stands, which are dense.
pub fn density(stand: f32) -> f32 {
    0.8 * smoothstep(0.05, 0.25, stand)
}

impl Chunk {
    /// The upper block goes when what's under it isn't reeds anymore.
    pub fn drop_reeds_top(&mut self, x: i32, y: i32, z: i32) {
        let is_top = y + 1 < HEIGHT && self.get(x, y + 1, z) == Block::ReedsTop;
        if is_top && self.get(x, y, z) != Block::Reeds {
            self.set(x, y + 1, z, Block::Air);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_grow_on_soft_ground_at_the_waterline() {
        for ground in [Block::Mud, Block::BogMoss, Block::Grass] {
            assert!(root_in(ground, 0) && root_in(ground, 1), "{ground:?}");
            assert!(!root_in(ground, -1) && !root_in(ground, 2), "{ground:?}");
        }
        assert!(!root_in(Block::Gravel, 0) && !root_in(Block::Stone, 0));
        assert!(density(-0.2) == 0.0 && density(0.4) > 0.7);
    }
}
