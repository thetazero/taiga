//! What lives in lava looks like: magma worms, in plates of rock with glow between them, and obsidian crabs. Before they come up, the
//! lava bubbles.

use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, MOLTEN};
use glam::{Mat3, Vec3};
use std::f32::consts::TAU;
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block};

const GLOW: Lit = Lit { shade: 1.0, level: Level::FIRE };
/// How many parts a worm has behind its head, and how long each is, in blocks.
const PARTS: usize = 6;
const LONG: f32 = 0.42;

pub fn paint_one(out: &mut Vec<Vertex>, lights: &Lights, animal: &Animal, t: f32) {
    let pos = animal.previous_pos.lerp(animal.pos, t).raw();
    let stands = animal.stands.min(1.0);
    if stands < 1.0 && !animal.is_dead() {
        bubble(out, pos, stands);
    }
    // It comes up at the very end, and sinks once it's dead.
    let sunk = if animal.is_dead() { animal.dead_for * 0.8 } else { ((1.0 - stands) * 4.0).min(1.0) };
    let pos = pos - Vec3::Y * sunk;
    let level = lights.at(pos + Vec3::Y * 0.9).with(Level { fire: 0.45, ..Level::DARK }, f32::max);
    let rock = Lit { shade: if animal.since_hit < 0.15 { 1.6 } else { 1.0 }, level };
    if animal.kind == Kind::MagmaWorm { worm(out, animal, pos, rock) } else { crab(out, animal, pos, rock) }
}

/// Lava that swells and pops, faster and faster.
fn bubble(out: &mut Vec<Vertex>, pos: Vec3, up: f32) {
    for i in 0..7 {
        let turn = i as f32 / 7.0 * TAU + i as f32;
        let at = pos + Vec3::new(turn.cos(), 0.0, turn.sin()) * (0.15 + 0.09 * i as f32) + Vec3::Y * 0.45;
        let swells = (up * (3.0 + 6.0 * up) + i as f32 * 0.37).fract();
        let size = Vec3::new(1.0, 0.8, 1.0) * (0.05 + 0.13 * swells) * (0.4 + up);
        add_box(out, -size, size, MOLTEN, GLOW, |p| at + p);
    }
}

/// A pair of a box of rock and one that glows, which sticks out behind it.
fn plate(out: &mut Vec<Vertex>, size: Vec3, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let rock = textures::layer(Block::Basalt, 2);
    add_box(out, -size, size, rock, lit, &place);
    let glows = Vec3::new(size.x * 0.8, size.y * 0.8, LONG * 0.62);
    add_box(out, -glows + Vec3::Z * 0.1, glows + Vec3::Z * 0.1, MOLTEN, GLOW, &place);
}

fn worm(out: &mut Vec<Vertex>, worm: &Animal, pos: Vec3, lit: Lit) {
    let turn = Mat3::from_rotation_y(-worm.yaw);
    let (reared, out_far) = worm.attack.map_or((0.0, 0.0), |attack| {
        let (lasts, lands, _) = attack.strike.times();
        let lunges = ((attack.time - lands + 0.12) / 0.12).clamp(0.0, 1.0);
        let back = 1.0 - ((attack.time - lands) / (lasts - lands)).clamp(0.0, 1.0);
        ((attack.time / (lands * 0.8)).min(1.0) * back, lunges * back)
    });
    let sways = |i: f32| 0.16 * (worm.walked * 2.4 - i * 0.9).sin() * (1.0 - reared) * i.min(2.0);
    let place = |i: f32| {
        // Its front goes up as it rears, and then out over the edge.
        let up = reared * (1.0 - i / 3.0).max(0.0).powf(0.8) * (1.25 - 0.55 * out_far);
        let dips = 0.09 * (worm.walked * 1.5 - i * 1.1).sin();
        let ahead = out_far * 1.5 * (1.0 - i / 4.0).max(0.0);
        Vec3::new(sways(i), 0.38 + up + dips - 0.05 * i, i * LONG * (1.0 - 0.35 * reared) - 0.2 - ahead)
    };
    for i in (0..=PARTS).rev() {
        let (at, before) = (place(i as f32), place(i as f32 - 1.0));
        let to = (at - before).normalize_or(Vec3::Z);
        let pitch = Mat3::from_rotation_x(-to.y.asin());
        let wide = 0.42 - 0.045 * i as f32;
        plate(out, Vec3::new(wide, wide * 0.8, LONG * 0.42), lit, |p| pos + turn * (at + pitch * p));
    }
    // Four jaws, that open as it rears, around a glowing mouth.
    let (head, nod) = (place(0.0), Mat3::from_rotation_x(-0.5 * reared * (1.0 - out_far)));
    let gapes = 0.08 + 0.2 * reared * (1.0 - 0.6 * out_far);
    let obsidian = textures::layer(Block::Obsidian, 0);
    let on_head = |p: Vec3| pos + turn * (head + nod * p);
    add_box(out, Vec3::new(-0.24, -0.2, -0.26), Vec3::new(0.24, 0.2, -0.15), MOLTEN, GLOW, on_head);
    for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let (side, middle) = (Vec3::new(x, y, 0.0), Vec3::new(x, y, 0.0) * (0.16 + gapes) - Vec3::Z * 0.36);
        let half = Vec3::splat(0.07) + Vec3::Z * 0.13 + Vec3::new(side.y, side.x, 0.0).abs() * 0.08;
        add_box(out, middle - half, middle + half, obsidian, lit, on_head);
    }
}

fn crab(out: &mut Vec<Vertex>, crab: &Animal, pos: Vec3, lit: Lit) {
    let obsidian = textures::layer(Block::Obsidian, 0);
    // On its back, once it's dead.
    let over = if crab.is_dead() { (crab.dead_for * 5.0).min(1.0) * TAU / 2.0 } else { 0.0 };
    let turn = Mat3::from_rotation_y(-crab.yaw) * Mat3::from_rotation_z(over);
    let place = |p: Vec3| pos + Vec3::Y * 0.3 + turn * (p - Vec3::Y * 0.3);
    let mut part =
        |min: [f32; 3], max: [f32; 3], layer: u16, lit: Lit| add_box(out, min.into(), max.into(), layer, lit, place);
    // A shell in three steps, with lava showing at its seams.
    part([-0.42, 0.2, -0.32], [0.42, 0.36, 0.32], obsidian, lit);
    part([-0.38, 0.36, -0.28], [0.38, 0.4, 0.28], MOLTEN, GLOW);
    part([-0.36, 0.4, -0.27], [0.36, 0.52, 0.27], obsidian, lit);
    part([-0.2, 0.52, -0.16], [0.2, 0.6, 0.16], obsidian, lit);
    for side in [-1.0, 1.0] {
        let mut mirrored = |min: [f32; 3], max: [f32; 3], layer: u16, lit: Lit| {
            let (a, b) = (min[0] * side, max[0] * side);
            part([a.min(b), min[1], min[2]], [a.max(b), max[1], max[2]], layer, lit);
        };
        // Eyes on stalks.
        mirrored([0.12, 0.36, -0.38], [0.18, 0.58, -0.32], obsidian, lit);
        mirrored([0.1, 0.58, -0.4], [0.2, 0.67, -0.3], MOLTEN, GLOW);
        for i in 0..3 {
            let steps = (crab.walked * 5.0 + i as f32 * 2.1 + side).sin();
            let (z, lift) = (-0.18 + 0.19 * i as f32 + 0.06 * steps, 0.06 * steps.max(0.0));
            mirrored([0.42, 0.2 + lift, z - 0.04], [0.6, 0.28 + lift, z + 0.04], obsidian, lit);
            mirrored([0.54, lift, z - 0.035], [0.61, 0.2 + lift, z + 0.035], obsidian, lit);
        }
        // Its claws, which close as it pinches. The right one is bigger.
        let big = if side > 0.0 { 1.0 } else { 0.75 };
        let opens = crab.attack.map_or(0.05, |a| if a.time < a.strike.times().1 { 0.14 } else { 0.0 });
        mirrored([0.29, 0.21, -0.5], [0.4, 0.285, -0.3], obsidian, lit);
        mirrored([0.24, 0.16, -0.5 - 0.28 * big], [0.46, 0.26, -0.48], obsidian, lit);
        mirrored([0.24, 0.27 + opens, -0.5 - 0.26 * big], [0.46, 0.35 + opens, -0.48], obsidian, lit);
        mirrored([0.27, 0.24, -0.52], [0.43, 0.29 + opens, -0.47], MOLTEN, GLOW);
    }
}
