//! What skeleton miners look like: bones that something pale blue in their ribs holds together, a pickaxe, and on a few an old helmet.
//! Smiths are the same, burnt black, with fire in their ribs, an apron and a hammer.

use crate::light::{Level, Lights};
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures::{self, BONES, BURNT_BONES, CHAR, FUR, MOLTEN, PALE_GLOW};
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4};
use taiga_sim::animals::Kind;
use taiga_sim::dragons::Attack;
use taiga_sim::metal::{Metal, Tool};
use taiga_sim::skeletons::TALL;
use taiga_sim::{Animal, Item, Sim};

/// What burnt smiths have over that: an apron, and what's still hot in them, which shows through cracks.
const APRON: [Bone; 3] = [
    ([-0.2, 0.42, -0.17], [0.2, 0.98, -0.13]),
    ([-0.14, 0.98, -0.17], [0.14, 1.3, -0.13]),
    ([-0.21, 0.86, -0.13], [0.21, 0.94, 0.09]),
];
const CRACKS: [Bone; 4] = [
    ([-0.045, 1.0, 0.075], [0.045, 1.05, 0.085]),
    ([-0.045, 1.13, 0.075], [0.045, 1.18, 0.085]),
    ([-0.045, 1.26, 0.075], [0.045, 1.31, 0.085]),
    ([-0.03, 1.66, -0.156], [0.03, 1.68, -0.14]),
];
/// And its hammer: the handle, the head and its face, which is hot, along the way that it's held.
const HAMMER: [(Bone, u16); 3] = [
    (([-0.025, -0.25, -0.025], [0.025, 0.6, 0.025]), CHAR),
    (([-0.1, 0.55, -0.2], [0.1, 0.75, 0.14]), textures::STEEL),
    (([-0.08, 0.57, 0.14], [0.08, 0.73, 0.17]), MOLTEN),
];

/// What it holds, which looks as it does in a player's hand.
const PICK: Item = Item::Tool(Tool::Pick, Metal::Iron);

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
/// The top of the skull, where there's no helmet over it.
const CROWN: Bone = ([-0.115, 1.74, -0.135], [0.115, TALL, 0.105]);
/// The rim of the helmet that a few still have, and the rest of it.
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
/// Where its right hand is.
const HAND: Vec3 = Vec3::new(-0.26, 0.72, 0.0);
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

/// How far through getting up the glow is where it belongs, 0 to 1, and how long each bone takes to join it.
const LIFTS: f32 = 0.35;
const JOINS: f32 = 0.35;
/// How a long bone lies in the heap.
const FLAT: Quat = Quat::from_xyzw(0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2);

/// For how long a hit shakes its bones, in seconds, how far they come apart at first, in blocks, and how far back it's thrown, in
/// radians.
const SHAKES: f32 = 0.35;
const LOOSENS: f32 = 0.12;
const THROWN: f32 = 0.35;
/// How big the glow is just before it goes out, of what it is at first.
const FAINTEST: f32 = 0.35;

/// How much a hit still shakes it, 0 to 1.
fn shaken(since_hit: f32) -> f32 {
    (1.0 - since_hit / SHAKES).clamp(0.0, 1.0).powi(2)
}

/// How big the glow is with so much of its health left, 0 to 1.
fn glows(health: f32) -> f32 {
    FAINTEST + (1.0 - FAINTEST) * health.clamp(0.0, 1.0)
}

fn smooth(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// How far a bone that belongs this high has come from the heap to its place, 0 to 1, as the skeleton is `up` so far. The lowest
/// go first.
fn joined(height: f32, up: f32) -> f32 {
    let starts = 0.15 + (1.0 - 0.15 - JOINS) * (height / TALL).clamp(0.0, 1.0);
    smooth((up - starts) / JOINS)
}

/// A bone on its way between the heap and where it belongs.
struct Joins {
    lies: Vec3,
    middle: Vec3,
    tumbled: Quat,
    part: f32,
}

impl Joins {
    fn new((min, max): Bone, pose: &dyn Fn(Vec3) -> Vec3, up: f32) -> Self {
        let (min, max) = (Vec3::from(min), Vec3::from(max));
        let still = (min + max) / 2.0;
        // What's on its head comes along with it.
        let of_head = min.y >= SKULL[1].0[1];
        let still = if of_head { (Vec3::from(SKULL[0].0) + Vec3::from(SKULL[0].1)) / 2.0 } else { still };
        // Anywhere around, but the same each time.
        let around = still.dot(Vec3::new(37.0, 91.0, 53.0));
        let lies = Vec3::new(around.sin() * 0.3, 0.1 + 0.08 * (around * 1.7).sin().abs(), (around * 2.3).cos() * 0.3);
        let is_long = !of_head && max.y - min.y > 0.2;
        let tumbled = Quat::from_rotation_y(around) * if is_long { FLAT } else { Quat::IDENTITY };
        Self { lies, middle: pose(still), tumbled, part: joined(still.y, up) }
    }

    fn at(&self, p: Vec3) -> Vec3 {
        if self.part >= 1.0 {
            return p;
        }
        let turned = self.tumbled.slerp(Quat::IDENTITY, self.part);
        self.lies.lerp(self.middle, self.part) + turned * (p - self.middle)
    }
}

pub fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, skeleton: &Animal, t: f32) {
    let mut pos = skeleton.previous_pos.lerp(skeleton.pos, t).raw();
    let shaken = shaken(skeleton.since_hit);
    let is_smith = skeleton.kind == Kind::Smith;
    // What holds it together flares up as it's hit. There's no blood in it to show.
    let lit = Lit {
        shade: 0.9,
        level: lights.at(pos + Vec3::Y).towards(if is_smith { Level::FIRE } else { Level::PALE }, shaken),
    };
    // It gets up from the ground, and falls onto its side.
    let fallen = if skeleton.is_dead() { (skeleton.dead_for / 0.5).min(1.0).powi(2) } else { 0.0 };
    let (roll, side) = (fallen * FRAC_PI_2, skeleton.falls_to());
    let turn = Mat3::from_rotation_y(-skeleton.yaw)
        * Mat3::from_rotation_z(-roll * side)
        * Mat3::from_rotation_x(THROWN * shaken);
    let (size, up) = (skeleton.life.size(skeleton.kind), skeleton.stands / TALL);
    // On top of the snow, with its middle staying over where it stood.
    pos.y += (sim.world.on_snow(pos.into()) - pos.y) * fallen;
    pos += Mat3::from_rotation_y(-skeleton.yaw) * Vec3::NEG_X * side * roll.sin() * TALL / 2.0 * size;
    let place = |p: Vec3| pos + Vec3::Y * 0.12 * fallen + turn * (p * size);
    let glow_at = (Vec3::from(CORE.0) + Vec3::from(CORE.1)) / 2.0;
    // `pose` is where a part is on one that's up, from where it is as it stands still.
    let mut add = |(min, max): Bone, layer: u16, pose: &dyn Fn(Vec3) -> Vec3| {
        let joins = Joins::new((min, max), pose, up);
        let apart = (joins.middle - glow_at).normalize_or_zero() * LOOSENS * shaken;
        add_box(out, min.into(), max.into(), layer, lit, |p| place(joins.at(pose(p)) + apart));
    };
    let still = |p: Vec3| p;
    let iron = textures::metal(Metal::Iron);
    let (bones, glows_as) = if is_smith { (BURNT_BONES, MOLTEN) } else { (BONES, PALE_GLOW) };
    BODY.into_iter().chain(SKULL).for_each(|bone| add(bone, bones, &still));
    if is_smith {
        APRON.into_iter().for_each(|part| add(part, textures::TANNED, &still));
    }
    if skeleton.helmet {
        HELMET.into_iter().for_each(|part| add(part, iron, &still));
        add(LAMP, FUR[4], &still);
    } else {
        add(CROWN, bones, &still);
    }
    // Its eyes and its nose.
    add(HOLES[2], FUR[4], &still);
    if skeleton.is_dead() {
        HOLES[..2].iter().for_each(|&hole| add(hole, FUR[4], &still));
    }

    let pace = skeleton.velocity.with_y(0.0).length();
    let swing = (skeleton.walked * 3.0).sin() * (pace * 0.2).min(0.6);
    let pick = raised(skeleton.attack);
    let mut pick_at = None;
    for side in [-1.0, 1.0] {
        let mirrored = |(min, max): Bone| {
            if side > 0.0 { (min, max) } else { ([-max[0], min[1], min[2]], [-min[0], max[1], max[2]]) }
        };
        let arm = if side < 0.0 { pick } else { -swing };
        for (limb, joint, angle) in [(LEG, HIP, side * swing), (ARM, SHOULDER, arm)] {
            let (swings, joint) = (Mat3::from_rotation_x(angle), Vec3::Y * joint);
            let pose = |p: Vec3| joint + swings * (p - joint);
            limb.into_iter().for_each(|bone| add(mirrored(bone), bones, &pose));
            if side < 0.0 && joint.y == SHOULDER {
                pick_at = Some((joint, swings));
            }
        }
    }
    if let Some((joint, swings)) = pick_at {
        // As players hold one, with the point to the front.
        let ahead = Mat3::from_rotation_x(-FRAC_PI_2);
        let on_its_side = Mat3::from_rotation_y(FRAC_PI_2);
        let held = swings * ahead * on_its_side.transpose() * Mat3::from_rotation_z(FRAC_PI_4) * 0.65;
        let hand = joint + swings * (HAND + Vec3::NEG_Z * 0.3 - joint);
        // It's the last to come.
        let joins = Joins { lies: Vec3::new(0.2, 0.1, -0.3), middle: hand, tumbled: FLAT, part: joined(TALL, up) };
        if is_smith {
            for ((min, max), layer) in HAMMER {
                let lit = if layer == MOLTEN { Lit { shade: 1.0, level: Level::FIRE } } else { lit };
                let at = |p: Vec3| place(joins.at(joint + swings * (HAND - joint + ahead * p)));
                add_box(out, min.into(), max.into(), layer, lit, at);
            }
        } else {
            Model::of(PICK).paint(out, lit, |p| place(joins.at(hand + held * p)));
        }
    }
    if !skeleton.is_dead() {
        let level = if is_smith { Level::FIRE } else { Level::PALE };
        let glow = Lit { shade: 1.0, level };
        // It rises first, and pulls the bones after it.
        let sunk = Vec3::Y * (1.0 - smooth(up / LIFTS)) * (CORE.0[1] - 0.1);
        let big = glows(skeleton.health / skeleton.life.health(skeleton.kind));
        add_box(out, CORE.0.into(), CORE.1.into(), glows_as, glow, |p| place(glow_at + (p - glow_at) * big - sunk));
        for (min, max) in [HOLES[0], HOLES[1]] {
            let joins = Joins::new(SKULL[0], &still, up);
            add_box(out, min.into(), max.into(), glows_as, glow, |p| place(joins.at(p)));
        }
        for crack in CRACKS.into_iter().filter(|_| is_smith) {
            let joins = Joins::new(crack, &still, up);
            add_box(out, crack.0.into(), crack.1.into(), glows_as, glow, |p| place(joins.at(p)));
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

    #[test]
    fn a_hit_shows_for_a_moment_and_the_glow_shows_what_is_left() {
        assert!(shaken(0.0) == 1.0 && shaken(SHAKES) == 0.0 && shaken(f32::MAX) == 0.0);
        assert!(glows(1.0) == 1.0 && glows(0.5) < 0.8 && glows(0.0) > 0.0);
    }

    #[test]
    fn bones_come_from_the_heap_one_by_one_from_the_feet_up() {
        assert!((0..=10).all(|i| joined(0.18 * i as f32, 0.0) == 0.0 && joined(0.18 * i as f32, 1.0) == 1.0));
        assert!(joined(0.0, 0.5) == 1.0 && joined(TALL, 0.5) == 0.0);
        let still = |p: Vec3| p;
        for bone in BODY.into_iter().chain(LEG).chain(ARM).chain(SKULL) {
            let middle = (Vec3::from(bone.0) + Vec3::from(bone.1)) / 2.0;
            assert!(Joins::new(bone, &still, 0.0).at(middle).y < 0.6, "{bone:?} isn't in the heap");
        }
    }
}
