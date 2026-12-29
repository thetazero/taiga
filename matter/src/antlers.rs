//! The antlers of a moose, which hang on a wall.

use crate::Block;
use crate::block::WAYS;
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
    pub fn antlers_on(on: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == on).expect("it's one of the four ways");
        Block::Antlers.plus(i as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_know_their_wall_and_are_carried_as_one_thing() {
        for on in WAYS {
            let hung = Block::antlers_on(on);
            assert_eq!((hung.antlers(), hung.as_carried()), (Some(on), Block::Antlers));
            assert!(!hung.is_solid() && hung.stands_in_snow() && !hung.blocks_light());
        }
    }
}
