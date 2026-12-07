//! The player's arm, and what's in their hand.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures::FUR;
use crate::thermal;
use glam::{Mat3, Quat, Vec3};
use std::f32::consts::{PI, TAU};
use taiga_sim::{Item, Sim};

/// Where the hand and the elbow are, as seen from the eye: right, up and back, in blocks.
const HAND: Vec3 = Vec3::new(0.64, -0.47, -0.95);
const ELBOW: Vec3 = Vec3::new(1.0, -1.1, -0.2);

/// `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    if sim.sleep.is_some() || sim.death.is_some() {
        return out;
    }
    let eye = sim.eye(t);
    let shade = if sim.world.sees_sky(eye.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(eye) };

    // It strikes fast, and is slow to come back.
    let swing = sim.hands.swing(t);
    let fast = swing.sqrt();
    let struck = (fast * PI).sin();
    let hand = HAND + Vec3::new(-0.26 * struck, 0.14 * (fast * TAU).sin(), -0.1 * (swing * PI).sin());
    let turn = rotate_y(22.0 * struck) * rotate_x(-65.0 * struck);

    let arm = Mat3::from_quat(Quat::from_rotation_arc(Vec3::NEG_Z, (hand - ELBOW).normalize()));
    let mut add = |wide: f32, from: f32, to: f32, layer: u8| {
        let (min, max) = (Vec3::new(-wide, -wide, from), Vec3::new(wide, wide, to));
        add_box(&mut out, min, max, layer, lit, |p| hand + arm * p);
    };
    // A mitten, and a sleeve with a fur cuff.
    add(0.068, -0.06, 0.1, FUR[0]);
    add(0.085, 0.1, 0.15, FUR[3]);
    add(0.078, 0.15, 1.2, FUR[1]);
    // The thumb.
    let (min, max) = (Vec3::new(-0.1, -0.01, -0.04), Vec3::new(-0.06, 0.05, 0.06));
    add_box(&mut out, min, max, FUR[0], lit, |p| hand + arm * p);

    for vertex in &mut out {
        vertex.level[3] = thermal::MITTEN;
    }

    if let Some(item) = sim.inventory.held() {
        let model = Model::of(item);
        let is_long = item.durability().is_some() || item == Item::Stick;
        let (pose, scale, at) = match () {
            // On top of the hand.
            _ if !model.is_flat => {
                let scale = 0.26 / model.longest;
                (rotate_x(8.0) * rotate_y(8.0), scale, Vec3::new(-0.03, 0.06 + model.size.y * scale / 2.0, -0.03))
            }
            // By the end of its handle, at the bottom left of the picture, with the blade to the front.
            _ if is_long => {
                let flip = Mat3::from_axis_angle(Vec3::new(1.0, 1.0, 0.0).normalize(), PI);
                let pose = rotate_y(118.0) * Mat3::from_rotation_z(0.25) * flip;
                (pose, 0.62, pose * Vec3::new(0.32, 0.32, 0.0) * 0.62)
            }
            _ => (rotate_y(-20.0), 0.3, Vec3::new(-0.03, 0.15, -0.03)),
        };
        model.paint(&mut out, lit, |p| hand + turn * (at + pose * p * scale));
    }
    out
}

fn rotate_x(degrees: f32) -> Mat3 {
    Mat3::from_rotation_x(degrees.to_radians())
}

fn rotate_y(degrees: f32) -> Mat3 {
    Mat3::from_rotation_y(degrees.to_radians())
}
