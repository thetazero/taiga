//! What a bow looks like in hand, and an arrow that's shot. They're made of whole pixels.

use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{self, LINEN};
use glam::{IVec3, Quat, Vec3};
use taiga_sim::Block;
use taiga_sim::shape::PIXEL;

/// How big the pixels of bows, arrows, spears and fishing rods are, in blocks. They're thin: with those of blocks, the string
/// of a bow would hide much of the view.
pub const FINE: f32 = PIXEL / 2.0;
/// Of an arrow, in blocks.
pub const LENGTH: f32 = 32.0 * FINE;
/// Where the upper half of a bow bends: up, and back, in blocks.
const BENDS: [(f32, f32); 4] = [(0.0, 0.0), (0.22, 0.02), (0.42, 0.09), (0.57, 0.19)];
/// How many rows of pixels a bow has up from its middle, and down.
const ROWS: i32 = 18;
/// How many of those rows the grip is.
const GRIP: i32 = 2;
/// How much more it bends once it's drawn.
const BENT: f32 = 0.6;
/// How many pixels deep the bow is, from its front to its string.
const DEEP: i32 = 2;
/// How many pixels back its string is pulled, and the row that this is in, which is that of the arrow.
const PULLED: f32 = 10.0;
const NOCK: i32 = 3;

/// How many pixels a bow is back in a row, which count down from -1 under its middle.
fn bends(row: i32, drawn: f32) -> i32 {
    let up = (row as f32 + 0.5).abs() * FINE;
    let i = BENDS.iter().rposition(|bend| bend.0 <= up).unwrap_or(0).min(BENDS.len() - 2);
    let ((low, near), (high, far)) = (BENDS[i], BENDS[i + 1]);
    let back = near + (far - near) * (up - low) / (high - low);
    (back * (1.0 + BENT * drawn) / FINE).round() as i32
}

/// The same for its string, which is behind it, and straight from both ends to where it's pulled.
fn string(row: i32, drawn: f32) -> i32 {
    let end = if row < NOCK { -ROWS } else { ROWS - 1 };
    let pulled = (row - end) as f32 / (NOCK - end) as f32 * PULLED * drawn;
    bends(end, drawn) + DEEP + pulled.round() as i32
}

/// It's held at zero, upright, and points to -Z. `drawn` is how far it is, 0 to 1. Then there's an arrow on it. Whole pixels
/// of it move as it's drawn, as in a picture.
pub fn paint(out: &mut Vec<Vertex>, lit: Lit, drawn: f32, place: impl Fn(Vec3) -> Vec3) {
    let [wood, wrap] = [Block::Planks, Block::SpruceLog].map(|block| textures::layer(block, 0));
    // Rows of it, so many pixels wide, and from one pixel back to before another. The middle of a pixel is at zero.
    let mut add = |[low, high]: [i32; 2], wide: i32, [from, to]: [i32; 2], layer: u16| {
        let (min, max) = (IVec3::new(-wide, 2 * low, 2 * from - 1), IVec3::new(wide, 2 * high, 2 * to - 1));
        add_box(out, min.as_vec3() * FINE / 2.0, max.as_vec3() * FINE / 2.0, layer, lit, &place);
    };
    // Each row goes on to where the one before it is, so that they're all joined. Rows that are alike are one.
    let limb = |row: i32| {
        let inner = if row < 0 { row + 1 } else { row - 1 };
        [bends(inner, drawn), bends(row, drawn) + DEEP]
    };
    let line = |row: i32| {
        let outer = if row < NOCK { row - 1 } else { row + 1 };
        let from = if (-ROWS..ROWS).contains(&outer) { string(outer, drawn) } else { string(row, drawn) };
        [from, string(row, drawn) + 1]
    };
    add([-GRIP, GRIP], 3, [0, DEEP], wrap);
    for (low, high) in [(-ROWS, -GRIP), (GRIP, ROWS)] {
        let rows: Vec<_> = (low..high).map(|row| (row, limb(row))).collect();
        rows.chunk_by(|a, b| a.1 == b.1).for_each(|run| add(ends(run), 1, run[0].1, wood));
    }
    let rows: Vec<_> = (-ROWS..ROWS).map(|row| (row, line(row))).collect();
    rows.chunk_by(|a, b| a.1 == b.1).for_each(|run| add(ends(run), 1, run[0].1, LINEN));
    if drawn > 0.0 {
        // Along the side of the bow, with room for its feathers.
        let tip = Vec3::new(-2.0, NOCK as f32 + 0.5, string(NOCK, drawn) as f32 + 0.5) * FINE - Vec3::Z * LENGTH;
        let turn = Quat::from_rotation_arc(Vec3::Y, Vec3::NEG_Z);
        paint_arrow(out, lit, |p| place(tip + turn * p));
    }
}

/// From the first of some rows to after the last.
fn ends<T>(rows: &[(i32, T)]) -> [i32; 2] {
    [rows[0].0, rows[rows.len() - 1].0 + 1]
}

/// Its tip is at zero and points up, and `place` puts it in the world.
pub fn paint_arrow(out: &mut Vec<Vertex>, lit: Lit, place: impl Fn(Vec3) -> Vec3) {
    let [wood, stone] = [Block::Planks, Block::Stone].map(|block| textures::layer(block, 0));
    add_rod(out, lit, [-32, -3], 1, wood, &place);
    add_rod(out, lit, [-1, 0], 1, stone, &place);
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u16| {
        add_box(out, Vec3::from(min) * FINE, Vec3::from(max) * FINE, layer, lit, &place);
    };
    add([-1.5, -3.0, -0.5], [1.5, -1.0, 0.5], stone);
    // Feathers, on all sides of the shaft.
    for (from, to) in [(-1.5, -0.5), (0.5, 1.5)] {
        add([from, -31.0, -0.5], [to, -26.0, 0.5], LINEN);
        add([-0.5, -31.0, from], [0.5, -26.0, to], LINEN);
    }
}

/// A straight piece, as long as from one place to another and that thick, in pixels, with its middle on the axis.
pub fn add_rod(
    out: &mut Vec<Vertex>,
    lit: Lit,
    [from, to]: [i32; 2],
    thick: i32,
    layer: u16,
    place: impl Fn(Vec3) -> Vec3,
) {
    let half = thick as f32 / 2.0;
    let (min, max) = (Vec3::new(-half, from as f32, -half), Vec3::new(half, to as f32, half));
    add_box(out, min * FINE, max * FINE, layer, lit, place);
}

/// Check that all that's drawn of an item is whole pixels next to each other, and doesn't flicker. Along each axis, all of
/// them may begin half a pixel from the middle, as what's an odd number wide does.
#[cfg(test)]
pub fn check_pixels(out: &[Vertex]) {
    for axis in 0..3 {
        let is_on = |from: f32| {
            let off = |v: &Vertex| v.pos[axis] / FINE - from;
            out.iter().all(|v| (off(v) - off(v).round()).abs() < 1e-3)
        };
        assert!(is_on(0.0) || is_on(0.5), "along axis {axis}");
    }
    assert_eq!(crate::flicker::overlaps(out), []);
    assert_eq!(crate::flicker::find(out, vec![]), []);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_whole_pixels_however_far_it_is_drawn() {
        let lit = Lit { shade: 1.0, level: crate::light::Level::OUTDOORS };
        for drawn in (0..=20).map(|i| i as f32 / 20.0) {
            let mut out = Vec::new();
            paint(&mut out, lit, drawn, |p| p);
            check_pixels(&out);
        }
    }

    #[test]
    fn its_string_is_straight_until_it_is_pulled() {
        assert!((-ROWS..ROWS).all(|row| string(row, 0.0) == string(-ROWS, 0.0)));
        assert_eq!(string(NOCK, 1.0) - string(-ROWS, 1.0), PULLED as i32);
    }
}
