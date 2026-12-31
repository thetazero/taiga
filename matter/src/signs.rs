//! How signs are put.

use crate::Block;
use glam::{IVec3, Vec3};
use std::f32::consts::TAU;

/// How many ways one on the ground could once face, all of which are still in old worlds.
const TURNS: u8 = 16;
/// How many of those are between two that they face now, which are only the four along the grid.
const APART: u8 = TURNS / 4;

/// How a sign is put.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sign {
    /// Where the wall is that it's on, unless it stands on the ground.
    pub on: Option<IVec3>,
    /// How far it's turned to the right, seen from above, in sixteenths, from facing south.
    turn: u8,
}

impl Sign {
    /// How far it's turned to the right, seen from above, from facing south, in radians.
    pub fn angle(self) -> f32 {
        f32::from(self.turn) / f32::from(TURNS) * TAU
    }
}

/// What a sign on the ground is turned by, to face this way as well as it can.
pub fn turned_to(way: Vec3) -> u8 {
    let quarters = (-way.x).atan2(way.z) / TAU * 4.0;
    (quarters.round() as i32).rem_euclid(4) as u8 * APART
}

impl Block {
    pub fn sign(self) -> Option<Sign> {
        let block = self.in_spruce();
        if let Some(turn) = block.nth(Block::Sign, Block::SignSse) {
            let quarters = (turn + APART / 2) / APART % 4;
            return Some(Sign { on: None, turn: quarters * APART });
        }
        // They face away from the wall.
        let on = block.way_from(Block::SignOnNorth)?;
        Some(Sign { on: Some(on), turn: turned_to(-on.as_vec3()) })
    }

    pub fn is_sign(self) -> bool {
        self.sign().is_some()
    }

    /// The same sign, standing on the ground.
    pub fn sign_turned(self, turn: u8) -> Self {
        self.in_its_wood(|_| Block::Sign.plus(turn % TURNS))
    }

    /// The same sign, on a wall that's that way from it.
    pub fn sign_on(self, on: IVec3) -> Self {
        self.in_its_wood(|_| Block::SignOnNorth.put_to(on))
    }

    /// The same sign after some quarter turns to the right, seen from above, if it's one that stands on the ground.
    pub(crate) fn sign_spun(self, turns: u8) -> Option<Self> {
        let sign = self.sign().filter(|sign| sign.on.is_none())?;
        Some(self.sign_turned(sign.turn + turns % 4 * APART))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::WAYS;
    use crate::wood::Wood;

    #[test]
    fn signs_know_how_they_are_put() {
        for wood in [Block::Sign, Block::DeadSign] {
            for turn in 0..TURNS {
                let sign = wood.sign_turned(turn);
                assert_eq!((sign.sign().unwrap().on, sign.as_carried()), (None, wood));
            }
            for way in WAYS {
                let sign = wood.sign_on(way);
                assert_eq!((sign.sign().unwrap().on, sign.as_carried()), (Some(way), wood));
                // It faces away from the wall.
                assert_eq!(sign.sign().unwrap().turn, turned_to(-way.as_vec3()));
            }
        }
        let all = Wood::ALL.len() * (usize::from(TURNS) + WAYS.len());
        assert_eq!(Block::ALL.iter().filter(|b| b.is_sign()).count(), all);
    }

    #[test]
    fn they_are_turned_with_what_they_are_in() {
        assert_eq!(Block::Sign.spun(1), Block::Sign.sign_turned(4));
        assert_eq!(Block::SignOnNorth.spun(3), Block::SignOnWest);
    }

    #[test]
    fn they_face_who_puts_them() {
        assert_eq!([Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z, Vec3::X].map(turned_to), [0, 4, 8, 12]);
        assert_eq!(turned_to(Vec3::new(-0.4, 0.7, 1.0)), 0);
        // As do those of old worlds that were turned in between.
        let turns = [Block::SignSsw, Block::SignSse, Block::PineSignSsw].map(|sign| sign.sign().unwrap().turn);
        assert_eq!(turns, [0; 3]);
        assert_eq!(turned_to(Vec3::new(0.05, 0.0, 1.0)), 0);
    }
}
