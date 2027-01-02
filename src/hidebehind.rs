//! What the hidebehind looks like: as narrow as a trunk, with bark for a coat. Far off, with its arms at its sides, it could be
//! a dead tree. Near a player, it opens its eyes, and the nearer it is, the farther it has its claws out.

use crate::animals::redness;
use crate::light::Lights;
use crate::looks::Look;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, FUR, PALE_GLOW};
use glam::{Mat3, Vec3};
use std::f32::consts::FRAC_PI_2;
use taiga_sim::noise::smoothstep;
use taiga_sim::{Animal, Block, Sim, TICK};

/// How high its hips and shoulders are, in sixteenths of a block, which its legs and arms turn around.
const HIP: f32 = 15.0;
const SHOULDER: f32 = 29.0;
/// Closer than this, in blocks, its eyes are open: from farther off, they'd give it away.
const OPENS_EYES: f32 = 9.0;
/// So far from someone, in blocks, it starts to raise its arms, and has them all the way up.
const RAISES: [f32; 2] = [7.0, 2.5];
/// How far up that is, in radians.
const UP: f32 = 1.9;
/// Seconds that a dead one takes to fall over, and to shrink away in the end.
const FALLS: f32 = 0.5;
const SHRINKS: f32 = 0.4;

const PALE: u16 = FUR[3];
const DARK: u16 = FUR[4];
const CLAW: u16 = FUR[26];

pub const LOOK: Look = Look::painted(paint_one);

/// How far its arms are up, 0 to 1, with the nearest player so far away.
fn raised(far: f32) -> f32 {
    1.0 - smoothstep(RAISES[1], RAISES[0], far)
}

pub fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, it: &Animal, t: f32) {
    let start = out.len();
    let mut pos = it.drawn_at(t).raw();
    let bark = textures::layer(Block::SpruceLog, 0);
    let dead_for = if it.is_dead() { (it.dead_for - TICK * (1.0 - t)).max(0.0) } else { 0.0 };
    let fallen = (dead_for / FALLS).min(1.0).powi(2);
    // It lies on top of the snow, as others do.
    pos.y += (sim.world.on_snow(pos.into()) - pos.y) * fallen;
    // On its back.
    let turn = Mat3::from_rotation_y(-it.yaw) * Mat3::from_rotation_x(fallen * FRAC_PI_2);
    let lit = Lit { shade: 1.0, level: lights.at(pos + Vec3::Y) };
    let size = it.life.size(it.kind);
    let place = |p: Vec3| pos + (Vec3::Y * fallen * 0.15 + turn * p) * size;
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16, joint: f32, swing: f32| {
        let (joint, swings) = (Vec3::Y * joint / 16.0, Mat3::from_rotation_x(swing));
        let (min, max) = (Vec3::from(min) / 16.0, Vec3::from(max) / 16.0);
        add_box(out, min, max, layer, lit, |p| place(joint + swings * (p - joint)));
    };
    // The body, the shoulders, and a head with no neck, which ends like a broken trunk.
    add([-2.6, 14.0, -2.0], [2.6, 30.0, 2.0], bark, 0.0, 0.0);
    add([-3.0, 25.0, -2.3], [3.0, 30.4, 2.3], bark, 0.0, 0.0);
    add([-2.3, 30.0, -2.6], [2.3, 35.6, 2.0], bark, 0.0, 0.0);
    add([-2.0, 35.6, -0.6], [-0.6, 37.4, 1.4], bark, 0.0, 0.0);
    add([0.7, 35.6, -1.4], [1.9, 36.6, 0.8], bark, 0.0, 0.0);
    // Its eyes, and a mouth, with teeth once it's close.
    let far =
        sim.everyone().filter(|p| !p.is_dead).map(|p| p.player.pos.distance(it.pos)).fold(f32::INFINITY, f32::min);
    let up = if it.is_dead() { 0.0 } else { raised(far) };
    if !it.is_dead() && far < OPENS_EYES {
        for side in [-1.0f32, 1.0] {
            let (a, b) = (side * 0.6, side * 1.7);
            add([a.min(b), 33.1, -2.8], [a.max(b), 34.1, -2.4], PALE_GLOW, 0.0, 0.0);
        }
    }
    let opens = 2.0 * up;
    add([-1.7, 31.7 - opens, -2.75], [1.7, 32.1, -2.4], DARK, 0.0, 0.0);
    if up > 0.3 {
        for x in [-1.4, -0.4, 0.6] {
            add([x, 31.3, -2.95], [x + 0.8, 32.1, -2.6], PALE, 0.0, 0.0);
        }
    }
    let pace = it.velocity.with_y(0.0).length();
    let swing = (it.walked * 2.0).sin() * (pace * 0.12).min(0.7);
    for side in [-1.0f32, 1.0] {
        let mut both = |min: [f32; 3], max: [f32; 3], layer, joint, swing| {
            let (a, b) = (side * min[0], side * max[0]);
            add([a.min(b), min[1], min[2]], [a.max(b), max[1], max[2]], layer, joint, swing);
        };
        both([0.3, 0.0, -1.3], [2.5, HIP + 0.5, 1.3], bark, HIP, side * swing);
        // Arms down to its shins, and claws on them.
        let arm = UP * up * (1.0 - 0.12 * (side + 1.0)) - side * swing * 0.5 * (1.0 - up);
        both([2.4, 9.0, -1.0], [4.0, SHOULDER + 0.8, 1.0], bark, SHOULDER, arm);
        for z in [-1.0, -0.2, 0.6] {
            both([2.9, 5.0, z], [3.5, 9.0, z + 0.4], CLAW, SHOULDER, arm);
        }
    }
    let red = (redness(it).clamp(0.0, 1.0) * 255.0) as u8;
    let left = if it.is_dead() { (it.gone_in() / SHRINKS).clamp(0.0, 1.0) } else { 1.0 };
    for vertex in &mut out[start..] {
        vertex.level[2] = red;
        if left < 1.0 {
            vertex.pos = pos.lerp(vertex.pos.into(), left).to_array();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::animals::Kind;

    #[test]
    fn a_trunk_hides_all_of_it_and_it_is_as_high_as_it_can_be_hit() {
        let mut sim = Sim::new(1, 1);
        sim.world.prepare(0, 0);
        let it = Animal::at(Kind::Hidebehind, Vec3::new(0.0, 90.0, 0.0));
        let mut out = Vec::new();
        paint_one(&mut out, &sim, &Lights::default(), &it, 1.0);
        let most = |axis: usize, from: f32| out.iter().map(|v| (v.pos[axis] - from).abs()).fold(0.0, f32::max);
        assert!(most(0, 0.0) <= 0.25 && most(2, 0.0) <= 0.25, "{} {}", most(0, 0.0), most(2, 0.0));
        assert!((most(1, 90.0) - taiga_sim::hidebehind::TALL).abs() < 0.1);
    }

    #[test]
    fn it_reaches_for_who_is_near() {
        assert_eq!([RAISES[0] + 1.0, RAISES[1] - 1.0].map(raised), [0.0, 1.0]);
    }
}
