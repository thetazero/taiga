//! The antlers of a moose: they hang on a wall, as a trophy.

use crate::block::WAYS;
use crate::{Block, Sim, Target};
use glam::IVec3;

impl Block {
    /// Where the wall is that antlers hang on.
    pub fn antlers(self) -> Option<IVec3> {
        self.nth(Block::Antlers, Block::AntlersWest).map(|i| WAYS[usize::from(i)])
    }

    pub fn is_antlers(self) -> bool {
        self.antlers().is_some()
    }

    /// Some on a wall that's that way from them.
    pub(crate) fn antlers_on(on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        Block::Antlers.plus(i as u8)
    }
}

impl Sim {
    /// The antlers there would be if some are placed: on the wall that's looked at.
    pub(crate) fn placed_antlers(&self, target: Target, pos: IVec3) -> Option<(IVec3, Block)> {
        let on = target.pos - pos;
        let holds = WAYS.contains(&on) && self.world.at(target.pos).is_some_and(Block::holds_ladder);
        holds.then(|| (pos, Block::antlers_on(on)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn they_know_their_wall_and_are_carried_as_one_thing() {
        for on in WAYS {
            let hung = Block::antlers_on(on);
            assert_eq!((hung.antlers(), hung.as_carried()), (Some(on), Block::Antlers));
            assert!(!hung.is_solid() && hung.stands_in_snow() && !hung.blocks_light());
        }
    }

    #[test]
    fn they_only_go_on_walls_and_come_down_with_them() {
        let mut sim = made::sim(1, 1);
        let wall = IVec3::new(8, made::GROUND + 2, 8);
        let front = wall + IVec3::Z;
        for p in [wall, front, wall - IVec3::Y] {
            sim.world.set(p, Block::Air);
        }
        let target = |front| Target { pos: wall, front };
        assert_eq!(sim.placed_antlers(target(front), front), None, "there's no wall");
        sim.world.set(wall, Block::Planks);
        let placed = sim.placed_antlers(target(front), front);
        assert_eq!(placed, Some((front, Block::antlers_on(IVec3::NEG_Z))));
        assert_eq!(sim.placed_antlers(target(wall + IVec3::Y), wall + IVec3::Y), None, "that's its top");
        sim.world.set(front, placed.unwrap().1);
        sim.world.set(wall, Block::Air);
        sim.tick_ladders();
        assert_eq!(sim.world.at(front), Some(Block::Air));
        assert!(sim.drops.iter().any(|d| d.item == crate::Item::Block(Block::Antlers)));
    }
}
