//! The shape of the rocks lying on the ground: a pile of stones, chiselled out of a block.

use crate::hands::march;
use crate::noise::hash;
use glam::{IVec3, Vec3};

/// A block is this many cells across, as its texture is this many pixels across.
pub const GRID: i32 = 16;

/// Each stone, from a corner up to another, in cells. Where stones overlap, the first one is there.
/// None is as high as one layer of snow, which would flicker.
pub const STONES: [(IVec3, IVec3); 7] = [
    (IVec3::new(4, 0, 4), IVec3::new(10, 4, 10)),
    (IVec3::new(10, 0, 5), IVec3::new(14, 3, 10)),
    (IVec3::new(5, 0, 10), IVec3::new(11, 3, 14)),
    (IVec3::new(7, 0, 1), IVec3::new(12, 3, 5)),
    (IVec3::new(1, 0, 6), IVec3::new(4, 3, 10)),
    (IVec3::new(6, 4, 5), IVec3::new(11, 6, 9)),
    (IVec3::new(12, 0, 11), IVec3::new(14, 1, 13)),
];

/// The pile in one block.
#[derive(Clone, Copy)]
pub struct Pile {
    pos: IVec3,
    /// Quarter turns, so that not all piles look the same.
    turns: u32,
}

impl Pile {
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

    /// Whether a ray hits the pile within `reach` blocks.
    pub fn is_hit(self, from: Vec3, direction: Vec3, reach: f32) -> bool {
        let scale = GRID as f32;
        let from = (from - self.pos.as_vec3()) * scale;
        march(from, direction, reach * scale).any(|step| self.stone_in(step.pos).is_some())
    }
}
