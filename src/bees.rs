//! Bees, on their way between their nest and flowers, or around the player if they're angry.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures;
use glam::{Mat3, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::bees::Hive;
use taiga_sim::noise::{hash01, smoothstep};
use taiga_sim::{Point, Sim, TICK};

/// How far off they're drawn, in blocks.
const SEEN: f32 = 48.0;
/// How many of a nest are seen, and how many when they're angry.
const BEES: i32 = 8;
const ANGRY_BEES: i32 = 12;
/// How long they are, in blocks: bigger than life.
const LENGTH: f32 = 0.13;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Point, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    let head = sim.eye(t);
    let time = sim.time + f64::from(t * TICK);
    for hive in sim.hives.iter().filter(|h| h.middle().distance(eye) < SEEN) {
        let angry = hive.angry > 0.0;
        // They don't follow anyone under water.
        let chases = angry && !sim.world.is_in_water(head);
        let count = if angry { ANGRY_BEES } else { BEES };
        for i in 0..count {
            let at = |time: f64| if chases { chasing(hive, head, i, time) } else { foraging(hive, i, time) };
            let (Some(pos), Some(before)) = (at(time), at(time - 0.05)) else { continue };
            let lit = Lit { shade: 0.95, level: lights.at(pos) };
            let way = pos - before;
            paint_one(&mut out, pos, way.x.atan2(way.z), time + f64::from(i) * 0.13, lit);
        }
    }
    out
}

/// A bit of a wobble, different for each of them.
fn wobble(i: i32, time: f64) -> Vec3 {
    let wave =
        |salt: u32, speed: f64| ((time * speed).rem_euclid(f64::from(TAU)) as f32 + TAU * hash01(salt, i, 0)).sin();
    Vec3::new(wave(1, 3.1), wave(2, 4.3), wave(3, 3.7)) * 0.16
}

/// None while one is in the nest.
fn foraging(hive: &Hive, i: i32, time: f64) -> Option<Vec3> {
    if !hive.out {
        return None;
    }
    let home = hive.middle() + hive.side.as_vec3() * -0.4;
    // A few only fly around it.
    if i % 4 == 0 || hive.blossoms.is_empty() {
        let angle = (time * 1.3).rem_euclid(f64::from(TAU)) as f32 + i as f32;
        // Not through the boards of one that was built.
        let far = if hive.is_built() { 0.85 } else { 0.35 };
        return Some(home.raw() + Vec3::new(angle.cos(), 0.0, angle.sin()) * far + wobble(i, time));
    }
    let takes = 16.0 + 8.0 * f64::from(hash01(0xB, i, hive.place.x));
    let trips = time / takes + f64::from(hash01(0xC, i, hive.place.z));
    let (trip, along) = (trips.floor() as i32, trips.fract() as f32);
    let nth = (hash01(0xD + i as u32, trip, hive.place.x) * hive.blossoms.len() as f32) as usize;
    let flower = hive.blossoms.get(nth)?.as_vec3() + Vec3::new(0.5, 0.9, 0.5);
    let away = smoothstep(0.0, 0.3, along) - smoothstep(0.65, 0.95, along);
    if along > 0.95 {
        return None;
    }
    Some(home.lerp(flower, away).raw() + Vec3::Y * (away * PI).sin() * 1.2 + wobble(i, time) * (along * 10.0).min(1.0))
}

/// Around someone's head.
fn chasing(hive: &Hive, head: Point, i: i32, time: f64) -> Option<Vec3> {
    let random = |salt: u32| hash01(salt, i, 0xA);
    let speed = 2.0 + 2.5 * f64::from(random(1));
    let angle = (time * speed).rem_euclid(f64::from(TAU)) as f32 + TAU * random(2);
    let far = 0.8 + 0.9 * random(3);
    let around = head + Vec3::new(angle.cos() * far, random(4) * 0.9 - 0.6, angle.sin() * far) + wobble(i, time * 2.0);
    (hive.middle().distance(head) < 16.0).then_some(around.raw())
}

fn paint_one(out: &mut Vec<Vertex>, pos: Vec3, yaw: f32, time: f64, lit: Lit) {
    let turn = Mat3::from_rotation_y(yaw);
    let place = |p: Vec3| pos + turn * p * LENGTH;
    // From the tail to the head.
    for (n, layer) in [textures::BEE[0], textures::BEE[1], textures::BEE[0], textures::BEE[1]].into_iter().enumerate() {
        let (from, thick) = (n as f32 * 0.25 - 0.5, [0.22, 0.3, 0.3, 0.2][n]);
        add_box(out, Vec3::new(-thick, -thick, from), Vec3::new(thick, thick, from + 0.25), layer, lit, place);
    }
    let up = 0.35 + 0.25 * (time * 60.0).sin() as f32;
    for side in [-1.0, 1.0] {
        let (a, b) = (Vec3::new(side * 0.15, up, -0.2), Vec3::new(side * 0.75, up + 0.06, 0.2));
        add_box(out, a.min(b), a.max(b), textures::BEE[2], lit, place);
    }
}
