//! Doors of forges: a block of clay with a hatch in it. Open, one gets at the fire behind it, to light it and to put wood on it.
//! Shut, it's as good as any other wall of clay.

use crate::Block;
use crate::shape::{PIXEL, Part};
use glam::{IVec3, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ForgeDoor {
    /// Which way the fire is from it.
    pub back: IVec3,
    pub open: bool,
}

/// How thick the frame around the hatch is, and the hatch.
const FRAME: f32 = 2.0 / 16.0;
const HATCH: f32 = 2.0 / 16.0;

impl ForgeDoor {
    /// The hatch, swung in, and the frame around it: all that's there of an open one.
    pub fn parts(self) -> [Part; 5] {
        let (back, side) = (self.back.as_vec3(), self.back.as_vec3().cross(Vec3::Y));
        // To the side, up, and from the front to the back.
        let place = |v: Vec3| Vec3::splat(0.5) + side * (v.x - 0.5) + Vec3::Y * (v.y - 0.5) + back * (v.z - 0.5);
        let part = |a: [f32; 3], b: [f32; 3]| Part::between(place(a.into()), place(b.into()));
        let far = 1.0 - FRAME;
        [
            part([FRAME, FRAME, PIXEL], [FRAME + HATCH, far, 13.0 * PIXEL]),
            part([0.0, 0.0, 0.0], [FRAME, 1.0, 1.0]),
            part([far, 0.0, 0.0], [1.0, 1.0, 1.0]),
            part([FRAME, 0.0, 0.0], [far, FRAME, 1.0]),
            part([FRAME, far, 0.0], [far, 1.0, 1.0]),
        ]
    }

    fn block(self) -> Block {
        let first = if self.open { Block::OpenForgeDoor } else { Block::ForgeDoor };
        first.put_to(self.back)
    }
}

impl Block {
    /// How it is, if it's the door of a forge.
    pub fn forge_door(self) -> Option<ForgeDoor> {
        let of = |first, open| Some(ForgeDoor { back: self.way_from(first)?, open });
        of(Block::ForgeDoor, false).or_else(|| of(Block::OpenForgeDoor, true))
    }

    pub fn is_open_forge_door(self) -> bool {
        self.forge_door().is_some_and(|door| door.open)
    }

    /// The same, open if it's shut, and the other way around.
    pub(crate) fn forge_door_swung(self) -> Option<Self> {
        self.forge_door().map(|door| ForgeDoor { open: !door.open, ..door }.block())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;
    use crate::passing::{lets_air_by, material};

    #[test]
    fn they_open_and_shut_and_only_a_shut_one_keeps_the_heat_in_as_clay_does() {
        for way in WAYS {
            let shut = Block::ForgeDoor.put_to(way);
            let open = shut.toggled().unwrap();
            assert_eq!(open.forge_door(), Some(ForgeDoor { back: way, open: true }));
            assert_eq!((open.toggled(), open.as_carried()), (Some(shut), Block::ForgeDoor));
            assert!(lets_air_by(open) && !lets_air_by(shut));
            assert!(!shut.is_level(), "nothing is put on it, which would float once it's open");
            let about = |block| material(block).map(|m| (m.conductivity, m.mass));
            assert_eq!(about(shut), about(Block::Clay));
        }
    }

    #[test]
    fn one_looks_through_the_middle_of_an_open_one() {
        for way in WAYS {
            let from = Vec3::splat(0.5) - way.as_vec3() * 2.0;
            let parts = ForgeDoor { back: way, open: true }.parts();
            assert!(parts.iter().all(|part| part.hit(from, way.as_vec3()).is_none()), "{way}");
        }
    }
}
