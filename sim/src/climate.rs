//! The seasons, and the weather they bring. A year starts in late summer, when the player does.

use crate::DAY;
use crate::Point;
use crate::generate::WATER_LEVEL;
use crate::noise::{hash01, noise, noise_around, smoothstep};
use crate::torus::AROUND;
use glam::Vec3;

pub const YEAR: f64 = 24.0 * DAY;
pub const AUTUMN: f64 = 5.0 * DAY;
pub const WINTER: f64 = 9.0 * DAY;
/// Winter ends in the morning.
pub const SPRING: f64 = (19.0 + 8.0 / 24.0) * DAY;

/// From where up to where clouds are. Rain and snow fall from there, so over that there's none.
pub const CLOUDS: std::ops::Range<f32> = 400.0..412.0;

/// How much warmer it is at the far south than where the player starts, and colder at the far north, in degrees.
const SOUTH_WARMER: f32 = 22.0;
const NORTH_COLDER: f32 = 18.0;
/// How sharply the climate turns back there, 0 to 1.
const TURNS: f32 = 0.98;

/// How far north or south a place is, by its z: from -1 in the far north, over 0 where the player starts, to 1 in the far
/// south. Past those it turns back, so it's 0 again halfway around the world.
pub fn latitude(z: f32) -> f32 {
    // Steadily, but for the ends.
    (TURNS * (z / AROUND as f32 * std::f32::consts::TAU).sin()).asin() / TURNS.asin()
}

/// How much warmer it is there, in degrees.
fn latitude_warmth(z: f32) -> f32 {
    let latitude = latitude(z);
    latitude * if latitude > 0.0 { SOUTH_WARMER } else { NORTH_COLDER }
}

/// How much of a winter there is at a place, 0 to 1. In the south, leaves don't fall.
fn wintry(z: f32) -> f32 {
    smoothstep(0.75, 0.45, latitude(z))
}

/// Whether plants die back in winter at a place.
pub(crate) fn withers(z: f32) -> bool {
    wintry(z) > 0.5
}

/// How wet it is on average.
const WET: f32 = 0.1;
/// How often a front passes over the world, in days, and how much wetter it is then. A year isn't a whole number
/// of these, or they'd be on the same dates every year.
const FRONTS: f64 = 1.65;
const FRONT_WET: f32 = 0.35;
/// How long the world's weather takes to change besides, in days, and by how much; and its warm
/// and cold spells.
const CHANGES: f64 = 0.35;
const CHANGE_WET: f32 = 0.4;
const SPELL: f64 = 1.7;
/// How many degrees spells make.
const SPELL_WARMTH: f32 = 1.5;

/// How far it is to different weather, in blocks, and how many of them the wind carries it in a second.
const LOCAL: f64 = 1000.0;
pub const DRIFT: f64 = 1.5;
/// How much that changes how wet it is, and the temperature.
const LOCAL_WET: f32 = 0.65;
const LOCAL_WARMTH: f32 = 2.0;

/// How wet it is when there are no clouds yet; when it's overcast, and rain or snow starts; when that
/// falls as hard as it can; and when a storm starts and is at its worst.
const CLEAR: f32 = 0.0;
const OVERCAST: f32 = 0.15;
const POURING: f32 = 0.45;
const STORMY: [f32; 2] = [0.35, 0.45];
/// How cold a storm needs it to be where the player starts for it to start, and to be at its worst.
const STORM_COLD: [f32; 2] = [-7.0, -10.0];
/// How much of the difference between day and night is left when it's overcast.
const OVERCAST_SWING: f32 = 0.15;
/// Degrees below freezing at which nothing falls as rain anymore.
const ALL_SNOW: f32 = 1.0;
/// How hard the wind blows, of 1, just before a storm.
const RISING_WIND: f32 = 0.35;
/// How much colder a storm makes it, everywhere: one of the mildest, and one of the strongest.
const STORM_CHILL: [f32; 2] = [10.0, 35.0];
/// How hard the wind blows in the strongest storms. In the mildest, it's 1.
pub const STRONGEST_WIND: f32 = 2.0;
/// How much wetter a front is with the strongest storms, so that they last longer.
const STRONG_WET: f32 = 0.45;
/// How cold the season has to be for storms to be stronger than the mildest, and for the strongest.
const STRONG_COLD: [f32; 2] = [-9.0, -12.0];
/// Each front gets a random number, 0 to 1. Up to the first of these, its storms are the mildest, and from the second on,
/// the strongest.
const STRENGTH: [f32; 2] = [0.5, 0.9];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    LateSummer,
    Autumn,
    Winter,
    Spring,
}

/// Weather that's the same everywhere and doesn't change, like for a screenshot.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Forced {
    wet: f32,
    /// How strong storms are, 0 to 1.
    strength: f32,
    /// The least and the most it can be, before a storm makes it colder.
    temperature: [f32; 2],
}

impl Forced {
    /// What they're called, from the driest to the worst.
    pub const NAMES: [&str; 9] =
        ["clear", "cloudy", "overcast", "drizzle", "rain", "light snow", "snow", "storm", "blizzard"];

    pub fn named(name: &str) -> Option<Self> {
        const ANY: [f32; 2] = [-100.0, 100.0];
        const THAWS: [f32; 2] = [3.0, 100.0];
        const FREEZES: [f32; 2] = [-100.0, -3.0];
        const STORMS: [f32; 2] = [-100.0, STORM_COLD[1]];
        let (wet, strength, temperature) = match name {
            "clear" => (CLEAR, 0.0, ANY),
            "cloudy" => ((CLEAR + OVERCAST) / 2.0, 0.0, ANY),
            "overcast" => (OVERCAST, 0.0, ANY),
            "drizzle" => (0.27, 0.0, THAWS),
            "rain" => (POURING, 0.0, THAWS),
            "light snow" => (0.27, 0.0, FREEZES),
            "snow" => (STORMY[0], 0.0, FREEZES),
            "storm" => (STORMY[1], 0.0, STORMS),
            "blizzard" => (STORMY[1], 1.0, STORMS),
            _ => return None,
        };
        Some(Self { wet, strength, temperature })
    }
}

/// What's usual on a day of the year: the day, the average temperature, and how much warmer than that a clear
/// day gets, or colder a clear night.
const NORMALS: [(f32, f32, f32); 10] = [
    (0.0, 4.0, 15.0),
    (4.8, 4.0, 15.0),
    (5.8, 2.0, 11.0),
    (6.2, -8.0, 4.0),
    (8.0, -9.0, 5.0),
    (10.0, -14.0, 8.0),
    (18.0, -14.0, 8.0),
    (19.33, -4.0, 10.0),
    (20.0, 8.0, 12.0),
    (24.0, 4.0, 15.0),
];

fn normal(day: f32) -> (f32, f32) {
    let i = NORMALS.iter().rposition(|n| n.0 <= day).unwrap_or(0).min(NORMALS.len() - 2);
    let (from, to) = (NORMALS[i], NORMALS[i + 1]);
    let along = ((day - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    (from.1 + (to.1 - from.1) * along, from.2 + (to.2 - from.2) * along)
}

pub fn season(time: f64) -> Season {
    match time.rem_euclid(YEAR) {
        t if t < AUTUMN => Season::LateSummer,
        t if t < WINTER => Season::Autumn,
        t if t < SPRING => Season::Winter,
        _ => Season::Spring,
    }
}

fn day_of_year(time: f64) -> f32 {
    (time.rem_euclid(YEAR) / DAY) as f32
}

/// How wintry the days are, 0 to 1: they get shorter.
pub fn winteriness(time: f64) -> f32 {
    let day = day_of_year(time);
    smoothstep(7.5, 10.0, day) - smoothstep(18.5, 20.0, day)
}

/// Whether the sun is down.
pub fn is_night(time: f64) -> bool {
    let (hour, winter) = ((time.rem_euclid(DAY) / DAY * 24.0) as f32, winteriness(time));
    !(6.0 + 2.5 * winter..20.0 - 2.5 * winter).contains(&hour)
}

/// How much leaves have turned at a z, 0 to 1.
pub fn leaf_turn(time: f64, z: f32) -> f32 {
    let day = day_of_year(time);
    (smoothstep(4.2, 7.5, day) - smoothstep(19.4, 21.0, day)) * wintry(z)
}

/// How much of their leaves birches and larches have dropped at a z, 0 to 1.
pub fn bareness(time: f64, z: f32) -> f32 {
    let day = day_of_year(time);
    (smoothstep(7.5, 9.0, day) - smoothstep(19.8, 21.0, day)) * wintry(z)
}

/// The weather of the whole world at a time. `at` is what it's like in one place.
#[derive(Clone, Copy, Debug)]
pub struct Weather {
    seed: u32,
    pub(crate) time: f64,
    /// The average temperature, and how far it is from that at noon or at night.
    mean: f32,
    swing: f32,
    /// Clouds come as this rises above `CLEAR`, then rain or snow.
    wet: f32,
    /// How much warmer than normal it is.
    warmth: f32,
    /// How strong storms are, 0 to 1.
    strength: f32,
    /// Which way the sun is, and the heat that level ground gets from it under a clear sky, per second.
    sun: Vec3,
    sun_heat: f32,
    forced: Option<Forced>,
}

/// The weather in one place.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    /// Outdoors, with the wind.
    pub temperature: f32,
    /// How overcast it is, 0 to 1. It clouds over before anything falls.
    pub clouds: f32,
    /// How much of the sun's heat gets through them, 0 to 1, and how much of it level ground gets, per second.
    pub sunshine: f32,
    pub sun: f32,
    /// How hard the wind blows, on average over gusts (see `wind.rs`): 1 in the mildest storms, up to `STRONGEST_WIND`. It rises before a storm.
    pub wind: f32,
    /// How hard it's raining or snowing, 0 to 1.
    pub precipitation: f32,
    /// How hard it's snowing, 0 to 1.
    pub snowfall: f32,
    /// How hard it's raining, 0 to 1.
    pub rain: f32,
    /// How hard it's storming, 0 to 1, which is as hard as the mildest storms get.
    pub storm: f32,
    /// How much worse than those it is, 0 to 1.
    pub severity: f32,
}

impl Weather {
    pub fn new(seed: u32, time: f64) -> Self {
        let (mean, swing) = normal(day_of_year(time));
        let over = |salt: u32, days: f64| noise(seed ^ salt, (time / (days * DAY)) as f32, 0.5);
        let turns = time / (FRONTS * DAY) + f64::from(hash01(seed ^ 0x540A, 0, 0));
        let front = (turns.fract() * std::f64::consts::TAU).sin() as f32;
        // It's the driest between fronts, so that's where one's strength gives way to the next one's.
        let between = smoothstep(-1.0, -0.2, front);
        let season = smoothstep(STRONG_COLD[0], STRONG_COLD[1], mean);
        let strength = front_strength(seed, (turns + 0.25).floor() as i32) * between * season;
        let wet = WET + FRONT_WET * front + CHANGE_WET * over(0x5408, CHANGES) + STRONG_WET * strength;
        let sun = crate::sun::sun(time);
        let sun_heat = crate::sun::beam(sun) * sun.y.max(0.0);
        Self {
            seed,
            time,
            mean,
            swing,
            wet,
            warmth: SPELL_WARMTH * over(0x5409, SPELL),
            strength,
            sun,
            sun_heat,
            forced: None,
        }
    }

    /// The same time, but with other weather, if there is any.
    pub fn forced(self, forced: Option<Forced>) -> Self {
        Self { forced, strength: forced.map_or(self.strength, |f| f.strength), ..self }
    }

    pub fn at(&self, p: impl Into<Vec3>) -> Local {
        let p = p.into();
        // It comes with the wind, along x.
        let around = f64::from(AROUND);
        let x = ((f64::from(p.x) - self.time * DRIFT).rem_euclid(around) / LOCAL) as f32;
        let z = (f64::from(p.z).rem_euclid(around) / LOCAL) as f32;
        let noise = |salt: u32| noise_around(self.seed ^ salt, x, z, AROUND / LOCAL as i32);
        let (wet, warmth) = (LOCAL_WET * noise(0x570A), LOCAL_WARMTH * noise(0x570B));
        let here = self.with(wet, warmth - altitude_chill(p.y), latitude_warmth(p.z));
        if p.y > CLOUDS.start {
            Local { precipitation: 0.0, snowfall: 0.0, rain: 0.0, sunshine: 1.0, sun: self.sun_heat, ..here }
        } else {
            here
        }
    }

    /// Which way the sun is.
    pub fn sun(&self) -> Vec3 {
        self.sun
    }

    /// What it's like in most places at a z, in the lowlands.
    pub fn typical(&self, z: f32) -> Local {
        self.with(0.0, 0.0, latitude_warmth(z))
    }

    /// The same for places by their `warmth`.
    pub(crate) fn typical_of(&self, warmth: f32) -> Local {
        self.with(0.0, 0.0, warmth)
    }

    /// Storms are the same at any latitude: they need it to be cold for there.
    fn with(&self, wetter: f32, warmer: f32, latitude: f32) -> Local {
        let wet = self.forced.map_or(self.wet + wetter, |f| f.wet);
        let warmer = self.warmth + warmer;
        // From -1 at 3:00 to 1 at 15:00.
        let sun = ((self.time.rem_euclid(DAY) / DAY - 15.0 / 24.0) as f32 * std::f32::consts::TAU).cos();
        // Clouds keep out the sun, and keep in the warmth.
        let clouds = smoothstep(CLEAR, OVERCAST, wet);
        let still = self.mean + self.swing * sun * (1.0 - (1.0 - OVERCAST_SWING) * clouds) + warmer;
        let (still, latitude) = match self.forced {
            Some(Forced { temperature: [least, most], .. }) => ((still + latitude).clamp(least, most), 0.0),
            None => (still, latitude),
        };
        let cold = smoothstep(STORM_COLD[0], STORM_COLD[1], still);
        let still = still + latitude;
        let precipitation = smoothstep(OVERCAST, POURING, wet);
        let storm = smoothstep(STORMY[0], STORMY[1], wet) * cold;
        let severity = storm * self.strength;
        let temperature = still - STORM_CHILL[0] * storm - (STORM_CHILL[1] - STORM_CHILL[0]) * severity;
        let snowfall = precipitation * smoothstep(0.0, -ALL_SNOW, temperature);
        Local {
            temperature,
            clouds,
            sunshine: 1.0 - clouds,
            sun: self.sun_heat * (1.0 - clouds),
            wind: (storm + (STRONGEST_WIND - 1.0) * severity).max(RISING_WIND * smoothstep(CLEAR, STORMY[0], wet)),
            precipitation,
            snowfall,
            rain: precipitation - snowfall,
            storm,
            severity,
        }
    }

    /// The temperature outdoors.
    pub fn outdoors(&self, p: impl Into<Vec3>) -> f32 {
        let p = p.into();
        self.at(p).temperature
    }
}

/// The same place, or if it's over where rain and snow fall from, the one under it where they do.
pub fn under_clouds(p: Vec3) -> Vec3 {
    p.with_y(p.y.min(CLOUDS.start))
}

/// How much warmer a place usually is than the lowlands where the player starts, in degrees.
pub(crate) fn warmth(p: Point) -> f32 {
    latitude_warmth(p.z.raw()) - altitude_chill(p.y)
}

/// How strong the storms of a front are, 0 to 1, by its number.
fn front_strength(seed: u32, front: i32) -> f32 {
    smoothstep(STRENGTH[0], STRENGTH[1], hash01(seed ^ 0x540B, front, 0))
}

/// How much colder it is this high up.
pub(crate) fn altitude_chill(y: f32) -> f32 {
    0.06 * (y - WATER_LEVEL as f32 - 20.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_can_be_forced_at_any_time_and_place() {
        assert!(Forced::NAMES.iter().all(|name| Forced::named(name).is_some()));
        // In late summer, in winter far away, and up a mountain.
        for (day, p) in [(1.6, Vec3::Y * 60.0), (12.0, Vec3::new(5000.0, 60.0, 9000.0)), (14.5, Vec3::Y * 120.0)] {
            let of = |name: &str| Weather::new(1, day * DAY).forced(Forced::named(name)).at(p);
            assert_eq!((of("clear").clouds, of("overcast").clouds, of("overcast").precipitation), (0.0, 1.0, 0.0));
            assert!(of("rain").rain == 1.0 && (0.1..0.6).contains(&of("drizzle").rain));
            assert!((0.1..0.6).contains(&of("light snow").snowfall) && of("light snow").rain == 0.0);
            assert!(of("snow").snowfall > 0.6 && of("snow").storm == 0.0);
            assert!(of("storm").storm == 1.0 && of("storm").severity == 0.0);
            assert_eq!(of("blizzard").severity, 1.0);
        }
    }
}
