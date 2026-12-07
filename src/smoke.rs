//! Smoke: what rises from fires, and what fills rooms that it can't get out of.

use crate::light::Lights;
use crate::mesh::Vertex;
use glam::{IVec3, Vec3};
use taiga_sim::heat::{Room, lets_air_by};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Sim, TICK};

/// Seconds between puffs from a fire, and how fast they go, in blocks per second.
const EVERY: f64 = 0.16;
const SPEED: f32 = 1.3;
/// How far they go before they're seen, which is above the flames, in blocks.
const UNSEEN: f32 = 0.6;
/// How far they go outdoors before they're gone, in blocks.
const RISE: i32 = 12;
/// How far off smoke is drawn, in blocks.
const SEEN: f32 = 160.0;
/// Puffs in each block of air that's full of it.
const IN_CELL: i32 = 2;

struct Puff {
    pos: Vec3,
    /// From its middle to its edges.
    size: f32,
    /// 0 to 1.
    alpha: f32,
}

/// Where the smoke is, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let time = sim.time + f64::from(t * TICK);
    let mut puffs = Vec::new();
    for &fire in sim.fires.keys() {
        if fire.as_vec3().distance(eye) < SEEN && sim.world.at(fire).is_some_and(Block::has_flames) {
            rise(&path(sim, fire), fire, time, sim.flames(fire), &mut puffs);
        }
    }
    let seen = |r: &&Room| r.cells.iter().any(|p| p.as_vec3().distance(eye) < SEEN);
    for room in sim.heat.rooms().iter().filter(seen) {
        let thickness = room.smoke();
        for p in &room.cells {
            let thick = thickness[&p.y];
            for i in 0..if thick > 0.0 { IN_CELL } else { 0 } {
                let random = |n: i32| hash01(n as u32, p.x * 31 + p.z, p.y * IN_CELL + i);
                let sway = |n: i32| 0.25 * (time as f32 % 1000.0 * (0.3 + 0.3 * random(n)) + 7.0 * random(n + 3)).sin();
                let at = Vec3::new(random(0), random(1), random(2)) * 0.6 + 0.2;
                let pos = p.as_vec3() + at + Vec3::new(sway(3), 0.4 * sway(4), sway(5));
                puffs.push(Puff { pos, size: 0.5, alpha: 0.55 * thick });
            }
        }
    }
    let look = sim.look_direction();
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look).normalize();
    // Those up close would be all that's seen.
    puffs.retain(|p| (p.pos - eye).dot(look) > 0.3 + p.size);
    // Farthest first, so that nearer ones go on top.
    puffs.sort_by(|a, b| b.pos.distance_squared(eye).total_cmp(&a.pos.distance_squared(eye)));
    let vertex = |puff: Puff| {
        let mut level = lights.at(puff.pos).bytes();
        level[2] = (puff.alpha * 255.0) as u8;
        [(0, 16), (16, 16), (16, 0), (0, 0)].map(|(u, v)| {
            let corner = right * (f32::from(u) / 8.0 - 1.0) + up * (1.0 - f32::from(v) / 8.0);
            let pos = (puff.pos + corner * puff.size).to_array();
            Vertex { pos, tex: [u, v, 0, 255], level }
        })
    };
    puffs.into_iter().flat_map(vertex).collect()
}

/// The way that smoke from a fire goes, from one point to the next.
fn path(sim: &Sim, fire: IVec3) -> Vec<Vec3> {
    let middle = |p: IVec3| p.as_vec3() + 0.5;
    let is_free = |p: IVec3| sim.world.at(p).is_some_and(lets_air_by);
    let mut path = vec![middle(fire)];
    let mut out = fire;
    if let Some(room) = sim.heat.room_at(fire) {
        // Up to the roof, and on to where it gets out.
        let mut top = fire;
        while room.cells.contains(&(top + IVec3::Y)) {
            top.y += 1;
        }
        path.push(middle(top));
        let Some((hole, side)) = room.outlet() else { return path };
        if room.holes.iter().any(|&(p, side)| p == top && side == IVec3::Y) {
            out = top;
        } else {
            path.extend([middle(hole), middle(hole + side)]);
            out = hole + side;
        }
    }
    let free = (1..=RISE).take_while(|&y| is_free(out + IVec3::Y * y)).count() as f32;
    let wind = Vec3::new(0.25, 0.0, 0.06) * (1.0 + 4.0 * sim.storm());
    // Above what's around before the wind takes it.
    let calm = free.min(2.0);
    path.push(middle(out) + Vec3::Y * calm);
    path.push(middle(out) + Vec3::Y * free + wind * (free - calm));
    path
}

/// The puffs along a path, which are as thick as `thick`, 0 to 1.
fn rise(path: &[Vec3], fire: IVec3, time: f64, thick: f32, puffs: &mut Vec<Puff>) {
    let length: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
    let newest = (time / EVERY).floor();
    for i in 0.. {
        let born = newest - f64::from(i);
        let went = (time - born * EVERY) as f32 * SPEED;
        if went >= length {
            break;
        }
        let (mut pos, mut left) = (path[0], went);
        for p in path.windows(2) {
            let step = p[0].distance(p[1]);
            if left <= step {
                pos = p[0].lerp(p[1], left / step.max(0.001));
                break;
            }
            left -= step;
        }
        let random = |n: u32| hash01(n, born as i64 as i32, fire.x * 31 + fire.z) - 0.5;
        let size = 0.1 + 0.05 * went;
        let spread = (0.25 + 0.06 * went).min(0.8);
        pos += Vec3::new(random(0), random(1), random(2)) * spread;
        let alpha = 0.6 * thick * ((went - UNSEEN) * 2.0).clamp(0.0, 1.0) * (1.0 - went / length).min(0.5) * 2.0;
        puffs.push(Puff { pos, size, alpha });
    }
}
