//! The seasons, and the weather they bring. A year starts in late summer, when the player does.

use crate::DAY;
use crate::generate::WATER_LEVEL;
use crate::noise::{hash01, noise, smoothstep};
use glam::Vec3;

pub const YEAR: f64 = 16.0 * DAY;
pub const AUTUMN: f64 = 3.0 * DAY;
pub const WINTER: f64 = 6.0 * DAY;
/// Winter ends in the morning.
pub const SPRING: f64 = (12.0 + 8.0 / 24.0) * DAY;

/// How often a front passes over the world, in days, and how much wetter it is than normal then.
const FRONTS: f64 = 1.6;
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
/// How cold a storm needs it to be to start, and to be at its worst.
const STORM_COLD: [f32; 2] = [-7.0, -10.0];
/// How much warmer than at other times it is in the afternoon when it's overcast, or colder at night.
const OVERCAST_SWING: f32 = 1.0;
/// Degrees below freezing at which nothing falls as rain anymore.
const ALL_SNOW: f32 = 1.0;
/// How hard the wind blows, of 1, just before a storm.
const RISING_WIND: f32 = 0.35;
/// How much colder the wind of a storm makes it.
const WIND_CHILL: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    LateSummer,
    Autumn,
    Winter,
    Spring,
}

/// What's usual on a day of the year.
#[derive(Clone, Copy, Debug)]
struct Normal {
    /// How cold clear nights get, and how warm clear days get.
    coldest: f32,
    warmest: f32,
    /// The temperature under clouds, which keep out the sun and keep in the warmth.
    overcast: f32,
    /// The temperature of the ground, which takes longer to freeze.
    ground: f32,
    wet: f32,
}

const fn normal(coldest: f32, warmest: f32, overcast: f32, ground: f32, wet: f32) -> Normal {
    Normal { coldest, warmest, overcast, ground, wet }
}

/// By the day of the year. From early autumn until spring, days stay below freezing.
const NORMALS: [(f32, Normal); 11] = [
    (0.0, normal(-12.0, 18.0, 4.0, 3.0, -0.9)),
    (1.3, normal(-12.0, 18.0, 4.0, 3.0, -0.9)),
    (2.8, normal(-12.0, 18.0, 4.0, 3.0, 0.0)),
    (3.2, normal(-12.0, -2.0, -6.0, 3.0, 0.3)),
    (5.0, normal(-15.0, -2.0, -7.0, 0.0, 0.2)),
    (7.0, normal(-22.0, -6.0, -13.0, -14.0, 0.2)),
    (11.0, normal(-22.0, -6.0, -13.0, -14.0, 0.2)),
    (12.33, normal(-14.0, 6.0, 2.0, -4.0, 0.0)),
    (13.0, normal(-4.0, 20.0, 9.0, 8.0, 0.0)),
    (15.0, normal(-4.0, 20.0, 9.0, 8.0, 0.0)),
    (16.0, normal(-12.0, 18.0, 4.0, 3.0, -0.9)),
];

impl Normal {
    fn on(day: f32) -> Self {
        let i = NORMALS.iter().rposition(|n| n.0 <= day).unwrap_or(0).min(NORMALS.len() - 2);
        let ((from, a), (to, b)) = (NORMALS[i], NORMALS[i + 1]);
        let along = ((day - from) / (to - from)).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * along;
        Self {
            coldest: mix(a.coldest, b.coldest),
            warmest: mix(a.warmest, b.warmest),
            overcast: mix(a.overcast, b.overcast),
            ground: mix(a.ground, b.ground),
            wet: mix(a.wet, b.wet),
        }
    }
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
    smoothstep(4.5, 7.0, day) - smoothstep(11.5, 13.0, day)
}

/// How much leaves have turned, 0 to 1.
pub fn leaf_turn(time: f64) -> f32 {
    let day = day_of_year(time);
    smoothstep(2.2, 4.5, day) - smoothstep(12.4, 14.0, day)
}

/// The weather of the whole world at a time. `at` is what it's like in one place.
#[derive(Clone, Copy, Debug)]
pub struct Weather {
    seed: u32,
    time: f64,
    normal: Normal,
    /// Clouds come as this rises above `CLEAR`, then rain or snow.
    wet: f32,
    /// How much warmer than normal it is.
    warmth: f32,
}

/// The weather in one place.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    /// Outdoors, with the wind.
    pub temperature: f32,
    /// How overcast it is, 0 to 1. It clouds over before anything falls.
    pub clouds: f32,
    /// How hard the wind blows, 0 to 1. It rises before a storm.
    pub wind: f32,
    /// How hard it's raining or snowing, 0 to 1.
    pub precipitation: f32,
    /// How hard it's snowing, 0 to 1.
    pub snowfall: f32,
    /// How hard it's storming, 0 to 1.
    pub storm: f32,
}

impl Weather {
    pub fn new(seed: u32, time: f64) -> Self {
        let normal = Normal::on(day_of_year(time));
        let over = |salt: u32, days: f64| noise(seed ^ salt, (time / (days * DAY)) as f32, 0.5);
        let turns = time / (FRONTS * DAY) + f64::from(hash01(seed ^ 0x540A, 0, 0));
        let front = (turns.fract() * std::f64::consts::TAU).sin() as f32;
        let wet = normal.wet + FRONT_WET * front + CHANGE_WET * over(0x5408, CHANGES);
        Self { seed, time, normal, wet, warmth: SPELL_WARMTH * over(0x5409, SPELL) }
    }

    pub fn at(&self, p: Vec3) -> Local {
        // It comes with the wind, along x.
        let x = ((f64::from(p.x) - self.time * DRIFT) / LOCAL) as f32;
        let z = (f64::from(p.z) / LOCAL) as f32;
        let wet = LOCAL_WET * noise(self.seed ^ 0x570A, x, z);
        let warmth = LOCAL_WARMTH * noise(self.seed ^ 0x570B, x, z);
        self.with(wet, warmth - altitude_chill(p.y))
    }

    /// What it's like in most places, in the lowlands.
    pub fn typical(&self) -> Local {
        self.with(0.0, 0.0)
    }

    /// How hard it's snowing in the lowlands, averaged over the world.
    pub fn snowfall(&self) -> f32 {
        let wetter = [-0.5, -0.25, 0.0, 0.25, 0.5].map(|local| local * LOCAL_WET);
        wetter.iter().map(|&w| self.with(w, 0.0).snowfall).sum::<f32>() / wetter.len() as f32
    }

    fn with(&self, wetter: f32, warmer: f32) -> Local {
        let (wet, warmer) = (self.wet + wetter, self.warmth + warmer);
        let Normal { coldest, warmest, overcast, .. } = self.normal;
        // From -1 at 3:00 to 1 at 15:00.
        let sun = ((self.time.rem_euclid(DAY) / DAY - 15.0 / 24.0) as f32 * std::f32::consts::TAU).cos();
        let clear = coldest + (warmest - coldest) * (0.5 + 0.5 * sun);
        let clouds = smoothstep(CLEAR, OVERCAST, wet);
        let still = clear + (overcast + OVERCAST_SWING * sun - clear) * clouds + warmer;
        let precipitation = smoothstep(OVERCAST, POURING, wet);
        let storm = smoothstep(STORMY[0], STORMY[1], wet) * smoothstep(STORM_COLD[0], STORM_COLD[1], still);
        Local {
            temperature: still - WIND_CHILL * storm,
            clouds,
            wind: storm.max(RISING_WIND * smoothstep(CLEAR, STORMY[0], wet)),
            precipitation,
            snowfall: precipitation * smoothstep(0.0, -ALL_SNOW, still),
            storm,
        }
    }

    /// The temperature outdoors.
    pub fn outdoors(&self, p: Vec3) -> f32 {
        self.at(p).temperature
    }

    /// The temperature of the ground at a height, which passing weather doesn't change.
    pub fn ground(&self, y: f32) -> f32 {
        self.normal.ground - altitude_chill(y)
    }
}

fn altitude_chill(y: f32) -> f32 {
    0.06 * (y - WATER_LEVEL as f32 - 20.0).max(0.0)
}
