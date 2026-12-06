//! The shape of the rocks lying on the ground: a pile of stones, chiselled out of a block.

use crate::hands::march;
use crate::noise::hash;
use glam::{IVec3, Vec3};

/// A block is this many cells across, as its texture is this many pixels across.
pub const GRID: i32 = 16;

/// Each stone's lowest corner and size, in cells. Where stones overlap, the first one is there.
const STONES: [(IVec3, IVec3); 6] = [
    (IVec3::new(2, 0, 3), IVec3::new(6, 5, 5)),
    (IVec3::new(8, 0, 2), IVec3::new(5, 4, 6)),
    (IVec3::new(9, 0, 8), IVec3::new(5, 5, 5)),
    (IVec3::new(3, 0, 8), IVec3::new(6, 4, 5)),
    (IVec3::new(6, 0, 12), IVec3::new(4, 3, 3)),
    (IVec3::new(5, 4, 5), IVec3::new(6, 4, 5)),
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
    pub fn stone(self, mut cell: IVec3) -> Option<usize> {
        for _ in 0..self.turns {
            cell = IVec3::new(cell.z, cell.y, GRID - 1 - cell.x);
        }
        STONES.iter().position(|&(min, size)| {
            let p = cell - min;
            let inside = p.cmpge(IVec3::ZERO).all() && p.cmplt(size).all();
            // Edges are chiselled off, other than those it lies on.
            let sides = [p.x == 0 || p.x == size.x - 1, p.y == size.y - 1, p.z == 0 || p.z == size.z - 1];
            inside && sides.into_iter().filter(|&s| s).count() < 2
        })
    }

    /// Whether a ray hits the pile within `reach` blocks.
    pub fn is_hit(self, from: Vec3, direction: Vec3, reach: f32) -> bool {
        let scale = GRID as f32;
        let from = (from - self.pos.as_vec3()) * scale;
        march(from, direction, reach * scale).any(|(_, cell)| self.stone(cell).is_some())
    }
}
