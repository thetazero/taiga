//! Flaps for animals, and trapdoors: lids that are level with the floor they're in. They hang on one side of their cell, and swing down to it.

use crate::Block;
use crate::shape::Part;
use glam::{IVec3, Vec3};

/// How a trapdoor is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Trapdoor {
    /// Which side its hinges are on.
    pub hinge: IVec3,
    pub open: bool,
}

/// How thick one is.
pub const LID: f32 = 3.0 / 16.0;
/// How far it is from the edges of its cell. Level with those, it would flicker.
const EDGE: f32 = 0.01;

impl Trapdoor {
    /// Between two points on it: how far from the hinges, down from its top, and to the side, each from 0.
    pub fn place(self, a: Vec3, b: Vec3) -> Part {
        let (way, side) = (self.hinge.as_vec3(), self.hinge.as_vec3().cross(Vec3::Y));
        let place = |v: Vec3| {
            let along = EDGE + v.x * (1.0 - 2.0 * EDGE);
            // How far from the side with the hinges, and up. What was its top faces away from that side once it's open.
            let (out, up) = if self.open { (EDGE + LID - v.y, 1.0 - along) } else { (along, 1.0 - v.y) };
            let across = (v.z - 0.5) * (1.0 - 2.0 * EDGE);
            Vec3::new(0.5, up, 0.5) + way * (0.5 - out) + side * across
        };
        Part::between(place(a), place(b))
    }

    /// All of it.
    pub fn part(self) -> Part {
        self.place(Vec3::ZERO, Vec3::new(1.0, LID, 1.0))
    }

    fn block(self) -> Block {
        let first = if self.open { Block::OpenTrapdoor } else { Block::Trapdoor };
        first.put_to(self.hinge)
    }
}

impl Block {
    /// How it is, if it's a trapdoor.
    pub fn trapdoor(self) -> Option<Trapdoor> {
        let of = |first, open| Some(Trapdoor { hinge: self.in_spruce().way_from(first)?, open });
        of(Block::Trapdoor, false).or_else(|| of(Block::OpenTrapdoor, true))
    }

    pub fn is_flap(self) -> bool {
        self.in_spruce() == Block::Flap
    }

    pub fn is_open_trapdoor(self) -> bool {
        self.trapdoor().is_some_and(|t| t.open)
    }

    pub fn is_shut_trapdoor(self) -> bool {
        self.trapdoor().is_some_and(|t| !t.open)
    }

    /// The same, open if it's shut, and the other way around.
    pub fn swung(self) -> Option<Self> {
        self.trapdoor().map(|t| Trapdoor { open: !t.open, ..t }.block())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;
    use crate::wood::Wood;

    #[test]
    fn they_know_their_hinges() {
        for way in WAYS {
            for lid in [Block::Trapdoor, Block::LarchTrapdoor] {
                let hung = lid.put_to(way);
                assert_eq!(hung.trapdoor(), Some(Trapdoor { hinge: way, open: false }));
                assert_eq!(hung.toggled().and_then(Block::trapdoor), Some(Trapdoor { hinge: way, open: true }));
                assert_eq!(hung.toggled().map(Block::as_carried), Some(lid));
            }
        }
        assert_eq!(Block::ALL.iter().filter(|b| b.trapdoor().is_some()).count(), Wood::ALL.len() * WAYS.len() * 2);
    }

    #[test]
    fn it_hangs_down_on_the_side_of_its_hinges() {
        for hinge in WAYS {
            let [shut, open] = [false, true].map(|open| Trapdoor { hinge, open }.part());
            assert!(shut.max.y == 1.0 && shut.min.y > 0.8, "{shut:?}");
            assert!(open.max.y - open.min.y > 0.9, "{open:?}");
            let middle = (open.min + open.max) / 2.0 - 0.5;
            assert!(middle.dot(hinge.as_vec3()) > 0.3, "{hinge}: {open:?}");
        }
    }
}
