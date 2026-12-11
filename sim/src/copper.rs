//! Copper in the ground. Some regions have more of it and some less, and that decides both how much ore is in the rock
//! and how often nuggets lie on top.

use crate::noise::{fractal_over, noise_over, smoothstep};

/// How wide regions with more or less copper are, in blocks.
const REGION: f32 = 3000.0;
/// How likely a nugget lies in a column, where there's the least copper and the most.
const NUGGETS: [f32; 2] = [1.0 / 14_000.0, 1.0 / 7_000.0];

/// About how far apart veins are, in blocks.
const APART: f32 = 44.0;
/// How far the two sheets that a vein is between lean over for each block up, along x and z.
const LEAN: [(f32, f32); 2] = [(1.3, 0.5), (-0.6, 1.1)];
/// How much closer a sheet can get with each block up.
const CLOSER: f32 = 4.0;
/// About how long a vein is before it thins out, in blocks.
const LONG: f32 = 60.0;
/// How thick a vein is on average, from its middle, where there's the least copper and the most. Less than 0 is none, so
/// that only what's thicker than usual is left.
const THICK: [f32; 2] = [-0.9, 0.5];
/// How much thicker or thinner it is in places.
const VARIES: f32 = 2.2;
const THICKEST: f32 = 2.0;

/// How much copper there is around a column, 0 to 1.
pub fn richness(seed: u32, x: i32, z: i32) -> f32 {
    smoothstep(-0.55, 0.55, fractal_over(seed ^ 0xC0B, x as f32, z as f32, REGION, 2))
}

fn between([least, most]: [f32; 2], richness: f32) -> f32 {
    least + (most - least) * richness
}

/// How likely a nugget lies in a column.
pub(crate) fn nuggets(seed: u32, x: i32, z: i32) -> f32 {
    between(NUGGETS, richness(seed, x, z))
}

/// The heights at which what's rock in a column is ore, up to the top of the ground. A vein runs where two wavy sheets,
/// which lean different ways, cross.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32) -> Vec<i32> {
    let leaning = |salt: u32, across: f32, (lean_x, lean_z): (f32, f32), y: i32| {
        noise_over(seed ^ salt, x as f32 + lean_x * y as f32, z as f32 + lean_z * y as f32, across)
    };
    // Roughly in blocks, by how steep noise is.
    let away = |salt: u32, lean, y| leaning(salt, APART, lean, y).abs() * APART / 1.5;
    let thick = between(THICK, richness(seed, x, z));
    let mut found = Vec::new();
    let mut y = 0;
    while y <= top {
        let first = away(0xC0C, LEAN[0], y);
        if first < THICKEST {
            let from_middle = first.hypot(away(0xC0D, LEAN[1], y));
            if from_middle < THICKEST && from_middle < thick + VARIES * leaning(0xC0E, LONG, LEAN[0], y) {
                found.push(y);
            }
        }
        // What's too far away for now is skipped, which is a lot faster.
        y += 1 + ((first - THICKEST) / CLOSER).max(0.0) as i32;
    }
    found
}
