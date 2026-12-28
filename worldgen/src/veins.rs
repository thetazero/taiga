//! Veins of ore through the rock. One runs where two wavy sheets, which lean different ways, cross.

use taiga_matter::noise::{NoiseAlong, fractal_over, smoothstep};

/// How much closer a sheet can get with each block up.
const CLOSER: f32 = 4.0;

/// How wide regions with more or less of a metal are, in blocks.
const REGION: f32 = 3000.0;

/// How much of a metal there is in the region around a column, 0 to 1.
pub(crate) fn region(seed: u32, x: i32, z: i32) -> f32 {
    smoothstep(-0.55, 0.55, fractal_over(seed, x as f32, z as f32, REGION, 2))
}

/// What the veins of a metal are like.
pub(crate) struct Veins {
    /// Others are elsewhere.
    pub salt: u32,
    /// About how far apart they are, in blocks.
    pub apart: f32,
    /// How far the two sheets lean over for each block up, along x and z.
    pub lean: [(f32, f32); 2],
    /// About how long one is before it thins out, in blocks.
    pub long: f32,
    /// How much thicker or thinner it is in places, from its middle.
    pub varies: f32,
    pub thickest: f32,
}

impl Veins {
    /// The heights at which what's rock in a column is ore, up to the top of the ground. `thick` is how thick veins are on
    /// average, from the middle. Less than 0 is none, so that only what's thicker than usual is left.
    pub fn at(&self, seed: u32, x: i32, z: i32, top: i32, thick: f32) -> Vec<i32> {
        let along = |salt: u32, across: f32| NoiseAlong::new(seed ^ (self.salt + salt), across);
        let mut sheets = [along(0, self.apart), along(1, self.apart)];
        let mut thicker = along(2, self.long);
        let leaning = |noise: &mut NoiseAlong, (lean_x, lean_z): (f32, f32), y: i32| {
            noise.at(x as f32 + lean_x * y as f32, z as f32 + lean_z * y as f32)
        };
        // Roughly in blocks, by how steep noise is.
        let mut away = |i: usize, y: i32| leaning(&mut sheets[i], self.lean[i], y).abs() * self.apart / 1.5;
        let mut found = Vec::new();
        let mut y = 0;
        while y <= top {
            let first = away(0, y);
            if first < self.thickest {
                let from_middle = first.hypot(away(1, y));
                if from_middle < self.thickest
                    && from_middle < thick + self.varies * leaning(&mut thicker, self.lean[0], y)
                {
                    found.push(y);
                }
            }
            // What's too far away for now is skipped, which is a lot faster.
            y += 1 + ((first - self.thickest) / CLOSER).max(0.0) as i32;
        }
        found
    }
}
