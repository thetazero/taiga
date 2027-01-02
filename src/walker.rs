//! What frost walkers look like: tall and thin, of snow, with no face.

use crate::light::Lights;
use crate::looks::Look;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::SNOW;
use glam::{Mat3, Vec3};
use taiga_sim::walker::TALL;
use taiga_sim::{Animal, Sim};

/// How high its hips and shoulders are, in blocks, which its legs and arms swing around.
const HIP: f32 = 1.3;
const SHOULDER: f32 = 2.3;
/// A bit darker than the snow around it.
const SHADE: f32 = 0.86;

/// The boxes that don't swing. Few of them, so that it's smooth all the way up.
const BODY: [([f32; 3], [f32; 3]); 3] = [
    ([-0.24, 1.2, -0.15], [0.24, 2.3, 0.15]),
    ([-0.3, 2.1, -0.16], [0.3, 2.42, 0.16]),
    ([-0.15, 2.4, -0.17], [0.15, TALL, 0.13]),
];
const LEG: ([f32; 3], [f32; 3]) = ([0.02, 0.0, -0.11], [0.22, 1.28, 0.11]);
/// The arms, which reach down to its knees.
const ARM: ([f32; 3], [f32; 3]) = ([0.25, 0.65, -0.08], [0.39, 2.36, 0.08]);

pub const LOOK: Look = Look::painted(paint_one);

pub fn paint_one(out: &mut Vec<Vertex>, _: &Sim, lights: &Lights, walker: &Animal, t: f32) {
    let pos = walker.drawn_at(t).raw();
    let turn = Mat3::from_rotation_y(-walker.yaw);
    let lit = Lit { shade: SHADE, level: lights.at(pos + Vec3::Y) };
    let tall = Vec3::new(1.0, walker.stands / TALL, 1.0) * walker.life.size(walker.kind);
    let sunk = Vec3::Y * (1.0 - walker.formed()) * walker.stands;
    let place = |p: Vec3| pos - sunk + turn * (p * tall);
    for (min, max) in BODY {
        add_box(out, min.into(), max.into(), SNOW, lit, place);
    }
    let pace = walker.velocity.with_y(0.0).length();
    let swing = (walker.walked * 2.2).sin() * (pace * 0.15).min(0.45);
    for side in [-1.0, 1.0] {
        for ((min, max), joint, swing) in [(LEG, HIP, swing), (ARM, SHOULDER, -0.4 * swing)] {
            let (a, b) = (Vec3::from(min) * Vec3::new(side, 1.0, 1.0), Vec3::from(max) * Vec3::new(side, 1.0, 1.0));
            let (swings, joint) = (Mat3::from_rotation_x(side * swing), Vec3::Y * joint);
            add_box(out, a.min(b), a.max(b), SNOW, lit, |p| place(joint + swings * (p - joint)));
        }
    }
}
