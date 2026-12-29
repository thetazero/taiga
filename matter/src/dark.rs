//! How far light gets, and what it gets by. And on which spots fungi grow, if those are dark.

use crate::Block;
use crate::block::Table;
use crate::noise::place_hash01;
use glam::IVec3;
use std::sync::LazyLock;

/// How far light gets through the air, in blocks.
pub const LIT: i32 = 12;
/// On how much of all dark floor there can be a fungus.
pub const FUNGI: f32 = 0.03;
/// Whether a fungus can grow in a cell, if that's on a dark floor.
pub fn bears_fungus(seed: u32, p: IVec3) -> bool {
    place_hash01(seed ^ 0xF07 ^ (p.y as u32) << 12, p.x, p.z) < FUNGI
}

/// Snow does, or there would be a cave under every fern in winter.
pub fn lets_light_by(b: Block) -> bool {
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(|b| b.lets_daylight_by() || b.is_snow()));
    LETS[b as usize]
}

/// Whether it's as dark with one block as with another there.
pub fn is_as_dark(a: Block, b: Block) -> bool {
    lets_light_by(a) == lets_light_by(b) && (a.glow() > 0.0) == (b.glow() > 0.0)
}
