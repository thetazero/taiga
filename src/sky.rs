//! Where the sun, the moon and the stars are, and the light they give. East is +x, and south is +z.

use glam::{Vec2, Vec3};
use std::f32::consts::TAU;
use taiga_sim::noise::{hash01, noise, smoothstep};
use taiga_sim::{DAY, climate};

/// How far north this is, and how far north of the equator the sun is in summer, or south in winter, in degrees.
/// In winter, it's never higher than 17 degrees, and up from about 8:30 to 17:30; in summer, 39, and 5:30 to 20:30.
const LATITUDE: f32 = 62.0;
const TILT: f32 = 11.4;
/// When the sun is highest.
const NOON: f64 = 13.0 / 24.0;
/// Days from one full moon to the next. There's one as the first day starts, and one in the middle of winter.
const MONTH: f64 = 8.0;
/// From where up to where clouds are. Rain and snow fall from there.
pub const CLOUDS: std::ops::Range<f32> = 400.0..412.0;
/// How much of the moon's light clouds keep out.
const CLOUDS_HIDE_MOON: f32 = 0.7;

/// The share of winter's nights with northern lights, if it's clear, and the days from when they're bright to when
/// they're faint.
const AURORA_NIGHTS: f32 = 0.6;
const AURORA_CHANGES: f64 = 0.08;
/// How faint they get on such a night.
const AURORA_FAINT: f32 = 0.35;
/// The light they give.
const AURORA_LIGHT: Vec3 = Vec3::new(0.002, 0.02, 0.011);

const STARLIGHT: Vec3 = Vec3::new(0.021, 0.028, 0.048);
const MOONLIGHT: Vec3 = Vec3::new(0.12, 0.15, 0.215);
/// How dark the sky is at night, next to the light there is.
const NIGHT_SKY: f32 = 0.6;
const DUSK: Vec3 = Vec3::new(0.43, 0.35, 0.4);
const OVERCAST_DUSK: Vec3 = Vec3::new(0.3, 0.3, 0.34);

const DAY_HORIZON: Vec3 = Vec3::new(0.62, 0.73, 0.82);
const DAY_ZENITH: Vec3 = Vec3::new(0.17, 0.36, 0.66);
/// On the side away from the sun.
const DUSK_HORIZON: Vec3 = Vec3::new(0.13, 0.17, 0.31);
const DUSK_ZENITH: Vec3 = Vec3::new(0.05, 0.1, 0.25);
/// Around the sun, when it's low and when it has set.
const GLOW: Vec3 = Vec3::new(1.0, 0.46, 0.12);
const AFTERGLOW: Vec3 = Vec3::new(0.62, 0.17, 0.09);

pub struct Sky {
    /// Which way the sun and the moon are.
    pub sun: Vec3,
    pub moon: Vec3,
    /// The color of the light outdoors, under no clouds that darken it.
    pub light: Vec3,
    /// The color of a clear sky, low and high.
    pub horizon: Vec3,
    pub zenith: Vec3,
    /// The color of a sunrise or sunset, and how strong it is, 0 to 1.
    pub glow: Vec3,
    pub glow_strength: f32,
    /// How well stars are seen, 0 to 1, and how far they have turned, in radians.
    pub stars: f32,
    pub turn: f32,
    /// How bright northern lights are, 0 to 1, and how far along their motion is, in seconds.
    pub aurora: f32,
    pub aurora_time: f32,
}

impl Sky {
    /// `clouds` is how overcast it is, 0 to 1.
    pub fn at(seed: u32, time: f64, clouds: f32) -> Self {
        let turn = ((time / DAY - NOON).rem_euclid(1.0)) as f32 * TAU;
        let tilt = TILT.to_radians() * (1.0 - 2.0 * climate::winteriness(time));
        // How far behind the sun the moon is: half of a turn when it's full. It's then as high as the sun is in the
        // opposite season.
        let behind = ((time / DAY / MONTH + 0.5).rem_euclid(1.0)) as f32 * TAU;
        let sun = direction(turn, tilt);
        let moon = direction(turn - behind, tilt * behind.cos());

        let high = sun.y;
        let (dusk, day) = (smoothstep(-0.12, 0.02, high), smoothstep(0.0, 0.19, high));
        let fullness = (1.0 - sun.dot(moon)) / 2.0;
        let moonlight = fullness * smoothstep(-0.03, 0.15, moon.y);
        let night = STARLIGHT + MOONLIGHT * moonlight * (1.0 - CLOUDS_HIDE_MOON * clouds);
        let stars = smoothstep(-0.05, -0.17, high) * (1.0 - 0.5 * moonlight) * (1.0 - clouds);
        let aurora = aurora(seed, time) * stars;
        let blend = |at_night: Vec3, at_dusk: Vec3, at_day: Vec3| at_night.lerp(at_dusk, dusk).lerp(at_day, day);
        Self {
            sun,
            moon,
            light: blend(night, DUSK.lerp(OVERCAST_DUSK, clouds), Vec3::ONE) + AURORA_LIGHT * aurora,
            horizon: blend(night * NIGHT_SKY * DAY_HORIZON, DUSK_HORIZON, DAY_HORIZON),
            zenith: blend(night * NIGHT_SKY * DAY_ZENITH, DUSK_ZENITH, DAY_ZENITH),
            glow: AFTERGLOW.lerp(GLOW, smoothstep(-0.1, 0.03, high)),
            glow_strength: smoothstep(-0.16, -0.01, high) * smoothstep(0.24, 0.03, high),
            stars,
            turn,
            aurora,
            aurora_time: time.rem_euclid(climate::YEAR) as f32,
        }
    }

    /// Which way the sun is along x and z.
    pub fn sun_side(&self) -> Vec2 {
        Vec2::new(self.sun.x, self.sun.z).normalize_or_zero()
    }
}

/// How bright northern lights would be in a dark, clear sky, 0 to 1.
fn aurora(seed: u32, time: f64) -> f32 {
    // Nights are from noon to noon, and those that start in winter count.
    let night = (time / DAY).round();
    let in_winter = climate::season((night - 0.5) * DAY) == climate::Season::Winter;
    if !in_winter || hash01(seed ^ 0xA02A, night as i32, 0) > AURORA_NIGHTS {
        return 0.0;
    }
    let change = noise(seed ^ 0xA021, (time / (AURORA_CHANGES * DAY)) as f32, 0.5);
    AURORA_FAINT + (1.0 - AURORA_FAINT) * smoothstep(-0.4, 0.3, change)
}

/// The axis that the sky turns around.
pub fn pole() -> Vec3 {
    let (up, south) = LATITUDE.to_radians().sin_cos();
    Vec3::new(0.0, up, -south)
}

/// Where something is that's this far past its highest, and this far north of the equator, in radians.
fn direction(turn: f32, north: f32) -> Vec3 {
    let pole = pole();
    let south = Vec3::new(0.0, -pole.z, pole.y);
    let around = south * turn.cos() - Vec3::X * turn.sin();
    around * north.cos() + pole * north.sin()
}

/// How much the weather is seen at a height, 0 to 1. Over the clouds, there's none.
pub fn under_clouds(y: f32) -> f32 {
    1.0 - smoothstep(CLOUDS.start, CLOUDS.end, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: f64, hour: f64) -> Sky {
        Sky::at(1, (day + hour / 24.0) * DAY, 0.0)
    }

    #[test]
    fn the_sun_rises_in_the_east_and_is_low_in_winter() {
        assert!(at(1.0, 7.0).sun.x > 0.5);
        assert!(at(1.0, 19.0).sun.x < -0.5);
        let (summer, winter) = (at(1.0, 13.0).sun, at(14.0, 13.0).sun);
        assert!(summer.y > 0.6 && summer.z > 0.0, "{summer}");
        assert!(winter.y > 0.2 && winter.y < 0.3 && winter.z > 0.0, "{winter}");
        assert!(at(14.0, 8.0).sun.y < 0.0 && at(14.0, 9.0).sun.y > 0.0);
    }

    #[test]
    fn nights_are_brighter_the_fuller_the_moon_is() {
        let full = at(16.0, 0.0);
        assert!(full.sun.dot(full.moon) < -0.9 && full.moon.y > 0.0);
        let nights = [16.0, 17.0, 20.0].map(|day| at(day, 1.0).light.y);
        assert!(nights.is_sorted_by(|a, b| a > b), "{nights:?}");
    }

    #[test]
    fn northern_lights_come_on_some_clear_winter_nights() {
        let lit = |seed: u32, day: u32, clouds: f32| Sky::at(seed, f64::from(day) * DAY, clouds).aurora > 0.0;
        let nights = (0..50).flat_map(|seed| (10..=19).map(move |day| lit(seed, day, 0.0)));
        let share = nights.filter(|&lit| lit).count() as f32 / 500.0;
        assert!((share - AURORA_NIGHTS).abs() < 0.1, "{share}");
        for seed in 0..50 {
            assert!(!(0..=9).chain(20..=24).any(|day| lit(seed, day, 0.0)));
            assert!(!(10..=19).any(|day| lit(seed, day, 1.0)));
            assert!(
                !(10..=19)
                    .any(|day| lit(seed, day, 0.0) && Sky::at(seed, (f64::from(day) + 0.45) * DAY, 0.0).aurora > 0.0)
            );
        }
    }
}
