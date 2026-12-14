//! The other players: what they look like, doing what they do. And the player, as they see themselves in bed.

use crate::figure::{self, Limb};
use crate::hand::{self, GRIP, SPEAR_GRIP, TORCH_SCALE};
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, torch_boxes};
use crate::models::Model;
use crate::{bow, fishing, spear, thermal};
use glam::{IVec3, Mat3, Quat, Vec3, Vec4};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use taiga_sim::shape::TORCH_TIP;
use taiga_sim::{Item, LIT_TORCH, Sim, Someone, TICK, TORCH};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 200.0;
/// How many torches in hands give light at once. The shader knows this too.
pub const TORCHES: usize = 4;

/// What limbs turn around, above the feet, in blocks, and how far from the middle hands are.
const HIPS: f32 = 0.76;
const SHOULDERS: f32 = 1.27;
const NECK: f32 = 1.38;
const HANDS: (f32, f32) = (0.385, 0.75);
/// How far the middle of the head is above the feet.
const FACE: f32 = 1.55;
/// How much lower the hips of someone who crouches are, in blocks, how far back they are, and how far they lean forward, in
/// radians. Even a hat fits under what's 1.5 blocks up.
const SQUATS: f32 = 0.28;
const BACK: f32 = 0.16;
const LEANS: f32 = 0.6;
/// How far over the bottom of a bed the back of someone in it is.
const LIES: f32 = 0.5;

/// How fast legs go back and forth, in radians per second, how far, in radians, and how fast one walks to do that.
const STRIDES: f32 = 9.0;
const STRIDE: f32 = 0.7;
const WALKS: f32 = 4.0;

/// How far arms are raised, in radians, to hold something, and to hold up a torch, to strike, to throw, to shoot, to eat and to pull.
const HOLDS: f32 = 0.6;
const HOLDS_UP: f32 = 1.25;
const STRIKES: f32 = 1.4;
const THROWS: f32 = 2.6;
const SHOOTS: f32 = 1.5;
const EATS: f32 = 2.1;

/// Where someone's limbs are.
struct Pose {
    /// Where the feet would be if they stood up straight, and how they're turned. They face z before that.
    pos: Vec3,
    turn: Mat3,
    /// How far up the head is turned, in radians.
    looks: f32,
    /// How far forward limbs are raised, right and left.
    arms: [f32; 2],
    legs: [f32; 2],
    /// How far down they are in a crouch, 0 to 1.
    crouched: f32,
}

impl Pose {
    /// `t` (0 to 1) of the way from the last tick to this one.
    fn of(sim: &Sim, who: &Someone, t: f32) -> Self {
        if let Some(sleep) = who.sleep {
            return Self::in_bed(sleep.head, sleep.way);
        }
        let (player, hands) = (who.player, who.hands);
        let speed = (player.pos - player.previous_pos).with_y(0.0).length() / TICK;
        let goes = if player.seated { 0.0 } else { (speed / WALKS).min(1.3) };
        let stride = ((sim.time + f64::from(t * TICK)) % 1000.0) as f32 * STRIDES;
        let swings = stride.sin() * STRIDE * goes;
        let eats = hands.at_mouth(t) * (EATS + 0.15 * hands.chew(t));
        let holds = |item: Option<Item>| match item {
            Some(TORCH | LIT_TORCH) => HOLDS_UP,
            Some(_) => HOLDS,
            None => 0.0,
        };
        let strikes = (hands.swing(t).sqrt() * PI).sin() * STRIKES;
        let (aim, draw) = match who.inventory.held() {
            Some(Item::Bow) => (0.0, (hands.draw(t) * 4.0).min(1.0)),
            _ => (hands.aim(t), 0.0),
        };
        let rest = |side: f32, item| swings * side * if item == None { 0.7 } else { 0.3 } + holds(item);
        let mut arms = [
            mix(mix(rest(-1.0, who.inventory.held()), THROWS, aim), SHOOTS, draw) + strikes,
            mix(rest(1.0, who.inventory.off_hand()), SHOOTS, draw * 0.9),
        ];
        let eating = &mut arms[usize::from(hands.eats_from_off_hand)];
        *eating = eating.max(eats);
        let mut pos = player.previous_pos.lerp(player.pos, t);
        let mut legs = [swings, -swings];
        if player.seated {
            // On the seat, with the legs along the bottom.
            pos.y -= HIPS - 0.42;
            legs = [1.45; 2];
        }
        // It's the way that legs go, even when looking straight up.
        let turn = Mat3::from_rotation_y(PI - player.facing(t));
        Self { pos, turn, looks: player.pitch, arms, legs, crouched: player.crouched }
    }

    /// On their back in the bed with this head, which is that way from its foot, with their own on the pillow.
    fn in_bed(head: IVec3, way: IVec3) -> Self {
        let way = way.as_vec3();
        let head = head.as_vec3() + Vec3::new(0.5, LIES, 0.5);
        let turn = Mat3::from_cols(way.cross(Vec3::Y), way, Vec3::Y);
        Self { pos: head - way * FACE, turn, looks: 0.0, arms: [0.0; 2], legs: [0.0; 2], crouched: 0.0 }
    }

    /// Where a point of a limb is in the world.
    fn place(&self, limb: Limb, p: Vec3) -> Vec3 {
        let (joint, up) = match limb {
            Limb::Body => (HIPS, -LEANS * self.crouched),
            Limb::Head => (NECK, self.looks * 0.8),
            Limb::RightArm => (SHOULDERS, self.arms[0]),
            Limb::LeftArm => (SHOULDERS, self.arms[1]),
            Limb::RightLeg => (HIPS, self.legs[0]),
            Limb::LeftLeg => (HIPS, self.legs[1]),
        };
        // Legs have no knees, so they get shorter instead.
        let is_leg = matches!(limb, Limb::RightLeg | Limb::LeftLeg);
        let short = if is_leg { 1.0 - SQUATS / HIPS * self.crouched } else { 1.0 };
        let hips = Vec3::new(0.0, HIPS - SQUATS * self.crouched, -BACK * self.crouched);
        let at = hips + Mat3::from_rotation_x(LEANS * self.crouched) * Vec3::Y * (joint - HIPS);
        let from_joint = (p - Vec3::Y * joint) * Vec3::new(1.0, short, 1.0);
        self.pos + self.turn * (at + Mat3::from_rotation_x(-up) * from_joint)
    }

    /// Where a hand is, and how what's in it is turned: up is y, and forward is -z.
    fn hand(&self, is_left: bool) -> (Vec3, Mat3) {
        let (limb, side) = if is_left { (Limb::LeftArm, 1.0) } else { (Limb::RightArm, -1.0) };
        let raised = Mat3::from_rotation_x(-self.arms[usize::from(is_left)]);
        // Straight across the arm.
        let across = Mat3::from_cols(Vec3::NEG_X, Vec3::Z, Vec3::Y);
        (self.place(limb, Vec3::new(side * HANDS.0, HANDS.1, 0.0)), self.turn * raised * across)
    }

    /// Where the tip of a torch in a hand is.
    fn torch_tip(&self, is_left: bool) -> Vec3 {
        let (hand, turn) = self.hand(is_left);
        hand + turn * Vec3::Y * (TORCH_TIP - GRIP) * TORCH_SCALE
    }
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

fn seen(sim: &Sim) -> impl Iterator<Item = Someone<'_>> {
    sim.others().filter(|p| !p.is_dead && !p.player.is_spectating())
}

/// All of them, and the player if they're in bed, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for who in seen(sim).filter(|p| p.player.pos.distance(eye) < SEEN) {
        paint_one(&mut out, sim, lights, &who, false, t);
    }
    if let Some(me) = sim.someone(sim.id).filter(|me| me.sleep.is_some() && !me.is_dead) {
        paint_one(&mut out, sim, lights, &me, true, t);
    }
    out
}

/// `is_me` is whether it's the player, who's looking out of their own head.
fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, who: &Someone, is_me: bool, t: f32) {
    let pose = Pose::of(sim, who, t);
    let middle = pose.pos + pose.turn * Vec3::Y * HIPS;
    let shade = if sim.world.sees_sky(middle.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(middle) };
    let start = out.len();
    if is_me {
        figure::paint_body(out, who.inventory, lit, |limb, p| pose.place(limb, p));
    } else {
        figure::paint(out, who.inventory, lit, |limb, p| pose.place(limb, p));
    }
    // They're closed in sleep.
    if who.sleep.is_none() {
        // Just in front of the face, or they'd flicker.
        figure::paint_eyes(out, lit, |p| pose.place(Limb::Head, p + Vec3::Z * 0.005));
    }
    for vertex in &mut out[start..] {
        let is_bare = vertex.tex[2] == crate::textures::FACE;
        vertex.level[3] = if is_bare { thermal::BODY } else { thermal::MITTEN };
    }
    if who.sleep.is_none() {
        paint_held(out, who, &pose, false, lit, t);
        paint_held(out, who, &pose, true, lit, t);
    }
}

/// What's in a hand.
fn paint_held(out: &mut Vec<Vertex>, who: &Someone, pose: &Pose, is_left: bool, lit: Lit, t: f32) {
    let held = if is_left { who.inventory.off_hand() } else { who.inventory.held() };
    let Some(item) = held else { return };
    let (hand, turn) = pose.hand(is_left);
    if [TORCH, LIT_TORCH].contains(&item) {
        let place = |p: Vec3| hand + turn * (p - Vec3::Y * GRIP) * TORCH_SCALE;
        torch_boxes(out, item == LIT_TORCH, lit, place);
    } else if item.is_spear() {
        // It goes straight ahead as it's thrown, or stabs.
        let (aim, swing) = if is_left { (0.0, 0.0) } else { (who.hands.aim(t), who.hands.swing(t)) };
        let ahead = aim.max((swing.sqrt() * PI).sin());
        let way = (turn * Vec3::Y).lerp(pose.turn * Vec3::Z, ahead);
        let points = Quat::from_rotation_arc(Vec3::Y, way.normalize_or(Vec3::Y));
        spear::paint(out, lit, item, |p| hand + points * (p + Vec3::Y * SPEAR_GRIP));
    } else if item == Item::Bow {
        let ahead = pose.turn * Mat3::from_rotation_y(PI);
        let drawn = if is_left { 0.0 } else { who.hands.draw(t) };
        bow::paint(out, lit, drawn, |p| hand + ahead * p);
    } else if item == Item::FishingRod {
        fishing::paint_rod(out, lit, |p| hand + turn * p);
    } else {
        let model = Model::of(item);
        let (how, scale, at) = match () {
            _ if !model.is_flat => {
                let scale = 0.3 / model.longest;
                (Mat3::IDENTITY, scale, Vec3::new(0.0, 0.07 + model.size.y * scale / 2.0, -0.05))
            }
            // By the end of its handle, which is at the bottom left of the picture.
            _ if hand::is_long(item) => {
                (Mat3::from_rotation_y(FRAC_PI_2) * Mat3::from_rotation_z(FRAC_PI_4), 0.65, Vec3::Y * 0.3)
            }
            _ => (Mat3::from_rotation_y(FRAC_PI_2), 0.35, Vec3::Y * 0.18),
        };
        model.paint(out, lit, |p| hand + turn * (at + how * p * scale));
    }
}

/// The tips of the burning torches in their hands, and how high the flames are.
pub fn torch_tips(sim: &Sim, t: f32) -> impl Iterator<Item = (Vec3, f32)> {
    seen(sim).filter(|p| p.sleep.is_none()).flat_map(move |who| {
        let (pose, high) = (Pose::of(sim, &who, t), who.inventory.flame());
        let hands = [who.inventory.held(), who.inventory.off_hand()];
        let burning = [false, true].into_iter().zip(hands).filter(|(_, item)| *item == Some(LIT_TORCH));
        burning.map(|(is_left, _)| (pose.torch_tip(is_left), high)).collect::<Vec<_>>()
    })
}

/// Where the nearest torches in hands are, from the eye, and how bright. The player's own is first, if they're `playing`.
pub fn torches(sim: &Sim, eye: Vec3, playing: bool, t: f32) -> [Vec4; TORCHES] {
    let mut torches = [Vec4::ZERO; TORCHES];
    torches[0].w = if playing { sim.held_flame() } else { 0.0 };
    let mut others: Vec<_> = torch_tips(sim, t).map(|(tip, high)| (tip - eye).extend(high)).collect();
    others.sort_by(|a, b| a.truncate().length().total_cmp(&b.truncate().length()));
    for (torch, other) in torches[1..].iter_mut().zip(others) {
        *torch = other;
    }
    torches
}

/// Their fishing lines.
pub fn lines(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for who in seen(sim) {
        if let Some(line) = who.line {
            let (hand, turn) = Pose::of(sim, &who, t).hand(false);
            out.extend(fishing::paint_line(sim, lights, line, hand + turn * Vec3::Y * fishing::TIP, t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::Level;
    use taiga_sim::{CLOTHES, FUR_CLOTHES, Inventory, sleep_eye};

    #[test]
    fn ones_own_body_in_bed_is_below_the_eye_and_toward_the_foot() {
        let head = IVec3::new(3, 70, -5);
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        for way in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            for set in [None, Some(CLOTHES), Some(FUR_CLOTHES)] {
                let mut inventory = Inventory::default();
                for item in set.into_iter().flatten() {
                    inventory.add(item, 1);
                    inventory.send_across(0);
                }
                let (pose, mut out) = (Pose::in_bed(head, way), Vec::new());
                figure::paint_body(&mut out, &inventory, lit, |limb, p| pose.place(limb, p));
                assert!(!out.is_empty());
                for vertex in out {
                    let from_eye = Vec3::from(vertex.pos) - sleep_eye(head);
                    assert!(from_eye.y < 0.0 && from_eye.dot(way.as_vec3()) < -0.1, "{way} {set:?}: {from_eye}");
                }
            }
        }
    }
}
