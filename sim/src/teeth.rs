//! The teeth of ice dragons: they're put on a wall or the floor, as a trophy.

use crate::block::WAYS;
use crate::{Block, Sim, Target};
use glam::IVec3;

impl Sim {
    /// The tooth there would be if one is placed: on the wall that's looked at, or else on the floor.
    pub(crate) fn placed_tooth(&self, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let on = target.pos - pos;
        if WAYS.contains(&on) && self.world.at(target.pos).is_some_and(Block::holds_ladder) {
            return Some((pos, Block::tooth_on(on)));
        }
        let is_dry = !self.world.at(pos).is_some_and(Block::is_water);
        let stands = is_dry && self.world.at(pos - IVec3::Y).is_some_and(Block::is_level);
        stands.then_some((pos, Block::DragonTooth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, made};

    #[test]
    fn they_go_on_walls_and_floors_and_come_down_with_them() {
        let mut sim = made::sim(1, 1);
        sim.collapses = false;
        let wall = IVec3::new(8, made::GROUND + 20, 8);
        let (front, top) = (wall + IVec3::Z, wall + IVec3::Y);
        let target = |front| Target { pos: wall, front };
        assert_eq!(sim.placed_tooth(target(front), front), None, "there's nothing to put it on");
        sim.world.set(wall, Block::Planks);
        let placed = [front, top].map(|p| sim.placed_tooth(target(p), p));
        assert_eq!(placed, [(front, IVec3::NEG_Z), (top, IVec3::NEG_Y)].map(|(p, on)| Some((p, Block::tooth_on(on)))));
        for (p, block) in placed.into_iter().flatten() {
            sim.world.set(p, block);
        }
        sim.world.set(wall, Block::Air);
        sim.world.loosen(top);
        sim.tick_ladders();
        sim.drop_broken();
        assert_eq!([front, top].map(|p| sim.world.at(p)), [Some(Block::Air); 2]);
        let tooth = Item::Block(Block::DragonTooth);
        assert_eq!(sim.drops.iter().filter(|d| d.item == tooth).map(|d| d.batch.count).sum::<u32>(), 2);
    }
}
