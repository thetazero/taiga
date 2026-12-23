//! The sun: where it is, and the heat it radiates. Clouds keep that out, and so does the air, more so the lower the sun
//! is. Whatever it shines on gets warmer than the air.
//!
//! It shines on what has nothing over it but blocks that let daylight by, as for plants. It doesn't matter where the sun is, so
//! what's beside something never shades it.

use crate::climate::winteriness;
use crate::heat::AIR_RESISTANCE;
use crate::{DAY, Point, Weather, World};
use glam::Vec3;
use std::f32::consts::TAU;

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
/// How much of it snow and bare ice take in. They reflect the rest. Anything else reflects little.
pub(crate) const SNOW_TAKES: f32 = 0.2;
pub(crate) const ICE_TAKES: f32 = 0.5;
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
pub(crate) fn beam(sun: Vec3) -> f32 {
    if sun.y < LOWEST { 0.0 } else { SUN_HEAT * AIR_LETS_BY.powf(1.0 / sun.y) }
}

/// How much warmer the air would have to be to pass something as much heat as this, which the sun or flames radiate to each
/// block of its surface.
pub(crate) fn feels_like(heat: f32) -> f32 {
    heat * AIR_RESISTANCE
}

impl World {
    /// How much warmer a body feels for being in the sun, in degrees.
    pub(crate) fn sun_on_body(&self, weather: &Weather, body: impl Into<Point>) -> f32 {
        let body = body.into();
        // Snow over it is a roof, as it doesn't lie on it.
        if self.is_in_the_dark(body.floor().as_ivec3()) {
            return 0.0;
        }
        // It only faces it with a quarter of its surface, as balls do.
        0.25 * feels_like(beam(weather.sun()) * weather.at(body).sunshine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;
    use glam::IVec3;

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

    #[test]
    fn bodies_feel_it_by_day_unless_there_is_a_roof_or_snow_right_over_them() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        let at = p.as_vec3() + 0.5;
        let hours = (0..24 * 24).map(|h| Weather::new(1, f64::from(h) / 24.0 * DAY));
        let sunny = hours.max_by(|a, b| a.at(at).sun.total_cmp(&b.at(at).sun)).expect("a year has hours");
        let open = world.sun_on_body(&sunny, at);
        assert!(open > 5.0);
        assert_eq!(world.sun_on_body(&Weather::new(1, sunny.time + DAY / 2.0), at), 0.0, "at night");
        // To the south.
        world.set(p + IVec3::Z, Block::Planks);
        for (roof, feels) in [
            (Block::Air, open),
            (Block::Glass, open),
            (Block::Planks, 0.0),
            (Block::Snow, 0.0),
            (Block::PackedSnow, 0.0),
        ] {
            world.set(p + IVec3::Y, roof);
            assert_eq!(world.sun_on_body(&sunny, at), feels, "{roof:?}");
        }
    }

    #[test]
    fn it_shines_through_what_lets_daylight_by_and_loose_snow() {
        let mut world = crate::made::world(1, 1);
        world.prepare(0, 0);
        let p = IVec3::new(8, 200, 8);
        let mut shines = |over: [Block; 2]| {
            (1..).zip(over).for_each(|(y, block)| world.set(p + IVec3::Y * y, block));
            !world.has_roof(p)
        };
        assert!(shines([Block::Air, Block::IceBlock]) && shines([Block::Glass, Block::Window]));
        assert!(shines([Block::Snow, Block::Snow2]) && shines([Block::SpruceLeaves, Block::Snow]));
        assert!(!shines([Block::Air, Block::Planks]) && !shines([Block::Air, Block::PackedSnow]));
    }
}
