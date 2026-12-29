//! The sun: where it is, and the heat it radiates. Clouds keep that out, and so does the air, more so the lower the sun is.

use crate::seasons::winteriness;
use glam::Vec3;
use std::f32::consts::TAU;
use taiga_matter::DAY;

/// How far north this is, and how far north of the equator the sun is in summer, or south in winter, in degrees.
/// In winter, it's never higher than 17 degrees, and up from about 8:30 to 17:30; in summer, 39, and 5:30 to 20:30.
const LATITUDE: f32 = 62.0;
const TILT: f32 = 11.4;
/// When the sun is highest.
pub const NOON: f64 = 13.0 / 24.0;

/// The heat that a face turned to the sun would get over the air, per second. It's about what it really is, next to what air passes
/// to a face per degree.
const SUN_HEAT: f32 = 50.0;
/// How much of that gets through the air if the sun is right overhead.
const AIR_LETS_BY: f32 = 0.7;
/// How high it has to be, as the sine of that, for there to be any to speak of.
const LOWEST: f32 = 0.1;

/// The axis that the sky turns around.
pub fn pole() -> Vec3 {
    let (up, south) = LATITUDE.to_radians().sin_cos();
    Vec3::new(0.0, up, -south)
}

/// Where something in the sky is that's this far past its highest, and this far north of the equator, in radians.
pub fn direction(turn: f32, north: f32) -> Vec3 {
    let pole = pole();
    let south = Vec3::new(0.0, -pole.z, pole.y);
    let around = south * turn.cos() - Vec3::X * turn.sin();
    around * north.cos() + pole * north.sin()
}

/// How far the sky has turned since the sun was highest, and how far north of the equator the sun is, in radians.
pub fn turned(time: f64) -> (f32, f32) {
    let turn = ((time / DAY - NOON).rem_euclid(1.0)) as f32 * TAU;
    (turn, TILT.to_radians() * (1.0 - 2.0 * winteriness(time)))
}

/// Which way the sun is. East is +x, and south is +z.
pub fn sun(time: f64) -> Vec3 {
    let (turn, north) = turned(time);
    direction(turn, north)
}

/// The heat that a face turned to the sun gets under a clear sky, per second.
pub fn beam(sun: Vec3) -> f32 {
    if sun.y < LOWEST { 0.0 } else { SUN_HEAT * AIR_LETS_BY.powf(1.0 / sun.y) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gives_more_heat_the_higher_it_is_and_none_at_night() {
        let heat = |day: f64, hour: f64| {
            let sun = sun((day + hour / 24.0) * DAY);
            beam(sun) * sun.y.max(0.0)
        };
        assert!(heat(1.0, 13.0) > heat(1.0, 9.0) && heat(1.0, 9.0) > 0.0);
        assert!(heat(1.0, 13.0) > 2.0 * heat(14.0, 13.0) && heat(14.0, 13.0) > 0.0);
        assert_eq!((heat(1.0, 0.0), heat(14.0, 7.0)), (0.0, 0.0));
    }
}
