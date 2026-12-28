//! The chunks that the world is cut up into: where each is, and which columns are in it.

use crate::ranks::Sorts;
use crate::torus::{AROUND, wrap_cell};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

/// Width of a chunk along x and z, in blocks.
pub const SIZE: i32 = 16;
/// Height of the world, in blocks.
pub const HEIGHT: i32 = 512;

/// All columns of a chunk, in the order of `nth_column`.
pub fn all_columns() -> impl Iterator<Item = (i32, i32)> + Clone {
    (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z)))
}

/// Where a column of the world is in its chunk.
#[inline]
pub fn in_chunk(x: i32, z: i32) -> (i32, i32) {
    (x.rem_euclid(SIZE), z.rem_euclid(SIZE))
}

/// Which of `all_columns` a column is, of the world or of a chunk.
#[inline]
pub fn nth_column(x: i32, z: i32) -> usize {
    let (x, z) = in_chunk(x, z);
    (x * SIZE + z) as usize
}

/// Where a chunk is. It's the same one however often someone went around the world to get there: see `torus`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl PartialEq for ChunkPos {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        let (x, z) = (self.x - other.x, self.z - other.z);
        (x | z) == 0 || (x % CHUNKS_AROUND == 0 && z % CHUNKS_AROUND == 0)
    }
}

impl Eq for ChunkPos {}

impl Hash for ChunkPos {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.x.rem_euclid(CHUNKS_AROUND), self.z.rem_euclid(CHUNKS_AROUND)).hash(state);
    }
}

impl ChunkPos {
    pub fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    pub fn containing(p: impl Into<Vec3>) -> Self {
        let p = p.into();
        Self::of_block(p.x.floor() as i32, p.z.floor() as i32)
    }

    pub fn of_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(SIZE), z.div_euclid(SIZE))
    }

    /// Its columns, as in the world.
    pub fn columns(self) -> impl Iterator<Item = (i32, i32)> + Clone {
        all_columns().map(move |(x, z)| (self.x * SIZE + x, self.z * SIZE + z))
    }

    /// Whether it's no more than so many chunks from another along either axis.
    pub fn is_within(self, other: Self, reach: i32) -> bool {
        let off = |by| wrap_cell(by, SIZE).abs() <= reach;
        off(self.x - other.x) && off(self.z - other.z)
    }

    pub fn distance_squared(self, other: Self) -> i32 {
        let off = |a: i32, b: i32| wrap_cell(a - b, SIZE).pow(2);
        off(self.x, other.x) + off(self.z, other.z)
    }

    /// Every position within `radius`, nearest first.
    pub fn within(self, radius: i32) -> Vec<Self> {
        let mut all: Vec<_> = self.around(radius).collect();
        all.sort_by_rank(|p| p.distance_squared(self));
        all
    }

    /// The same in no particular order, which is quicker.
    pub fn around(self, radius: i32) -> impl Iterator<Item = Self> {
        (-radius..=radius)
            .flat_map(move |x| (-radius..=radius).map(move |z| Self::new(self.x + x, self.z + z)))
            .filter(move |p| p.distance_squared(self) <= radius * radius)
    }
}

/// How many chunks there are around the world.
const CHUNKS_AROUND: i32 = AROUND / SIZE;
