//! The flames of fires, and the sparks that fly from them.

use crate::light::Level;
use crate::mesh::{FACES, Lit, Vertex, add_box};
use crate::perspective::Viewpoint;
use crate::{friends, hand, held, textures};
use glam::{IVec3, Vec3};
use std::cmp::Reverse;
use taiga_sim::fires::Burns;
use taiga_sim::heat::lets_air_by;
use taiga_sim::noise::hash01;
use taiga_sim::torches::TorchKind;
use taiga_sim::tulikettu::SPARKS_LAST;
use taiga_sim::{Point, Sim, TICK};

/// How far off flames are drawn, in blocks, and sparks.
const SEEN: f32 = 160.0;
const SPARKS_SEEN: f32 = 32.0;
/// How many sparks a fire has in the air, at most, unless it's blown on, and how many seconds they last.
const SPARKS: i32 = 9;
const LAST: f64 = 1.6;

/// How far off the sparks that a tulikettu strikes are drawn, in blocks, and how high they rise before they burn up.
const STRUCK_SEEN: f32 = 96.0;
const STRUCK_RISE: f32 = 2.4;

/// The campfires that have flames.
fn campfires(sim: &Sim, eye: Point, seen: f32) -> impl Iterator<Item = IVec3> {
    let fires = sim.all_fires().filter(|fire| fire.what == Burns::Campfire && fire.is_there);
    fires.map(|fire| fire.pos).filter(move |p| eye.distance(p.as_vec3()) < seen)
}

/// How big the flames of torches are, next to a campfire's, and those of candles next to that.
const TORCH_SIZE: f32 = 0.36;
const HELD_SIZE: f32 = 0.24;
const CANDLE_SIZE: f32 = 0.35;

fn size(kind: TorchKind) -> f32 {
    match kind {
        TorchKind::Torch => 1.0,
        TorchKind::Candle | TorchKind::Tallow => CANDLE_SIZE,
    }
}

/// Flames, in a box.
struct Flame {
    /// Where the corner of the block would be if it were a campfire as small as this.
    corner: Vec3,
    /// How high they are, 0 to 1.
    high: f32,
    /// How big, next to a campfire's.
    size: f32,
    /// How hard bellows blow on them, 0 to 1.
    blown: f32,
    /// Whether they're in the player's hand, where nothing hides them.
    held: bool,
    /// What makes them flicker unlike others, 0 to 255.
    seed: u8,
}

impl Flame {
    fn of_torch(tip: Vec3, high: f32, size: f32, held: bool, seed: u8) -> Self {
        // From inside of the bark.
        let corner = tip - Vec3::new(0.5, 0.3, 0.5) * size;
        Self { corner, high, size, blown: 0.0, held, seed }
    }
}

/// The boxes that flames are in, `t` (0 to 1) of the way from the last tick to this one. The shader draws what's in
/// them.
pub fn paint(sim: &Sim, view: &Viewpoint, t: f32) -> Vec<Vertex> {
    let &Viewpoint { eye, wider, .. } = view;
    let seed = |p: IVec3| (hash01(0xF1A, p.x, p.z) * 255.0) as u8;
    let campfire = |p: IVec3| {
        let (corner, high, blown) = (p.as_vec3(), sim.flames(p), sim.blown(p));
        Flame { corner, high, size: 1.0, blown, held: false, seed: seed(p) }
    };
    let mut flames: Vec<_> = campfires(sim, eye, SEEN).map(campfire).collect();
    for fire in sim.all_fires().filter(|fire| fire.is_there && eye.distance(fire.at) < SEEN) {
        if let Burns::Torch(kind) = fire.what {
            // Not just like those next to it on a table.
            let seed = seed((fire.at.raw() * 4.0).floor().as_ivec3());
            flames.push(Flame::of_torch(fire.at.raw(), fire.flames, TORCH_SIZE * size(kind), false, seed));
        }
    }
    for (tip, kind, high) in friends::torch_tips(sim, view.shows_player, t).filter(|(tip, ..)| tip.distance(eye) < SEEN)
    {
        // The same wherever they're carried.
        flames.push(Flame::of_torch(tip.raw(), high, TORCH_SIZE * held::TORCH_SCALE * size(kind), false, 0));
    }
    // Farthest first, so that nearer ones go on top.
    flames.sort_by_key(|f| Reverse((eye.distance_squared(f.corner) * 16.0) as i32));
    let held = |(tip, kind): (Vec3, TorchKind)| {
        let tip = hand::in_world(sim, eye, tip, wider, t);
        Flame::of_torch(tip, sim.entities.me.inventory.flame(kind), HELD_SIZE * size(kind) * wider, true, 0)
    };
    if view.is_first() {
        flames.extend(hand::torch_tips(sim, t).into_iter().map(held));
    }
    let mut out = Vec::new();
    for flame in flames {
        let [high, size] = [flame.high, flame.size].map(|v| (v * 255.0).ceil() as u8);
        for (face, right, up, _) in FACES {
            out.extend([(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(r, u)| {
                let [x, y, z] = (face + right * r + up * u).to_array().map(|side| u8::from(side > 0));
                let level = [size, if flame.held { 255 } else { 0 }, (flame.blown * 255.0) as u8, flame.seed];
                Vertex { pos: flame.corner.to_array(), tex: [x, y, z, high], level }
            }));
        }
    }
    out
}

/// Where the sparks are, `t` (0 to 1) of the way from the last tick to this one.
pub fn sparks(sim: &Sim, eye: Point, t: f32) -> Vec<Vertex> {
    let time = sim.time + f64::from(t * TICK);
    let mut out = Vec::new();
    for fire in campfires(sim, eye, SPARKS_SEEN) {
        let is_free = |y: &i32| sim.world.at(fire + IVec3::Y * *y).is_some_and(lets_air_by);
        // Not through the roof.
        let top = (1..4).take_while(is_free).count() as f32 + 0.95;
        for i in 0..(SPARKS as f32 * sim.flames(fire) * (1.0 + 2.0 * sim.blown(fire))).round() as i32 {
            let turns = time / LAST + f64::from(i) / f64::from(SPARKS);
            let age = turns.fract() as f32;
            let random = |n: u32| hash01(n, turns.floor() as i32 * SPARKS + i, fire.x * 31 + fire.z);
            let angle = random(0) * std::f32::consts::TAU;
            let out_by = Vec3::new(angle.cos(), 0.0, angle.sin()) * (0.1 + (0.1 + 0.3 * random(1)) * age);
            let sway = 0.06 * age * (age * 9.0 + random(2) * 6.0).sin();
            let pos = Vec3::new(0.5 + sway, 0.3 + (1.0 + 1.4 * random(3)) * age, 0.5 - sway) + out_by;
            if pos.y < top && pos.with_y(0.5).clamp(Vec3::ZERO, Vec3::ONE) == pos.with_y(0.5) {
                // They burn up.
                let half = Vec3::splat(0.016 * (1.0 - age));
                let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
                add_box(&mut out, pos - half, pos + half, textures::EMBERS, lit, |p| fire.as_vec3() + p);
            }
        }
    }
    struck(&mut out, sim, eye, time);
    out
}

/// The sparks that the tail of a tulikettu struck off the snow. They fly up, as if to the sky.
fn struck(out: &mut Vec<Vertex>, sim: &Sim, eye: Point, time: f64) {
    for spark in sim.sparks().iter().filter(|spark| eye.distance(spark.from) < STRUCK_SEEN) {
        let age = (time - spark.since) as f32 / SPARKS_LAST;
        if !(0.0..1.0).contains(&age) {
            continue;
        }
        // None is struck where and when another is.
        let from = spark.from.raw();
        let [x, z] = [from.x, from.z].map(|v| (v * 64.0) as i32);
        let random = |n: u32| hash01(0x7A11 + n, x, z);
        let angle = random(0) * std::f32::consts::TAU;
        let aside = Vec3::new(angle.cos(), 0.0, angle.sin()) * (0.15 + 0.7 * random(1)) * age.sqrt();
        let up = STRUCK_RISE * (0.3 + 0.7 * random(2)) * age;
        let sway = 0.1 * age * (age * 11.0 + random(3) * 6.0).sin();
        let half = Vec3::splat((0.012 + 0.013 * random(4)) * (1.0 - age));
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        let at = aside + Vec3::new(sway, up + 0.05, -sway);
        add_box(out, at - half, at + half, textures::EMBERS, lit, |p| from + p);
    }
}
