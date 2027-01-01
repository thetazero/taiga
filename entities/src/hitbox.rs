//! Where something can be hit.

use crate::body::Body;
use glam::{Quat, Vec3};
use taiga_matter::Point;
use taiga_matter::shape::Part;

/// A box that's turned around a point, and reaches this far from there before that.
#[derive(Clone, Copy, Debug)]
pub struct Hitbox {
    pub at: Point,
    pub turn: Quat,
    pub min: Vec3,
    pub max: Vec3,
}

impl Hitbox {
    /// Of one that has moved by this much since.
    pub fn of(body: Body, moved: Vec3) -> Self {
        let (min, max) = body.reaches();
        Self { at: body.pos + moved, turn: Quat::IDENTITY, min, max }
    }

    /// How far along a ray it's hit, if it is.
    pub fn hit(&self, from: Point, direction: Vec3) -> Option<f32> {
        let back = self.turn.inverse();
        let part = Part { min: self.min, max: self.max, capped: false };
        Some(part.hit(back * (from - self.at), back * direction)?.0)
    }

    /// From `at` to the ends of each of its edges.
    pub fn edges(&self) -> [[Vec3; 2]; 12] {
        // Each corner is a number, with a bit for each axis.
        let corner = |i: usize| {
            let is_far = glam::BVec3::new(i & 1 != 0, i & 2 != 0, i & 4 != 0);
            self.turn * Vec3::select(is_far, self.max, self.min)
        };
        std::array::from_fn(|i| {
            let (axis, others) = (i / 4, i % 4);
            let from = [others << 1, others & 1 | (others & 2) << 1, others][axis];
            [corner(from), corner(from | 1 << axis)]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_twelve_edges() {
        let (min, max) = (Vec3::new(-1.0, 0.0, -2.0), Vec3::new(1.0, 5.0, 2.0));
        let hitbox = Hitbox { at: Point::ZERO, turn: Quat::IDENTITY, min, max };
        let edges = hitbox.edges();
        // Four along each axis, each as long as the box is.
        for (axis, along) in Vec3::AXES.into_iter().enumerate() {
            let same = edges.iter().filter(|[a, b]| b - a == along * (max - min)[axis]);
            assert_eq!(same.count(), 4);
        }
        let differ = |i: usize| edges[..i].iter().all(|other| *other != edges[i]);
        assert!((0..edges.len()).all(differ));
    }
}
