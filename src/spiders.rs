//! What cave spiders look like, and the webs that they shoot. Like dragons, they're made of parts that bend: eight legs, which
//! reach to whatever they hold on to.

use crate::animals::redness;
use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, SPIDER};
use glam::{Affine3A, Quat, Vec3};
use std::f32::consts::TAU;
use taiga_sim::dragons::Bolt;
use taiga_sim::{Animal, Block, Sim, TICK};

const SHELL: u16 = SPIDER[0];
const LEG: u16 = SPIDER[1];
const FANG: u16 = SPIDER[2];

/// All of these are in sixteenths of a block. How high its middle is over what it holds on to, and how long the parts of its
/// legs are.
const HIGH: f32 = 6.0;
const THIGH: f32 = 8.5;
const SHIN: f32 = 13.0;
/// How far back each pair of legs starts and points, in radians, from the front.
const PAIRS: [(f32, f32); 4] = [(-3.4, -0.95), (-1.6, -0.35), (0.2, 0.25), (2.0, 0.85)];
/// How many times its legs go around for each block that it walks.
const STRIDES: f32 = 1.4;

/// Seconds that a dying one takes to curl up, and to shrink away at last.
const CURLS: f32 = 0.7;
const SHRINKS: f32 = 0.4;

struct Parts<'a> {
    out: &'a mut Vec<Vertex>,
    lit: Lit,
}

impl Parts<'_> {
    fn add(&mut self, at: Affine3A, min: [f32; 3], max: [f32; 3], layer: u16) {
        add_box(self.out, Vec3::from(min) / 16.0, Vec3::from(max) / 16.0, layer, self.lit, |p| {
            at.transform_point3(p * 16.0)
        });
    }

    /// Its middle is at zero, and it faces along -z. There's nothing where its eyes would be.
    fn body(&mut self, at: Affine3A) {
        self.add(at, [-3.2, -1.8, -5.4], [3.2, 2.0, 1.2], SHELL);
        // Its head is a bit lower.
        self.add(at, [-2.3, -2.2, -8.2], [2.3, 0.9, -5.2], SHELL);
        for side in [-1.0f32, 1.0] {
            let (a, b) = (side * 0.5, side * 1.9);
            self.add(at, [a.min(b), -4.6, -8.6], [a.max(b), -1.4, -7.4], LEG);
            let (a, b) = (side * 0.8, side * 1.5);
            self.add(at, [a.min(b), -6.2, -8.4], [a.max(b), -4.5, -7.7], FANG);
            // Feelers, as it can't see.
            let (a, b) = (side * 2.4, side * 3.3);
            self.add(at, [a.min(b), -3.4, -11.4], [a.max(b), -2.4, -6.4], LEG);
        }
        // The waist, and what it spins from, tilted up.
        self.add(at, [-1.2, -0.8, 1.0], [1.2, 0.9, 2.8], LEG);
        let back = at * Affine3A::from_translation(Vec3::new(0.0, 0.6, 2.2)) * Affine3A::from_rotation_x(-0.22);
        self.add(back, [-4.0, -2.8, 0.2], [4.0, 3.6, 10.4], SHELL);
        self.add(back, [-5.0, -1.9, 1.6], [5.0, 2.7, 8.8], SHELL);
        self.add(back, [-3.0, -2.0, 1.4], [3.0, 4.5, 8.0], SHELL);
        self.add(back, [-1.1, -1.7, 10.2], [1.1, 0.5, 12.0], LEG);
    }

    /// `curled` is how far it's curled up, 0 to 1.
    fn legs(&mut self, at: Affine3A, walked: f32, swings: f32, curled: f32) {
        for (side, i) in [-1.0f32, 1.0].into_iter().flat_map(|side| (0..4).map(move |i| (side, i))) {
            let (z, back) = PAIRS[i];
            // Every other one is off the ground at once.
            let turn = walked * STRIDES * TAU + if (i % 2 == 0) == (side > 0.0) { 0.0 } else { TAU / 2.0 };
            let (swing, lift) = (turn.sin() * 0.32 * swings, turn.cos().max(0.0) * 0.3 * swings);
            let up = 0.62 + lift + 0.5 * curled;
            // So that its foot gets down to what it's on.
            let reaches = (HIGH + THIGH * 0.62f32.sin()) / SHIN;
            let down = reaches.min(1.0).asin() - lift + 1.5 * curled;
            let hip = at
                * Affine3A::from_translation(Vec3::new(side * 2.6, 0.0, z))
                * Affine3A::from_rotation_y(-side * (back + swing));
            let thigh = hip * Affine3A::from_rotation_z(side * up);
            let mut along = |at: Affine3A, long: f32, thick: f32| {
                let (a, b) = (-side * 0.4, side * long);
                self.add(at, [a.min(b), -thick, -thick], [a.max(b), thick, thick], LEG);
            };
            along(thigh, THIGH, 0.85);
            let knee = thigh * Affine3A::from_translation(Vec3::X * side * THIGH);
            along(knee * Affine3A::from_rotation_z(-side * (up + down)), SHIN, 0.6);
        }
    }
}

/// One that stands still, from its feet up, for a picture.
pub fn standing() -> Vec<Vertex> {
    let mut out = Vec::new();
    let mut parts = Parts { out: &mut out, lit: Lit { shade: 1.0, level: Level::OUTDOORS } };
    let place = Affine3A::from_scale(Vec3::splat(1.0 / 16.0)) * Affine3A::from_translation(Vec3::Y * HIGH);
    parts.body(place);
    parts.legs(place, 0.0, 0.0, 0.0);
    out
}

pub fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, spider: &Animal, t: f32) {
    let start = out.len();
    let up = spider.crawl.up.normalize_or(Vec3::Y);
    let half = spider.size().1 / 2.0;
    let dead_for = if spider.is_dead() { (spider.dead_for - TICK * (1.0 - t)).max(0.0) } else { 0.0 };
    let curled = (dead_for / CURLS).min(1.0);
    let middle = spider.previous_pos.lerp(spider.pos, t).raw() + Vec3::Y * half;
    // How far its middle is from what it holds on to: less along a wall, as it's wider than high.
    let off = up.abs().dot(spider.off_wall());
    // A dead one lies on its back.
    let turn = spider.clings_as() * Quat::from_rotation_z(curled * TAU / 2.0);
    let size = spider.life.size(spider.kind);
    let rises = mix(HIGH, 4.6, curled) / 16.0 * size;
    let foot = if spider.is_dead() { middle - Vec3::Y * half } else { middle - up * off };
    let pos = foot + if spider.is_dead() { Vec3::Y * rises } else { up * rises };
    let shade = if sim.world.sees_sky(middle.floor().as_ivec3()) { 1.0 } else { 0.72 };
    let lit = Lit { shade, level: lights.at(middle) };
    let place =
        Affine3A::from_translation(pos) * Affine3A::from_quat(turn) * Affine3A::from_scale(Vec3::splat(size / 16.0));
    let swings = (spider.velocity.length() / 2.0).min(1.0) * (1.0 - curled);
    let mut parts = Parts { out, lit };
    parts.body(place);
    parts.legs(place, spider.walked, swings, curled);
    let red = (redness(spider).clamp(0.0, 1.0) * 255.0) as u8;
    let left = if spider.is_dead() { (spider.gone_in() / SHRINKS).clamp(0.0, 1.0) } else { 1.0 };
    for vertex in &mut out[start..] {
        vertex.level[2] = red;
        if left < 1.0 {
            vertex.pos = foot.lerp(vertex.pos.into(), left).to_array();
        }
    }
}

fn mix(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// A web on its way: a clump of threads that comes apart.
pub fn paint_web(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, web: &Bolt, t: f32) {
    let pos = web.previous_pos.lerp(web.pos, t).raw();
    let lit = Lit { shade: 1.0, level: lights.at(pos) };
    let spins = ((sim.time + f64::from(TICK * t)) % 1000.0) as f32 * 7.0;
    let way = Quat::from_rotation_arc(Vec3::NEG_Z, web.velocity.normalize_or(Vec3::NEG_Z));
    let layer = textures::layer(Block::SpiderEggs, 0);
    for i in 0..6 {
        let turn = way * Quat::from_rotation_z(spins + i as f32 * TAU / 6.0) * Quat::from_rotation_x(0.5);
        let half = Vec3::new(0.02, 0.02, web.size * (1.0 - 0.08 * i as f32));
        add_box(out, -half, half, layer, lit, |p| pos + turn * p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;
    use taiga_sim::spiders;

    /// How far the part of one that gets the farthest is from its middle, down to what it holds on to, for each way up.
    fn reach(up: Vec3) -> f32 {
        let mut sim = Sim::new(1, 1);
        let p = IVec3::new(0, 90, 0);
        sim.world.prepare(0, 0);
        sim.world.set(p - up.as_ivec3(), Block::Stone);
        let spider = spiders::put_at(&sim.world, p, up, Default::default());
        assert_eq!(spider.crawl.up, up);
        let mut out = Vec::new();
        paint_one(&mut out, &sim, &Lights::default(), &spider, 1.0);
        let middle = p.as_vec3() + 0.5;
        out.iter().map(|v| (Vec3::from(v.pos) - middle).dot(-up)).fold(f32::MIN, f32::max)
    }

    #[test]
    fn its_feet_are_on_floors_walls_and_ceilings() {
        for up in [Vec3::Y, Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z] {
            assert!((reach(up) - 0.5).abs() < 0.08, "{up}: {}", reach(up));
        }
    }
}
