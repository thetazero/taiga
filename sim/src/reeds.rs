//! Reeds: two blocks high, in stands along banks and shores, and by the pools of bogs. They're generated, eaten and grow
//! back by their lower block, and the upper one follows it.

use crate::chunk::{Chunk, HEIGHT};
use crate::noise::smoothstep;
use crate::{Block, World};
use glam::IVec3;

/// Whether reeds grow on some ground so high above the water, if that's near.
pub(crate) fn root_in(ground: Block, above_water: i32) -> bool {
    use Block::{BogMoss, Clay, Grass, LushGrass, Moss, Mud, Needles};
    let soft = matches!(ground, Mud | Clay | BogMoss | Grass | LushGrass | Moss | Needles);
    soft && (0..=1).contains(&above_water)
}

/// How likely they are in a column by water. `stand` is noise: most shores are in between stands, which are dense.
pub(crate) fn density(stand: f32) -> f32 {
    0.8 * smoothstep(0.05, 0.25, stand)
}

/// Plants that leave stubble when they're cut or eaten, and grow back from it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stubble {
    Reeds,
    Shrub,
    Sedge,
}

impl Stubble {
    pub const ALL: [Self; 3] = [Stubble::Reeds, Stubble::Shrub, Stubble::Sedge];

    /// What it is while it's cut, and full-grown.
    pub fn block(self, grown: bool) -> Block {
        match (self, grown) {
            (_, false) => Block::ReedStubble.plus(self as u8),
            (Stubble::Reeds, _) => Block::Reeds,
            (Stubble::Shrub, _) => Block::Shrub,
            (Stubble::Sedge, _) => Block::Sedge,
        }
    }
}

impl Block {
    /// Which one this is the stubble of.
    pub fn stubble(self) -> Option<Stubble> {
        Stubble::ALL.into_iter().find(|s| s.block(false) == self)
    }

    /// The stubble that's left when it's cut or eaten.
    pub(crate) fn cut(self) -> Option<Block> {
        Stubble::ALL.into_iter().find(|s| s.block(true) == self).map(|s| s.block(false))
    }
}

impl Chunk {
    /// The upper block goes when what's under it isn't reeds anymore.
    pub(crate) fn drop_reeds_top(&mut self, x: i32, y: i32, z: i32) {
        let is_top = y + 1 < HEIGHT && self.get(x, y + 1, z) == Block::ReedsTop;
        if is_top && self.get(x, y, z) != Block::Reeds {
            self.set(x, y + 1, z, Block::Air);
        }
    }
}

impl World {
    /// Whether stubble that's planted here would grow.
    pub(crate) fn can_root_stubble(&self, stubble: Stubble, foot: IVec3) -> bool {
        let ground = foot - IVec3::Y;
        match (stubble, self.at(ground)) {
            (_, None) => false,
            (Stubble::Reeds, Some(on)) => root_in(on, 0) && self.height_over_water(ground) <= 1.0,
            (_, Some(on)) => self.can_root(foot) || on == Block::Mud,
        }
    }

    /// A block changed: the upper one of reeds comes and goes with the lower one.
    pub(crate) fn match_reeds_top(&mut self, p: IVec3, before: Block, after: Block) {
        let above = p + IVec3::Y;
        match self.at(above) {
            Some(Block::Air) if after == Block::Reeds && before != after => self.set_snow(above, Block::ReedsTop),
            // Snow around it stays.
            Some(Block::ReedsTop) if after != Block::Reeds => self.set_snow(above, self.left_without(above)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, made};

    #[test]
    fn they_grow_on_soft_ground_at_the_waterline() {
        for ground in [Block::Mud, Block::BogMoss, Block::Grass] {
            assert!(root_in(ground, 0) && root_in(ground, 1), "{ground:?}");
            assert!(!root_in(ground, -1) && !root_in(ground, 2), "{ground:?}");
        }
        assert!(!root_in(Block::Gravel, 0) && !root_in(Block::Stone, 0));
        assert!(density(-0.2) == 0.0 && density(0.4) > 0.7);
    }

    #[test]
    fn both_blocks_come_and_go_together() {
        let mut sim = made::sim(1, 2);
        let p = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let top = p + IVec3::Y;
        let here = |sim: &crate::Sim| [p, top].map(|p| sim.world.at(p).unwrap());
        for cut in [p, top] {
            sim.world.set(p - IVec3::Y, Block::Mud);
            sim.world.set(p, Block::Reeds);
            assert_eq!(here(&sim), [Block::Reeds, Block::ReedsTop]);
            let given = sim.gather(cut, sim.world.at(cut).unwrap());
            assert!(given.iter().any(|(item, batch)| *item == Item::Reeds && batch.count > 0));
            assert_eq!(here(&sim), [Block::ReedStubble, Block::Air]);
        }
        // Over deep snow, what lies around the top comes down by itself.
        sim.world.set(p, Block::Reeds);
        sim.world.bury(p, 8);
        sim.world.bury(top, 3);
        sim.world.set(p, Block::Planks);
        assert_eq!(here(&sim), [Block::Planks, Block::Snow3]);
    }
}
