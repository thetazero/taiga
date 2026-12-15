//! How hands and feet go on a ladder. They stay where they are on it while the body goes by, and then move on to the next
//! rungs, a hand along with the foot of the other side. So it's all about how high someone is, whichever way they go.

use glam::Vec3;
use std::f32::consts::{PI, TAU};
use taiga_sim::ladders::Hold;

/// How far they climb until a hand is back where it was, in blocks. It's a number of rungs, which are 0.25 apart.
const STRIDE: f32 = 1.0;
/// How far from the wall the middle of a hand is, and from the middle of the ladder, in blocks.
pub const HAND_OUT: f32 = 0.12;
pub const HANDS_APART: f32 = 0.22;
/// How far under the end of a ladder its last rung is.
const LAST_RUNG: f32 = 0.1;
/// How far off the ladder hands and feet are at most, on their way to the next rungs.
const OFF: f32 = 0.1;

/// How far under the highest that a hand or foot gets it is, and how far off the ladder, for someone whose own feet are
/// this high. The right hand and the left foot go `first`.
pub fn goes(feet: f32, first: bool) -> (f32, f32) {
    let along = (feet / STRIDE + if first { 0.0 } else { 0.5 }).rem_euclid(1.0);
    if along < 0.5 {
        return (along * STRIDE, 0.0);
    }
    let on_its_way = (along - 0.5) * 2.0;
    (0.5 * STRIDE * (1.0 - smooth(on_its_way)), (on_its_way * PI).sin() * OFF)
}

/// How far over their feet a hand is, which gets this high, and how far off the ladder. There's nothing to hold on to over
/// the end of that.
pub fn hand(hold: &Hold, feet: f32, highest: f32, is_left: bool) -> (f32, f32) {
    let (under, off) = goes(feet, !is_left);
    ((highest - under).min(hold.top.y - LAST_RUNG - feet), off)
}

/// Slowly at first and at last.
pub fn smooth(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

/// How far to turn from one yaw to another, the short way, in radians.
pub fn turns(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// The yaw of someone who looks at the wall of the ladder.
pub fn yaw(hold: &Hold) -> f32 {
    let on: Vec3 = hold.on.as_vec3();
    on.x.atan2(-on.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    const FEET: std::ops::Range<i32> = -2000..2000;

    #[test]
    fn what_is_on_the_ladder_stays_in_place() {
        for first in [true, false] {
            for (a, b) in FEET.map(|i| (i as f32 / 1000.0, (i + 1) as f32 / 1000.0)) {
                let ((under_a, off_a), (under_b, off_b)) = (goes(a, first), goes(b, first));
                // Nothing jumps.
                assert!((under_a - under_b).abs() < 0.004 && (off_a - off_b).abs() < 0.004, "at {a}");
                if off_a == 0.0 && off_b == 0.0 {
                    assert!(((a - under_a) - (b - under_b)).abs() < 1e-4, "slips at {a}");
                    // On a rung, if the highest is at one.
                    let rungs = (a - under_a) / 0.25;
                    assert!((rungs - rungs.round()).abs() < 1e-3, "{rungs} at {a}");
                }
            }
        }
    }

    #[test]
    fn one_of_the_hands_always_holds_on() {
        for feet in FEET.map(|i| i as f32 / 1000.0) {
            assert!(goes(feet, true).1 < 1e-3 || goes(feet, false).1 < 1e-3, "at {feet}");
        }
    }

    #[test]
    fn hands_do_not_go_over_the_end() {
        let hold = Hold { top: Vec3::new(0.5, 5.0, 0.0).into(), on: IVec3::NEG_Z, firm: 1.0 };
        for feet in (0..500).map(|i| i as f32 / 100.0) {
            assert!(feet + hand(&hold, feet, 1.65, false).0 < 5.0, "at {feet}");
        }
        assert_eq!(hand(&hold, 1.0, 1.65, false).0, 1.65);
    }

    #[test]
    fn turns_the_short_way() {
        assert!((turns(0.1, TAU - 0.1) + 0.2).abs() < 1e-5);
        for (on, look) in [(IVec3::NEG_Z, 0.0), (IVec3::X, PI / 2.0), (IVec3::NEG_X, -PI / 2.0)] {
            assert!((yaw(&Hold { top: Vec3::ZERO.into(), on, firm: 1.0 }) - look).abs() < 1e-5);
        }
    }
}
