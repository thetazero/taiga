//! What skeleton warriors look like: bones with nothing on them, an old helmet, and a sword that they strike with.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, BONES, FUR};
use glam::{Mat3, Vec3};
use std::f32::consts::FRAC_PI_2;
use taiga_sim::metal::Metal;
use taiga_sim::skeletons::TALL;
use taiga_sim::{Animal, Block};

type Bone = ([f32; 3], [f32; 3]);

/// How high its hips and shoulders are, in blocks, which its legs and arms swing around.
const HIP: f32 = 0.82;
const SHOULDER: f32 = 1.34;
/// What doesn't swing: its hips, its spine, its collarbones, and its ribs, in front and at the sides.
const BODY: [Bone; 13] = [
    ([-0.17, 0.78, -0.07], [0.17, 0.9, 0.07]),
    ([-0.04, 0.9, 0.0], [0.04, 1.42, 0.08]),
    ([-0.25, 1.32, -0.04], [0.25, 1.38, 0.045]),
    ([-0.19, 1.22, -0.12], [0.19, 1.27, -0.08]),
    ([-0.18, 1.12, -0.12], [0.18, 1.17, -0.08]),
    ([-0.16, 1.02, -0.11], [0.16, 1.07, -0.07]),
    ([-0.19, 1.22, -0.08], [-0.15, 1.27, 0.08]),
    ([0.15, 1.22, -0.08], [0.19, 1.27, 0.08]),
    ([-0.18, 1.12, -0.08], [-0.14, 1.17, 0.08]),
    ([0.14, 1.12, -0.08], [0.18, 1.17, 0.08]),
    ([-0.16, 1.02, -0.07], [-0.12, 1.07, 0.08]),
    ([0.12, 1.02, -0.07], [0.16, 1.07, 0.08]),
    ([-0.03, 1.0, -0.13], [0.03, 1.3, -0.1]),
];
/// The skull and the jaw, and then what's dark in it.
const SKULL: [Bone; 2] = [([-0.13, 1.5, -0.15], [0.13, 1.74, 0.12]), ([-0.09, 1.42, -0.14], [0.09, 1.49, 0.02])];
const HOLES: [Bone; 3] = [
    ([-0.1, 1.58, -0.156], [-0.03, 1.65, -0.14]),
    ([0.03, 1.58, -0.156], [0.1, 1.65, -0.14]),
    ([-0.015, 1.52, -0.156], [0.015, 1.56, -0.14]),
];
/// Its rim, and the rest.
const HELMET: [Bone; 2] = [([-0.16, 1.68, -0.18], [0.16, 1.72, 0.15]), ([-0.145, 1.72, -0.165], [0.145, TALL, 0.135])];
/// On the left. Those on the right are the other way around.
const LEG: [Bone; 3] = [
    ([0.07, 0.42, -0.035], [0.14, 0.82, 0.035]),
    ([0.075, 0.05, -0.03], [0.135, 0.42, 0.03]),
    ([0.06, 0.0, -0.16], [0.15, 0.05, 0.05]),
];
const ARM: [Bone; 3] = [
    ([0.23, 1.05, -0.03], [0.29, 1.36, 0.03]),
    ([0.235, 0.76, -0.025], [0.285, 1.05, 0.025]),
    ([0.225, 0.68, -0.035], [0.295, 0.76, 0.035]),
];
/// In its right hand, pointing ahead: the grip, the guard and the blade.
const SWORD: [Bone; 3] = [
    ([-0.28, 0.7, -0.1], [-0.24, 0.74, 0.1]),
    ([-0.34, 0.69, -0.13], [-0.18, 0.75, -0.1]),
    ([-0.275, 0.69, -0.75], [-0.245, 0.75, -0.13]),
];
/// How far its sword arm is raised, in radians, and how far while it strikes, at first and at last.
const HOLDS: f32 = 0.5;
const STRIKES: [f32; 2] = [2.5, 0.3];

/// How far the sword arm is raised so long after it struck.
fn raised(since: Option<f32>, lasts: f32) -> f32 {
    let Some(share) = since.map(|time| (time / lasts).clamp(0.0, 1.0)) else { return HOLDS };
    let [up, down] = STRIKES;
    match share {
        s if s < 0.5 => up + (down - up) * s / 0.5,
        s => down + (HOLDS - down) * (s - 0.5) / 0.5,
    }
}

pub fn paint_one(out: &mut Vec<Vertex>, lights: &Lights, skeleton: &Animal, t: f32) {
    let pos = skeleton.previous_pos.lerp(skeleton.pos, t).raw();
    let lit = Lit { shade: 0.9, level: lights.at(pos + Vec3::Y) };
    // It gets up from the ground, and falls onto its side.
    let fallen = if skeleton.is_dead() { (skeleton.dead_for / 0.5).min(1.0).powi(2) } else { 0.0 };
    let turn = Mat3::from_rotation_y(-skeleton.yaw) * Mat3::from_rotation_z(-fallen * FRAC_PI_2 * skeleton.falls_to());
    let up = Vec3::new(1.0, (skeleton.stands / TALL).clamp(0.05, 1.0), 1.0) * skeleton.life.size(skeleton.kind);
    let place = |p: Vec3| pos + Vec3::Y * 0.12 * fallen + turn * (p * up);
    let mut add = |(min, max): Bone, layer: u16, place: &dyn Fn(Vec3) -> Vec3| {
        add_box(out, min.into(), max.into(), layer, lit, place);
    };
    let iron = textures::metal(Metal::Iron);
    BODY.into_iter().chain(SKULL).for_each(|bone| add(bone, BONES, &place));
    HOLES.into_iter().for_each(|hole| add(hole, FUR[4], &place));
    HELMET.into_iter().for_each(|part| add(part, iron, &place));

    let pace = skeleton.velocity.with_y(0.0).length();
    let swing = (skeleton.walked * 3.0).sin() * (pace * 0.2).min(0.6);
    let struck = skeleton.attack.map(|a| (a.time, a.strike.times().0));
    let sword = raised(struck.map(|s| s.0), struck.map_or(1.0, |s| s.1));
    for side in [-1.0, 1.0] {
        let mirrored = |(min, max): Bone| {
            if side > 0.0 { (min, max) } else { ([-max[0], min[1], min[2]], [-min[0], max[1], max[2]]) }
        };
        let arm = if side < 0.0 { sword } else { -swing };
        for (bones, joint, angle) in [(LEG, HIP, side * swing), (ARM, SHOULDER, arm)] {
            let (swings, joint) = (Mat3::from_rotation_x(angle), Vec3::Y * joint);
            let place = |p: Vec3| place(joint + swings * (p - joint));
            bones.into_iter().for_each(|bone| add(mirrored(bone), BONES, &place));
            if side < 0.0 && joint.y == SHOULDER {
                let steel = [textures::layer(Block::SpruceLog, 0), iron, iron];
                SWORD.into_iter().zip(steel).for_each(|(part, layer)| add(part, layer, &place));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sword_comes_down_and_goes_back_to_how_it_was_held() {
        let at = |time| raised(Some(time), 0.5);
        assert!(at(0.0) > at(0.1) && at(0.1) > at(0.25) && at(0.25) < HOLDS);
        assert!((at(0.5) - HOLDS).abs() < 1e-5 && raised(None, 0.5) == HOLDS);
    }
}
