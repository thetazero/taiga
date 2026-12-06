//! The shape of the rocks lying on the ground: a few scattered stones, chiselled out of a block.

use crate::hands::march;
use crate::noise::hash;
use glam::{IVec3, Vec3};

/// A block is this many cells across, as its texture is this many pixels across.
pub const GRID: i32 = 16;

/// Each stone, from a corner up to another, in cells. None touch.
/// Their tops are at odd heights, so that none is level with snow, which would flicker.
pub const STONES: [(IVec3, IVec3); 4] = [
    (IVec3::new(2, 0, 4), IVec3::new(7, 3, 8)),
    (IVec3::new(9, 0, 10), IVec3::new(13, 3, 14)),
    (IVec3::new(11, 0, 3), IVec3::new(14, 1, 5)),
    (IVec3::new(4, 0, 12), IVec3::new(6, 1, 14)),
];

/// The stones in one block.
#[derive(Clone, Copy)]
pub struct Rocks {
    pos: IVec3,
    /// Quarter turns, so that not all blocks of them look the same.
    turns: u32,
}

impl Rocks {
    pub fn at(pos: IVec3) -> Self {
        Self { pos, turns: hash(pos.y as u32, pos.x, pos.z) % 4 }
    }

    /// Which stone fills a cell, if any does.
    pub fn stone_in(self, mut cell: IVec3) -> Option<usize> {
        for _ in 0..self.turns {
            cell = IVec3::new(cell.z, cell.y, GRID - 1 - cell.x);
        }
        STONES.iter().position(|&(min, max)| cell.cmpge(min).all() && cell.cmplt(max).all())
    }

    /// Whether a ray hits a stone within `reach` blocks.
    pub fn is_hit(self, from: Vec3, direction: Vec3, reach: f32) -> bool {
        let scale = GRID as f32;
        let from = (from - self.pos.as_vec3()) * scale;
        march(from, direction, reach * scale).any(|step| self.stone_in(step.pos).is_some())
    }
}
