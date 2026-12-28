//! Copper in the ground. Some regions have more of it and some less, and that decides both how much ore is in the rock
//! and how often nuggets lie on top.

use crate::veins::{Veins, region};
use taiga_matter::noise::mix;

/// How likely a nugget lies in a column, where there's the least copper and the most.
const NUGGETS: [f32; 2] = [1.0 / 14_000.0, 1.0 / 7_000.0];

/// How thick a vein is on average, as `Veins::at` has it, where there's the least copper and the most.
const THICK: [f32; 2] = [-0.9, 0.5];
const VEINS: Veins =
    Veins { salt: 0xC0C, apart: 44.0, lean: [(1.3, 0.5), (-0.6, 1.1)], long: 60.0, varies: 2.2, thickest: 2.0 };

/// How much copper there is around a column, 0 to 1.
pub fn richness(seed: u32, x: i32, z: i32) -> f32 {
    region(seed ^ 0xC0B, x, z)
}

/// How likely a nugget lies in a column.
pub(crate) fn nuggets(seed: u32, x: i32, z: i32) -> f32 {
    mix(NUGGETS, richness(seed, x, z))
}

/// The heights at which what's rock in a column is ore, up to the top of the ground.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32) -> Vec<i32> {
    VEINS.at(seed, x, z, top, mix(THICK, richness(seed, x, z)))
}
