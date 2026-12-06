//! The seasons, and the weather they bring. A year starts in late summer, when the player does.

use crate::DAY;
use crate::generate::WATER_LEVEL;
use crate::noise::{hash01, noise, smoothstep};

pub const YEAR: f64 = 16.0 * DAY;
pub const AUTUMN: f64 = 3.0 * DAY;
pub const WINTER: f64 = 6.0 * DAY;
/// Winter ends in the morning.
pub const SPRING: f64 = (12.0 + 8.0 / 24.0) * DAY;

/// When it first snows in a year. It goes on for `FIRST_SNOWFALL`.
pub const FIRST_SNOW: f64 = (3.0 + 10.0 / 24.0) * DAY;
const FIRST_SNOWFALL: f64 = 10.0 / 24.0 * DAY;

/// Storms in a winter, the days from the start of it to the first, and from one to the next.
const STORMS: i32 = 4;
const UNTIL_STORM: f64 = 0.5;
const STORM_INTERVAL: f64 = 1.6;
/// How much later than that one may come, in days, and how long it lasts.
const STORM_DELAY: f64 = 0.5;
const STORM: f64 = 0.45 * DAY;
/// How much colder the wind makes it.
const WIND_CHILL: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    LateSummer,
    Autumn,
    Winter,
    Spring,
}

/// The average temperature of a day, and how far it gets from that, by the day of the year.
const TEMPERATURES: [(f32, f32, f32); 9] = [
    (0.0, 3.0, 15.0),
    (3.0, 3.0, 15.0),
    (5.0, 0.0, 15.0),
    (7.0, -14.0, 8.0),
    (11.0, -14.0, 8.0),
    (12.33, -4.0, 10.0),
    (13.0, 8.0, 12.0),
    (15.0, 8.0, 12.0),
    (16.0, 3.0, 15.0),
];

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

/// How much of their leaves birches and larches have dropped, 0 to 1.
pub fn bareness(time: f64) -> f32 {
    let day = day_of_year(time);
    smoothstep(4.5, 6.0, day) - smoothstep(12.8, 14.0, day)
}

/// How hard it's storming, 0 to 1.
pub fn storm(seed: u32, time: f64) -> f32 {
    let (year, t) = (time.div_euclid(YEAR) as i32, time.rem_euclid(YEAR));
    let strength = |i: i32| {
        let delay = f64::from(hash01(seed ^ 0x5709, i, year)) * STORM_DELAY;
        let since = t - WINTER - (UNTIL_STORM + f64::from(i) * STORM_INTERVAL + delay) * DAY;
        smoothstep(0.0, 60.0, since.min(STORM - since) as f32)
    };
    (0..STORMS).map(strength).fold(0.0, f32::max)
}

/// How hard it's snowing, 0 to 1.
pub fn snowfall(seed: u32, time: f64) -> f32 {
    let t = time.rem_euclid(YEAR);
    let since = t - FIRST_SNOW;
    if since < 0.0 || t >= SPRING {
        return 0.0;
    }
    if since < FIRST_SNOWFALL {
        let edge = since.min(FIRST_SNOWFALL - since) as f32;
        return smoothstep(0.0, 20.0, edge);
    }
    let calm = smoothstep(0.05, 0.4, noise(seed ^ 0x5408, (time / (DAY * 0.4)) as f32, 0.5));
    calm.max(storm(seed, time))
}

/// What decides the temperature outdoors.
#[derive(Clone, Copy, Debug)]
pub struct Weather {
    hour: f32,
    /// The average of the day, and how far it gets from that.
    average: f32,
    swing: f32,
    /// Both 0 to 1.
    snowfall: f32,
    storm: f32,
    /// Layers of snow lying that keep the days from getting warm.
    chilling_snow: f32,
}

impl Weather {
    pub fn new(seed: u32, time: f64, snow_cover: f32) -> Self {
        let day = day_of_year(time);
        let i = TEMPERATURES.iter().rposition(|t| t.0 <= day).unwrap_or(0).min(TEMPERATURES.len() - 2);
        let (from, to) = (TEMPERATURES[i], TEMPERATURES[i + 1]);
        let along = ((day - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
        Self {
            hour: (time.rem_euclid(DAY) / DAY * 24.0) as f32,
            average: from.1 + (to.1 - from.1) * along,
            swing: from.2 + (to.2 - from.2) * along,
            snowfall: snowfall(seed, time),
            storm: storm(seed, time),
            // In spring, the sun wins.
            chilling_snow: if season(time) == Season::Spring { 0.0 } else { snow_cover.min(2.0) },
        }
    }

    /// The temperature outdoors: coldest at 3:00 and warmest at 15:00.
    pub fn outdoors(&self, y: f32) -> f32 {
        let temperature = self.average + self.swing * ((self.hour - 15.0) / 24.0 * std::f32::consts::TAU).cos();
        let most = (18.0 - 7.0 * self.chilling_snow).min(18.0 - 19.0 * self.snowfall);
        temperature.min(most) - WIND_CHILL * self.storm - altitude_chill(y)
    }

    /// The temperature of the ground, which a single night doesn't change.
    pub fn ground(&self, y: f32) -> f32 {
        self.average - altitude_chill(y)
    }
}

fn altitude_chill(y: f32) -> f32 {
    0.06 * (y - WATER_LEVEL as f32 - 20.0).max(0.0)
}
