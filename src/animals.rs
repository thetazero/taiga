//! What animals look like: boxes.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::FUR;
use crate::thermal;
use glam::{Mat3, Vec3};
use std::f32::consts::FRAC_PI_2;
use taiga_sim::animals::{DYING, Kind};
use taiga_sim::{Animal, Sim, TICK};

const HARE: u8 = FUR[0];
const DEER: u8 = FUR[1];
const WOLF: u8 = FUR[2];
const PALE: u8 = FUR[3];
const DARK: u8 = FUR[4];
const RAT: u8 = FUR[5];
const SKIN: u8 = FUR[6];
const BEAR: u8 = FUR[7];

/// Seconds that all of an animal is red after a hit, fading.
const FLASH: f32 = 0.3;
/// How much of it is bloody when it's nearly dead, 0 to 1.
const BLOODY: f32 = 0.2;
/// Seconds that a dying animal takes to fall over, and to shrink into its meat in the end.
const FALLS: f32 = 0.5;
const SHRINKS: f32 = 0.4;

/// Part of an animal that looks along -z, in sixteenths of a block.
struct Part {
    min: [f32; 3],
    max: [f32; 3],
    layer: u8,
}

const fn part(min: [f32; 3], max: [f32; 3], layer: u8) -> Part {
    Part { min, max, layer }
}

/// The body, and how long and thick the legs are and how far from the middle, sideways and lengthwise.
fn shape(kind: Kind) -> (&'static [Part], (f32, f32, f32, f32), u8) {
    match kind {
        Kind::Hare => (
            const {
                &[
                    part([-2.5, 2.0, -3.5], [2.5, 6.5, 4.0], HARE),
                    part([-2.0, 4.5, -6.5], [2.0, 8.0, -2.5], HARE),
                    part([-1.7, 8.0, -4.2], [-0.5, 12.0, -3.2], HARE),
                    part([0.5, 8.0, -4.2], [1.7, 12.0, -3.2], HARE),
                    part([-2.2, 6.0, -5.5], [2.2, 7.0, -4.7], DARK),
                    part([-1.0, 4.0, 4.0], [1.0, 6.0, 5.2], PALE),
                ]
            },
            (2.5, 1.5, 1.5, 2.5),
            HARE,
        ),
        Kind::Rat => (
            const {
                &[
                    part([-1.6, 0.8, -2.0], [1.6, 3.6, 3.0], RAT),
                    // The rump.
                    part([-1.9, 0.7, 0.0], [1.9, 4.0, 2.7], RAT),
                    part([-1.2, 1.2, -4.0], [1.2, 3.3, -1.8], RAT),
                    part([-0.7, 1.3, -5.2], [0.7, 2.5, -4.0], RAT),
                    part([-0.35, 1.9, -5.5], [0.35, 2.5, -5.1], SKIN),
                    part([-1.35, 2.4, -3.7], [1.35, 3.0, -3.2], DARK),
                    part([-1.9, 2.9, -2.7], [-0.6, 4.3, -2.3], SKIN),
                    part([0.6, 2.9, -2.7], [1.9, 4.3, -2.3], SKIN),
                    // The tail.
                    part([-0.4, 1.0, 3.0], [0.4, 1.8, 5.5], SKIN),
                    part([-0.3, 0.6, 5.5], [0.3, 1.2, 8.5], SKIN),
                ]
            },
            (1.2, 0.8, 1.2, 1.5),
            SKIN,
        ),
        Kind::Deer => (
            const {
                &[
                    part([-4.0, 11.0, -9.0], [4.0, 19.0, 9.0], DEER),
                    part([-3.0, 16.0, -12.0], [3.0, 25.0, -7.0], DEER),
                    part([-2.5, 22.0, -18.0], [2.5, 27.0, -9.0], DEER),
                    part([-1.7, 22.2, -18.4], [1.7, 24.2, -17.0], DARK),
                    part([-2.8, 24.6, -14.5], [2.8, 25.8, -13.3], DARK),
                    part([-5.0, 25.5, -11.0], [-2.5, 27.5, -9.5], DEER),
                    part([2.5, 25.5, -11.0], [5.0, 27.5, -9.5], DEER),
                    // Antlers.
                    part([-3.0, 27.0, -11.5], [-2.0, 34.0, -10.5], PALE),
                    part([2.0, 27.0, -11.5], [3.0, 34.0, -10.5], PALE),
                    part([-6.0, 31.0, -11.5], [-3.0, 32.0, -10.5], PALE),
                    part([3.0, 31.0, -11.5], [6.0, 32.0, -10.5], PALE),
                    part([-6.0, 32.0, -11.5], [-5.0, 35.0, -10.5], PALE),
                    part([5.0, 32.0, -11.5], [6.0, 35.0, -10.5], PALE),
                    part([-1.5, 15.0, 9.0], [1.5, 19.0, 10.5], PALE),
                ]
            },
            (11.5, 2.2, 2.6, 7.2),
            DEER,
        ),
        Kind::Chipmunk => (
            const {
                &[
                    part([-1.7, 1.0, -2.2], [1.7, 4.0, 3.0], DEER),
                    part([-1.4, 0.8, -2.0], [1.4, 1.2, 2.6], PALE),
                    // The stripes along its back.
                    part([-1.75, 3.2, -2.1], [-1.1, 4.1, 2.9], DARK),
                    part([-0.3, 3.5, -2.1], [0.3, 4.1, 2.9], DARK),
                    part([1.1, 3.2, -2.1], [1.75, 4.1, 2.9], DARK),
                    part([-1.1, 3.5, -2.1], [-0.3, 4.05, 2.9], PALE),
                    part([0.3, 3.5, -2.1], [1.1, 4.05, 2.9], PALE),
                    part([-1.4, 2.2, -4.6], [1.4, 4.8, -2.0], DEER),
                    part([-0.7, 2.3, -5.4], [0.7, 3.4, -4.6], PALE),
                    part([-0.3, 3.0, -5.6], [0.3, 3.5, -5.3], DARK),
                    part([-1.5, 3.6, -4.1], [1.5, 4.2, -3.5], DARK),
                    // The cheeks, which it hoards with.
                    part([-1.6, 2.4, -4.4], [1.6, 3.4, -2.6], PALE),
                    part([-1.4, 4.6, -3.0], [-0.5, 5.7, -2.6], DEER),
                    part([0.5, 4.6, -3.0], [1.4, 5.7, -2.6], DEER),
                    // The tail.
                    part([-0.7, 2.0, 3.0], [0.7, 3.4, 5.0], DEER),
                    part([-0.9, 2.6, 4.6], [0.9, 7.0, 6.2], DEER),
                    part([-0.7, 7.0, 4.8], [0.7, 7.8, 6.0], DARK),
                ]
            },
            (1.4, 0.9, 1.2, 1.7),
            DEER,
        ),
        Kind::Wolf => (
            const {
                &[
                    part([-3.5, 6.5, -3.0], [3.5, 13.0, 8.5], WOLF),
                    // The mane.
                    part([-4.2, 6.0, -8.0], [4.2, 14.5, -2.0], WOLF),
                    part([-3.2, 9.5, -13.0], [3.2, 15.5, -7.5], WOLF),
                    part([-1.6, 9.7, -17.0], [1.6, 12.5, -13.0], PALE),
                    part([-0.9, 11.6, -17.5], [0.9, 13.0, -16.4], DARK),
                    part([-3.0, 15.5, -9.5], [-1.2, 18.0, -8.3], DARK),
                    part([1.2, 15.5, -9.5], [3.0, 18.0, -8.3], DARK),
                    part([-2.5, 13.0, -13.3], [-1.2, 14.0, -12.8], DARK),
                    part([1.2, 13.0, -13.3], [2.5, 14.0, -12.8], DARK),
                    part([-1.3, 8.0, 8.5], [1.3, 11.5, 16.0], WOLF),
                    part([-1.0, 8.3, 16.0], [1.0, 11.0, 18.0], DARK),
                    part([-3.0, 5.5, -7.0], [3.0, 6.5, 6.0], PALE),
                ]
            },
            (7.0, 2.2, 2.3, 6.2),
            WOLF,
        ),
        Kind::Bear => (
            const {
                &[
                    part([-7.0, 7.0, -4.0], [7.0, 20.0, 13.0], BEAR),
                    // The shoulders, with their hump.
                    part([-6.5, 7.5, -11.0], [6.5, 21.0, -4.0], BEAR),
                    part([-4.0, 21.0, -10.0], [4.0, 23.0, -2.0], BEAR),
                    // The rump.
                    part([-6.0, 7.5, 13.0], [6.0, 18.0, 15.5], BEAR),
                    part([-1.5, 14.0, 15.5], [1.5, 16.5, 17.0], BEAR),
                    // The head.
                    part([-4.5, 12.5, -19.0], [4.5, 21.0, -11.0], BEAR),
                    part([-2.4, 12.8, -23.5], [2.4, 16.5, -19.0], DEER),
                    part([-1.3, 15.2, -24.0], [1.3, 17.0, -22.8], DARK),
                    part([-4.9, 20.0, -14.5], [-2.2, 23.0, -13.0], BEAR),
                    part([2.2, 20.0, -14.5], [4.9, 23.0, -13.0], BEAR),
                    part([-3.2, 17.2, -19.3], [-2.0, 18.4, -18.8], DARK),
                    part([2.0, 17.2, -19.3], [3.2, 18.4, -18.8], DARK),
                ]
            },
            (8.0, 4.6, 4.3, 9.5),
            BEAR,
        ),
    }
}

/// Where the animals are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for animal in &sim.animals.all {
        paint_one(&mut out, sim, lights, animal, t);
    }
    out
}

/// Sixteenths of a block from the middle of its body to its side, and from its feet up to its middle.
fn trunk(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Hare => (2.5, 4.5),
        Kind::Rat => (1.9, 2.3),
        Kind::Chipmunk => (1.7, 2.6),
        Kind::Deer => (4.0, 13.0),
        Kind::Wolf => (4.2, 9.0),
        Kind::Bear => (7.0, 13.5),
    }
}

/// Sixteenths of a block that it's lower when it lies down.
fn lies(kind: Kind) -> f32 {
    match kind {
        Kind::Hare => 1.8,
        Kind::Rat => 0.6,
        Kind::Chipmunk => 0.8,
        Kind::Deer => 10.5,
        Kind::Wolf => 5.3,
        Kind::Bear => 7.0,
    }
}

/// Where a part of `shape` is while it's asleep, besides being lower, if it's seen: the head is down, and the eyes
/// are closed.
fn asleep(kind: Kind, i: usize, part: &Part) -> Option<([f32; 3], [f32; 3])> {
    let ([x, y, z], [x2, y2, z2]) = (part.min, part.max);
    let down = |by: f32| Some(([x, y - by, z], [x2, y2 - by, z2]));
    match (kind, i) {
        (Kind::Hare | Kind::Deer, 4)
        | (Kind::Rat, 5)
        | (Kind::Chipmunk, 10)
        | (Kind::Wolf, 7 | 8)
        | (Kind::Bear, 10 | 11) => None,
        (Kind::Hare, 1) => down(2.3),
        // The ears are laid back.
        (Kind::Hare, 2 | 3) => Some(([x, 5.7, -4.0], [x2, 6.9, 0.5])),
        (Kind::Rat, 2..=7) => down(0.5),
        (Kind::Chipmunk, 7..=13) => down(1.2),
        // The tail is laid down.
        (Kind::Chipmunk, 15) => Some(([x, 1.6, 4.6], [x2, 3.3, 9.0])),
        (Kind::Chipmunk, 16) => Some(([x, 1.8, 9.0], [x2, 3.1, 9.8])),
        (Kind::Deer, 1) => down(6.0),
        (Kind::Deer, 2..=12) => down(10.5),
        (Kind::Wolf, 2..=8) => down(4.0),
        (Kind::Wolf, 9 | 10) => down(2.4),
        (Kind::Bear, 5..=9) => down(5.5),
        _ => down(0.0),
    }
}

/// The top of the snow at a point, or the point if it's higher: the dead lie on snow that the living sink into.
fn on_snow(sim: &Sim, pos: Vec3) -> f32 {
    let cell = pos.floor();
    let layers = sim.world.snow_at(cell.as_ivec3()).map_or(0, |s| s.0);
    pos.y.max(cell.y + f32::from(layers) / 8.0)
}

/// How much of an animal is red, 0 to 1.
fn redness(animal: &Animal) -> f32 {
    let hurt = (1.0 - animal.health / animal.kind.health()).clamp(0.0, 1.0);
    (hurt * BLOODY).max(1.0 - animal.since_hit / FLASH)
}

fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, animal: &Animal, t: f32) {
    let start = out.len();
    let mut pos = animal.previous_pos.lerp(animal.pos, t);
    // Snow would hide it, and it's light enough to stay on top.
    if matches!(animal.kind, Kind::Rat | Kind::Chipmunk) || animal.asleep {
        pos.y = on_snow(sim, pos);
    }
    let dead_for = if animal.is_dead() { (animal.dead_for - TICK * (1.0 - t)).max(0.0) } else { 0.0 };
    // It tips over faster and faster.
    let fallen = (dead_for / FALLS).min(1.0).powi(2);
    let side = if animal.yaw.sin() > 0.0 { 1.0 } else { -1.0 };
    let roll = fallen * FRAC_PI_2;
    let (half, middle) = trunk(animal.kind);
    let turn = Mat3::from_rotation_y(-animal.yaw);
    // Onto its side, with its middle staying over where it stood.
    let aside = turn * Vec3::X * side * roll.sin() * middle / 16.0;
    let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.72 };
    // In the cell that its feet are in, even if they've sunk a bit.
    let light = Lit { shade, level: lights.at(pos + Vec3::Y * 0.1) };
    let ground = pos.with_y(on_snow(sim, pos));
    pos += aside + Vec3::Y * ((ground.y - pos.y) * fallen + roll.sin() * half / 16.0);
    let turn = turn * Mat3::from_rotation_z(roll * side);
    let (parts, (length, thick, aside, along), fur) = shape(animal.kind);
    let scale = |p: [f32; 3]| Vec3::from(p) / 16.0;
    let lying = animal.asleep && !animal.is_dead();
    let lower = if lying { Vec3::Y * lies(animal.kind) / 16.0 } else { Vec3::ZERO };
    for (i, part) in parts.iter().enumerate() {
        let place = if lying { asleep(animal.kind, i, part) } else { Some((part.min, part.max)) };
        let Some((min, max)) = place else { continue };
        add_box(out, scale(min), scale(max), part.layer, light, |p| pos - lower + turn * p);
    }
    let pace = animal.velocity.with_y(0.0).length();
    let swing = (pace * 0.2).min(0.8);
    for (side, end) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        if lying {
            // Folded, along its side.
            let (x, z) = (side * (half - thick * 0.2), end * along - 0.25 * length);
            let min = [x - thick / 2.0, 0.0, z - 0.3 * length];
            let max = [x + thick / 2.0, thick, z + 0.3 * length];
            add_box(out, scale(min), scale(max), fur, light, |p| pos + turn * p);
            continue;
        }
        let angle = (animal.walked * 3.5 + if side == end { 0.0 } else { std::f32::consts::PI }).sin() * swing;
        let hip = Vec3::new(side * aside, length, end * along) / 16.0;
        let swung = Mat3::from_rotation_x(angle);
        let (min, max) = ([-thick / 2.0, -length, -thick / 2.0], [thick / 2.0, 0.5, thick / 2.0]);
        add_box(out, scale(min), scale(max), fur, light, |p| pos + turn * (hip + swung * p));
    }
    let size = ((DYING - dead_for) / SHRINKS).clamp(0.0, 1.0);
    for vertex in &mut out[start..] {
        vertex.level[3] = thermal::BODY;
        vertex.level[2] = (redness(animal).clamp(0.0, 1.0) * 255.0) as u8;
        if size < 1.0 {
            vertex.pos = ground.lerp(vertex.pos.into(), size).to_array();
        }
    }
}
