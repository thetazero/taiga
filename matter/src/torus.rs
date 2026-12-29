//! The world is a torus: past any side of it is the opposite one.
//!
//! Every place has one set of coordinates, from -16,000 up to 16,000. Someone who walks across the seam between those is at
//! the other end of them from one step to the next, and nothing else is moved for that:
//!
//! - What moves about is at a `Point`, which wraps by itself. How far one is from another is always the short way around, and
//!   so is how far that is along x or z.
//! - A `ChunkPos` equals any other of the same chunk, and `Places` and `PlaceSet` find what's in a place by any coordinates
//!   that it could have. `settle` gives the ones that it does have.
//! - Land is the same wherever it's asked for: what makes it, and what keeps it once it's made, `wrap` first.
//!
//! A `Vec3` or `IVec3` is for what's local: how far something is from somewhere, or which way. What's counted from a place,
//! like the blocks around it, may be past the seam, and that's fine. What `IVec3`s can't do is tell how far two blocks are
//! from each other: use `off`, or `near` to have one next to the other, and `same` rather than `==`. `raw` is for what does
//! depend on where in the world it is, like climate, and for drawing. Never subtract or compare what it gives. What's to be
//! random but always the same in a place uses `place_hash` and `noise_over`.
//!
//! CI runs the tests again with the seam right where everyone starts, so what doesn't work across it fails.

use crate::ChunkPos;
use crate::chunk::SIZE;
use glam::{IVec2, IVec3};

/// How far it is around the world, along x and z, in blocks.
pub const AROUND: i32 = 32_000;
const _: () = assert!(AROUND % crate::chunk::SIZE == 0);

/// The one of the coordinates of a place that's in the middle of the world: from -16,000 up to 16,000.
pub fn wrap(v: i32) -> i32 {
    (v + AROUND / 2).rem_euclid(AROUND) - AROUND / 2
}

/// Where the coordinates of places start. Tests also run with `TAIGA_SEAM` set, which has the seam go right through where
/// everyone starts, rather than through the other side of the world: then what doesn't work across it fails there.
#[cfg(debug_assertions)]
pub fn start() -> i32 {
    static START: std::sync::LazyLock<i32> =
        std::sync::LazyLock::new(|| if std::env::var_os("TAIGA_SEAM").is_some() { 0 } else { -AROUND / 2 });
    *START
}

#[cfg(not(debug_assertions))]
#[inline]
pub fn start() -> i32 {
    -AROUND / 2
}

/// The coordinate that what's kept at a place has, of all those that it could have. `wrap` is for what's the same wherever
/// the seam is: how far it is to something, and how land is made.
pub fn settle(v: i32) -> i32 {
    let start = start();
    (v - start).rem_euclid(AROUND) + start
}

pub fn settle_chunk(pos: ChunkPos) -> ChunkPos {
    let settle = |v: i32| settle(v * SIZE).div_euclid(SIZE);
    ChunkPos::new(settle(pos.x), settle(pos.z))
}

/// How far `wrap` moves a column back, in blocks: add it to what was found there.
pub fn laps(x: i32, z: i32) -> IVec2 {
    IVec2::new(x - wrap(x), z - wrap(z))
}

/// The same as `wrap` for what's in square cells, in cells.
pub fn wrap_cell(v: i32, width: i32) -> i32 {
    debug_assert!(AROUND % width == 0);
    let around = AROUND / width;
    (v + around / 2).rem_euclid(around) - around / 2
}

pub fn wrap_chunk(pos: ChunkPos) -> ChunkPos {
    let wrap = |v| wrap_cell(v, crate::chunk::SIZE);
    ChunkPos::new(wrap(pos.x), wrap(pos.z))
}

/// The coordinate of a place that's the closest to some other.
pub fn closest(v: f32, to: f32) -> f32 {
    let around = AROUND as f32;
    v - ((v - to) / around).round() * around
}

/// The same for a place: which of those it is doesn't matter to anything, but it may to what's counted from there.
pub fn near(p: IVec3, to: IVec3) -> IVec3 {
    to + off(p, to)
}

/// How far it is to a block from another, the short way around.
pub fn off(to: IVec3, from: IVec3) -> IVec3 {
    let by = to - from;
    IVec3::new(wrap(by.x), by.y, wrap(by.z))
}

/// The same along x and z.
pub fn off_flat(to: IVec2, from: IVec2) -> IVec2 {
    let by = to - from;
    IVec2::new(wrap(by.x), wrap(by.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: i32 = AROUND / 2;

    #[test]
    fn it_wraps() {
        assert_eq!([0, HALF - 1, HALF, -HALF, AROUND + 5].map(wrap), [0, HALF - 1, -HALF, -HALF, 5]);
        assert_eq!(laps(HALF, -HALF - 1), IVec2::new(AROUND, -AROUND));
        assert_eq!(wrap_cell(HALF / 16, 16), -HALF / 16);
        assert_eq!(closest(15_990.0, -15_990.0), -16_010.0);
    }
}
