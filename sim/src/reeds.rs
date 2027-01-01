//! Reeds in the world: the upper block follows the lower one.

use crate::{Block, World};
use glam::IVec3;

impl World {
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
    fn both_blocks_come_and_go_together() {
        let mut sim = made::sim(1, 2);
        let p = sim.world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let top = p + IVec3::Y;
        let here = |sim: &crate::Sim| [p, top].map(|p| sim.world.at(p).unwrap());
        for cut in [p, top] {
            sim.world.set(p - IVec3::Y, Block::Mud);
            sim.world.set(p, Block::Reeds);
            assert_eq!(here(&sim), [Block::Reeds, Block::ReedsTop]);
            let reeds = sim.world.at(cut).unwrap();
            let given = sim.turn().gather(cut, reeds);
            assert!(given.iter().any(|(item, batch)| *item == Item::Reeds && batch.count > 0));
            assert_eq!(here(&sim), [Block::Air; 2]);
        }
        // Over deep snow, what lies around the top comes down by itself.
        sim.world.set(p, Block::Reeds);
        sim.world.bury(p, 8);
        sim.world.bury(top, 3);
        sim.world.set(p, Block::Planks);
        assert_eq!(here(&sim), [Block::Planks, Block::Snow3]);
    }
}
