//! The seasons, and what the weather is like in a place: that follows from the air there, see `air.rs`. A year starts in late
//! summer, when the player does.

use crate::air::{self, Air};
use crate::generate::WATER_LEVEL;
use crate::noise::{hash01, noise, smoothstep};
use crate::skies::Skies;
use crate::torus::AROUND;
use crate::{DAY, Point};
use glam::{Vec2, Vec3};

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
pub(crate) fn latitude_warmth(z: f32) -> f32 {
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

/// How wet it is usually, with some clouds.
const WET: f32 = 0.05;
/// How wet it is when there are no clouds yet; when it's overcast, and rain or snow starts; when that falls as hard as it
/// can; and when there's a storm if it also blows, and the worst one.
const CLEAR: f32 = 0.0;
const OVERCAST: f32 = 0.15;
const POURING: f32 = 0.52;
const STORMY: [f32; 2] = [0.3, 0.42];
/// How hard the wind has to blow for a storm to start, and to be at its worst.
const STORM_WIND: [f32; 2] = [0.17, 0.44];
/// How cold a storm needs it to be where the player starts for it to start, and to be at its worst.
const STORM_COLD: [f32; 2] = [-7.0, -10.0];
/// How much of the difference between day and night is left when it's overcast.
const OVERCAST_SWING: f32 = 0.15;
/// Degrees below freezing at which nothing falls as rain anymore.
const ALL_SNOW: f32 = 1.0;
/// How much colder a storm makes it, everywhere: one of the mildest, and one of the strongest.
const STORM_CHILL: [f32; 2] = [12.0, 34.0];
/// The hardest that the wind blows. In the mildest storms, it's up to about 1.
pub const STRONGEST_WIND: f32 = 2.0;
/// How hard it blows for storms to be stronger than the mildest, and for the strongest.
const STRONG_WIND: [f32; 2] = [0.85, 2.0];
/// How much of the winter's strongest wind there is in summer; and how warm the season is for that, and how cold for winter's.
const SUMMER_WIND: f32 = 0.6;
const WINDIER: [f32; 2] = [4.0, -12.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    LateSummer,
    Autumn,
    Winter,
    Spring,
}

pub const DAYS_IN_YEAR: u32 = (YEAR / DAY) as u32;

/// The year, starting from 0, and the day in it, starting from 1, of a day counted from the start of the world, also from 1.
pub fn year_and_day(day: u32) -> (u32, u32) {
    let before = day.saturating_sub(1);
    (before / DAYS_IN_YEAR, before % DAYS_IN_YEAR + 1)
}

/// The `Sim::time` at some hour of a day, from what `year_and_day` tells.
pub fn time_of(year: u32, day: u32, hour: f64) -> f64 {
    f64::from(year) * YEAR + (f64::from(day) - 1.0 + hour / 24.0) * DAY
}

/// A kind of weather: for a screenshot, it's the same everywhere and doesn't change. In a world, it can be conjured somewhere,
/// see `skies.rs`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Forced {
    wet: f32,
    /// How hard it blows, toward the east.
    wind: f32,
    /// The least and the most it can be, before a storm makes it colder.
    temperature: [f32; 2],
}

impl Forced {
    /// What they're called, from the driest to the worst.
    pub const NAMES: [&str; 9] =
        ["clear", "cloudy", "overcast", "drizzle", "rain", "light snow", "snow", "storm", "blizzard"];

    /// Air like that at a place along x and z, some time, from the air that's there. It blows the way it did. How warm it is
    /// goes by low land, however high up whoever wants it is: it's colder than that on mountains, as always.
    pub(crate) fn of_air(&self, is: Air, time: f64, p: Vec2) -> Air {
        let (mean, swing) = normal(day_of_year(time) as f32);
        let clouds = smoothstep(CLEAR, OVERCAST, self.wet);
        let others = still(mean, swing, time, clouds);
        let [least, most] = self.temperature;
        // Storms need it to be cold for there.
        let most = if most <= STORM_COLD[1] { most + latitude_warmth(p.y).min(0.0) } else { most };
        let warmth = (others + is.warmth).clamp(least, most) - others;
        let way = is.wind.try_normalize().unwrap_or(Vec2::X);
        Air { wind: way * air::SPEED * self.wind.sqrt(), warmth, wet: self.wet }
    }

    pub fn named(name: &str) -> Option<Self> {
        const ANY: [f32; 2] = [-100.0, 100.0];
        const THAWS: [f32; 2] = [3.0, 100.0];
        const FREEZES: [f32; 2] = [-100.0, -3.0];
        const STORMS: [f32; 2] = [-100.0, STORM_COLD[1]];
        let (wet, wind, temperature) = match name {
            "clear" => (CLEAR, 0.0, ANY),
            "cloudy" => ((CLEAR + OVERCAST) / 2.0, 0.1, ANY),
            "overcast" => (OVERCAST, 0.2, ANY),
            "drizzle" => (0.27, 0.25, THAWS),
            "rain" => (POURING, 0.35, THAWS),
            "light snow" => (0.27, 0.25, FREEZES),
            "snow" => (0.42, 0.15, FREEZES),
            "storm" => (POURING, 0.85, STORMS),
            "blizzard" => (POURING, STRONGEST_WIND, STORMS),
            _ => return None,
        };
        Some(Self { wet, wind, temperature })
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

/// How many days into the year it is.
pub(crate) fn day_of_year(time: f64) -> f64 {
    time.rem_euclid(YEAR) / DAY
}

/// The time of day, from 0 up to 24.
pub(crate) fn hour(time: f64) -> f32 {
    (time.rem_euclid(DAY) / DAY * 24.0) as f32
}

/// When the sun rises and sets, in hours.
pub(crate) fn daylight(time: f64) -> (f32, f32) {
    let winter = winteriness(time);
    (6.0 + 2.5 * winter, 20.0 - 2.5 * winter)
}

/// How wintry the days are, 0 to 1: they get shorter.
pub fn winteriness(time: f64) -> f32 {
    let day = day_of_year(time) as f32;
    smoothstep(7.5, 10.0, day) - smoothstep(18.5, 20.0, day)
}

/// Whether the sun is down.
pub fn is_night(time: f64) -> bool {
    let (sunrise, sunset) = daylight(time);
    !(sunrise..sunset).contains(&hour(time))
}

/// The share of winter's nights with northern lights, if it's clear, and the days from when they're bright to when
/// they're faint.
pub const AURORA_NIGHTS: f32 = 0.6;
const AURORA_CHANGES: f64 = 0.08;
/// How faint they get on such a night.
const AURORA_FAINT: f32 = 0.35;

/// How bright northern lights would be in a dark, clear sky, 0 to 1.
pub fn aurora(seed: u32, time: f64) -> f32 {
    // Nights are from noon to noon, and those that start in winter count.
    let night = (time / DAY).round();
    let in_winter = season((night - 0.5) * DAY) == Season::Winter;
    if !in_winter || hash01(seed ^ 0xA02A, night as i32, 0) > AURORA_NIGHTS {
        return 0.0;
    }
    let change = noise(seed ^ 0xA021, (time / (AURORA_CHANGES * DAY)) as f32, 0.5);
    AURORA_FAINT + (1.0 - AURORA_FAINT) * smoothstep(-0.4, 0.3, change)
}

/// How much leaves have turned at a z, 0 to 1.
pub fn leaf_turn(time: f64, z: f32) -> f32 {
    let day = day_of_year(time) as f32;
    (smoothstep(4.2, 7.5, day) - smoothstep(19.4, 21.0, day)) * wintry(z)
}

/// How much of their leaves birches and larches have dropped at a z, 0 to 1.
pub fn bareness(time: f64, z: f32) -> f32 {
    let day = day_of_year(time) as f32;
    (smoothstep(7.5, 9.0, day) - smoothstep(19.8, 21.0, day)) * wintry(z)
}

/// How hard it blows around the world at that time of the year, next to the middle of winter.
pub(crate) fn storminess(time: f64) -> f32 {
    let (mean, _) = normal(day_of_year(time) as f32);
    SUMMER_WIND + (1.0 - SUMMER_WIND) * smoothstep(WINDIER[0], WINDIER[1], mean)
}

/// The weather of the whole world at a time. `at` is what it's like in one place.
#[derive(Clone, Debug)]
pub struct Weather {
    pub(crate) time: f64,
    /// The average temperature, and how far it is from that in the afternoon or at night.
    mean: f32,
    swing: f32,
    air: air::Now,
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
    /// How hard the wind blows, on average over gusts (see `wind.rs`): about 1 in the mildest storms, up to `STRONGEST_WIND`.
    pub wind: f32,
    /// Which way it blows, along x and z.
    pub way: Vec2,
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

impl Local {
    /// Which way air goes along x and z, and how fast, next to wind of 1.
    pub fn goes(&self) -> Vec2 {
        self.way * self.wind.sqrt()
    }
}

/// The weather over a place.
pub(crate) struct Column<'a> {
    weather: &'a Weather,
    air: Air,
    /// How much warmer it usually is at that latitude.
    latitude: f32,
}

impl Column<'_> {
    pub fn at(&self, y: f32) -> Local {
        let Self { weather, air, latitude } = *self;
        let here = weather.with(Air { warmth: air.warmth - latitude - altitude_chill(y), ..air }, latitude);
        if y > CLOUDS.start {
            Local { precipitation: 0.0, snowfall: 0.0, rain: 0.0, sunshine: 1.0, sun: weather.sun_heat, ..here }
        } else {
            here
        }
    }
}

impl Weather {
    /// What it is in a world where nothing ever changed it. In one that's played, `Sim::weather` is what it's really like.
    pub fn new(seed: u32, time: f64) -> Self {
        Self::of(&Skies::Usual(seed), time)
    }

    pub(crate) fn of(skies: &Skies, time: f64) -> Self {
        Self::with_air(skies.now(time), time)
    }

    fn with_air(air: air::Now, time: f64) -> Self {
        let (mean, swing) = normal(day_of_year(time) as f32);
        let sun = crate::sun::sun(time);
        let sun_heat = crate::sun::beam(sun) * sun.y.max(0.0);
        Self { time, mean, swing, air, sun, sun_heat, forced: None }
    }

    /// At another time, for what's `typical` then. The air isn't known yet, so it's still that of now.
    pub(crate) fn by(&self, time: f64) -> Self {
        Self::with_air(self.air.clone(), time)
    }

    /// The same time, but with other weather, if there is any.
    pub fn forced(self, forced: Option<Forced>) -> Self {
        Self { forced, ..self }
    }

    pub fn at(&self, p: impl Into<Vec3>) -> Local {
        let p = p.into();
        self.column(p.x, p.z).at(p.y)
    }

    /// To look at several heights in a place.
    pub(crate) fn column(&self, x: f32, z: f32) -> Column<'_> {
        Column { weather: self, air: self.air.at(x, z), latitude: latitude_warmth(z) }
    }

    /// Which way the sun is.
    pub fn sun(&self) -> Vec3 {
        self.sun
    }

    /// What it's usually like at a z, in the lowlands, at that time of the year and the day.
    pub fn typical(&self, z: f32) -> Local {
        self.typical_of(latitude_warmth(z))
    }

    /// The same for places by their `warmth`.
    pub(crate) fn typical_of(&self, warmth: f32) -> Local {
        self.with(Air { wind: Vec2::ZERO, warmth: 0.0, wet: WET }, warmth)
    }

    /// In such air, whose warmth is how much warmer it is than usual there. Storms are the same at any latitude: they need it
    /// to be cold for there.
    fn with(&self, air: Air, latitude: f32) -> Local {
        let wet = self.forced.map_or(air.wet, |f| f.wet);
        let way = air.wind.try_normalize().filter(|_| self.forced.is_none()).unwrap_or(Vec2::X);
        let wind = self.forced.map_or_else(|| push(air.wind.length()), |f| f.wind);
        // Clouds keep out the sun, and keep in the warmth.
        let clouds = smoothstep(CLEAR, OVERCAST, wet);
        let still = still(self.mean, self.swing, self.time, clouds) + air.warmth;
        let (still, latitude) = match self.forced {
            Some(Forced { temperature: [least, most], .. }) => ((still + latitude).clamp(least, most), 0.0),
            None => (still, latitude),
        };
        let cold = smoothstep(STORM_COLD[0], STORM_COLD[1], still);
        let still = still + latitude;
        let precipitation = smoothstep(OVERCAST, POURING, wet);
        let blows = smoothstep(STORM_WIND[0], STORM_WIND[1], wind);
        let storm = smoothstep(STORMY[0], STORMY[1], wet) * blows * cold;
        let severity = storm * smoothstep(STRONG_WIND[0], STRONG_WIND[1], wind);
        let temperature = still - STORM_CHILL[0] * storm - (STORM_CHILL[1] - STORM_CHILL[0]) * severity;
        let snowfall = precipitation * smoothstep(0.0, -ALL_SNOW, temperature);
        Local {
            temperature,
            clouds,
            sunshine: 1.0 - clouds,
            sun: self.sun_heat * (1.0 - clouds),
            wind,
            way,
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

/// How warm it is at some time of a day that's this warm on average, and this much warmer in the afternoon, if it's not
/// cloudy.
fn still(mean: f32, swing: f32, time: f64, clouds: f32) -> f32 {
    // From -1 at 3:00 to 1 at 15:00.
    let sun = ((time.rem_euclid(DAY) / DAY - 15.0 / 24.0) as f32 * std::f32::consts::TAU).cos();
    mean + swing * sun * (1.0 - (1.0 - OVERCAST_SWING) * clouds)
}

/// How hard wind blows that goes this many blocks per second: what it does to things goes by the square of that.
fn push(speed: f32) -> f32 {
    (speed / air::SPEED).powi(2).min(STRONGEST_WIND)
}

/// How much warmer a place usually is than the lowlands where the player starts, in degrees.
pub(crate) fn warmth(p: Point) -> f32 {
    latitude_warmth(p.z.raw()) - altitude_chill(p.y)
}

/// How much colder it is this high up.
pub(crate) fn altitude_chill(y: f32) -> f32 {
    0.06 * (y - WATER_LEVEL as f32 - 20.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_start_over_each_year() {
        let dates = [1, 14, 24, 25, 34, 48, 49].map(year_and_day);
        assert!([1, 24, 25, 49].iter().all(|&day| {
            let (year, of_year) = year_and_day(day);
            crate::day(time_of(year, of_year, 12.0)) == day
        }));
        assert_eq!(dates, [(0, 1), (0, 14), (0, 24), (1, 1), (1, 10), (1, 24), (2, 1)]);
    }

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
