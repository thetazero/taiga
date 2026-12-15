//! Sleds, carts and trains, with what's on them, and the ropes of those that are pulled.

use crate::animals;
use crate::crates;
use crate::engines;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box, chest_boxes, crate_boxes};
use crate::textures;
use glam::{IVec3, Quat, Vec3};
use std::f32::consts::FRAC_PI_4;
use taiga_sim::sleds::{AXLE, BENCH, CAR_AXLE, CAR_FRAME, CART_FRAME, FRAME, MOTOR, Puller, SIDES, SledKind};
use taiga_sim::trains::{ENGINE, Link};
use taiga_sim::{Block, Metal, Point, Sim, Sled};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 96.0;
/// Where the rope is tied to the sled, how far to each side if a deer pulls it, and where the player holds it, above
/// their feet.
const TIED: Vec3 = Vec3::new(0.0, 0.34, -0.95);
const CART_TIED: Vec3 = Vec3::new(0.0, 0.3, -0.54);
const CAR_TIED: Vec3 = Vec3::new(0.0, 0.42, -1.82);
/// How big the wheels of a car are, from their middle.
const CAR_WHEEL: f32 = 0.27;
const APART: f32 = 0.45;
const HELD: f32 = 0.9;

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (n, sled) in sim.sleds.iter().enumerate() {
        let pos = sled.drawn(t).0;
        if pos.distance(eye) > SEEN {
            continue;
        }
        let pos = pos.raw();
        let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
        let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.5) };
        let turn = sled.turned(t);
        let place = |p: Vec3| pos + turn * p;
        let tied = match sled.kind {
            SledKind::Sled => TIED,
            SledKind::Cart => CART_TIED,
            SledKind::EngineCar | SledKind::TrainCar => CAR_TIED,
        };
        empty(&mut out, sled, lit, place);
        if let Some(motor) = sled.motor {
            // It turns towards the front.
            let state = engines::State { angle: -motor.turned(t), fuel: motor.fuel / ENGINE.holds(), chimney: true };
            engines::build(&mut out, ENGINE, state, lit, |p| place(in_car(p)));
        }
        for (i, loaded) in sled.crates.iter().enumerate() {
            let Some(loaded) = loaded else { continue };
            // From the corner of a whole one.
            let on = |p: Vec3| place(sled.crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * sled.crate_size());
            if loaded.block() == Block::Chest {
                chest_boxes(&mut out, lit, on);
            } else {
                crate_boxes(&mut out, lit, on);
            }
            if let Some(stored) = &loaded.stored {
                crates::fill(&mut out, stored, IVec3::new(n as i32, 0, i as i32), lit, on);
            }
        }
        match sled.pulled {
            Some(Puller::Player(id)) => {
                if let Some(who) = sim.someone(id).filter(|p| !p.is_dead) {
                    let hand = who.player.previous_pos.lerp(who.player.pos, t).near(pos) + Vec3::Y * HELD;
                    rope(&mut out, lit, place(tied), hand);
                }
            }
            Some(Puller::Animal(id)) => {
                if let Some(deer) = sim.animals.all.iter().find(|a| a.life.id == id && !a.is_dead()) {
                    for (side, to) in [-APART, APART].into_iter().zip(animals::strap(sim, deer, t)) {
                        rope(&mut out, lit, place(tied + Vec3::X * side), Point::from(to).near(pos));
                    }
                }
            }
            None => {}
        }
    }
    out
}

/// Where a point of an engine is in its car: as in `engines::build`, around the middle of its axle's cell. It's along the
/// car, with its chimney to the front.
fn in_car(p: Vec3) -> Vec3 {
    let size = MOTOR.1.x - MOTOR.0.x;
    Vec3::new(p.z * size, MOTOR.0.y + (p.y + 0.5) * size, MOTOR.1.z - (p.x + 0.5) * size)
}

/// Where the smoke of an engine in a car comes out.
pub fn chimney(sled: &Sled, t: f32) -> Point {
    sled.drawn(t).0 + sled.turned(t) * in_car(Vec3::new(1.0, 1.35, 0.0))
}

/// One without what's on it.
fn empty(out: &mut Vec<Vertex>, sled: &Sled, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    match sled.kind {
        SledKind::Sled => frame(out, lit, place),
        SledKind::Cart => cart(out, lit, place),
        SledKind::EngineCar | SledKind::TrainCar => car(out, sled, lit, place),
    }
}

/// An engine car or a train car.
fn car(out: &mut Vec<Vertex>, sled: &Sled, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let steel = textures::metal(Metal::Steel);
    let (min, max) = CAR_FRAME;
    let deck = max.y - 0.07;
    car_wheels(out, steel, lit, &place);
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u8, shade: f32| {
        add_box(out, Vec3::from(from), Vec3::from(to), layer, lit.times(shade), &place);
    };
    for x in [-0.9, -0.24, 0.14, 0.8] {
        add([x, 0.46, min.z + 0.08], [x + 0.1, deck, max.z - 0.08], wood, 1.0);
    }
    for (end, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let mut out_to = |x: [f32; 2], y: [f32; 2], from: f32, to: f32, layer: u8, shade: f32| {
            let (from, to) = (side * (max.z + from), side * (max.z + to));
            add([x[0], y[0], from.min(to)], [x[1], y[1], from.max(to)], layer, shade);
        };
        // A beam across, with two buffers, and what it couples with: next to that of the other, or else folded in.
        out_to([min.x + 0.01, max.x - 0.01], [0.35, max.y + 0.01], -0.09, 0.0, wood, 1.0);
        for x in [-0.6, 0.6] {
            out_to([x - 0.05, x + 0.05], [0.43, 0.53], -0.01, 0.15, steel, 0.6);
            out_to([x - 0.12, x + 0.12], [0.36, 0.6], 0.14, 0.19, steel, 0.8);
        }
        let long = if sled.links[end] == Link::Coupled { 0.33 } else { 0.1 };
        let x = if side > 0.0 { [-0.1, 0.0] } else { [0.0, 0.1] };
        out_to(x, [0.4, 0.51], -0.01, long, steel, 0.7);
    }
    for i in 0..15 {
        let z = min.z + 0.07 + i as f32 * 0.224;
        add([min.x + 0.03, deck, z], [max.x - 0.03, max.y, z + 0.21], boards, 1.0);
    }
    // Sides: all around a train car, and around where the driver of an engine car stands.
    let from = if sled.kind.is_engine() { MOTOR.1.z + 0.06 } else { min.z };
    let posts = if sled.kind.is_engine() { vec![from + 0.04, max.z - 0.04] } else { vec![-1.71, -0.57, 0.57, 1.71] };
    for side in [-1.0f32, 1.0] {
        let x = side * (max.x - 0.025);
        let high = (SIDES - max.y + 0.03) / 3.0;
        for i in 0..3 {
            let y = max.y - 0.03 + i as f32 * high;
            add([x - 0.025, y, from], [x + 0.025, y + high - 0.015, max.z], boards, 0.95);
        }
        for &z in &posts {
            add([x - 0.04, 0.48, z - 0.045], [x + 0.04, SIDES + 0.02, z + 0.045], steel, 0.7);
        }
    }
    for side in if sled.kind.is_engine() { vec![1.0f32] } else { vec![-1.0, 1.0] } {
        let z = side * (max.z - 0.03);
        add([min.x + 0.05, max.y - 0.02, z - 0.025], [max.x - 0.05, SIDES - 0.02, z + 0.025], boards, 0.9);
    }
    if sled.kind.is_engine() {
        // What the engine stands on, which shows where it goes.
        for x in [-0.52, 0.4] {
            add([x, max.y - 0.01, MOTOR.0.z + 0.03], [x + 0.12, max.y + 0.015, MOTOR.1.z - 0.03], steel, 0.8);
        }
        // The driver's bench.
        let top = max.y + BENCH;
        add([-0.45, top - 0.07, 1.14], [0.45, top, 1.62], boards, 1.0);
        for x in [-0.4, 0.3] {
            add([x, max.y - 0.005, 1.18], [x + 0.1, top - 0.06, 1.58], wood, 1.0);
        }
    }
}

/// Those of a car, which are round, and its axles.
fn car_wheels(out: &mut Vec<Vertex>, metal: u8, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let high = CAR_WHEEL + 0.01;
    for z in [-CAR_AXLE, CAR_AXLE] {
        let (from, to) = (Vec3::new(-0.39, high - 0.04, z - 0.04), Vec3::new(0.39, high + 0.04, z + 0.04));
        add_box(out, from, to, metal, lit.times(0.7), &place);
        for (x, i) in [-0.31, 0.31].into_iter().flat_map(|x| (0..4).map(move |i| (x, i))) {
            let turn = Quat::from_rotation_x(i as f32 * FRAC_PI_4);
            let half = Vec3::new(0.045 - i as f32 * 0.003, CAR_WHEEL, CAR_WHEEL * (FRAC_PI_4 / 2.0).tan());
            add_box(out, -half, half, metal, lit, |p| place(Vec3::new(x, high, z) + turn * p));
        }
    }
}

/// On two axles that are so far from the middle.
fn wheels(out: &mut Vec<Vertex>, axle: f32, metal: u8, rim: u8, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    for z in [-axle, axle] {
        add_box(out, Vec3::new(-0.38, 0.11, z - 0.025), Vec3::new(0.38, 0.16, z + 0.025), metal, lit, &place);
    }
    // Wheels: two squares, one of them turned, make eight sides.
    for (z, x) in [-axle, axle].into_iter().flat_map(|z| [-0.31, 0.31].map(|x| (z, x))) {
        for (turn, wide) in [(0.0, 0.035), (FRAC_PI_4, 0.03)] {
            let turn = Quat::from_rotation_x(turn);
            let half = Vec3::new(wide, 0.125, 0.125);
            add_box(out, -half, half, rim, lit, |p| place(Vec3::new(x, 0.135, z) + turn * p));
        }
    }
}

fn frame(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let (min, max) = FRAME;
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u8| {
        add_box(out, Vec3::from(from), Vec3::from(to), layer, lit, &place);
    };
    let deck = max.y - 0.07;
    for side in [-1.0, 1.0] {
        let x = side * 0.52;
        let (left, right) = (x - 0.05, x + 0.05);
        // Runners, which curve up at the front, in steps.
        add([left, 0.0, -0.66], [right, 0.08, 0.1], wood);
        add([left, 0.0, 0.1], [right, 0.08, max.z], wood);
        // Each is a bit wider than the last, so that they don't flicker where they overlap.
        add([left - 0.002, 0.05, -0.8], [right + 0.002, 0.14, -0.64], wood);
        add([left - 0.004, 0.12, -0.91], [right + 0.004, 0.225, -0.78], wood);
        add([left - 0.006, 0.21, min.z], [right + 0.006, 0.38, -0.89], wood);
        // Posts.
        for z in [-0.5, 0.05, 0.6] {
            add([left + 0.01, 0.08, z - 0.04], [right - 0.01, deck - 0.01, z + 0.04], wood);
        }
        add([left, deck - 0.06, -0.92], [right, deck, max.z], wood);
    }
    // The bar at the front that the rope is tied to.
    add([-0.5, 0.3, min.z + 0.01], [0.5, 0.36, -0.9], wood);
    // Boards across.
    for i in 0..6 {
        let z = -0.62 + i as f32 * 0.224;
        add([min.x, deck, z], [max.x, max.y, z + 0.2], boards);
    }
}

fn cart(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let metal = textures::metal(Metal::Copper);
    let (min, max) = CART_FRAME;
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u8| {
        add_box(out, Vec3::from(from), Vec3::from(to), layer, lit, &place);
    };
    let deck = max.y - 0.07;
    // Beams along it, and one across at each end.
    for x in [-0.24, 0.16] {
        add([x, 0.2, min.z + 0.07], [x + 0.08, deck, max.z - 0.07], wood);
    }
    for z in [min.z, max.z - 0.08] {
        add([min.x + 0.04, 0.22, z], [max.x - 0.04, max.y + 0.03, z + 0.08], wood);
    }
    for i in 0..4 {
        let z = -0.43 + i as f32 * 0.217;
        add([min.x, deck, z], [max.x, max.y, z + 0.2], boards);
    }
    wheels(out, AXLE, metal, wood, lit, &place);
}

/// It sags a bit.
fn rope(out: &mut Vec<Vertex>, lit: Lit, from: Vec3, to: Vec3) {
    const PIECES: u32 = 8;
    let at = |i: u32| {
        let along = i as f32 / PIECES as f32;
        from.lerp(to, along) - Vec3::Y * 0.5 * along * (1.0 - along)
    };
    for i in 0..PIECES {
        let (a, b) = (at(i), at(i + 1));
        let turn = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z));
        let half = Vec3::new(0.015, 0.015, a.distance(b) / 2.0);
        add_box(out, -half, half, textures::STRAW, lit, |p| (a + b) / 2.0 + turn * p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        for kind in SledKind::ALL {
            let mut sled = Sled::at(Vec3::ZERO, 0.0);
            (sled.kind, sled.links) = (kind, [Link::Coupled, Link::Open]);
            let mut out = Vec::new();
            empty(&mut out, &sled, lit, |p| p);
            for i in 0..kind.holds() {
                crate_boxes(&mut out, lit, |p| sled.crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * sled.crate_size());
            }
            // The deck hides what stands on it from below.
            let (min, max) = sled.frame();
            let deck = flicker::Solid::new(min.with_y(max.y - 0.07), max + Vec3::Y * 0.002);
            assert_eq!(flicker::find(&out, if kind.has_wheels() { vec![deck] } else { vec![] }), [], "{kind:?}");
        }
    }
}
