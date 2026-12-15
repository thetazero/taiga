//! Sleds, with the crates on them, and the ropes of those that are pulled.

use crate::animals;
use crate::crates;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box, crate_boxes};
use crate::textures;
use glam::{IVec3, Quat, Vec3};
use taiga_sim::sleds::{CRATE_SIZE, FRAME, Puller, Sled};
use taiga_sim::{Block, Point, Sim};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 96.0;
/// Where the rope is tied to the sled, how far to each side if a deer pulls it, and where the player holds it, above
/// their feet.
const TIED: Vec3 = Vec3::new(0.0, 0.34, -0.95);
const APART: f32 = 0.45;
const HELD: f32 = 0.9;

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (n, sled) in sim.sleds.iter().enumerate() {
        let (pos, yaw) = sled.drawn(t);
        if pos.distance(eye) > SEEN {
            continue;
        }
        let pos = pos.raw();
        let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
        let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.5) };
        let turn = Sled::turn(yaw);
        let place = |p: Vec3| pos + turn * p;
        frame(&mut out, lit, place);
        for (i, loaded) in sled.crates.iter().enumerate() {
            let Some(loaded) = loaded else { continue };
            // From the corner of a whole one.
            let on = |p: Vec3| place(Sled::crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * CRATE_SIZE);
            crate_boxes(&mut out, lit, on);
            if let Some(stored) = &loaded.stored {
                crates::fill(&mut out, stored, IVec3::new(n as i32, 0, i as i32), lit, on);
            }
        }
        match sled.pulled {
            Some(Puller::Player(id)) => {
                if let Some(who) = sim.someone(id).filter(|p| !p.is_dead) {
                    let hand = who.player.previous_pos.lerp(who.player.pos, t).near(pos).raw() + Vec3::Y * HELD;
                    rope(&mut out, lit, place(TIED), hand);
                }
            }
            Some(Puller::Animal(id)) => {
                if let Some(deer) = sim.animals.all.iter().find(|a| a.life.id == id && !a.is_dead()) {
                    for (side, to) in [-APART, APART].into_iter().zip(animals::strap(sim, deer, t)) {
                        rope(&mut out, lit, place(TIED + Vec3::X * side), Point::from(to).near(pos).raw());
                    }
                }
            }
            None => {}
        }
    }
    out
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
        let mut out = Vec::new();
        frame(&mut out, lit, |p| p);
        for i in 0..Sled::at(Vec3::ZERO, 0.0).crates.len() {
            crate_boxes(&mut out, lit, |p| Sled::crate_at(i) + (p - Vec3::new(0.5, 0.0, 0.5)) * CRATE_SIZE);
        }
        assert_eq!(flicker::find(&out, vec![]), []);
    }
}
