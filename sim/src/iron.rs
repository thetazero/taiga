//! Iron in the ground: only in the far north, in thicker veins than copper's.

use crate::noise::smoothstep;
use crate::veins::Veins;

/// Where there starts to be iron, and where there's the most, by `generate::lift`. All of it is tundra, even where the
/// edge of that is ragged.
const NORTH: [f32; 2] = [54.0, 90.0];
/// As `Veins::at` has it, where there's the least iron and the most.
const THICK: [f32; 2] = [-1.2, 1.0];
const VEINS: Veins =
    Veins { salt: 0xFE0, apart: 56.0, lean: [(-1.1, 0.7), (0.5, 1.2)], long: 70.0, varies: 3.0, thickest: 3.0 };

/// How much iron there is, 0 to 1, by `generate::lift`.
fn richness(lift: f32) -> f32 {
    smoothstep(NORTH[0], NORTH[1], lift)
}

/// The heights at which what's rock in a column is ore, up to the top of the ground.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32, lift: f32) -> Vec<i32> {
    match richness(lift) {
        0.0 => Vec::new(),
        rich => VEINS.at(seed, x, z, top, THICK[0] + (THICK[1] - THICK[0]) * rich),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{TUNDRA, lift};

    /// How many blocks would be ore in a square that's 128 wide.
    fn amount(z: i32, lift: f32) -> usize {
        (0..128).flat_map(|dx| (0..128).map(move |dz| (dx, z + dz))).map(|(x, z)| ore(1, x, z, 80, lift).len()).sum()
    }

    #[test]
    fn there_is_more_iron_farther_north_and_none_before_the_tundra() {
        assert_eq!(amount(0, TUNDRA), 0);
        let (edge, far) = (amount(0, 65.0), amount(0, 95.0));
        assert!(0 < edge && edge * 2 < far, "{edge} {far}");
    }

    #[test]
    fn only_the_north_is_cold_enough_for_iron() {
        let rich = |z: i32| richness(lift(1, 0, z));
        // Where the player starts, the sea, and the taiga on the other side of the north.
        for z in (-1500..16_000).chain(-16_000..-14_500).step_by(50) {
            assert_eq!(rich(z), 0.0, "{z}");
        }
        assert_eq!(rich(-8000), 1.0);
    }
}
