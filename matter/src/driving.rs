//! What axles drive: the bellows and mills that they end at.

use crate::{Block, SIDES};
use glam::IVec3;

impl Block {
    /// How much it holds back an axle that drives it, if one can.
    pub fn drags(self) -> Option<f32> {
        match self {
            Block::Bellows => Some(0.1),
            Block::Mill => Some(0.15),
            _ => None,
        }
    }
}

/// On which side of bellows or a mill the axle is that drives it, if one does. `next` is what's beside it. If there are
/// more, it's only the first.
pub fn driven_from(block: Block, next: impl Fn(IVec3) -> Block) -> Option<IVec3> {
    block.drags()?;
    let is_driver = |side: &IVec3| {
        let beside = next(*side);
        beside.turner().is_some() && beside.axis() == side.abs()
    };
    SIDES.into_iter().find(is_driver)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_axle_that_ends_at_it_drives_it() {
        let by = |block: Block, side: IVec3, beside: Block| {
            driven_from(block, |to| if to == side { beside } else { Block::Air })
        };
        for block in [Block::Bellows, Block::Mill] {
            assert_eq!(by(block, IVec3::NEG_X, Block::AxleX), Some(IVec3::NEG_X));
            assert_eq!(by(block, IVec3::Z, Block::WaterWheel), Some(IVec3::Z));
            // One that goes past.
            assert_eq!(by(block, IVec3::X, Block::Axle), None);
            assert_eq!(by(block, IVec3::Y, Block::Axle), None);
        }
        assert_eq!(by(Block::Crate, IVec3::X, Block::AxleX), None);
    }
}
