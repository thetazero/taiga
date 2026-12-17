//! What a bow looks like in hand, and an arrow that's shot.

use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, LINEN};
use glam::{Quat, Vec3};
use taiga_sim::Block;

/// Of an arrow, in blocks.
pub const LENGTH: f32 = 1.0;
/// Where the upper half of a bow bends: up, and back.
const BENDS: [(f32, f32); 4] = [(0.0, 0.0), (0.22, 0.02), (0.42, 0.09), (0.56, 0.19)];
/// How far back its string is pulled.
const PULLED: f32 = 0.32;
/// How far over the hand an arrow is.
const OVER: f32 = 0.1;
/// How much more it bends once it's drawn.
const BENT: f32 = 0.6;

/// It's held at zero, upright, and points to -Z. `drawn` is how far it is, 0 to 1. Then there's an arrow on it.
pub fn paint(out: &mut Vec<Vertex>, lit: Lit, drawn: f32, place: impl Fn(Vec3) -> Vec3) {
    let [wood, wrap] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    let at = |i: usize, side: f32| {
        let (up, back) = BENDS[i];
        Vec3::new(0.0, (up - 0.12 * drawn * back) * side, back * (1.0 + BENT * drawn))
    };
    let last = BENDS.len() - 1;
    let string = Vec3::new(0.0, OVER, at(last, 1.0).z + PULLED * drawn);
    for side in [1.0, -1.0] {
        for i in 0..last {
            add_rod(out, lit, at(i, side), at(i + 1, side), 0.026 - 0.005 * i as f32, wood, &place);
        }
        // Not quite as thick as each other, or they'd flicker where they meet.
        add_rod(out, lit, at(last, side), string, 0.005 + 0.0006 * side, LINEN, &place);
    }
    let grip = Vec3::new(0.032, 0.08, 0.032);
    add_box(out, -grip, grip, wrap, lit, &place);
    if drawn > 0.0 {
        // Along the side of the bow.
        let tip = string + Vec3::new(-0.03, 0.0, -LENGTH);
        let turn = Quat::from_rotation_arc(Vec3::Y, Vec3::NEG_Z);
        paint_arrow(out, lit, |p| place(tip + turn * p));
    }
}

/// Its tip is at zero and points up, and `place` puts it in the world.
pub fn paint_arrow(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [wood, stone] = [Block::Planks, Block::Stone].map(|block| textures::layer(block, 0));
    let mut add = |from: f32, to: f32, wide: f32, thick: f32, layer: u16| {
        add_box(out, Vec3::new(-wide, from, -thick), Vec3::new(wide, to, thick), layer, lit, &place);
    };
    add(-LENGTH, -0.08, 0.01, 0.01, wood);
    add(-0.1, -0.04, 0.03, 0.012, stone);
    add(-0.04, 0.0, 0.014, 0.008, stone);
    // Feathers.
    let (from, to) = (0.04 - LENGTH, 0.2 - LENGTH);
    add(from, to, 0.045, 0.004, LINEN);
    add(from, to, 0.004, 0.045, LINEN);
}

/// A straight piece from one point to another. `thick` is half of how thick it is.
fn add_rod(out: &mut Vec<Vertex>, lit: Lit, a: Vec3, b: Vec3, thick: f32, layer: u16, place: impl Fn(Vec3) -> Vec3) {
    let turn = Quat::from_rotation_arc(Vec3::Y, (b - a).normalize_or(Vec3::Y));
    let half = Vec3::new(thick, a.distance(b) / 2.0, thick);
    add_box(out, -half, half, layer, lit, |p| place((a + b) / 2.0 + turn * p));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flicker;

    #[test]
    fn does_not_flicker() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        for drawn in [0.0, 0.3, 0.7, 1.0] {
            let mut out = Vec::new();
            paint(&mut out, lit, drawn, |p| p);
            assert_eq!(flicker::find(&out, vec![]), [], "{drawn} drawn");
        }
    }
}
