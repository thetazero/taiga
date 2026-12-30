//! Which of the four ways a block faces, and the same block turned another way.

use crate::Block;
use crate::block::{SHAPES, Table, WAYS};
use glam::IVec3;
use std::sync::LazyLock;

/// The first of each four blocks that only differ in which way they face, and are defined in the order of `WAYS`. Those
/// that come in kinds of wood are there in spruce. Stairs are in `SHAPES`.
const FIRSTS: [Block; 20] = [
    Block::Bed,
    Block::BedHead,
    Block::LargeBed,
    Block::Chair,
    Block::Shelf,
    Block::LitShelf,
    Block::Ladder,
    Block::Antlers,
    Block::DragonToothOnNorth,
    Block::SignOnNorth,
    Block::Trapdoor,
    Block::OpenTrapdoor,
    Block::ForgeDoor,
    Block::OpenForgeDoor,
    Block::TorchNorth,
    Block::LitTorchNorth,
    Block::CandleNorth,
    Block::LitCandleNorth,
    Block::TallowCandleNorth,
    Block::LitTallowCandleNorth,
];

impl Block {
    /// The first of the four that it's one of, in its own wood, and which of `WAYS` it faces.
    fn four(self) -> Option<(Self, usize)> {
        // It's asked all the time.
        static FOURS: LazyLock<Table<Option<(Block, usize)>>> = LazyLock::new(|| Block::table(Block::find_four));
        FOURS[self as usize]
    }

    fn find_four(self) -> Option<(Self, usize)> {
        let stairs = SHAPES.iter().flat_map(|shapes| shapes.stairs);
        FIRSTS.into_iter().chain(stairs).find_map(|first| {
            let i = (self.in_spruce() as usize).checked_sub(first as usize).filter(|&i| i < WAYS.len())?;
            Some((self.in_its_wood(|_| first), i))
        })
    }

    /// Which of the four ways it faces, if it's a block that does. What that means depends on the block: it's where the
    /// wall is that a ladder is on, where the back of a chair is, or which way stairs go up.
    pub fn way(self) -> Option<IVec3> {
        self.four().map(|(_, i)| WAYS[i])
    }

    /// The same, if it's one of the four that start with this one.
    pub(crate) fn way_from(self, first: Self) -> Option<IVec3> {
        self.four().filter(|four| four.0 == first).map(|(_, i)| WAYS[i])
    }

    /// The same block, facing that way, which has to be one of the four. Anything that doesn't face one is as it is.
    pub fn put_to(self, way: IVec3) -> Self {
        let Some((first, _)) = self.four() else { return self };
        let i = WAYS.iter().position(|&w| w == way).expect("it's one of the four ways");
        first.plus(i as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_faces_a_way_can_be_put_to_any_of_them() {
        for &block in Block::ALL {
            let Some(was) = block.way() else {
                assert_eq!(block.put_to(IVec3::X), block);
                continue;
            };
            assert_eq!(block.put_to(was), block);
            for way in WAYS {
                let put = block.put_to(way);
                assert_eq!((put.way(), put.wood(), put.put_to(was)), (Some(way), block.wood(), block));
            }
        }
    }
}
