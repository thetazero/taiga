//! The cells that a straight line goes through.

use glam::{IVec3, Vec3};

/// A ray passing through a cell.
pub struct Step {
    pub pos: IVec3,
    /// The cell it comes from.
    pub front: IVec3,
    /// How far along the ray it enters and leaves.
    pub enters: f32,
    pub leaves: f32,
}

/// The cells that a ray enters.
pub fn march(from: impl Into<Vec3>, direction: Vec3, reach: f32) -> impl Iterator<Item = Step> {
    let from = from.into();
    let mut pos = from.floor().as_ivec3();
    let step = direction.signum().as_ivec3();
    let per_cell = direction.abs().max(Vec3::splat(1e-6)).recip();
    // How far along the ray the next cell begins, for each axis.
    let mut next = Vec3::ZERO;
    for a in 0..3 {
        let into = from[a] - pos[a] as f32;
        next[a] = per_cell[a] * if step[a] > 0 { 1.0 - into } else { into };
    }
    std::iter::from_fn(move || {
        let axis = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b]))?;
        let enters = next[axis];
        if enters > reach {
            return None;
        }
        let front = pos;
        pos[axis] += step[axis];
        next[axis] += per_cell[axis];
        Some(Step { pos, front, enters, leaves: next.min_element() })
    })
}
