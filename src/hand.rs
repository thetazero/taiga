//! The player's arms, and what's in their hands.

use crate::bow;
use crate::fishing;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box, torch_boxes};
use crate::models::Model;
use crate::spear;
use crate::textures::{CLOTH, FUR, LINEN, TANNED, WARM_FUR};
use crate::thermal;
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::shape::TORCH_TIP;
use taiga_sim::{Item, LIT_TORCH, Point, Sim, TORCH};

/// Where the hand and the elbow are, as seen from the eye: right, up and back, in blocks.
const HAND: Vec3 = Vec3::new(0.64, -0.47, -0.95);
const ELBOW: Vec3 = Vec3::new(1.0, -1.1, -0.2);

/// How far the hand is raised to throw something, and which way that points then.
const RAISED: Vec3 = Vec3::new(0.0, 0.36, 0.12);
const READY: Vec3 = Vec3::new(-0.3, 0.05, -1.0);

/// Which way a spear points, at rest and as it stabs, how far that goes, and how far behind its tip it's held.
const SPEAR: Vec3 = Vec3::new(-0.3, 0.6, -0.75);
const STAB: Vec3 = Vec3::new(-0.45, 0.2, -1.0);
const STAB_REACH: f32 = 0.4;
pub const SPEAR_GRIP: f32 = 1.15;

/// How far the hand is moved to shoot, how a bow is turned, at rest and then, in degrees around the way it
/// points and then up and left, and how much of the draw that takes.
const SHOOTS: Vec3 = Vec3::new(-0.34, 0.2, -0.05);
const BOW: Vec3 = Vec3::new(-20.0, 10.0, 35.0);
const BOW_DRAWN: Vec3 = Vec3::new(-25.0, 8.0, 10.0);
const BOW_RAISED: f32 = 0.3;

/// Where the hand is to eat, how far it goes to bite, and how far what's in it is turned then, in degrees, back and left.
const MOUTH: Vec3 = Vec3::new(0.06, -0.42, -0.68);
const BITE: Vec3 = Vec3::new(-0.01, 0.035, 0.03);
const TO_MOUTH: (f32, f32) = (30.0, 20.0);

/// Which way a fishing rod points.
const ROD: Vec3 = Vec3::new(-0.3, 0.55, -0.8);

/// How far up its stick a torch is held, and how much smaller it's drawn.
pub const GRIP: f32 = 0.14;
pub const TORCH_SCALE: f32 = 0.7;

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    if !are_seen(sim) {
        return out;
    }
    let eye = sim.eye(t);
    let shade = if sim.world.sees_sky(eye.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(eye.raw()) };
    // How wide the sleeve is, and what it's of.
    let sleeve = match () {
        _ if sim.inventory.wears(Item::FurCoat) => (0.096, WARM_FUR),
        _ if sim.inventory.wears(Item::LeatherCoat) => (0.088, TANNED),
        _ if sim.inventory.wears(Item::LinenShirt) => (0.082, LINEN),
        _ => (0.078, CLOTH),
    };
    // It may have been the last piece.
    let eats = |off_hand: bool, item: Option<Item>| {
        let is_it = sim.hands.eats_from_off_hand == off_hand && item.is_none_or(|item| item.food().is_some());
        if is_it { (sim.hands.at_mouth(t), sim.hands.chew(t)) } else { (0.0, 0.0) }
    };
    let off_hand = sim.inventory.off_hand();
    let eaten = eats(true, off_hand);
    if off_hand.is_some() || eaten.0 > 0.0 {
        paint_arm(&mut out, off_hand, sleeve, lit, Moves { eats: eaten, ..Moves::default() });
        // It's a mirror image, so the corners of faces go around the other way.
        for face in out.chunks_exact_mut(4) {
            face.reverse();
            face.iter_mut().for_each(|vertex| vertex.pos[0] *= -1.0);
        }
    }
    let held = sim.inventory.held();
    let aim = if held == Some(Item::Bow) { sim.hands.draw(t) } else { sim.hands.aim(t) };
    paint_arm(&mut out, held, sleeve, lit, Moves { swing: sim.hands.swing(t), aim, eats: eats(false, held) });
    out
}

fn are_seen(sim: &Sim) -> bool {
    sim.sleep.is_none() && sim.death.is_none() && !sim.player.is_spectating()
}

/// The tips of the burning torches in the player's hands, as seen from the eye.
pub fn torch_tips(sim: &Sim, t: f32) -> Vec<Vec3> {
    let tip = |swing: f32| {
        let (hand, turn) = swung(swing);
        hand + turn * torch_pose() * Vec3::Y * (TORCH_TIP - GRIP) * TORCH_SCALE
    };
    let mut tips = Vec::new();
    if are_seen(sim) {
        if sim.inventory.off_hand() == Some(LIT_TORCH) {
            tips.push(tip(0.0) * Vec3::new(-1.0, 1.0, 1.0));
        }
        if sim.inventory.held() == Some(LIT_TORCH) {
            tips.push(tip(sim.hands.swing(t)));
        }
    }
    tips
}

/// Where in the world something has to be to be seen at `p`, which is as seen from the eye, next to hands. Those look the
/// same at any field of view: the world's is `wider` times as wide.
pub fn in_world(sim: &Sim, eye: Point, p: Vec3, wider: f32, t: f32) -> Vec3 {
    let look = sim.look_direction(t);
    let right = look.cross(Vec3::Y).normalize();
    let up = right.cross(look);
    eye.raw() + (right * p.x + up * p.y) * wider - look * p.z
}

/// The tip of the fishing rod in the player's hand, as seen from the eye.
pub fn rod_tip(sim: &Sim, t: f32) -> Vec3 {
    let (hand, turn) = swung(sim.hands.swing(t));
    hand + turn * rod_pose() * Vec3::Y * fishing::TIP
}

fn rod_pose() -> Mat3 {
    Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, ROD.normalize()))
}

/// Leaning forward and in.
fn torch_pose() -> Mat3 {
    rotate_x(-12.0) * Mat3::from_rotation_z(0.15)
}

/// Where the hand is, and how it's turned, this far into a swing.
fn swung(swing: f32) -> (Vec3, Mat3) {
    // It strikes fast, and is slow to come back.
    let fast = swing.sqrt();
    let struck = (fast * PI).sin();
    let hand = HAND + Vec3::new(-0.26 * struck, 0.14 * (fast * TAU).sin(), -0.1 * (swing * PI).sin());
    (hand, rotate_y(22.0 * struck) * rotate_x(-65.0 * struck))
}

/// What an arm is doing. All are 0 to 1.
#[derive(Clone, Copy, Default)]
struct Moves {
    swing: f32,
    /// How far it's raised to throw what's in hand, or a bow is drawn.
    aim: f32,
    /// How far it's raised to the mouth, and how far that bites.
    eats: (f32, f32),
}

/// The right arm, in a sleeve this wide and of this, and what's in its hand.
fn paint_arm(out: &mut Vec<Vertex>, held: Option<Item>, sleeve: (f32, u8), lit: Lit, moves: Moves) {
    let Moves { swing, aim, eats: (at_mouth, bite) } = moves;
    let (hand, turn) = swung(swing);
    // Slowly at first and at last.
    let at_mouth = at_mouth * at_mouth * (3.0 - 2.0 * at_mouth);
    let hand = hand.lerp(MOUTH + BITE * bite, at_mouth);
    let turn = turn * rotate_y(TO_MOUTH.1 * at_mouth) * rotate_x(TO_MOUTH.0 * at_mouth);
    // A spear goes straight ahead.
    let spear = held.filter(|item| item.is_spear());
    let stab = if spear.is_some() { (swing.sqrt() * PI).sin() } else { 0.0 };
    let hand = if spear.is_some() { HAND + STAB.normalize() * STAB_REACH * stab } else { hand };
    let raised = (aim / BOW_RAISED).min(1.0);
    let hand = hand + if held == Some(Item::Bow) { SHOOTS * raised } else { RAISED * aim };
    let start = out.len();
    let arm = Mat3::from_quat(Quat::from_rotation_arc(Vec3::NEG_Z, (hand - ELBOW).normalize()));
    let mut add = |wide: f32, from: f32, to: f32, layer: u8| {
        let (min, max) = (Vec3::new(-wide, -wide, from), Vec3::new(wide, wide, to));
        add_box(out, min, max, layer, lit, |p| hand + arm * p);
    };
    // A mitten, and a sleeve with a fur cuff. A coat's is wider.
    add(0.068, -0.06, 0.1, FUR[0]);
    add(sleeve.0.max(0.085), 0.1, 0.15, FUR[3]);
    add(sleeve.0, 0.15, 1.2, sleeve.1);
    // The thumb.
    let (min, max) = (Vec3::new(-0.1, -0.01, -0.04), Vec3::new(-0.06, 0.05, 0.06));
    add_box(out, min, max, FUR[0], lit, |p| hand + arm * p);

    for vertex in &mut out[start..] {
        vertex.level[3] = thermal::MITTEN;
    }

    if let Some(TORCH | LIT_TORCH) = held {
        let pose = turn * torch_pose() * TORCH_SCALE;
        torch_boxes(out, held == Some(LIT_TORCH), lit, |p| hand + pose * (p - Vec3::Y * GRIP));
    } else if let Some(spear) = spear {
        let way = SPEAR.normalize().lerp(STAB.normalize(), stab).lerp(READY.normalize(), aim);
        let pose = Quat::from_rotation_arc(Vec3::Y, way.normalize());
        spear::paint(out, lit, spear, |p| hand + pose * (p + Vec3::Y * SPEAR_GRIP));
    } else if held == Some(Item::Bow) {
        let angles = BOW.lerp(BOW_DRAWN, raised);
        let pose = turn * rotate_y(angles.z) * rotate_x(angles.y) * Mat3::from_rotation_z(angles.x.to_radians());
        bow::paint(out, lit, aim, |p| hand + pose * p);
    } else if held == Some(Item::FishingRod) {
        let pose = turn * rod_pose();
        fishing::paint_rod(out, lit, |p| hand + pose * p);
    } else if let Some(item) = held {
        let model = Model::of(item);
        let (pose, scale, at) = match () {
            // On top of the hand.
            _ if !model.is_flat => {
                let scale = 0.26 / model.longest;
                (rotate_x(8.0) * rotate_y(8.0), scale, Vec3::new(-0.03, 0.06 + model.size.y * scale / 2.0, -0.03))
            }
            // By the end of its handle, at the bottom left of the picture, with the blade to the front.
            _ if is_long(item) => {
                let flip = Mat3::from_axis_angle(Vec3::new(1.0, 1.0, 0.0).normalize(), PI);
                let pose = rotate_y(118.0) * Mat3::from_rotation_z(0.25) * flip;
                (pose, 0.62, pose * Vec3::new(0.32, 0.32, 0.0) * 0.62)
            }
            _ => (rotate_y(-20.0), 0.3, Vec3::new(-0.03, 0.15, -0.03)),
        };
        model.paint(out, lit, |p| hand + turn * (at + pose * p * scale));
    }
}

/// Whether it's held by the end of its handle.
pub fn is_long(item: Item) -> bool {
    (item.durability().is_some() && item.worn_in().is_none()) || item == Item::Stick
}

fn rotate_x(degrees: f32) -> Mat3 {
    Mat3::from_rotation_x(degrees.to_radians())
}

fn rotate_y(degrees: f32) -> Mat3 {
    Mat3::from_rotation_y(degrees.to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn what_is_held_is_by_the_eye_past_the_seam() {
        let mut sim = taiga_sim::made::sim(1, 1);
        sim.player.look(0.7, -0.3);
        for x in [0.0, 20_000.0, -40_000.0] {
            let eye = Point::from(Vec3::new(x, 70.0, 20_000.0));
            assert!(in_world(&sim, eye, Vec3::new(0.3, -0.2, -1.0), 1.0, 1.0).distance(eye.raw()) < 1.2, "{x}");
        }
    }

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        let mut items: Vec<_> = taiga_sim::RECIPES.iter().map(|r| Some(r.makes.0)).collect();
        items.push(None);
        for held in items {
            for aim in [0.0, 1.0] {
                for sleeve in [(0.075, crate::textures::CLOTH), (0.1, crate::textures::CLOTH)] {
                    let mut out = Vec::new();
                    paint_arm(&mut out, held, sleeve, lit, Moves { aim, ..Moves::default() });
                    let found = flicker::find_from_above(&out);
                    assert!(found.is_empty(), "{held:?} {aim}: {found:?}");
                }
            }
        }
    }
}
