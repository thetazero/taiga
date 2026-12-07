//! The food in crates and on racks. In crates, it stands on top, where it's seen.

use crate::light::Lights;
use crate::mesh::{self, Lit, Vertex, add_box};
use crate::models::Model;
use crate::textures;
use glam::{IVec3, Mat3, Vec3};
use taiga_sim::food::{CRATE_HOLDS, RACK_HOLDS, Stored};
use taiga_sim::noise::hash01;
use taiga_sim::{Block, Item, Sim};

/// How far away it's drawn, in blocks.
const SEEN: f32 = 48.0;
/// How high in a crate it stands.
pub const BOTTOM: f32 = 0.86;
/// How many pictures of it are in a full crate, along x and z, and how big each is.
const ROW: u32 = 3;
const SIZE: f32 = 0.36;
/// How high the bar of a rack is, how many things hang on a full one, how big each is, and how high.
pub const BAR: f32 = 0.86;
const HANGING: u32 = 4;
const HUNG_SIZE: f32 = 0.5;
const HUNG_AT: f32 = 0.52;

pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3) -> Vec<Vertex> {
    let mut out = Vec::new();
    for (&p, stored) in sim.crates.iter().filter(|(p, _)| p.as_vec3().distance(eye) < SEEN) {
        let above = p + IVec3::Y;
        let shade = if sim.world.sees_sky(p) { 1.0 } else { 0.8 };
        if sim.world.at(p) == Some(Block::Rack) {
            let along_x = mesh::is_rack_along_x(|side| sim.world.at(p + side) == Some(Block::Rack));
            hang(&mut out, stored, p, along_x, Lit { shade, level: lights.at(p.as_vec3() + 0.5) });
        } else if sim.world.at(above) == Some(Block::Air) {
            // Otherwise, snow or a block on top hides it.
            fill(&mut out, stored, p, Lit { shade, level: lights.at(above.as_vec3() + 0.5) });
        }
    }
    out
}

/// What each thing that's seen of it is, of `most` when there are as many as it `holds`. Any that's bad shows, and how
/// far along smoking it is.
fn shown(stored: &Stored, holds: u32, most: u32) -> Vec<Item> {
    let (count, rotten) = (stored.pile.count(), stored.pile.rotten());
    let shown = (count * most).div_ceil(holds).clamp(1, most);
    let item = |i: u32| match stored.item.smoked() {
        _ if i * count < rotten * shown => Item::Rotten,
        Some(smoked) if (i as f32 + 0.5) < stored.smoked * shown as f32 => smoked,
        _ => stored.item,
    };
    (0..shown).map(item).collect()
}

fn hang(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, along_x: bool, lit: Lit) {
    let along = if along_x { Vec3::X } else { Vec3::Z };
    for (i, item) in (0u32..).zip(shown(stored, RACK_HOLDS, HANGING)) {
        let random = |seed| hash01(seed + i, p.x * 31 + p.y, p.z) - 0.5;
        // From the middle out.
        let place = [1.0, 2.0, 0.0, 3.0][i as usize] - 1.5;
        let at = p.as_vec3() + Vec3::new(0.5, 0.0, 0.5) + along * (place * 0.21 + random(0x40) * 0.04);
        // Turned enough to be seen from the front and from the side.
        let turn = Mat3::from_rotation_y(0.8 + random(0x50) * 0.5);
        let at_height = at + Vec3::Y * HUNG_AT;
        Model::of(item).paint(out, lit, |v| at_height + turn * v * HUNG_SIZE);
        let (half, top) = (Vec3::new(0.012, 0.0, 0.012), Vec3::Y * BAR);
        add_box(out, Vec3::Y * HUNG_AT - half, top + half, textures::STRAW, lit, |v| at + v);
    }
}

fn fill(out: &mut Vec<Vertex>, stored: &Stored, p: IVec3, lit: Lit) {
    let most = ROW * ROW;
    for (i, item) in (0u32..).zip(shown(stored, CRATE_HOLDS, most)) {
        let layer = textures::icon(item);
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
