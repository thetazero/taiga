//! Sleds, carts and trains, with what's on them, and the ropes of those that are pulled.

use crate::animals;
use crate::crates;
use crate::light::Lights;
use crate::locomotive;
use crate::mesh::{Lit, Vertex, add_beam, add_box, crate_or_chest};
use crate::textures;
use glam::{Quat, Vec3};
use std::f32::consts::FRAC_PI_4;
use taiga_sim::shape::GAUGE;
use taiga_sim::sleds::{AXLE, BENCH_ON_SLED, CAR_AXLE, CAR_FRAME, CART_FRAME, Puller, SIDES, SledKind};
use taiga_sim::trains::Link;
use taiga_sim::{Block, Metal, Point, Sim, Sled};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 96.0;
/// Where ropes are tied to a sled, from the middle of its front, and to a cart, how far to each side those of the animals
/// next to it are, and those of the ones farther ahead, which go between them, and where the player holds one, above their
/// feet.
const TIED: Vec3 = Vec3::new(0.0, 0.34, 0.05);
const CART_TIED: Vec3 = Vec3::new(0.0, 0.3, -0.54);
const CAR_TIED: Vec3 = Vec3::new(0.0, 0.42, -1.82);
/// How big the wheels of a car are, from their middle.
const CAR_WHEEL: f32 = 0.27;
const APART: f32 = 0.45;
const BETWEEN: f32 = 0.08;
const HELD: f32 = 0.9;

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for sled in &sim.sleds {
        let pos = sled.drawn(t).0;
        if pos.distance(eye) > SEEN {
            continue;
        }
        let pos = pos.raw();
        let lit = Lit::at(sim, lights, pos.floor().as_ivec3(), pos + Vec3::Y * 0.5);
        let turn = sled.turned(t);
        let place = |p: Vec3| pos + turn * p;
        let tied = match sled.kind {
            SledKind::Sled | SledKind::BigSled => TIED + Vec3::Z * sled.frame().0.z,
            SledKind::Cart => CART_TIED,
            SledKind::EngineCar | SledKind::TrainCar => CAR_TIED,
        };
        empty(&mut out, sled, t, lit, place);
        for (i, loaded) in sled.crates.iter().enumerate() {
            let Some(loaded) = loaded else { continue };
            // From the corner of a whole one.
            let on = |p: Vec3| place(sled.crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * sled.crate_size());
            crate_or_chest(&mut out, loaded.block(), lit, on);
            if let Some(stored) = &loaded.stored {
                crates::fill(&mut out, stored, loaded.block().capacity(), lit, on);
            }
        }
        let team = sled.team().count();
        let mut before = 0;
        for who in &sled.ropes {
            match who {
                Puller::Player(id) => {
                    if let Some(who) = sim.someone(*id).filter(|p| !p.is_dead) {
                        let hand = who.player.previous_pos.lerp(who.player.pos, t).near(pos) + Vec3::Y * HELD;
                        rope(&mut out, lit, place(tied), hand);
                    }
                }
                Puller::Animal(id) => {
                    let i = before;
                    before += 1;
                    let Some(animal) = sim.animals.all.iter().find(|a| a.life.id == *id && !a.is_dead()) else {
                        continue;
                    };
                    let straps = animals::strap(sim, animal, t).map(|to| Point::from(to).near(pos));
                    for (side, to) in ends_of_ropes(i, team, straps) {
                        rope(&mut out, lit, place(tied + Vec3::X * side), to);
                    }
                }
            }
        }
    }
    out
}

/// Which ropes go from a sled to the animal that's `i`th in a team of this many, with `straps` on its left and its right: how
/// far aside each is tied to the sled, and where to it goes. One alone has one on each side. Those in pairs have it on the
/// side where the other is, so that it doesn't go through them.
fn ends_of_ropes(i: usize, team: usize, straps: [Vec3; 2]) -> Vec<(f32, Vec3)> {
    if team == 1 {
        return vec![(-APART, straps[0]), (APART, straps[1])];
    }
    let (side, inner) = if i.is_multiple_of(2) { (-1.0, straps[1]) } else { (1.0, straps[0]) };
    vec![(side * if i < 2 { APART } else { BETWEEN }, inner)]
}

/// One without what's on it, but with its engine and its seat.
fn empty(out: &mut Vec<Vertex>, sled: &Sled, t: f32, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    match sled.kind {
        SledKind::Sled | SledKind::BigSled => {
            frame(out, sled, lit, &place);
            if sled.seat {
                bench(out, sled.seat_at(), lit, place);
            }
        }
        SledKind::Cart => cart(out, lit, place),
        SledKind::EngineCar => {
            ends(out, sled.links, lit, &place);
            locomotive::build(out, sled.motor, t, lit, place);
        }
        SledKind::TrainCar => {
            ends(out, sled.links, lit, &place);
            car(out, lit, place);
        }
    }
}

/// What's at both ends of a car: a beam across, with two buffers, and what it couples with, which is next to that of the
/// other, or else folded in.
fn ends(out: &mut Vec<Vertex>, links: [Link; 2], lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let (wood, steel) = (textures::layer(Block::SpruceLog, 0), textures::metal(Metal::Steel));
    let (min, max) = CAR_FRAME;
    for (side, link) in [-1.0f32, 1.0].into_iter().zip(links) {
        let mut out_to = |x: [f32; 2], y: [f32; 2], from: f32, to: f32, layer: u16, shade: f32| {
            let (from, to) = (side * (max.z + from), side * (max.z + to));
            let (from, to) = (Vec3::new(x[0], y[0], from.min(to)), Vec3::new(x[1], y[1], from.max(to)));
            add_box(out, from, to, layer, lit.times(shade), &place);
        };
        out_to([min.x + 0.01, max.x - 0.01], [0.35, max.y + 0.01], -0.09, 0.0, wood, 1.0);
        for x in [-0.6, 0.6] {
            out_to([x - 0.05, x + 0.05], [0.43, 0.53], -0.01, 0.15, steel, 0.6);
            out_to([x - 0.12, x + 0.12], [0.36, 0.6], 0.14, 0.19, steel, 0.8);
        }
        let long = if link == Link::Coupled { 0.33 } else { 0.1 };
        let x = if side > 0.0 { [-0.1, 0.0] } else { [0.0, 0.1] };
        out_to(x, [0.4, 0.51], -0.01, long, steel, 0.7);
    }
}

/// A train car, between its ends.
fn car(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let steel = textures::metal(Metal::Steel);
    let (min, max) = CAR_FRAME;
    let deck = max.y - 0.07;
    car_wheels(out, steel, lit, &place);
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u16, shade: f32| {
        add_box(out, Vec3::from(from), Vec3::from(to), layer, lit.times(shade), &place);
    };
    for x in [-0.9, -0.24, 0.14, 0.8] {
        add([x, 0.46, min.z + 0.08], [x + 0.1, deck, max.z - 0.08], wood, 1.0);
    }
    for i in 0..15 {
        let z = min.z + 0.07 + i as f32 * 0.224;
        add([min.x + 0.03, deck, z], [max.x - 0.03, max.y, z + 0.21], boards, 1.0);
    }
    for side in [-1.0f32, 1.0] {
        let x = side * (max.x - 0.025);
        let high = (SIDES - max.y + 0.03) / 3.0;
        for i in 0..3 {
            let y = max.y - 0.03 + i as f32 * high;
            add([x - 0.025, y, min.z], [x + 0.025, y + high - 0.015, max.z], boards, 0.95);
        }
        for z in [-1.71, -0.57, 0.57, 1.71] {
            add([x - 0.04, 0.48, z - 0.045], [x + 0.04, SIDES + 0.02, z + 0.045], steel, 0.7);
        }
        let z = side * (max.z - 0.03);
        add([min.x + 0.05, max.y - 0.02, z - 0.025], [max.x - 0.05, SIDES - 0.02, z + 0.025], boards, 0.9);
    }
}

/// Those of a train car, which are round, and its axles.
fn car_wheels(out: &mut Vec<Vertex>, metal: u16, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let high = CAR_WHEEL + 0.01;
    for z in [-CAR_AXLE, CAR_AXLE] {
        let (from, to) = (Vec3::new(-0.39, high - 0.04, z - 0.04), Vec3::new(0.39, high + 0.04, z + 0.04));
        add_box(out, from, to, metal, lit.times(0.7), &place);
        for x in [-GAUGE / 2.0, GAUGE / 2.0] {
            wheel(out, CAR_WHEEL, metal, lit, |p| place(Vec3::new(x, high, z) + p));
        }
    }
}

/// One with eight sides, around its middle.
pub fn wheel(out: &mut Vec<Vertex>, radius: f32, metal: u16, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    for i in (0..4).map(|i| i as f32) {
        let turn = Quat::from_rotation_x(i * FRAC_PI_4);
        let half = Vec3::new(0.045 - i * 0.003, radius, radius * (FRAC_PI_4 / 2.0).tan());
        add_box(out, -half, half, metal, lit, |p| place(turn * p));
    }
}

/// On two axles that are so far from the middle.
fn wheels(out: &mut Vec<Vertex>, axle: f32, metal: u16, rim: u16, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    for z in [-axle, axle] {
        add_box(out, Vec3::new(-0.38, 0.11, z - 0.025), Vec3::new(0.38, 0.16, z + 0.025), metal, lit, &place);
    }
    // Wheels: two squares, one of them turned, make eight sides.
    for (z, x) in [-axle, axle].into_iter().flat_map(|z| [-GAUGE / 2.0, GAUGE / 2.0].map(|x| (z, x))) {
        for (turn, wide) in [(0.0, 0.035), (FRAC_PI_4, 0.03)] {
            let turn = Quat::from_rotation_x(turn);
            let half = Vec3::new(wide, 0.125, 0.125);
            add_box(out, -half, half, rim, lit, |p| place(Vec3::new(x, 0.135, z) + turn * p));
        }
    }
}

/// The seat of who drives a team, across all of a sled.
fn bench(out: &mut Vec<Vertex>, at: Vec3, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let Vec3 { x, y, z } = BENCH_ON_SLED;
    let mut add = |from: Vec3, to: Vec3, layer: u16| add_box(out, at + from, at + to, layer, lit, &place);
    add(Vec3::new(-x, y - 0.06, -z), Vec3::new(x, y, z), boards);
    for side in [-1.0, 1.0] {
        let middle = side * (x - 0.1);
        add(Vec3::new(middle - 0.05, 0.0, -z + 0.05), Vec3::new(middle + 0.05, y - 0.06, z - 0.05), wood);
    }
}

fn frame(out: &mut Vec<Vertex>, sled: &Sled, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let (min, max) = sled.frame();
    let front = min.z;
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u16| {
        add_box(out, Vec3::from(from), Vec3::from(to), layer, lit, &place);
    };
    let deck = max.y - 0.07;
    for side in [-1.0, 1.0] {
        let x = side * 0.52;
        let (left, right) = (x - 0.05, x + 0.05);
        // Runners, which curve up at the front, in steps.
        add([left, 0.0, front + 0.34], [right, 0.08, front + 1.1], wood);
        add([left, 0.0, front + 1.1], [right, 0.08, max.z], wood);
        // Each is a bit wider than the last, so that they don't flicker where they overlap.
        add([left - 0.002, 0.05, front + 0.2], [right + 0.002, 0.14, front + 0.36], wood);
        add([left - 0.004, 0.12, front + 0.09], [right + 0.004, 0.225, front + 0.22], wood);
        add([left - 0.006, 0.21, front], [right + 0.006, 0.38, front + 0.11], wood);
        // Posts.
        let posts = if sled.kind == SledKind::BigSled { 5 } else { 3 };
        let apart = (max.z - 0.12 - (front + 0.5)) / (posts - 1) as f32;
        for z in (0..posts).map(|i| front + 0.5 + i as f32 * apart) {
            add([left + 0.01, 0.08, z - 0.04], [right - 0.01, deck - 0.01, z + 0.04], wood);
        }
        add([left, deck - 0.06, front + 0.08], [right, deck, max.z], wood);
    }
    // The bar at the front that the rope is tied to.
    add([-0.5, 0.3, front + 0.01], [0.5, 0.36, front + 0.1], wood);
    // Boards across.
    let boarded = max.z - (front + 0.38);
    for i in 0..(boarded / 0.224).round() as u32 {
        let z = front + 0.38 + i as f32 * 0.224;
        add([min.x, deck, z], [max.x, max.y, z + 0.2], boards);
    }
}

fn cart(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [boards, wood] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let metal = textures::metal(Metal::Copper);
    let (min, max) = CART_FRAME;
    let mut add = |from: [f32; 3], to: [f32; 3], layer: u16| {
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
        add_beam(out, at(i), at(i + 1), 0.015, textures::STRAW, lit, |p| p);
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
            empty(&mut out, &sled, 1.0, lit, |p| p);
            sled.seat = !kind.has_wheels();
            for i in (0..kind.holds()).skip(if sled.seat { 2 } else { 0 }) {
                crate_or_chest(&mut out, Block::Crate, lit, |p| {
                    sled.crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * sled.crate_size()
                });
            }
            // The deck hides what stands on it from below.
            let (min, max) = sled.frame();
            let deck = flicker::Solid::new(min.with_y(max.y - 0.07), max + Vec3::Y * 0.002);
            assert_eq!(flicker::find(&out, if kind.has_wheels() { vec![deck] } else { vec![] }), [], "{kind:?}");
        }
    }
}
