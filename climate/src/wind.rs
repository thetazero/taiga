//! Wind comes in gusts that cross the land. How hard it blows on average is up to the weather (`weather.rs`).

use crate::Weather;
use glam::{Vec2, Vec3};
use std::f64::consts::TAU;
use taiga_matter::noise::smoothstep;
use taiga_matter::torus::AROUND;

/// Gusts are waves that add up. There are some that go each way, at all times, and those that go about the way the wind does
/// are what's felt: that way, nothing jumps as it turns.
const WAYS: usize = 15;
/// What they're like, in turn: how many there are around the world, how fast they go, in blocks per second, and how much of a
/// gust they are. Any that are next to each other, this many, have one of each.
pub const WAVES: [(f32, f64, f32); 5] =
    [(178.0, 13.0, 0.3), (450.0, 14.0, 0.2), (258.0, 12.0, 0.1), (297.0, 15.0, 0.25), (657.0, 17.0, 0.15)];
/// How much they are all together, if each has an equal part of what they are at most.
const WHOLE: f32 = 0.474;
/// How hard it blows between gusts, next to the average, and in the strongest.
pub const LULL: f32 = 0.45;
pub const GUST: f32 = 1.6;
/// What the waves have to add up to for a gust to start, and to be as strong as any.
pub const GUSTY: [f32; 2] = [-0.5, 0.7];

/// The waves that gusts are made of: how far along each is per block along x and z, in radians, how far along it is at
/// x and z of 0, and how much of a gust it is. `way` is the one that the wind blows.
pub fn waves(time: f64, way: Vec2) -> [[f32; 4]; WAVES.len()] {
    let between = TAU as f32 / WAYS as f32;
    let nearest = (way.to_angle() / between).round() as i32;
    let mut waves = std::array::from_fn(|i| {
        let number = (nearest + i as i32 - WAVES.len() as i32 / 2).rem_euclid(WAYS as i32) as usize;
        let goes = Vec2::from_angle(number as f32 * between);
        let (count, speed, part) = WAVES[number % WAVES.len()];
        // As many as fit around the world.
        let wave = (goes * count).round().as_dvec2() * TAU / f64::from(AROUND);
        let passed = (time * speed * wave.length()).rem_euclid(TAU);
        // None of it is left once it's one of those on the other end.
        let edge = (between * WAVES.len() as f32 / 2.0).cos();
        let felt = part * (goes.dot(way) - edge).max(0.0);
        [wave.x as f32, wave.y as f32, -passed as f32, felt]
    });
    let all = waves.iter().map(|w: &[f32; 4]| w[3] * w[3]).sum::<f32>().sqrt();
    waves.iter_mut().for_each(|w| w[3] *= WHOLE / all);
    waves
}

/// How hard it blows at a place, next to the average. The shader does this too.
pub fn gust(waves: &[[f32; 4]], x: f32, z: f32) -> f32 {
    let sum: f32 = waves.iter().map(|w| w[3] * (w[0] * x + w[1] * z + w[2]).sin()).sum();
    LULL + (GUST - LULL) * smoothstep(GUSTY[0], GUSTY[1], sum)
}

impl Weather {
    /// How hard it blows at a place right now, next to the average there.
    pub fn gust(&self, p: impl Into<Vec3>) -> f32 {
        let p = p.into();
        gust(&waves(self.time, self.at(p).way), p.x, p.z)
    }

    /// The same, from 0 between gusts to 1 in the strongest.
    pub fn gust_part(&self, p: impl Into<Vec3>) -> f32 {
        let p = p.into();
        (self.gust(p) - LULL) / (GUST - LULL)
    }

    /// How hard the wind blows at a place right now, in gusts.
    pub fn blowing(&self, p: impl Into<Vec3>) -> f32 {
        self.blows(p).length()
    }

    /// The same, and which way.
    pub fn blows(&self, p: impl Into<Vec3>) -> Vec3 {
        let p = p.into();
        let here = self.at(p);
        let blowing = here.way * here.wind * gust(&waves(self.time, here.way), p.x, p.z);
        Vec3::new(blowing.x, 0.0, blowing.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gusts_cross_the_land() {
        let at = |time: f64, x: f32| gust(&waves(time, Vec2::X), x, 50.0);
        let all: Vec<_> = (0..2000).map(|i| at(f64::from(i) * 0.1, 10.0)).collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let (least, most) = all.iter().fold((9.0f32, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
        assert!((0.8..1.2).contains(&mean) && least < 0.6 && most > 1.4, "{least} {mean} {most}");
        // What's felt here is felt downwind soon after, much more than at the same time.
        let off = |later: f64| {
            (0..500).map(|i| f64::from(i) * 0.7).map(|t| (at(t, 0.0) - at(t + later, 28.0)).abs()).sum::<f32>()
        };
        assert!(off(2.0) < 0.5 * off(0.0), "{} {}", off(2.0), off(0.0));
        // It's the same all the way around the world.
        assert!((at(5.0, 3.0) - at(5.0, 3.0 + AROUND as f32)).abs() < 0.03);
    }
}
