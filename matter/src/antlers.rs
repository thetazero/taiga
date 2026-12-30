//! The antlers of a moose, which hang on a wall.

use crate::Block;
use glam::IVec3;

impl Block {
    /// Where the wall is that antlers hang on.
    pub fn antlers(self) -> Option<IVec3> {
        self.way_from(Block::Antlers)
    }

    pub fn is_antlers(self) -> bool {
        self.antlers().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;

    #[test]
    fn they_know_their_wall_and_are_carried_as_one_thing() {
        for on in WAYS {
            let hung = Block::Antlers.put_to(on);
            assert_eq!((hung.antlers(), hung.as_carried()), (Some(on), Block::Antlers));
            assert!(!hung.is_solid() && hung.stands_in_snow() && !hung.blocks_light());
        }
    }
}
