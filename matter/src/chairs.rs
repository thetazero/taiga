//! Chairs.

use crate::Block;
use glam::IVec3;

/// How high the seat is. Like a bed, that's too high to walk onto without jumping.
pub const SEAT: f32 = 9.0 / 16.0;

impl Block {
    /// Which way the back of a chair is. It faces the other way.
    pub fn chair(self) -> Option<IVec3> {
        self.in_spruce().way_from(Block::Chair)
    }

    pub fn is_chair(self) -> bool {
        self.chair().is_some()
    }
}
