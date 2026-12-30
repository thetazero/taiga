//! Coal in the ground, in flat seams through the rock. It's everywhere, but there's more toward the south, and most of it
//! is under bogs, above all warm ones. There, a seam lies right under the clay, and is so thick in places that it comes up
//! through the peat.

use taiga_matter::latitude::latitude;
use taiga_matter::noise::{noise_over, smoothstep};

/// About how far seams in the rock are over each other, how much higher or lower one is in places, and over how many blocks
/// along the ground that changes.
const APART: f32 = 22.0;
const WAVES: f32 = 7.0;
const WAVY: f32 = 150.0;
/// About how wide a seam is before it thins out.
const WIDE: f32 = 70.0;
/// From how much of the noise on there's a seam in the rock, in the far north and the far south. The less, the more there is.
const ROCK: [f32; 2] = [0.62, 0.34];
/// How much thicker a seam gets with more than that, and how thick at most, in blocks.
const THICKENS: f32 = 8.0;
const THICKEST: f32 = 3.0;

/// The same for those under bogs, from where it's cold to where it's as warm as bogs get.
const BOG_WIDE: f32 = 45.0;
const BOG: [f32; 2] = [0.55, 0.1];
const COLD_TO_WARM: [f32; 2] = [-0.7, 0.4];
const BOG_THICKENS: f32 = 15.0;
const BOG_THICKEST: f32 = 6.5;
/// How high the lumps on it are, in blocks, and about how wide. Only they get out of the ground.
const LUMPS: f32 = 4.5;
const LUMPY: f32 = 7.0;
/// How far down its lowest block is.
const BOG_BOTTOM: i32 = 8;

fn between([from, to]: [f32; 2], t: f32) -> f32 {
    from + (to - from) * t
}

/// How many blocks of a seam there are where it's this thick.
fn thick(blocks: f32, most: f32) -> i32 {
    blocks.clamp(0.0, most).ceil() as i32
}

/// The heights at which what's rock in a column is coal, up to the top of the ground.
pub(crate) fn seams(seed: u32, x: i32, z: i32, top: i32) -> Vec<i32> {
    let (fx, fz) = (x as f32, z as f32);
    let from = between(ROCK, (latitude(fz) + 1.0) / 2.0);
    let wave = WAVES * noise_over(seed ^ 0xC0A1, fx, fz, WAVY);
    let seams = 0..=((top as f32 + WAVES) / APART) as u32;
    let found = seams.flat_map(|i| {
        let bottom = (APART * i as f32 + wave) as i32;
        let noise = noise_over(seed ^ (0xC0A2 + i), fx, fz, WIDE);
        bottom..bottom + thick((noise - from) * THICKENS, THICKEST)
    });
    found.filter(|y| (0..=top).contains(y)).collect()
}

/// From how many blocks down to how many there's coal in a column of a bog. The end isn't part of it, as in a range.
pub(crate) fn under_bog(seed: u32, x: i32, z: i32) -> [i32; 2] {
    let (fx, fz) = (x as f32, z as f32);
    let warm = smoothstep(COLD_TO_WARM[0], COLD_TO_WARM[1], latitude(fz));
    let most = BOG_BOTTOM + 1;
    let noise = noise_over(seed ^ 0xC0A0, fx, fz, BOG_WIDE);
    let even = ((noise - between(BOG, warm)) * BOG_THICKENS).min(BOG_THICKEST);
    let lumps = if even > 0.0 { LUMPS * noise_over(seed ^ 0xC09F, fx, fz, LUMPY) } else { 0.0 };
    [most - thick(even + lumps, most as f32), most]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many blocks of coal there are in rock that's 100 blocks deep, and in a bog, in many columns around a z.
    fn around(z: i32) -> (usize, i32) {
        let columns = (0..40_000).map(|i| (i * 7, z + i % 101));
        columns.fold((0, 0), |sum, (x, z)| {
            let [from, to] = under_bog(1, x, z);
            (sum.0 + seams(1, x, z, 99).len(), sum.1 + to - from)
        })
    }

    #[test]
    fn there_is_more_coal_toward_the_south_and_most_of_it_in_warm_bogs() {
        let [north, middle, south] = [-7000, 0, 3500].map(around);
        assert!(0 < north.0 && north.0 < middle.0 && middle.0 < south.0, "{north:?} {middle:?} {south:?}");
        assert!(0 < north.1 && north.1 < middle.1 && middle.1 < south.1, "{north:?} {middle:?} {south:?}");
        // By how many blocks of each there are, even where there's the least in bogs.
        let share = |(rock, bog): (usize, i32)| (rock as f32 / 100.0, bog as f32 / (BOG_BOTTOM + 1) as f32);
        for (rock, bog) in [north, middle, south].map(share) {
            assert!(bog > 2.0 * rock, "{rock} {bog}");
        }
    }

    #[test]
    fn seams_stay_in_the_ground() {
        for x in 0..2000 {
            assert!(seams(1, x, 0, 60).iter().all(|y| (0..=60).contains(y)));
            let [from, to] = under_bog(1, x, 0);
            assert!(0 <= from && from <= to);
        }
    }
}
