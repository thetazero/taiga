//! Chairs.

use crate::Block;
use crate::block::WAYS;
use glam::IVec3;

/// How high the seat is. Like a bed, that's too high to walk onto without jumping.
pub const SEAT: f32 = 0.53;

impl Block {
    /// Which way the back of a chair is. It faces the other way.
    pub fn chair(self) -> Option<IVec3> {
        Some(WAYS[usize::from(self.in_spruce().nth(Block::Chair, Block::ChairWest)?)])
    }

    pub fn is_chair(self) -> bool {
        self.chair().is_some()
    }

    /// The same chair, with its back that way.
    pub fn backed_to(self, back: IVec3) -> Self {
        let i = WAYS.iter().position(|&way| way == back).expect("it's one of the four ways");
        self.in_its_wood(|_| Block::Chair.plus(i as u8))
    }
}
