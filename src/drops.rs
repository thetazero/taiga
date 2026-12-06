//! Items lying in the world: blocks as small cubes, and other things flat on the ground.

use crate::light::Lights;
use crate::mesh::{FACES, Lit, Vertex};
use crate::textures;
use glam::{Mat3, Vec3};
use taiga_sim::noise::hash01;
use taiga_sim::{Drop, Item, Sim};

/// How far away they're drawn, in blocks.
const SEEN: f32 = 64.0;
/// How big a cube is, and a picture.
const CUBE: f32 = 0.28;
const PICTURE: f32 = 0.5;
/// A picture is this many sheets, this far apart, so that it's not as thin as paper.
const SHEETS: u32 = 4;
const THICKNESS: f32 = 0.012;

/// Where they are, `t` (0 to 1) of the way from the last tick to this one.
pub fn paint(sim: &Sim, lights: &Lights, eye: Vec3, t: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    for drop in sim.drops.iter().filter(|d| d.pos.distance(eye) < SEEN) {
        paint_one(&mut out, sim, lights, drop, t);
    }
    out
}

fn paint_one(out: &mut Vec<Vertex>, sim: &Sim, lights: &Lights, drop: &Drop, t: f32) {
    let pos = drop.previous_pos.lerp(drop.pos, t);
    let shade = if sim.world.sees_sky(pos.floor().as_ivec3()) { 1.0 } else { 0.8 };
    let lit = Lit { shade, level: lights.at(pos + Vec3::Y * 0.1) };
    // A heap looks like one.
    let shown = match drop.batch.count {
        1 => 1,
        2..=4 => 2,
        5..=9 => 3,
        _ => 4,
    };
    for i in 0..shown as i32 {
        let random = |salt: u32| hash01(salt, i, 0xD0) - 0.5;
        let turn = Mat3::from_rotation_y(drop.yaw + i as f32 * 2.0);
        let cube = textures::is_cube(drop.item);
        // The first is in the middle, and the fourth cube is on top of the others.
        let aside = match i {
            0 => Vec3::ZERO,
            3 if cube => Vec3::new(0.08, CUBE, 0.1),
            _ => Vec3::new(0.2 + random(1) * 0.08, 0.0, 0.2 + random(2) * 0.08) * [1.0, -1.0][i as usize % 2],
        };
        let base = pos + Mat3::from_rotation_y(drop.yaw) * aside;
        match drop.item {
            Item::Block(block) if cube => {
                let height = CUBE * block.height().max(0.4);
                let half = Vec3::new(CUBE, height, CUBE) / 2.0;
                let rows = (16.0 * height / CUBE) as u8;
                for (face, right, up, light) in FACES {
                    let layer = textures::layer(block, face.y);
                    let rows = if face.y == 0 { rows } else { 16 };
                    out.extend([(-1, -1, 0, rows), (1, -1, 16, rows), (1, 1, 16, 0), (-1, 1, 0, 0)].map(
                        |(r, u, x, y)| {
                            let corner = Vec3::Y * half.y + (face + right * r + up * u).as_vec3() * half;
                            lit.times(light).vertex(base + turn * corner, [x, y, layer])
                        },
                    ));
                }
            }
            item => {
                let layer = textures::icon(item);
                for sheet in 0..SHEETS {
                    let height = 0.01 + (i as f32 * SHEETS as f32 + sheet as f32) * THICKNESS;
                    // Darker at the bottom.
                    let lit = lit.times(if sheet + 1 == SHEETS { 1.0 } else { 0.6 });
                    let corners = [(-1.0, 1.0, 0, 16), (1.0, 1.0, 16, 16), (1.0, -1.0, 16, 0), (-1.0, -1.0, 0, 0)];
                    let corners = corners.map(|(x, z, u, v)| {
                        let flat = turn * Vec3::new(x, 0.0, z) * PICTURE / 2.0;
                        lit.vertex(base + flat + Vec3::Y * height, [u, v, layer])
                    });
                    out.extend(corners);
                    // From below, as it falls.
                    out.extend(corners.into_iter().rev());
                }
            }
        }
    }
}
