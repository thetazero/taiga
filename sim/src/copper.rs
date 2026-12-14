//! Copper in the ground. Some regions have more of it and some less, and that decides both how much ore is in the rock
//! and how often nuggets lie on top.

use crate::noise::{fractal_over, smoothstep};
use crate::veins::Veins;

/// How wide regions with more or less copper are, in blocks.
const REGION: f32 = 3000.0;
/// How likely a nugget lies in a column, where there's the least copper and the most.
const NUGGETS: [f32; 2] = [1.0 / 14_000.0, 1.0 / 7_000.0];

/// How thick a vein is on average, as `Veins::at` has it, where there's the least copper and the most.
const THICK: [f32; 2] = [-0.9, 0.5];
const VEINS: Veins =
    Veins { salt: 0xC0C, apart: 44.0, lean: [(1.3, 0.5), (-0.6, 1.1)], long: 60.0, varies: 2.2, thickest: 2.0 };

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

/// The heights at which what's rock in a column is ore, up to the top of the ground.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32) -> Vec<i32> {
    VEINS.at(seed, x, z, top, between(THICK, richness(seed, x, z)))
}
