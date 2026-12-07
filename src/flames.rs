//! The flames of fires, and the sparks that fly from them.

use crate::light::Level;
use crate::mesh::{FACES, Lit, Vertex, add_box};
use crate::textures;
use glam::{IVec3, Vec3};
use std::cmp::Reverse;
use taiga_sim::heat::lets_air_by;
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Sim, TICK};

/// How far off flames are drawn, in blocks, and sparks.
const SEEN: f32 = 160.0;
const SPARKS_SEEN: f32 = 32.0;
/// How many sparks a fire has in the air, at most, and how many seconds they last.
const SPARKS: i32 = 9;
const LAST: f64 = 1.6;

/// Those that have flames.
fn fires(sim: &Sim, eye: Vec3, seen: f32) -> impl Iterator<Item = IVec3> {
    let burns = move |p: &IVec3| p.as_vec3().distance(eye) < seen && sim.world.at(*p).is_some_and(Block::has_flames);
    sim.fires.keys().copied().filter(burns)
}

/// The boxes that flames are in. The shader draws what's in them.
pub fn paint(sim: &Sim, eye: Vec3) -> Vec<Vertex> {
    let mut fires: Vec<_> = fires(sim, eye, SEEN).collect();
    // Farthest first, so that nearer ones go on top.
    fires.sort_by_key(|p| Reverse((p.as_vec3().distance_squared(eye) * 16.0) as i32));
    let mut out = Vec::new();
    for fire in fires {
        let high = (sim.flames(fire) * 255.0).ceil() as u8;
        for (face, right, up, _) in FACES {
            out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
                let [x, y, z] = (face + right * r + up * u).to_array().map(|side| u8::from(side > 0));
                Vertex { pos: fire.as_vec3().to_array(), tex: [x, y, z, high], level: [0; 4] }
            }));
        }
    }
    out
}

/// Where the sparks are, `t` (0 to 1) of the way from the last tick to this one.
pub fn sparks(sim: &Sim, eye: Vec3, t: f32) -> Vec<Vertex> {
    let time = sim.time + f64::from(t * TICK);
    let mut out = Vec::new();
    for fire in fires(sim, eye, SPARKS_SEEN) {
        let is_free = |y: &i32| sim.world.at(fire + IVec3::Y * *y).is_some_and(lets_air_by);
        // Not through the roof.
        let top = (1..4).take_while(is_free).count() as f32 + 0.95;
        for i in 0..(SPARKS as f32 * sim.flames(fire)).round() as i32 {
            let turns = time / LAST + f64::from(i) / f64::from(SPARKS);
            let age = turns.fract() as f32;
            let random = |n: u32| hash01(n, turns.floor() as i32 * SPARKS + i, fire.x * 31 + fire.z);
            let angle = random(0) * std::f32::consts::TAU;
            let out_by = Vec3::new(angle.cos(), 0.0, angle.sin()) * (0.1 + (0.1 + 0.3 * random(1)) * age);
            let sway = 0.06 * age * (age * 9.0 + random(2) * 6.0).sin();
            let pos = Vec3::new(0.5 + sway, 0.3 + (1.0 + 1.4 * random(3)) * age, 0.5 - sway) + out_by;
            if pos.y < top && pos.with_y(0.5).clamp(Vec3::ZERO, Vec3::ONE) == pos.with_y(0.5) {
                // They burn up.
                let half = Vec3::splat(0.016 * (1.0 - age));
                let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
                add_box(&mut out, pos - half, pos + half, textures::EMBERS, lit, |p| fire.as_vec3() + p);
            }
        }
    }
    out
}
