//! The shape of the rocks, nuggets and sticks lying on the ground: a few scattered pieces, chiselled out of a block.

use crate::hands::march;
use crate::noise::place_hash;
use crate::{Block, World};
use glam::{IVec3, Vec3};

/// A block is this many cells across, as its texture is this many pixels across.
pub const GRID: i32 = 16;

/// A piece, from a corner up to another, in cells.
type Piece = (IVec3, IVec3);

/// None touch. Their tops are at odd heights, so that none is level with snow, which would flicker.
const STONES: &[Piece] = &[
    (IVec3::new(2, 0, 4), IVec3::new(7, 3, 8)),
    (IVec3::new(9, 0, 10), IVec3::new(13, 3, 14)),
    (IVec3::new(11, 0, 3), IVec3::new(14, 1, 5)),
    (IVec3::new(4, 0, 12), IVec3::new(6, 1, 14)),
];

/// Their tops are as high as those of the others.
const STONE: &[Piece] = &[(IVec3::new(5, 0, 6), IVec3::new(10, 3, 10))];

const STICK: &[Piece] = &[
    (IVec3::new(1, 0, 7), IVec3::new(8, 1, 9)),
    (IVec3::new(8, 0, 8), IVec3::new(15, 1, 10)),
    (IVec3::new(5, 0, 5), IVec3::new(6, 1, 7)),
];

/// One lump.
const NUGGET: &[Piece] = &[
    (IVec3::new(6, 0, 6), IVec3::new(10, 3, 9)),
    (IVec3::new(5, 0, 7), IVec3::new(6, 1, 10)),
    (IVec3::new(6, 0, 9), IVec3::new(9, 1, 11)),
];

/// Two sticks, each a bit crooked and with a twig.
const STICKS: &[Piece] = &[
    (IVec3::new(1, 0, 4), IVec3::new(8, 1, 6)),
    (IVec3::new(8, 0, 5), IVec3::new(15, 1, 7)),
    (IVec3::new(5, 0, 2), IVec3::new(6, 1, 4)),
    (IVec3::new(3, 0, 12), IVec3::new(8, 1, 14)),
    (IVec3::new(8, 0, 11), IVec3::new(12, 1, 13)),
    (IVec3::new(12, 0, 10), IVec3::new(14, 1, 11)),
];

/// What lies in one block.
#[derive(Clone, Copy)]
pub struct Litter {
    pos: IVec3,
    pieces: &'static [Piece],
    /// How far below its block it lies, because what's under that isn't a full block.
    sunk: f32,
    /// Quarter turns, so that not all blocks of it look the same.
    turns: u32,
}

impl Litter {
    /// What lies at a position, if the block there is litter.
    pub fn of(block: Block, below: Block, pos: IVec3) -> Option<Self> {
        let pieces = match block {
            Block::Pebbles => STONES,
            Block::CopperNugget | Block::IronNugget => NUGGET,
            Block::Sticks => STICKS,
            Block::LoneRock => STONE,
            Block::LoneStick => STICK,
            _ => return None,
        };
        let sunk = if below.is_thin_snow() { 1.0 - below.height() } else { 0.0 };
        Some(Self { pos, pieces, sunk, turns: place_hash(pos.y as u32, pos.x, pos.z) % 4 })
    }

    pub fn at(world: &World, pos: IVec3) -> Option<Self> {
        Self::of(world.at(pos)?, world.at(pos - IVec3::Y)?, pos)
    }

    /// Where its first cell's corner is.
    pub fn corner(self) -> Vec3 {
        self.pos.as_vec3() - Vec3::Y * self.sunk
    }

    /// Which piece fills a cell, if any does.
    pub fn piece_in(self, mut cell: IVec3) -> Option<usize> {
        for _ in 0..self.turns {
            cell = IVec3::new(cell.z, cell.y, GRID - 1 - cell.x);
        }
        self.pieces.iter().position(|&(min, max)| cell.cmpge(min).all() && cell.cmplt(max).all())
    }

    /// Whether a ray hits a piece within `reach` blocks.
    pub fn is_hit(self, from: impl Into<Vec3>, direction: Vec3, reach: f32) -> bool {
        let scale = GRID as f32;
        let from = (from.into() - self.corner()) * scale;
        march(from, direction, reach * scale).any(|step| self.piece_in(step.pos).is_some())
    }
}
