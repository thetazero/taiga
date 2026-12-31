//! What stops bodies among blocks, and what doesn't, in a few numbers, and which cells they're in.

use glam::IVec3;

/// Kept between a body and what it touches, so rounding never puts it inside.
pub const GAP: f32 = 0.001;
/// What's walked up without jumping, like snow.
pub const STEP: f32 = 0.51;
/// The farthest fall that doesn't hurt, in blocks.
pub const SAFE_FALL: f32 = 4.0;

/// All the cells from the lowest to the highest.
pub fn cells_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))))
}

/// The columns that those are in.
pub fn columns_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = (i32, i32)> {
    (lo.x..=hi.x).flat_map(move |x| (lo.z..=hi.z).map(move |z| (x, z)))
}
