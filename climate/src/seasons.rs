//! The seasons, and how long days are and what plants are like in them. A year starts in late summer, when the player does.

use taiga_matter::DAY;
use taiga_matter::latitude::latitude;
use taiga_matter::noise::{hash01, noise, smoothstep};

pub const YEAR: f64 = 24.0 * DAY;
pub const AUTUMN: f64 = 5.0 * DAY;
pub const WINTER: f64 = 9.0 * DAY;
/// Winter ends in the morning.
pub const SPRING: f64 = (19.0 + 8.0 / 24.0) * DAY;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    LateSummer,
    Autumn,
    Winter,
    Spring,
}

/// The day that a time is on, counted from the start of the world, from 1.
pub fn day(time: f64) -> u32 {
    (time / DAY) as u32 + 1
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

pub fn season(time: f64) -> Season {
    match time.rem_euclid(YEAR) {
        t if t < AUTUMN => Season::LateSummer,
        t if t < WINTER => Season::Autumn,
        t if t < SPRING => Season::Winter,
        _ => Season::Spring,
    }
}

/// How many days into the year it is.
pub fn day_of_year(time: f64) -> f64 {
    time.rem_euclid(YEAR) / DAY
}

/// The time of day, from 0 up to 24.
pub fn hour(time: f64) -> f32 {
    (time.rem_euclid(DAY) / DAY * 24.0) as f32
}

/// When the sun rises and sets, in hours.
pub fn daylight(time: f64) -> (f32, f32) {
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
pub const AURORA_NIGHTS: f32 = 0.2;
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

/// How much of a winter there is at a place, 0 to 1. In the south, leaves don't fall.
fn wintry(z: f32) -> f32 {
    smoothstep(0.75, 0.45, latitude(z))
}

/// Whether plants die back in winter at a place.
pub fn withers(z: f32) -> bool {
    wintry(z) > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_start_over_each_year() {
        let dates = [1, 14, 24, 25, 34, 48, 49].map(year_and_day);
        assert!([1, 24, 25, 49].iter().all(|&n| {
            let (year, of_year) = year_and_day(n);
            day(time_of(year, of_year, 12.0)) == n
        }));
        assert_eq!(dates, [(0, 1), (0, 14), (0, 24), (1, 1), (1, 10), (1, 24), (2, 1)]);
    }
}
