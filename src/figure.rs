//! What the player looks like, with what they wear.

use crate::light::Level;
use crate::mesh::{Lit, Vertex, add_box};
use crate::textures::{CLOTH, FACE, FUR, TANNED};
use glam::Vec3;
use taiga_sim::{Inventory, Item};

/// How high the middle is, in blocks.
const MIDDLE: f32 = 0.92;

/// Four vertices per face, around the middle, facing z.
pub fn faces(inventory: &Inventory) -> Vec<Vertex> {
    let (mitten, cuff, dark) = (FUR[0], FUR[3], FUR[4]);
    let mut out = Vec::new();
    let mut add = |min: [f32; 3], max: [f32; 3], layer: u8| {
        let lit = Lit { shade: 1.0, level: Level::OUTDOORS };
        add_box(&mut out, min.into(), max.into(), layer, lit, |p| p - Vec3::Y * MIDDLE);
    };
    // Both sides of something, from how far out to how far out.
    let mut pair = |[from, to]: [f32; 2], [bottom, top]: [f32; 2], [back, front]: [f32; 2], layer: u8| {
        add([from, bottom, back], [to, top, front], layer);
        add([-to, bottom, back], [-from, top, front], layer);
    };
    let wears = |clothes| inventory.wears(clothes);

    let boots = wears(Item::LeatherBoots);
    if boots {
        pair([0.005, 0.265], [0.0, 0.34], [-0.14, 0.15], TANNED);
        pair([0.01, 0.26], [0.0, 0.12], [0.15, 0.25], TANNED);
    } else {
        pair([0.02, 0.24], [0.0, 0.1], [-0.12, 0.2], dark);
    }
    let trousers = if wears(Item::LeatherTrousers) { TANNED } else { CLOTH };
    pair([0.015, 0.245], [if boots { 0.34 } else { 0.1 }, 0.76], [-0.12, 0.12], trousers);

    let coat = wears(Item::LeatherCoat);
    let (sleeve, wide) = if coat { (TANNED, 0.03) } else { (CLOTH, 0.0) };
    pair([0.3 + wide, 0.46 + wide], [0.7, 0.8], [-0.08, 0.08], mitten);
    pair([0.29 + wide, 0.47 + wide], [0.8, 0.85], [-0.1, 0.1], cuff);
    pair([0.29 + wide, 0.46 + wide * 2.0], [0.85, 1.35], [-0.09 - wide, 0.09 + wide], sleeve);
    // The eyes.
    pair([0.06, 0.11], [1.56, 1.61], [0.2, 0.205], dark);

    if coat {
        add([-0.31, 0.6, -0.18], [0.31, 1.37, 0.18], TANNED);
        // A belt.
        add([-0.315, 0.82, -0.185], [0.315, 0.88, 0.185], dark);
    } else {
        add([-0.28, 0.76, -0.14], [0.28, 1.35, 0.14], CLOTH);
    }
    add([-0.2, 1.38, -0.2], [0.2, 1.7, 0.2], FACE);
    if wears(Item::LeatherHat) {
        add([-0.24, 1.66, -0.24], [0.24, 1.88, 0.24], TANNED);
        add([-0.245, 1.66, -0.245], [0.245, 1.72, 0.245], cuff);
        // Over the ears.
        add([0.2, 1.44, -0.12], [0.24, 1.66, 0.1], TANNED);
        add([-0.24, 1.44, -0.12], [-0.2, 1.66, 0.1], TANNED);
    } else {
        // Hair.
        add([-0.21, 1.7, -0.21], [0.21, 1.79, 0.21], dark);
    }
    out
}
