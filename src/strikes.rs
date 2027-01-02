//! How what's in hand is seen to strike: a sword slashes across the view, from one side and then the other, an axe comes down from
//! over the head, and a knife or a spear stabs. The hit itself counts as the button is pressed, so there's no long windup: by the
//! next few frames the blade is where it hits. It stops there for a moment, if there's someone.

use crate::climbing::smooth;
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::FRAC_1_SQRT_2;
use taiga_sim::blows::Stroke;
use taiga_sim::{Item, Tool};

/// Seconds until it's where it strikes from.
const LEADS: f32 = 0.025;
/// Seconds that it takes to sweep, how far through that it meets someone, and for how long it stops in them: of a slash, a chop
/// and a stab. All of it is over by the time that the next can hit.
const SWEEPS: [f32; 3] = [0.17, 0.17, 0.065];
const MEETS: [f32; 3] = [0.25, 0.35, 1.0];
const STOPS: [f32; 3] = [0.05, 0.08, 0.05];
/// Seconds for which it stays where it went, and that it takes to get back.
const STAYS: f32 = 0.03;
const BACK: f32 = 0.16;

/// How something in hand strikes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// From side to side.
    Slash,
    /// From over the head.
    Chop,
    Stab,
}

impl Way {
    pub fn of(item: Option<Item>) -> Option<Self> {
        match item?.tool()? {
            Tool::Sword | Tool::Scythe => Some(Self::Slash),
            Tool::Axe | Tool::Pick => Some(Self::Chop),
            Tool::Knife | Tool::Spear => Some(Self::Stab),
            Tool::Shovel | Tool::Hoe | Tool::ClimbingPick => None,
        }
    }

    /// How far it has swept after so many seconds, 0 to 1, and how far it is from rest to there.
    fn goes(self, hits: bool, seconds: f32) -> (f32, f32) {
        let [sweeps, meets, stops] = [SWEEPS, MEETS, STOPS].map(|all| all[self as usize]);
        let met = LEADS + sweeps * meets;
        let time = if hits && seconds > met { (seconds - stops).max(met) } else { seconds };
        // Fastest at first.
        let swept = 1.0 - (1.0 - ((time - LEADS) / sweeps).clamp(0.0, 1.0)).powi(2);
        let back = (time - LEADS - sweeps - STAYS) / BACK;
        (swept, smooth((time / LEADS).clamp(0.0, 1.0)) * (1.0 - smooth(back.clamp(0.0, 1.0))))
    }
}

/// Where a hand is as it strikes, as seen from the eye, how what it holds is turned, and how far that's so rather than as at rest.
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub way: Way,
    /// Which side it came from: 1 is the right, and -1 the left.
    pub side: f32,
    /// How far it has swept, 0 to 1.
    pub swept: f32,
    pub much: f32,
    pub hand: Vec3,
    /// Which way the blade points, and its flat side.
    pub along: Vec3,
    flat: Vec3,
}

impl Strike {
    /// None if that's not how it's used.
    pub fn of(stroke: Option<(Stroke, f32)>) -> Option<Self> {
        let (stroke, seconds) = stroke?;
        let way = Way::of(stroke.with)?;
        Some(Self::at(way, if stroke.is_second { -1.0 } else { 1.0 }, stroke.hits, seconds))
    }

    fn at(way: Way, side: f32, hits: bool, seconds: f32) -> Self {
        let (swept, much) = way.goes(hits, seconds);
        let mix = |from: f32, to: f32| from + (to - from) * swept;
        let (hand, along, flat) = match way {
            Way::Slash => {
                // Down a bit, to the other side. In the middle the blade points up, or it would only be seen from its end.
                let plane = Mat3::from_rotation_z(0.35 * side) * Mat3::from_rotation_x(0.5);
                let angle = side * mix(1.5, -1.45);
                let out = plane * Vec3::new(angle.sin(), 0.0, -angle.cos());
                (Vec3::new(0.14, -0.42, -0.56) + out * Vec3::new(0.42, 0.25, 0.34), out, plane * Vec3::Y)
            }
            Way::Chop => {
                let angle = mix(2.0, -0.15);
                let over = Vec3::new(0.0, angle.sin(), -angle.cos());
                let out = (over - Vec3::X * 0.35).normalize();
                let hand = Vec3::new(mix(0.5, 0.26), -0.4, -0.6) + over * Vec3::new(0.0, 0.25, 0.3);
                // Turned a bit, or its head would only be seen from the edge.
                (hand, out, Vec3::new(1.0, 0.0, 0.7).reject_from(out).normalize())
            }
            Way::Stab => {
                let out = Vec3::new(-0.2, 0.36, -1.0).normalize();
                let hand = Vec3::new(0.5, -0.42, -0.6).lerp(Vec3::new(0.16, -0.36, -1.15), swept);
                (hand, out, Vec3::Y.reject_from(out).normalize())
            }
        };
        Self { way, side, swept, much, hand, along, flat }
    }

    /// How something that's held by its end is turned, whose picture points to the top right, if it's turned like `rest` at rest.
    pub fn turned(&self, rest: Mat3) -> Mat3 {
        let picture = |along: Vec3, flat: Vec3| Mat3::from_cols(along, flat.cross(along), flat);
        let turn =
            picture(self.along, self.flat) * picture(Vec3::new(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0), Vec3::Z).transpose();
        Mat3::from_quat(Quat::from_mat3(&rest).slerp(Quat::from_mat3(&turn), self.much))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::blows::STROKE;

    const WAYS: [Way; 3] = [Way::Slash, Way::Chop, Way::Stab];

    #[test]
    fn a_strike_is_seen_at_once_and_over_by_the_next() {
        for way in WAYS {
            assert!(way.goes(true, 1.0 / 60.0).1 > 0.4, "{way:?}");
            assert_eq!(way.goes(true, STROKE).1, 0.0, "{way:?}");
        }
    }

    #[test]
    fn a_blade_stops_in_whom_it_hits_right_ahead_and_soon() {
        for way in WAYS {
            let at = |ms: i32| way.goes(true, ms as f32 / 1000.0).0;
            let stops: Vec<_> =
                (1..130).filter(|&ms| at(ms) > 0.0 && at(ms) < 1.0 + 1e-6 && at(ms) == at(ms + 20)).collect();
            let first = *stops.first().expect("it stops");
            assert!(first <= 130, "{way:?} {first}");
            let strike = Strike::at(way, 1.0, true, first as f32 / 1000.0);
            assert!(strike.along.z < -0.6, "{way:?} {strike:?}");
        }
    }

    #[test]
    fn slashes_go_from_side_to_side() {
        let aside = |side: f32, seconds: f32| Strike::at(Way::Slash, side, false, seconds).along.x;
        assert!(aside(1.0, LEADS) > 0.8 && aside(1.0, 0.2) < -0.8);
        assert!(aside(-1.0, LEADS) < -0.8 && aside(-1.0, 0.2) > 0.8);
    }
}
