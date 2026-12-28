//! Heat from deep in the ground. It decides how likely springs are to be hot: hardly any are, but for a few places where
//! it peaks, which have several close together.

use taiga_matter::noise::fractal_over;

/// How far apart those places are, roughly, in blocks.
const REGION: f32 = 2500.0;
/// From how much of what noise gets to on there's any of it, and where it's the most.
const PEAK: [f32; 2] = [0.1, 0.59];
/// How much steeper it gets toward the top.
const SPIKY: i32 = 4;
/// How likely a small spring is hot where there's none of it, and where there's the most.
const HOT: [f32; 2] = [0.0015, 0.95];

/// How much of it there is at a column, 0 to 1.
pub fn strength(seed: u32, x: i32, z: i32) -> f32 {
    spike(fractal_over(seed ^ 0x6E07, x as f32, z as f32, REGION, 3))
}

fn spike(noise: f32) -> f32 {
    ((noise - PEAK[0]) / (PEAK[1] - PEAK[0])).clamp(0.0, 1.0).powi(SPIKY)
}

/// How likely a small spring there is hot.
pub(crate) fn chance(seed: u32, x: i32, z: i32) -> f32 {
    HOT[0] + (HOT[1] - HOT[0]) * strength(seed, x, z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_matter::ranks::Sorts;
    use taiga_matter::torus::AROUND;

    /// Chances all over the world.
    fn chances(seed: u32) -> Vec<f32> {
        let across = || (-AROUND / 2..AROUND / 2).step_by(100);
        across().flat_map(|x| across().map(move |z| chance(seed, x, z))).collect()
    }

    /// About 5 in 8 springs are small, so that's 1 in 100 of all.
    #[test]
    fn few_small_springs_are_hot() {
        for seed in 1..5 {
            let chances = chances(seed);
            let mean = chances.iter().sum::<f32>() / chances.len() as f32;
            assert!((0.012..0.021).contains(&mean), "seed {seed}: {mean}");
        }
    }

    #[test]
    fn hot_springs_are_close_together() {
        let mut chances = chances(1);
        chances.sort_by_rank(|a| std::cmp::Reverse(*a));
        let hottest = &chances[..chances.len() / 20];
        assert!(hottest.iter().sum::<f32>() > 0.6 * chances.iter().sum::<f32>());
        assert!(chances[0] > 0.6 && chances[chances.len() / 2] < 0.01);
    }
}
