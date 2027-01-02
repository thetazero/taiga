//! How hands and feet go on a ladder, or on a face of rock with picks. They stay where they are on it while the body goes by, and then move on to the next
//! rungs, a hand along with the foot of the other side. So it's all about how high someone is, whichever way they go.

use glam::Vec3;
use std::f32::consts::PI;
use taiga_sim::heading;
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

/// Where what they climb is as someone gets on, right at its wall: the middle of a ladder, or of rock, what's right ahead.
pub fn ahead(hold: &Hold, from: Vec3) -> Vec3 {
    let (top, on) = (hold.top.near(from), hold.on.as_vec3());
    if hold.picks { (from + on * (top - from).dot(on)).with_y(top.y) } else { top }
}

/// How far someone who's drawn here has climbed, for `goes`, and is yet to get this far in the tick: how high they are, or on
/// rock, how far they got in any direction.
pub fn climbed(hold: &Hold, at: Vec3, yet: Vec3) -> f32 {
    if hold.picks { hold.climbed_before(yet) } else { at.y }
}

/// How far under the highest that a hand or foot gets it is, and how far off the ladder, for someone who has
/// climbed this far. The right hand and the left foot go `first`.
pub fn goes(climbed: f32, first: bool) -> (f32, f32) {
    let along = (climbed / STRIDE + if first { 0.0 } else { 0.5 }).rem_euclid(1.0);
    if along < 0.5 {
        return (along * STRIDE, 0.0);
    }
    let on_its_way = (along - 0.5) * 2.0;
    (0.5 * STRIDE * (1.0 - smooth(on_its_way)), (on_its_way * PI).sin() * OFF)
}

/// How far over their feet a hand is, which gets this high, and how far off the ladder. There's nothing to hold on to over
/// the end of that.
pub fn hand(hold: &Hold, at: Vec3, yet: Vec3, highest: f32, is_left: bool) -> (f32, f32) {
    let (under, off) = goes(climbed(hold, at, yet), !is_left);
    ((highest - under).min(hold.top.y - LAST_RUNG - at.y), off)
}

/// Slowly at first and at last.
pub fn smooth(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

/// The yaw of someone who looks at the wall of the ladder.
pub fn yaw(hold: &Hold) -> f32 {
    heading::yaw(hold.on.as_vec3())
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
        let hold = Hold {
            top: Vec3::new(0.5, 5.0, 0.0).into(),
            on: IVec3::NEG_Z,
            firm: 1.0,
            picks: false,
            ledge: false,
            climbed: 0.0,
        };
        for feet in (0..500).map(|i| i as f32 / 100.0) {
            assert!(feet + hand(&hold, Vec3::Y * feet, Vec3::ZERO, 1.65, false).0 < 5.0, "at {feet}");
        }
        assert_eq!(hand(&hold, Vec3::Y, Vec3::ZERO, 1.65, false).0, 1.65);
    }

    #[test]
    fn on_rock_they_go_sideways_too() {
        let ladder = Hold {
            top: Vec3::new(0.5, 5.0, 0.0).into(),
            on: IVec3::NEG_Z,
            firm: 1.0,
            picks: false,
            ledge: false,
            climbed: 0.0,
        };
        let rock = Hold { picks: true, ..ladder };
        let at = Vec3::new(0.7, 2.0, 0.4);
        let before = |hold: Hold, yet: Vec3| climbed(&hold, at - yet, yet) < climbed(&hold, at, Vec3::ZERO);
        assert_eq!([Vec3::X, Vec3::NEG_X].map(|way| before(rock, way * 0.2)), [true; 2]);
        assert!(!before(ladder, Vec3::X * 0.2) && before(ladder, Vec3::Y * 0.2));
        assert_eq!([ladder, rock].map(|hold| ahead(&hold, at)), [0.5, 0.7].map(|x| Vec3::new(x, 5.0, 0.0)));
    }
}
