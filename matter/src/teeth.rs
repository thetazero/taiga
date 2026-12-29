//! The teeth of ice dragons, which hang on a wall or stand on the floor.

use crate::Block;
use crate::block::WAYS;
use glam::IVec3;

impl Block {
    /// Which way what a tooth is on is from it: a wall, or down.
    pub fn tooth(self) -> Option<IVec3> {
        let i = self.nth(Block::DragonTooth, Block::DragonToothOnWest)?;
        Some(i.checked_sub(1).map_or(IVec3::NEG_Y, |i| WAYS[usize::from(i)]))
    }

    pub fn is_tooth(self) -> bool {
        self.tooth().is_some()
    }

    /// One on a wall that's that way from it, or else on the floor.
    pub fn tooth_on(on: IVec3) -> Self {
        Block::DragonTooth.plus(WAYS.iter().position(|&way| way == on).map_or(0, |i| i as u8 + 1))
    }

    /// Whether it's off an animal, to look at.
    pub fn is_trophy(self) -> bool {
        self.is_antlers() || self.is_tooth()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_know_what_they_are_on_and_are_carried_as_one_thing() {
        for on in WAYS.into_iter().chain([IVec3::NEG_Y]) {
            let put = Block::tooth_on(on);
            assert_eq!((put.tooth(), put.as_carried()), (Some(on), Block::DragonTooth));
            assert_eq!((put.hung(), put.needs_floor()), (Some(on).filter(|on| on.y == 0), on.y != 0));
            assert!(!put.is_solid() && put.stands_in_snow() && !put.blocks_light());
        }
        assert_eq!(Block::tooth_on(WAYS[0]).spun(1).tooth(), Some(crate::spun::spin(WAYS[0], 1)));
    }
}
