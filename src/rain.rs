//! The rain in the air, and its splashes.

use crate::flakes::{Cover, falling};
use crate::light::{Level, Lights};
use crate::mesh::Vertex;
use glam::{IVec3, Vec3};
use taiga_sim::climate::{CLOUDS, under_clouds};
use taiga_sim::noise::hash01;
use taiga_sim::{Sim, TICK};

/// How many drops there are when it rains as hard as it can.
const COUNT: f32 = 9000.0;
/// They're in a box this wide around the eye.
const BOX: f32 = 30.0;
/// Blocks per second.
const FALL: Vec3 = Vec3::new(1.6, -18.0, 0.4);
/// How wide and long the streak of a drop is.
const WIDTH: f32 = 0.012;
const LENGTH: f32 = 0.7;
/// The same of splashes: how many, how wide the box is, how big they get, and how many seconds each lasts.
const SPLASHES: f32 = 1800.0;
const SPLASH_BOX: f32 = 24.0;
const SPLASH_SIZE: f32 = 0.025;
const SPLASH_TIME: f64 = 0.25;

/// Where the rain is, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    // Over the clouds, what falls under them is still seen.
    let rain = sim.weather().at(under_clouds(sim.player.pos)).rain;
    if rain <= 0.0 {
        return Vec::new();
    }
    let time = sim.time + f64::from(t * TICK);
    let look = sim.look_direction(t);
    let mut cover = Cover::new(sim);
    let mut out = Vec::new();
    let mut quad = |middle: Vec3, right: Vec3, up: Vec3, alpha: f32| {
        let mut level = if sim.fires.is_empty() { Level::OUTDOORS } else { lights.at(middle) }.bytes();
        level[2] = (alpha * 255.0) as u8;
        let corners = [-right - up, right - up, right + up, -right + up];
        out.extend(corners.map(|c| Vertex { pos: (middle + c).to_array(), tex: [0, 0, 0, 255], level }));
    };
    for i in 0..(rain * COUNT) as i32 {
        let fall = FALL * (0.85 + 0.3 * hash01(3, i, 0));
        let p = falling(i, time, fall, BOX, eye);
        // Those up close would be bars across the screen.
        if p.y > CLOUDS.start || (p - eye).dot(look) < 2.0 || cover.covers(p.floor().as_ivec3()) {
            continue;
        }
        let along = fall.normalize();
        let right = along.cross(p - eye).normalize_or_zero() * (WIDTH / 2.0);
        quad(p + along * (LENGTH / 2.0), right, along * (LENGTH / 2.0), 0.4);
    }
    for i in 0..(rain * SPLASHES) as i32 {
        let turns = time / SPLASH_TIME + f64::from(hash01(4, i, 0));
        // Somewhere else each time.
        let turn = (turns.floor() % 65536.0) as i32;
        let place = |salt: u32, eye: f32| eye + (hash01(salt, i, turn) - 0.5) * SPLASH_BOX;
        let (x, z) = (place(5, eye.x), place(6, eye.z));
        let (cell_x, cell_z) = (x.floor() as i32, z.floor() as i32);
        let y = cover.top(cell_x, cell_z);
        let Some(block) = sim.world.block(cell_x, y, cell_z) else { continue };
        let height = match block {
            _ if block.is_leaves() => continue,
            _ if block.is_water() => sim.world.fill(IVec3::new(cell_x, y, cell_z)),
            _ if sim.world.is_lower_step(IVec3::new(cell_x, y, cell_z), Vec3::new(x, y as f32, z)) => 0.5,
            _ => sim.world.standing_height(cell_x, y, cell_z),
        };
        let age = turns.fract() as f32;
        let size = SPLASH_SIZE * (0.4 + 0.6 * age);
        let p = Vec3::new(x, y as f32 + height + size, z);
        if p.y < CLOUDS.start && (p - eye).dot(look) > 1.0 {
            let right = look.cross(Vec3::Y).normalize_or_zero();
            quad(p, right * size, Vec3::Y * size * 0.6, 0.5 * (1.0 - age));
        }
    }
    out
}
