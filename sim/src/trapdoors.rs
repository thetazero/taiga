//! Trapdoors: lids that are level with the floor they're in. They hang on one side of their cell, and swing down to it.
//! What can be climbed up to one goes on through it.

use crate::block::WAYS;
use crate::shape::Part;
use crate::{Block, World};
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
    pub(crate) fn part(self) -> Part {
        self.place(Vec3::ZERO, Vec3::new(1.0, LID, 1.0))
    }

    fn block(self) -> Block {
        let first = if self.open { Block::OpenTrapdoor } else { Block::Trapdoor };
        let i = WAYS.iter().position(|&way| way == self.hinge).expect("it's one of the four ways");
        first.plus(i as u8)
    }
}

impl Block {
    /// How it is, if it's a trapdoor.
    pub fn trapdoor(self) -> Option<Trapdoor> {
        let i = usize::from(self.in_spruce().nth(Block::Trapdoor, Block::OpenTrapdoorWest)?);
        Some(Trapdoor { hinge: WAYS[i % WAYS.len()], open: i >= WAYS.len() })
    }

    pub fn is_open_trapdoor(self) -> bool {
        self.trapdoor().is_some_and(|t| t.open)
    }

    pub fn is_shut_trapdoor(self) -> bool {
        self.trapdoor().is_some_and(|t| !t.open)
    }

    /// The same trapdoor, with its hinges on that side. Anything else is as it is.
    pub(crate) fn hinged_on(self, hinge: IVec3) -> Self {
        self.trapdoor().map_or(self, |t| self.in_its_wood(|_| Trapdoor { hinge, ..t }.block()))
    }

    /// The same, open if it's shut, and the other way around.
    pub(crate) fn swung(self) -> Option<Self> {
        self.trapdoor().map(|t| Trapdoor { open: !t.open, ..t }.block())
    }
}

impl World {
    /// Where the wall is that's climbed in a cell: that of a ladder, or of one that ends under an open trapdoor.
    pub(crate) fn climbed_at(&self, p: IVec3) -> Option<IVec3> {
        let block = self.at(p)?;
        let under = || self.at(p - IVec3::Y).and_then(Block::ladder).filter(|_| block.is_open_trapdoor());
        block.ladder().or_else(under)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::{self, GROUND};
    use crate::player::Player;
    use crate::wood::Wood;
    use crate::{Input, Point};
    use glam::Vec2;

    #[test]
    fn they_know_their_hinges() {
        for way in WAYS {
            for lid in [Block::Trapdoor, Block::LarchTrapdoor] {
                let hung = lid.hinged_on(way);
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

    /// A shaft with a ladder in it, and a trapdoor over that, level with the ground. Returns how high above the bottom
    /// someone gets who climbs it.
    fn climbed(lid: Block) -> f32 {
        let mut world = made::world(1, 1);
        world.prepare(0, 0);
        let bottom = IVec3::Y * (GROUND - 3);
        for y in 0..3 {
            world.set(bottom + IVec3::Y * y, Block::Ladder.hung_on(IVec3::NEG_Z));
        }
        world.set(bottom + IVec3::Y * 3, lid);
        let start = Point::from(bottom.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut player = Player { pos: start, ..Player::at(start) };
        (0..240).for_each(|_| player.tick(&world, &Input { walk: Vec2::Y, ..Default::default() }));
        (player.pos - start).y
    }

    #[test]
    fn ladders_go_on_through_open_ones() {
        assert!(climbed(Block::OpenTrapdoor) >= 4.0);
        assert!(climbed(Block::Trapdoor) < 2.5);
    }
}
