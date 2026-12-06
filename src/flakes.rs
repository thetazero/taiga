//! The snow in the air.

use crate::light::{Level, Lights};
use crate::mesh::Vertex;
use crate::textures;
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use taiga_sim::noise::hash01;
use taiga_sim::{Block, ChunkPos, Sim, TICK};

/// How many there are when it snows as hard as it can.
const COUNT: f32 = 7000.0;
/// They're in a box this wide around the eye.
const BOX: f32 = 36.0;
/// Blocks per second.
const FALL: Vec3 = Vec3::new(2.2, -3.2, 0.5);
/// The same, for what a storm adds.
const STORM_COUNT: f32 = 9000.0;
const STORM_FALL: Vec3 = Vec3::new(17.0, -5.0, 3.0);
const SIZE: f32 = 0.028;

/// Where the flakes are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let count = (sim.snowfall() * COUNT) as i32;
    if count == 0 {
        return Vec::new();
    }
    let time = sim.time + f64::from(t * TICK);
    let look = sim.player.look_direction();
    let right = look.cross(Vec3::Y).normalize() * SIZE;
    let up = right.cross(look).normalize() * SIZE;
    let layer = textures::layer(Block::Snow, 0);
    let mut tops = HashMap::new();
    // Nothing falls through a roof.
    let mut covered = |p: IVec3| {
        let top = *tops.entry((p.x, p.z)).or_insert_with(|| {
            let chunk = sim.world.chunk(ChunkPos::of_block(p.x, p.z));
            let within = |v: i32| v.rem_euclid(taiga_sim::chunk::SIZE);
            chunk.map_or(0, |c| c.top(within(p.x), within(p.z)))
        });
        p.y <= top
    };
    let mut out = Vec::new();
    let storm_count = (sim.storm() * STORM_COUNT) as i32;
    for i in 0..count + storm_count {
        let fall = if i < storm_count { STORM_FALL } else { FALL };
        let pace = 0.8 + 0.4 * hash01(3, i, 0);
        let sway = (time as f32 * 1.5 + i as f32).sin() * 0.3;
        let mut p = Vec3::ZERO;
        for a in 0..3 {
            let start = f64::from(hash01(a as u32, i, 1) * BOX);
            // Wherever the eye is, the box around it is full.
            let moved = start + time * f64::from(fall[a] * pace);
            let corner = f64::from(eye[a] - BOX / 2.0);
            p[a] = (corner + (moved - corner).rem_euclid(f64::from(BOX))) as f32;
        }
        p.x += sway;
        if (p - eye).dot(look) < 0.4 || covered(p.floor().as_ivec3()) {
            continue;
        }
        let level = if sim.fires.is_empty() { Level::OUTDOORS } else { lights.at(p) }.bytes();
        let corners = [-right - up, right - up, right + up, -right + up];
        out.extend(corners.map(|c| Vertex { pos: (p + c).to_array(), tex: [0, 0, layer, 250], level }));
    }
    out
}
