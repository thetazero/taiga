//! What skeleton miners look like: bones that something pale blue in their ribs holds together, an old helmet, and a pickaxe.

use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, BONES, FUR, PALE_GLOW};
use glam::{Mat3, Vec3};
use std::f32::consts::FRAC_PI_2;
use taiga_sim::dragons::Attack;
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
/// What glows in its ribs for as long as it's up.
const CORE: Bone = ([-0.08, 1.06, -0.065], [0.08, 1.21, -0.01]);
/// The lamp on its helmet, which is out.
const LAMP: Bone = ([-0.045, 1.71, -0.205], [0.045, 1.785, -0.16]);
/// In its right hand, pointing ahead: the handle, and the head in three parts, of which the outer ones are thinner.
const PICKAXE: [Bone; 4] = [
    ([-0.28, 0.7, -0.62], [-0.24, 0.74, 0.16]),
    ([-0.295, 0.6, -0.68], [-0.225, 0.84, -0.6]),
    ([-0.28, 0.84, -0.66], [-0.24, 0.99, -0.61]),
    ([-0.28, 0.45, -0.66], [-0.24, 0.6, -0.61]),
];
/// How far the arm with the pickaxe is raised, in radians, and how far as a blow is about to come down, and once it has.
const HOLDS: f32 = 0.5;
const BLOW: [f32; 2] = [2.7, 0.25];
/// How long it takes to come down, in seconds.
const FALLS: f32 = 0.1;

/// How far that arm is raised, so long into a blow, if there's one. It shows well before it comes down.
fn raised(blow: Option<Attack>) -> f32 {
    let Some(blow) = blow else { return HOLDS };
    let (lasts, lands, _) = blow.strike.times();
    let [up, down] = BLOW;
    let part = |from: f32, to: f32| ((blow.time - from) / (to - from)).clamp(0.0, 1.0);
    match blow.time {
        time if time < lands - FALLS => HOLDS + (up - HOLDS) * part(0.0, 0.7 * lands),
        time if time < lands => up + (down - up) * part(lands - FALLS, lands),
        _ => down + (HOLDS - down) * part(lands + 0.3, lasts),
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
    HELMET.into_iter().for_each(|part| add(part, iron, &place));
    add(LAMP, FUR[4], &place);
    // Its eyes and its nose.
    add(HOLES[2], FUR[4], &place);
    if skeleton.is_dead() {
        HOLES[..2].iter().for_each(|&hole| add(hole, FUR[4], &place));
    }

    let pace = skeleton.velocity.with_y(0.0).length();
    let swing = (skeleton.walked * 3.0).sin() * (pace * 0.2).min(0.6);
    let pick = raised(skeleton.attack);
    for side in [-1.0, 1.0] {
        let mirrored = |(min, max): Bone| {
            if side > 0.0 { (min, max) } else { ([-max[0], min[1], min[2]], [-min[0], max[1], max[2]]) }
        };
        let arm = if side < 0.0 { pick } else { -swing };
        for (bones, joint, angle) in [(LEG, HIP, side * swing), (ARM, SHOULDER, arm)] {
            let (swings, joint) = (Mat3::from_rotation_x(angle), Vec3::Y * joint);
            let place = |p: Vec3| place(joint + swings * (p - joint));
            bones.into_iter().for_each(|bone| add(mirrored(bone), BONES, &place));
            if side < 0.0 && joint.y == SHOULDER {
                let wood = textures::layer(Block::SpruceLog, 0);
                PICKAXE.into_iter().zip([wood, iron, iron, iron]).for_each(|(part, layer)| add(part, layer, &place));
            }
        }
    }
    if !skeleton.is_dead() {
        let glow = Lit { shade: 1.0, level: Level::PALE };
        for (min, max) in [CORE, HOLES[0], HOLES[1]] {
            add_box(out, min.into(), max.into(), PALE_GLOW, glow, place);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_sim::dragons::Strike;

    #[test]
    fn a_blow_shows_before_it_comes_down() {
        let at = |time| raised(Some(Attack { strike: Strike::Pick, time, way: Vec3::X }));
        let (lasts, lands, _) = Strike::Pick.times();
        assert!(at(0.1) > HOLDS && at(lands - 0.15) > 2.0 && at(lands) < HOLDS);
        assert!((at(0.0) - HOLDS).abs() < 1e-5 && (at(lasts) - HOLDS).abs() < 1e-5);
    }
}
