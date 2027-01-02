//! What stops bodies among blocks, and what doesn't, in a few numbers, and which cells they're in.

use crate::Point;
use glam::{IVec3, Vec3};

/// Kept between a body and what it touches, so rounding never puts it inside.
pub const GAP: f32 = 0.001;
/// What's walked up without jumping, like snow.
pub const STEP: f32 = 0.51;
/// The farthest fall that doesn't hurt, in blocks.
pub const SAFE_FALL: f32 = 4.0;
/// How far into a fire's cell one can be without being burned.
const FIRE_EDGE: f32 = 0.2;

/// All the cells from the lowest to the highest.
pub fn cells_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| IVec3::new(x, y, z))))
}

/// The columns that those are in.
pub fn columns_between(lo: IVec3, hi: IVec3) -> impl Iterator<Item = (i32, i32)> {
    (lo.x..=hi.x).flat_map(move |x| (lo.z..=hi.z).map(move |z| (x, z)))
}

/// The cells that a fire burns a body from, which has its feet here and is this wide and tall: also from right under it.
pub fn burned_from(feet: Point, width: f32, height: f32) -> impl Iterator<Item = IVec3> + use<> {
    let base = feet.floor().as_ivec3().with_y(0);
    let feet = feet - Point::from(base.as_vec3());
    let side = Vec3::new(width / 2.0 - FIRE_EDGE, 0.0, width / 2.0 - FIRE_EDGE);
    let (lo, hi) = (feet - side - Vec3::Y * 0.1, feet + side + Vec3::Y * height);
    let (lo, hi) = (base + lo.floor().as_ivec3(), base + hi.floor().as_ivec3());
    columns_between(lo, hi).flat_map(move |(x, z)| (lo.y..=hi.y).map(move |y| IVec3::new(x, y, z)))
}
