//! The food in crates. It stands on top, where it's seen.

use crate::light::Lights;
use crate::mesh::{Lit, Vertex};
use crate::textures;
use glam::{IVec3, Vec3};
use taiga_sim::food::{CRATE_HOLDS, Stored};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Item, Sim};

/// How far away it's drawn, in blocks.
const SEEN: f32 = 48.0;
/// How high in a crate it stands.
pub const BOTTOM: f32 = 0.86;
/// How many pictures of it are in a full crate, along x and z, and how big each is.
const ROW: u32 = 3;
const SIZE: f32 = 0.36;

pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (&p, stored) in &sim.crates {
        // Snow or a block on top hides it.
        let above = p + IVec3::Y;
        if p.as_vec3().distance(eye) < SEEN && sim.world.at(above) == Some(Block::Air) {
            let shade = if sim.world.sees_sky(p) { 1.0 } else { 0.8 };
            fill(&mut out, stored, p, Lit { shade, level: lights.at(above.as_vec3() + 0.5) });
        }
    }
    out
}

fn fill(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit) {
    let (count, rotten) = (stored.pile.count(), stored.pile.rotten());
    let most = ROW * ROW;
    let pictures = (count * most).div_ceil(CRATE_HOLDS).clamp(1, most);
    for i in 0..pictures {
        // Any that's bad shows, and how far along smoking it is.
        let is_smoked = (i as f32 + 0.5) < stored.smoked * pictures as f32;
        let layer = textures::icon(match stored.item.smoked() {
            _ if i * count < rotten * pictures => Item::Rotten,
            Some(smoked) if is_smoked => smoked,
            _ => stored.item,
        });
        // From the middle out.
        let place = (i + most / 2) % most;
        let random = |seed| hash01(seed + i, p.x, p.z) - 0.5;
        let at = Vec3::new((place % ROW) as f32 - 1.0, 0.0, (place / ROW) as f32 - 1.0) * 0.26;
        let base = p.as_vec3() + Vec3::new(0.5, BOTTOM, 0.5) + at + Vec3::new(random(0x10), 0.0, random(0x20)) * 0.06;
        let (sin, cos) = (random(0x30) * std::f32::consts::TAU).sin_cos();
        let side = Vec3::new(cos, 0.0, sin) * SIZE / 2.0;
        let across = side.cross(Vec3::Y);
        for side in [side, -side, across, -across] {
            let corners = [(-1.0, 0.0, 0, 16), (1.0, 0.0, 16, 16), (1.0, 1.0, 16, 0), (-1.0, 1.0, 0, 0)];
            out.extend(corners.map(|(r, u, x, y)| lit.vertex(base + side * r + Vec3::Y * u * SIZE, [x, y, layer])));
        }
    }
}
