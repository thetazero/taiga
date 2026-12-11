//! Items lying in the world: blocks as small ones, and other things flat on the ground.

use crate::bow;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::{spear, textures};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};
use taiga_sim::noise::hash01;
use taiga_sim::{Drop, Item, Sim};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 64.0;
/// How big a block is, and a picture.
pub const BLOCK: f32 = 0.28;
const PICTURE: f32 = 0.5;
/// How deep a spear or an arrow sticks in the ground.
const STUCK: f32 = 0.15;
/// How high a puddle of metal is.
const PUDDLE: f32 = 0.06;
/// How much farther than its length the tip of one that flies has to be to be drawn.
const JUST_THROWN: f32 = 0.5;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    // One that was just thrown or shot would be all that's seen.
    let seen = |d: &&Drop| {
        let far = d.previous_pos.lerp(d.pos, t).distance(eye);
        let length = if d.item == Item::Arrow { bow::LENGTH } else { spear::LENGTH };
        far < SEEN && !(d.flying && far < length + JUST_THROWN)
    };
    for drop in sim.drops.iter().filter(seen) {
        paint_one(&mut out, sim, lights, drop, t);
    }
    out
}

fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, drop: &Drop, t: f32) {
    let pos = drop.previous_pos.lerp(drop.pos, t);
    let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.1) };
    if drop.item.is_spear() {
        let (way, tip) = match drop.points {
            Some(way) if drop.flying => (way, pos),
            Some(way) => (way, pos + way * STUCK),
            // Lying flat.
            None => {
                let middle = pos + Vec3::Y * (spear::THICK + 0.01);
                let way = way_to_lie(sim, middle, drop.yaw);
                (way, middle + way * spear::LENGTH / 2.0)
            }
        };
        let turn = Quat::from_rotation_arc(Vec3::Y, way);
        spear::paint(out, lit, drop.item, |p| tip + turn * p);
        return;
    }
    // Those that just lie there are pictures.
    if let Some(way) = drop.points.filter(|_| drop.item == Item::Arrow) {
        let tip = if drop.flying { pos } else { pos + way * STUCK };
        let turn = Quat::from_rotation_arc(Vec3::Y, way);
        bow::paint_arrow(out, lit, |p| tip + turn * p);
        return;
    }
    if drop.is_molten() {
        let turn = Mat3::from_rotation_y(drop.yaw);
        // More of it is bigger.
        let wide = (0.2 + 0.03 * drop.batch.count as f32).min(0.4);
        // A square without its corners. One part is higher, so that they don't flicker where they overlap, and
        // so are some puddles.
        let high = PUDDLE + 0.003 * drop.yaw;
        for (x, z, high) in [(wide, wide * 0.6, high), (wide * 0.6, wide, high - 0.004)] {
            let (min, max) = (Vec3::new(-x, 0.005, -z), Vec3::new(x, high, z));
            add_box(out, min, max, textures::MOLTEN, lit, |p| pos + turn * p);
        }
        return;
    }
    let model = Model::of(drop.item);
    // A heap looks like one.
    let shown = match drop.batch.count {
        1 => 1,
        2..=4 => 2,
        5..=9 => 3,
        _ => 4,
    };
    for i in 0..shown {
        let random = |salt: u32| hash01(salt, i, 0xD0) - 0.5;
        let turn = Mat3::from_rotation_y(drop.yaw + i as f32 * 2.0);
        // The first is in the middle, and the fourth block is on top of the others.
        let aside = match i {
            0 => Vec3::ZERO,
            3 if !model.is_flat => Vec3::new(0.08, model.size.y * BLOCK, 0.1),
            _ => Vec3::new(0.2 + random(1) * 0.08, 0.0, 0.2 + random(2) * 0.08) * [1.0, -1.0][i as usize % 2],
        };
        let base = pos + Mat3::from_rotation_y(drop.yaw) * aside;
        let (turn, scale, height) = if model.is_flat {
            // On top of each other, where they overlap.
            let thick = model.size.z * PICTURE;
            (turn * Mat3::from_rotation_x(-FRAC_PI_2), PICTURE, thick * (i as f32 + 0.5))
        } else {
            // Not quite as high as each other, so that they don't flicker where they overlap.
            (turn, BLOCK, model.size.y * BLOCK / 2.0 + 0.002 * i as f32)
        };
        model.paint(out, lit, |p| base + turn * p * scale + Vec3::Y * (height + 0.005));
    }
}

/// Which way a spear lies, as close to `yaw` as it can so that it isn't hidden in a wall or a bank.
fn way_to_lie(sim: &Sim, middle: Vec3, yaw: f32) -> Vec3 {
    let hidden = |way: &Vec3| {
        let is_hidden = |along: &f32| {
            let p = middle + *way * *along * spear::LENGTH;
            let cell = p.floor().as_ivec3();
            p.y < cell.y as f32 + sim.world.standing_height(cell.x, cell.y, cell.z)
        };
        [-0.5, -0.35, -0.2, 0.2, 0.35, 0.5].iter().filter(|along| is_hidden(along)).count()
    };
    // The first of the best.
    let turns = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0];
    let ways = turns.map(|turn| Quat::from_rotation_y(yaw + turn * PI / 8.0) * Vec3::X);
    ways.into_iter().min_by_key(hidden).unwrap_or(Vec3::X)
}
