//! Where the world is seen from: the player's own eyes, or from behind or in front of them.

use crate::gait::Moved;
use crate::hand;
use glam::Vec3;
use taiga_sim::{Point, Sim};

/// How far from the player's eyes they're seen from, in blocks, unless something is in the way.
const AWAY: f32 = 4.0;
/// How far around it there's nothing solid, or one would see into what's next to it.
const ROOM: f32 = 0.15;
/// Nearer than this, the player would be seen from inside of their head.
const TOO_NEAR: f32 = 0.7;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Perspective {
    #[default]
    First,
    /// From behind the player, the way they look.
    Behind,
    /// From in front, back at their face.
    Facing,
}

impl Perspective {
    pub fn next(self) -> Self {
        match self {
            Self::First => Self::Behind,
            Self::Behind => Self::Facing,
            Self::Facing => Self::First,
        }
    }
}

pub struct Viewpoint {
    pub perspective: Perspective,
    pub eye: Point,
    /// The same in the coordinates around the player, which may go on past the seam of the world.
    pub raw_eye: Vec3,
    pub direction: Vec3,
    /// How many times as wide the world's field of view is as that of the hands: see `hand::in_world`.
    pub wider: f32,
    /// How far hands are moved by steps: see `gait`.
    pub hands: Vec3,
    /// Whether the player's own body is seen from outside.
    pub shows_player: bool,
}

impl Viewpoint {
    /// `t` (0 to 1) of the way from the last tick to this one. Those without a body that's up, as in bed, look out of their
    /// own eyes.
    pub fn new(sim: &Sim, perspective: Perspective, moved: &Moved, wider: f32, t: f32) -> Self {
        let perspective = if hand::are_seen(sim) { perspective } else { Perspective::First };
        let (eye, looks) = (sim.eye(t), sim.look_direction(t));
        let (back, direction) = match perspective {
            Perspective::First => (Vec3::ZERO, looks),
            Perspective::Behind => (-looks, looks),
            Perspective::Facing => (looks, -looks),
        };
        let away = if perspective == Perspective::First { 0.0 } else { sim.room_toward(eye, back, AWAY, ROOM) };
        let by = match perspective {
            Perspective::First => looks.cross(Vec3::Y).normalize_or_zero() * moved.eye.x + Vec3::Y * moved.eye.y,
            _ => back * away,
        };
        let shows_player = away > TOO_NEAR;
        Self { perspective, eye: eye + by, raw_eye: eye.raw() + by, direction, wider, hands: moved.hands, shows_player }
    }

    /// Whether it's out of the player's own eyes.
    pub fn is_first(&self) -> bool {
        self.perspective == Perspective::First
    }

    /// Whether the middle of the view is what the player looks at.
    pub fn is_aimed(&self) -> bool {
        self.perspective != Perspective::Facing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_behind_then_in_front_and_back() {
        let all = [Perspective::First, Perspective::Behind, Perspective::Facing, Perspective::First];
        assert!(all.windows(2).all(|two| two[0].next() == two[1]));
    }
}
