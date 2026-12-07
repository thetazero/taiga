//! Items lying in the world: blocks as small ones, and other things flat on the ground.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex};
use crate::models::Model;
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::FRAC_PI_2;
use taiga_sim::noise::hash01;
use taiga_sim::{Drop, Sim};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 64.0;
/// How big a block is, and a picture.
pub const BLOCK: f32 = 0.28;
const PICTURE: f32 = 0.5;
/// How big a spear that flies or sticks in the ground is, and how deep it's in there.
const SPEAR: f32 = 0.9;
const STUCK: f32 = 0.15;
/// How close a spear isn't drawn yet.
const JUST_THROWN: f32 = 1.6;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    // One that was just thrown would be all that's seen.
    let seen = |d: &&Drop| d.pos.distance(eye) < SEEN && !(d.flying && d.pos.distance(eye) < JUST_THROWN);
    for drop in sim.drops.iter().filter(seen) {
        paint_one(&mut out, sim, lights, drop, t);
    }
    out
}

fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, drop: &Drop, t: f32) {
    let pos = drop.previous_pos.lerp(drop.pos, t);
    let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.1) };
    let model = Model::of(drop.item);
    if let Some(way) = drop.points {
        // Its tip is at the top right of the picture.
        let turn = Quat::from_rotation_arc(Vec3::new(1.0, 1.0, 0.0).normalize(), way);
        let tip = if drop.flying { pos } else { pos + way * STUCK };
        model.paint(out, lit, |p| tip + turn * (p - Vec3::new(0.5, 0.5, 0.0)) * SPEAR);
        return;
    }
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
            (turn, BLOCK, model.size.y * BLOCK / 2.0)
        };
        model.paint(out, lit, |p| base + turn * p * scale + Vec3::Y * (height + 0.005));
    }
}
