//! What the sun shines on. That gets warmer than the air.
//!
//! It shines on what has nothing over it but blocks that let daylight by, as for plants. It doesn't matter where the sun is, so
//! what's beside something never shades it.

use crate::heat::AIR_RESISTANCE;
use crate::{Point, Weather, World};

pub use taiga_climate::sun::*;

/// How much of the sun's heat snow and bare ice take in. They reflect the rest. Anything else reflects little.
pub(crate) const SNOW_TAKES: f32 = 0.2;
pub(crate) const ICE_TAKES: f32 = 0.5;

/// How much warmer the air would have to be to pass something as much heat as this, which the sun or flames radiate to each
/// block of its surface.
pub(crate) fn feels_like(heat: f32) -> f32 {
    heat * AIR_RESISTANCE
}

/// How warm wet ground or water is when half of the sun's heat goes into drying it, in °C.
const DRIES_AT: f32 = 12.0;

/// How much of the sun's heat stays in wet ground or water that's this warm. The rest dries it: the warmer it is, the more.
/// So in the south it doesn't get much warmer than the air, and where it's cold, it takes in nearly all of it.
pub(crate) fn stays_in(temperature: f32) -> f32 {
    1.0 / (1.0 + (temperature.max(0.0) / DRIES_AT).powi(2))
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
    use crate::{Block, DAY};
    use glam::IVec3;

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
    fn most_heat_dries_what_is_warm_and_stays_in_what_is_cold() {
        assert_eq!((stays_in(-10.0), stays_in(0.0)), (1.0, 1.0));
        assert!(stays_in(5.0) > 0.8 && stays_in(25.0) < 0.2);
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
