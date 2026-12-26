//! Iron in the ground: only in the far north, besides craters (see `craters`), in thicker veins than copper's. As with
//! copper, some regions there have more of it and some less, and that decides both how much ore is in the rock and how
//! often nuggets lie on top.

use crate::generate::lift;
use crate::noise::{mix, smoothstep};
use crate::veins::{Veins, region};
use std::ops::Range;

/// Where there starts to be iron, and from where on there's as much as the region has, by `generate::lift`. All of it is
/// tundra, even where the edge of that is ragged.
const NORTH: [f32; 2] = [54.0, 90.0];
/// How much there is in the poorest regions of what there is in the richest.
const POOREST: f32 = 0.2;
/// How likely a nugget lies in a column where there's the most iron. With less, it's as much less likely.
const NUGGETS: f32 = 1.0 / 7_000.0;
/// How thick a vein is on average, as `Veins::at` has it, where there's the least iron and the most.
const THICK: [f32; 2] = [-1.2, 1.4];
const VEINS: Veins =
    Veins { salt: 0xFE0, apart: 56.0, lean: [(-1.1, 0.7), (0.5, 1.2)], long: 70.0, varies: 3.0, thickest: 3.0 };

/// How much iron there is around a column, 0 to 1.
pub fn richness(seed: u32, x: i32, z: i32) -> f32 {
    let north = smoothstep(NORTH[0], NORTH[1], lift(seed, x, z));
    if north == 0.0 {
        return 0.0;
    }
    north * (POOREST + (1.0 - POOREST) * region(seed ^ 0xFE4, x, z))
}

/// How likely a nugget lies in a column.
pub(crate) fn nuggets(seed: u32, x: i32, z: i32) -> f32 {
    NUGGETS * richness(seed, x, z)
}

/// Between which heights there may be any in a patch of columns: see `Veins::near`.
pub(crate) fn near(seed: u32, x: i32, z: i32) -> Vec<Range<i32>> {
    VEINS.near(seed, (x, z))
}

/// The heights at which what's rock in a column is ore, up to the top of the ground, from what's `near` its patch.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32, near: &[Range<i32>]) -> Vec<i32> {
    match richness(seed, x, z) {
        0.0 => Vec::new(),
        rich => VEINS.at(seed, (x, z), top, mix(THICK, rich), near),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_iron_only_in_the_north() {
        // Where the player starts, the sea, and the taiga on the other side of the north.
        for (x, z) in (-1500..16_000).chain(-16_000..-14_500).step_by(50).map(|z| (z * 7, z)) {
            assert_eq!((richness(1, x, z), nuggets(1, x, z)), (0.0, 0.0), "{x} {z}");
        }
    }

    #[test]
    fn some_regions_of_the_north_have_more_iron() {
        let all: Vec<_> = (-16_000..16_000).step_by(400).map(|x| richness(1, x, -8000)).collect();
        let (least, most) = all.iter().fold((1.0_f32, 0.0_f32), |(a, b), &r| (a.min(r), b.max(r)));
        assert!(least > 0.0 && least < 0.4 && most > 0.8, "{least} {most}");
    }
}
