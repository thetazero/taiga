//! Veins of ore through the rock. One runs where two wavy sheets, which lean different ways, cross.

use crate::chunk::HEIGHT;
use crate::noise::{NoiseAlong, fractal_over, smoothstep};
use std::ops::Range;

/// How much closer a sheet can get with each block along x and z. It's 1.9 at most, as far as was found.
const CLOSER: f32 = 2.2;

/// How wide the squares of columns are that are looked at together for where veins may be.
pub(crate) const PATCH: i32 = 4;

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
    /// How far away one of the sheets is at a place, roughly in blocks, by how steep noise is.
    fn away(&self, sheets: &mut [NoiseAlong; 2], i: usize, (x, z): (f32, f32), y: i32) -> f32 {
        let (lean_x, lean_z) = self.lean[i];
        sheets[i].at(x + lean_x * y as f32, z + lean_z * y as f32).abs() * self.apart / 1.5
    }

    fn along(&self, seed: u32, salt: u32, across: f32) -> NoiseAlong {
        NoiseAlong::new(seed ^ (self.salt + salt), across)
    }

    /// The heights between which there may be ore in any column of a patch, from its corner. That's a lot faster to find
    /// than what there is in each.
    pub fn near(&self, seed: u32, (x, z): (i32, i32)) -> Vec<Range<i32>> {
        let half = (PATCH - 1) as f32 / 2.0;
        let middle = (x as f32 + half, z as f32 + half);
        let near = self.thickest + CLOSER * half.hypot(half);
        // With each block up, too.
        let closer = CLOSER * self.lean.map(|(x, z)| x.hypot(z)).into_iter().fold(0.0, f32::max);
        let mut sheets = [0, 1].map(|i| self.along(seed, i, self.apart));
        let mut found: Vec<Range<i32>> = Vec::new();
        let mut y = 0;
        while y < HEIGHT {
            let away = self.away(&mut sheets, 0, middle, y);
            let away = if away < near { away.max(self.away(&mut sheets, 1, middle, y)) } else { away };
            if away >= near {
                // What's too far away for now is skipped.
                y += 1 + ((away - near) / closer) as i32;
                continue;
            }
            match found.last_mut() {
                Some(last) if last.end == y => last.end += 1,
                _ => found.push(y..y + 1),
            }
            y += 1;
        }
        found
    }

    /// The heights at which what's rock in a column is ore, up to the top of the ground, from what's `near` its patch.
    /// `thick` is how thick veins are on average, from the middle. Less than 0 is none, so that only what's thicker than
    /// usual is left.
    pub fn at(&self, seed: u32, (x, z): (i32, i32), top: i32, thick: f32, near: &[Range<i32>]) -> Vec<i32> {
        // As thick as one gets at most in this column.
        let most = self.thickest.min(thick + self.varies);
        if most <= 0.0 || near.is_empty() {
            return Vec::new();
        }
        let here = (x as f32, z as f32);
        let mut sheets = [0, 1].map(|i| self.along(seed, i, self.apart));
        let mut thicker = self.along(seed, 2, self.long);
        let (lean_x, lean_z) = self.lean[0];
        let mut is_ore = |y: i32| {
            let first = self.away(&mut sheets, 0, here, y);
            if first >= most {
                return false;
            }
            let from_middle = first.hypot(self.away(&mut sheets, 1, here, y));
            from_middle < most
                && from_middle
                    < thick + self.varies * thicker.at(here.0 + lean_x * y as f32, here.1 + lean_z * y as f32)
        };
        near.iter().cloned().flatten().take_while(|&y| y <= top).filter(|&y| is_ore(y)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIKE_IRON: Veins =
        Veins { salt: 1, apart: 56.0, lean: [(-1.1, 0.7), (0.5, 1.2)], long: 70.0, varies: 3.0, thickest: 3.0 };

    /// The same, looked for at every height.
    fn all(veins: &Veins, seed: u32, (x, z): (i32, i32), top: i32, thick: f32) -> Vec<i32> {
        let at = |salt: u32, across: f32, (lean_x, lean_z): (f32, f32), y: i32| {
            let (x, z) = (x as f32 + lean_x * y as f32, z as f32 + lean_z * y as f32);
            NoiseAlong::new(seed ^ (veins.salt + salt), across).at(x, z)
        };
        let away = |i: usize, y: i32| at(i as u32, veins.apart, veins.lean[i], y).abs() * veins.apart / 1.5;
        let is_ore = |&y: &i32| {
            let from_middle = away(0, y).hypot(away(1, y));
            let here = thick + veins.varies * at(2, veins.long, veins.lean[0], y);
            from_middle < veins.thickest && from_middle < here
        };
        (0..=top).filter(is_ore).collect()
    }

    #[test]
    fn what_is_skipped_has_no_ore() {
        let mut found = 0;
        for i in 0..4000_i32 {
            let (at, thick) = ((i * 37 % 1000, i * 91 % 1300), [-4.0, -1.5, 0.0, 1.5][i as usize % 4]);
            let patch = (at.0.div_euclid(PATCH) * PATCH, at.1.div_euclid(PATCH) * PATCH);
            let ore = LIKE_IRON.at(7, at, 100, thick, &LIKE_IRON.near(7, patch));
            assert_eq!(ore, all(&LIKE_IRON, 7, at, 100, thick), "{at:?} {thick}");
            found += ore.len();
        }
        assert!(found > 500, "{found}");
    }
}
