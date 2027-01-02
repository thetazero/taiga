//! What squonks cry: the trail of tears behind them, and the puddle that one dissolves into.

use crate::animals::level_at;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::TEARS;
use glam::Vec3;
use taiga_sim::noise::hash01;
use taiga_sim::squonk::TEARS_LAST;
use taiga_sim::{Point, Sim, TICK};

/// How far off tears are drawn, in blocks.
const SEEN: f32 = 40.0;
/// Half as wide as the biggest is, and how high, in blocks.
const HALF: f32 = 1.0 / 16.0;
const HIGH: f32 = 0.02;
/// How far apart those are at most that fall in the same place, in blocks.
const SCATTERED: f32 = 0.6;

/// The boxes of a whole puddle, in sixteenths of a block: from where to where it goes, and how high.
const PUDDLE: [([f32; 2], [f32; 2], f32); 4] = [
    ([-9.0, -7.0], [9.0, 7.0], 1.0),
    ([-6.0, -10.0], [5.0, 10.0], 0.9),
    ([-12.0, -3.0], [-9.0, 4.0], 0.8),
    ([9.0, -5.0], [13.0, 1.0], 0.8),
];

/// The trails, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    let now = sim.time + f64::from(t * TICK);
    for tear in sim.tears().iter().filter(|tear| eye.distance(tear.at) < SEEN) {
        // It dries from its edges.
        let left = (1.0 - (now - tear.since) as f32 / TEARS_LAST).clamp(0.0, 1.0).sqrt();
        let from = tear.at.raw();
        // Out of either eye, and not all as big.
        let [x, z] = [from.x, from.z].map(|v| (v * 64.0) as i32);
        let random = |n: u32| hash01(0x7EA2 + n, x, z);
        let at = from + Vec3::new(random(0) - 0.5, 0.0, random(1) - 0.5) * SCATTERED;
        let left = left * (0.45 + 0.55 * random(2));
        let light = Lit { shade: 1.0, level: level_at(sim, lights, at + Vec3::Y * 0.1) };
        let half = Vec3::new(HALF, 0.0, HALF) * left;
        add_box(&mut out, -half, half + Vec3::Y * HIGH, TEARS, light, |p| at + p);
    }
    out
}

/// A puddle on the ground there, `much` (0 to 1) of it.
pub fn paint_puddle(out: &mut Vec<Vertex>, ground: Vec3, much: f32, light: Lit) {
    for ([x, z], [x2, z2], high) in PUDDLE {
        let (min, max) = (Vec3::new(x, 0.0, z) * much, Vec3::new(x2 * much, high, z2 * much));
        add_box(out, min / 16.0, max / 16.0, TEARS, light, |p| ground + p);
    }
}
