//! The player's arms, and what's in their hands.

use crate::bow;
use crate::climbing;
use crate::figure;
use crate::fishing;
use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box, torch_boxes};
use crate::models::Model;
use crate::spear;
use crate::textures::{CLOTH, FUR, TANNED, WARM_FUR};
use crate::thermal;
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::torches::TorchKind;
use taiga_sim::{Item, Point, Sim};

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

/// How high over their feet a climber's hands get as they see them, which is on a rung, and how far from the eye they're
/// drawn at least.
const CLIMBS_UP: f32 = 1.9;
const CLIMBS_AWAY: f32 = 0.6;
/// How far from the middle of the ladder they are, in blocks, which is less than others see, or they'd be out of view.
const CLIMBS_APART: f32 = 0.13;
/// How far up and down from the middle of the view they get at most, for each block away.
const IN_VIEW: f32 = 0.6;
/// Where an empty off-hand comes up from, next to where it would hold something.
const DOWN: Vec3 = Vec3::new(0.0, -0.7, 0.0);
/// How far hands that hold something go on a ladder, next to empty ones.
const SWAYS: f32 = 0.3;

/// How far up its stick a torch is held, or a candle.
pub fn grip_of(kind: TorchKind) -> f32 {
    match kind {
        TorchKind::Torch => 0.14,
        TorchKind::Candle | TorchKind::Tallow => 0.04,
    }
}

/// How much smaller they're drawn.
pub const TORCH_SCALE: f32 = 0.7;

/// How far a hand is out, 0 to 1, this far through a swing: quickly out, and slowly back.
pub fn struck(swing: f32) -> f32 {
    (swing.sqrt() * PI).sin()
}

/// `t` (0 to 1) of the way from the last tick to this one. `wider` is as in `in_world`.
pub fn paint(sim: &Sim, lights: &Lights, wider: f32, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    if !are_seen(sim) {
        return out;
    }
    let eye = sim.eye(t);
    let lit = Lit::at(sim, lights, eye.floor().as_ivec3(), eye.raw());
    // How wide the sleeve is, and what it's of.
    let sleeve = match figure::worn(&sim.inventory, 1) {
        Some(WARM_FUR) => (0.096, WARM_FUR),
        Some(TANNED) => (0.088, TANNED),
        Some(worn) => (0.082, worn),
        None => (0.078, CLOTH),
    };
    // It may have been the last piece.
    let eats = |off_hand: bool, item: Option<Item>| {
        let is_it = sim.hands.eats_from_off_hand == off_hand && item.is_none_or(|item| item.food().is_some());
        if is_it { (sim.hands.at_mouth(t), sim.hands.chew(t)) } else { (0.0, 0.0) }
    };
    let off_hand = sim.inventory.off_hand();
    let eaten = eats(true, off_hand);
    let climbs = grip(sim, true, wider, t);
    if off_hand.is_some() || eaten.0 > 0.0 || climbs.is_some() {
        let (sways, rests) = (sways(sim, true, t), if off_hand.is_some() { Vec3::ZERO } else { DOWN });
        paint_arm(
            &mut out,
            off_hand,
            sleeve,
            lit,
            Moves { swing: sim.hands.off_hand_swing(t), eats: eaten, climbs, sways: sways + rests, ..Moves::default() },
        );
        // It's a mirror image, so the corners of faces go around the other way.
        for face in out.chunks_exact_mut(4) {
            face.reverse();
            face.iter_mut().for_each(|vertex| vertex.pos[0] *= -1.0);
        }
    }
    let held = sim.inventory.held();
    let aim = if held == Some(Item::Bow) { sim.hands.draw(t) } else { sim.hands.aim(t) };
    let (climbs, sways) = (grip(sim, false, wider, t), sways(sim, false, t));
    let moves = Moves { swing: sim.hands.swing(t), aim, eats: eats(false, held), climbs, sways };
    paint_arm(&mut out, held, sleeve, lit, moves);
    out
}

/// Where an empty hand holds on to a ladder, in front of the rung that's seen there, and how far it does, 0 to 1. The left
/// one is a mirror image. Those who look away from the ladder don't see it.
fn grip(sim: &Sim, is_left: bool, wider: f32, t: f32) -> Option<(Vec3, f32)> {
    let holds = if is_left { sim.inventory.off_hand() } else { sim.inventory.held() };
    let hold = sim.player.hold.as_ref().filter(|_| holds.is_none())?;
    let faces = (climbing::yaw(hold) - sim.player.facing(t)).cos();
    let firm = climbing::smooth(hold.firm) * climbing::smooth(((faces - 0.2) / 0.4).clamp(0.0, 1.0));
    let feet = sim.player.previous_pos.lerp(sim.player.pos, t).y;
    // How far off the ladder it is can't be seen, and this close by it would swing far aside.
    let (up, _) = climbing::hand(hold, feet, CLIMBS_UP, is_left);
    let (on, side) = (hold.on.as_vec3(), if is_left { -1.0 } else { 1.0 });
    let at = hold.top + on.cross(Vec3::Y) * side * CLIMBS_APART + on * -climbing::HAND_OUT;
    let seen = from_eye(sim, at.with_y(feet + up) - sim.eye(t), wider, t) * Vec3::new(side, 1.0, 1.0);
    (firm > 0.0).then(|| (in_view(seen), firm))
}

/// Where to draw a hand that's seen there. In the middle of the view it's right there, only farther away, and it doesn't
/// get out of that at the top or the bottom.
fn in_view(seen: Vec3) -> Vec3 {
    let ahead = (-seen.z).max(0.05);
    let way = Vec3::new(seen.x / ahead, IN_VIEW * (seen.y / ahead / IN_VIEW).tanh(), -1.0);
    way * CLIMBS_AWAY.max(ahead)
}

/// How far a hand that holds something is moved as its owner climbs. The left one is a mirror image.
fn sways(sim: &Sim, is_left: bool, t: f32) -> Vec3 {
    let Some(hold) = &sim.player.hold else { return Vec3::ZERO };
    let feet = sim.player.previous_pos.lerp(sim.player.pos, t).y;
    let (under, off) = climbing::goes(feet, !is_left);
    Vec3::new(0.0, 0.25 - under, off) * SWAYS * climbing::smooth(hold.firm)
}

fn are_seen(sim: &Sim) -> bool {
    sim.sleep.is_none() && sim.death.is_none() && !sim.player.is_spectating()
}

/// The tips of the burning torches and candles in the player's hands, as seen from the eye.
pub fn torch_tips(sim: &Sim, t: f32) -> Vec<(Vec3, TorchKind)> {
    let tip = |kind: TorchKind, swing: f32| {
        let (hand, turn) = swung(swing);
        hand + turn * torch_pose() * Vec3::Y * (kind.tip() - grip_of(kind)) * TORCH_SCALE
    };
    let mut tips = Vec::new();
    if are_seen(sim) {
        let burning = |item: Option<Item>| item.and_then(Item::torch).filter(|torch| torch.1).map(|torch| torch.0);
        if let Some(kind) = burning(sim.inventory.off_hand()) {
            tips.push(((tip(kind, 0.0) + sways(sim, true, t)) * Vec3::new(-1.0, 1.0, 1.0), kind));
        }
        if let Some(kind) = burning(sim.inventory.held()) {
            tips.push((tip(kind, sim.hands.swing(t)) + sways(sim, false, t), kind));
        }
    }
    tips
}

/// Where in the world something has to be to be seen at `p`, which is as seen from the eye, next to hands. Those look the
/// same at any field of view: the world's is `wider` times as wide.
pub fn in_world(sim: &Sim, eye: Point, p: Vec3, wider: f32, t: f32) -> Vec3 {
    eye.raw() + view(sim, t) * (p * Vec3::new(wider, wider, 1.0))
}

/// The other way around: where something is seen next to hands that's this far from the eye.
fn from_eye(sim: &Sim, p: Vec3, wider: f32, t: f32) -> Vec3 {
    view(sim, t).transpose() * p / Vec3::new(wider, wider, 1.0)
}

/// Which way right, up and back are for the eye.
fn view(sim: &Sim, t: f32) -> Mat3 {
    let look = sim.look_direction(t);
    let right = look.cross(Vec3::Y).normalize();
    Mat3::from_cols(right, right.cross(look), -look)
}

/// The tip of the fishing rod in the player's hand, as seen from the eye.
pub fn rod_tip(sim: &Sim, t: f32) -> Vec3 {
    let (hand, turn) = swung(sim.hands.swing(t));
    hand + turn * rod_pose() * Vec3::Y * fishing::TIP + sways(sim, false, t)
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

/// What an arm is doing. How far is 0 to 1, but for `sways`.
#[derive(Clone, Copy, Default)]
struct Moves {
    swing: f32,
    /// How far it's raised to throw what's in hand, or a bow is drawn.
    aim: f32,
    /// How far it's raised to the mouth, and how far that bites.
    eats: (f32, f32),
    /// Where it holds on to a ladder, as seen from the eye, and how far it does.
    climbs: Option<(Vec3, f32)>,
    /// How far it's moved, in blocks.
    sways: Vec3,
}

/// The right arm, in a sleeve this wide and of this, and what's in its hand.
fn paint_arm(out: &mut Vec<Vertex>, held: Option<Item>, sleeve: (f32, u8), lit: Lit, moves: Moves) {
    let Moves { swing, aim, eats: (at_mouth, bite), climbs, sways } = moves;
    let (hand, turn) = swung(swing);
    // Slowly at first and at last.
    let at_mouth = climbing::smooth(at_mouth);
    let hand = hand.lerp(MOUTH + BITE * bite, at_mouth);
    let turn = turn * rotate_y(TO_MOUTH.1 * at_mouth) * rotate_x(TO_MOUTH.0 * at_mouth);
    // A spear goes straight ahead.
    let spear = held.filter(|item| item.is_spear());
    let stab = if spear.is_some() { struck(swing) } else { 0.0 };
    let hand = if spear.is_some() { HAND + STAB.normalize() * STAB_REACH * stab } else { hand };
    let raised = (aim / BOW_RAISED).min(1.0);
    let hand = hand + if held == Some(Item::Bow) { SHOOTS * raised } else { RAISED * aim };
    let hand = hand + sways;
    // It lets go to hit something.
    let busy = at_mouth.max(struck(swing));
    let hand = climbs.map_or(hand, |(at, firm)| hand.lerp(at, firm * (1.0 - busy)));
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

    if let Some((kind, burns)) = held.and_then(Item::torch) {
        let pose = turn * torch_pose() * TORCH_SCALE;
        torch_boxes(out, kind, burns, lit, |p| hand + pose * (p - Vec3::Y * grip_of(kind)));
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
                // Over the hand, however thin it is.
                let up = (0.06 + model.size.y * scale / 2.0).max(0.09);
                (rotate_x(8.0) * rotate_y(8.0), scale, Vec3::new(-0.03, up, -0.03))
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
    fn climbing_hands_stay_in_view() {
        for seen in [Vec3::new(0.1, 0.3, -0.2), Vec3::new(0.1, -0.5, -0.2), Vec3::new(0.1, 0.3, 0.1)] {
            let at = in_view(seen);
            assert!((at.y / at.z).abs() <= IN_VIEW && at.y * seen.y > 0.0 && at.z <= -CLIMBS_AWAY, "{seen}: {at}");
        }
        // On the rung that's seen there.
        let (seen, at) = (Vec3::new(0.1, 0.02, -0.2), in_view(Vec3::new(0.1, 0.02, -0.2)));
        assert!((at / at.z - seen / seen.z).length() < 0.01, "{at}");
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
