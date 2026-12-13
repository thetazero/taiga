//! The snow in the air.

use crate::light::{Level, Lights};
use crate::mesh::Vertex;
use crate::textures;
use glam::{IVec3, Vec3};
use std::collections::HashMap;
use taiga_sim::climate::{CLOUDS, under_clouds};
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
/// And for what the strongest add to that.
const SEVERE_COUNT: f32 = 8000.0;
const SEVERE_FALL: Vec3 = Vec3::new(32.0, -4.0, 6.0);
const SIZE: f32 = 0.028;

/// Finds where rain and snow don't get: in and under what they land on.
pub struct Cover<'a> {
    sim: &'a Sim,
    tops: HashMap<(i32, i32), i32>,
}

impl<'a> Cover<'a> {
    pub fn new(sim: &'a Sim) -> Self {
        Self { sim, tops: HashMap::new() }
    }

    /// The y of the block that they land on in a column.
    pub fn top(&mut self, x: i32, z: i32) -> i32 {
        *self.tops.entry((x, z)).or_insert_with(|| {
            let Some(chunk) = self.sim.world.chunk(ChunkPos::of_block(x, z)) else { return 0 };
            let (x, z) = (x.rem_euclid(taiga_sim::chunk::SIZE), z.rem_euclid(taiga_sim::chunk::SIZE));
            let mut top = chunk.top(x, z);
            while top + 1 < taiga_sim::chunk::HEIGHT && chunk.get(x, top + 1, z).is_water() {
                top += 1;
            }
            top
        })
    }

    pub fn covers(&mut self, p: IVec3) -> bool {
        p.y <= self.top(p.x, p.z)
    }
}

/// Where something is that falls this fast, in a box this wide around the eye. Wherever that is, the box is full.
pub fn falling(i: i32, time: f64, fall: Vec3, size: f32, eye: Vec3) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|a| {
        let moved = f64::from(hash01(a as u32, i, 1) * size) + time * f64::from(fall[a]);
        let corner = f64::from(eye[a] - size / 2.0);
        // Not `rem_euclid`, which is so slow that it would take most of a frame for all the flakes of a storm.
        let boxes = ((moved - corner) / f64::from(size)).floor();
        (moved - boxes * f64::from(size)) as f32
    }))
}

/// Where the flakes are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    // Over the clouds, those under them are still seen.
    let count = (sim.weather().at(under_clouds(sim.player.pos)).snowfall * COUNT) as i32;
    if count == 0 {
        return Vec::new();
    }
    let time = sim.time + f64::from(t * TICK);
    let look = sim.look_direction(t);
    let right = look.cross(Vec3::Y).normalize() * SIZE;
    let up = right.cross(look).normalize() * SIZE;
    let layer = textures::layer(Block::Snow, 0);
    let mut cover = Cover::new(sim);
    let mut out = Vec::new();
    let storm_count = (sim.storm() * STORM_COUNT) as i32;
    let severe_count = (sim.severity() * SEVERE_COUNT) as i32;
    let kinds = [(FALL, count), (STORM_FALL, storm_count), (SEVERE_FALL, severe_count)];
    let all = kinds.into_iter().flat_map(|(fall, count)| (0..count).map(move |_| fall));
    for (i, fall) in (0..).zip(all) {
        let pace = 0.8 + 0.4 * hash01(3, i, 0);
        let sway = (time as f32 * 1.5 + i as f32).sin() * 0.3;
        let mut p = falling(i, time, fall * pace, BOX, eye);
        p.x += sway;
        if p.y > CLOUDS.start || (p - eye).dot(look) < 0.4 || cover.covers(p.floor().as_ivec3()) {
            continue;
        }
        let level = if sim.fires.is_empty() { Level::OUTDOORS } else { lights.at(p) }.bytes();
        let corners = [-right - up, right - up, right + up, -right + up];
        out.extend(corners.map(|c| Vertex { pos: (p + c).to_array(), tex: [0, 0, layer, 250], level }));
    }
    out
}
