//! Where animals, players, sleds and boats can be hit, for whoever wants to see that.

use crate::body::Body;
use crate::{Point, Sim};
use glam::{Quat, Vec3};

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
    fn of(body: Body, moved: Vec3) -> Self {
        let (min, max) = body.reaches();
        Self { at: body.pos + moved, turn: Quat::IDENTITY, min, max }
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

impl Sim {
    /// All that there are but the player's own, where they're drawn `t` (0 to 1) of the way from the last tick to this one.
    pub fn hitboxes(&self, t: f32) -> Vec<Hitbox> {
        let flying = self.animals.flocks.iter().flat_map(|flock| &flock.geese);
        let animals = self.animals.living().chain(flying).flat_map(|animal| {
            let moved = animal.previous_pos.lerp(animal.pos, t) - animal.pos;
            animal.bodies().map(move |body| Hitbox::of(body, moved))
        });
        let players = self.others().filter(|p| p.is_up).flat_map(|p| {
            let pos = p.body().pos;
            let moved = p.was_at().lerp(pos, t) - pos;
            p.bodies().map(|body| Hitbox::of(body, moved)).collect::<Vec<_>>()
        });
        let sleds = self.sleds.iter().flat_map(|sled| {
            let (at, turn) = (sled.drawn(t).0, sled.turned(t));
            let boxes = sled.boxes([false; 2]).into_iter().flatten();
            boxes.map(move |(_, min, max)| Hitbox { at, turn, min, max })
        });
        let boats = self.boats.iter().flat_map(|boat| {
            let (at, yaw) = boat.drawn(t);
            let turn = boat.turn(yaw);
            boat.boxes().into_iter().map(move |(_, min, max)| Hitbox { at, turn, min, max })
        });
        animals.chain(players).chain(sleds).chain(boats).collect()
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
