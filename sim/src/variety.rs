//! How the land differs from one region to the next: how steep and how jagged it is, how wet, and how deep its rivers cut.
//! Those are four numbers that change slowly from place to place, none of them by any other.

use crate::noise::{fractal_over, hash, hash01, mix, smoothstep};
use std::cell::RefCell;

/// About how wide regions are, in blocks. One sees 2048 blocks far, so it takes a journey to get to another.
const REGION: f32 = 5000.0;
/// How far all of a world may lean one way, in what noise gets to.
const LEAN: f32 = 0.12;
/// How much steeper than usual land is, from the gentlest to the steepest.
const STEEP: [f32; 2] = [0.2, 1.8];
/// How much wider than usual hills and mountains are where land is smoothest, and where it's the most jagged.
const WIDE: [f32; 2] = [1.6, 0.6];
/// How much higher than usual land gets at most, so that the highest peaks are still under the clouds, with all that the land
/// under them can be raised by.
const TALLEST: f32 = 1.35;
/// How many of the nodes of the plan that no water comes to have a spring, from the driest land to the wettest.
const SPRINGS: [f32; 2] = [0.2, 1.0];
/// How much more there is of lakes, as a power of e, and of bogs, in what noise gets to.
const LAKES: [f32; 2] = [-2.6, 1.6];
const BOGS: [f32; 2] = [-0.9, 0.5];
/// How far under the land around them rivers run where they cut the deepest, in blocks.
const CUT: f32 = 26.0;

/// One of the numbers, 0 to 1. All of that is about as common. With salts that are close to each other, one number in a world
/// would be the same as another in the next.
fn field(seed: u32, salt: u32, x: f32, z: f32) -> f32 {
    let lean = LEAN * (2.0 * hash01(seed ^ salt, 0, 0) - 1.0);
    smoothstep(-0.32, 0.32, fractal_over(seed ^ salt, x, z, REGION, 2) + lean)
}

fn steepness(seed: u32, x: f32, z: f32) -> f32 {
    field(seed, 0x51C6_3A9D, x, z)
}

fn frequency(seed: u32, x: f32, z: f32) -> f32 {
    field(seed, 0xA3E8_174B, x, z)
}

pub(crate) fn wetness(seed: u32, x: f32, z: f32) -> f32 {
    field(seed, 0xD90F_62E7, x, z)
}

pub(crate) fn river_deepness(seed: u32, x: f32, z: f32) -> f32 {
    field(seed, 0x2F74_C851, x, z)
}

/// All four at a column, 0 to 1, by name: for whoever looks for places to take pictures of.
pub fn all(seed: u32, x: i32, z: i32) -> [(&'static str, f32); 4] {
    let (x, z) = (x as f32, z as f32);
    [
        ("steepness", steepness(seed, x, z)),
        ("frequency", frequency(seed, x, z)),
        ("wetness", wetness(seed, x, z)),
        ("river deepness", river_deepness(seed, x, z)),
    ]
}

/// How hills and mountains are formed somewhere.
#[derive(Clone, Copy, Default)]
pub(crate) struct Form {
    /// How much steeper than usual they are.
    pub steep: f32,
    /// How much higher: as steep, but wider ones are higher.
    pub tall: f32,
    /// From smooth, 0, to jagged, 1.
    jagged: f32,
}

impl Form {
    /// Every column needs it, and it changes slowly, so it's worked out at the corners of squares, and goes evenly from one to
    /// another in between.
    pub fn at(seed: u32, x: f32, z: f32) -> Self {
        /// How wide those are, in blocks.
        const SQUARE: f32 = 32.0;
        /// How many each thread remembers. A power of 2.
        const SQUARES: usize = 256;
        /// Steepness and frequency at the corners, by x and then z.
        type Corners = [[f32; 2]; 4];
        thread_local! {
            static KNOWN: RefCell<Vec<Option<((u32, i32, i32), Corners)>>> = RefCell::new(vec![None; SQUARES]);
        }
        let (across, down) = (x / SQUARE, z / SQUARE);
        let key = (seed, across.floor() as i32, down.floor() as i32);
        let index = hash(seed, key.1, key.2) as usize % SQUARES;
        let corners = KNOWN.with_borrow_mut(|known| match known[index] {
            Some((k, corners)) if k == key => corners,
            _ => {
                let corners = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(dx, dz)| {
                    let (x, z) = ((key.1 + dx) as f32 * SQUARE, (key.2 + dz) as f32 * SQUARE);
                    [steepness(seed, x, z), frequency(seed, x, z)]
                });
                known[index] = Some((key, corners));
                corners
            }
        });
        let (along_x, along_z) = (across - across.floor(), down - down.floor());
        let [steepness, frequency] = [0, 1].map(|i| {
            let [a, b, c, d] = corners.map(|corner| corner[i]);
            mix([mix([a, b], along_z), mix([c, d], along_z)], along_x)
        });
        Self::new(steepness, frequency)
    }

    fn new(steepness: f32, jagged: f32) -> Self {
        let steep = mix(STEEP, steepness);
        Self { steep, tall: (steep * mix(WIDE, jagged)).min(TALLEST), jagged }
    }

    /// Noise with features as wide as they are here, given that with some seed and features about so many blocks across.
    /// Stretching one noise would tear it apart far from the middle of the world, so this goes over from one to another.
    pub fn noise(&self, seed: u32, across: f32, noise: impl Fn(u32, f32) -> f32) -> f32 {
        let smooth = || noise(seed, across * WIDE[0]);
        let jagged = || noise(seed ^ 0x7A50_0000, across * WIDE[1]);
        match self.jagged {
            0.0 => smooth(),
            1.0 => jagged(),
            // So that it gets as far from 0 in between.
            t => mix([smooth(), jagged()], t) / t.hypot(1.0 - t),
        }
    }

    /// How much of cliffs, clefts and towers there is, 0 to 1: gentle mountains are only high hills.
    pub fn rugged(&self) -> f32 {
        smoothstep(0.45, 0.85, self.steep)
    }
}

/// The share of places without water that have a spring.
pub(crate) fn springs(wetness: f32) -> f32 {
    mix(SPRINGS, wetness)
}

/// How many times more lakes than usual there are.
pub(crate) fn lakes(wetness: f32) -> f32 {
    mix(LAKES, wetness).exp()
}

/// How much more of the land is bog.
pub(crate) fn bogs(wetness: f32) -> f32 {
    mix(BOGS, wetness)
}

/// How far under the land around it a river runs, in blocks, where that's so high over the lakes. By the coast, it can't.
pub(crate) fn cut(deepness: f32, land: f32) -> f32 {
    CUT * deepness * deepness * smoothstep(2.0, 14.0, land)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torus::AROUND;

    type Field = fn(u32, f32, f32) -> f32;
    const FIELDS: [Field; 4] = [steepness, frequency, wetness, river_deepness];

    fn all_over(seed: u32, field: Field) -> Vec<f32> {
        let places = (0..32).flat_map(|x| (0..32).map(move |z| (x as f32 * 1000.0, z as f32 * 1000.0)));
        places.map(|(x, z)| field(seed, x, z)).collect()
    }

    fn mean(all: &[f32]) -> f32 {
        all.iter().sum::<f32>() / all.len() as f32
    }

    #[test]
    fn every_world_has_regions_of_all_kinds() {
        for (seed, field) in (0..8).flat_map(|seed| FIELDS.map(|field| (seed, field))) {
            let all = all_over(seed, field);
            let share = |is: fn(f32) -> bool| all.iter().filter(|v| is(**v)).count() as f32 / all.len() as f32;
            assert!(share(|v| v < 0.2) > 0.08 && share(|v| v > 0.8) > 0.08, "seed {seed}");
        }
    }

    #[test]
    fn they_do_not_go_by_each_other() {
        for (i, a) in FIELDS.into_iter().enumerate() {
            for b in &FIELDS[..i] {
                // Over several worlds, as there are few regions in one.
                let [a, b] = [a, *b].map(|field| (0..12).flat_map(|seed| all_over(seed, field)).collect::<Vec<_>>());
                let (mean_a, mean_b) = (mean(&a), mean(&b));
                let both = |a: &[f32], ma: f32, b: &[f32], mb: f32| {
                    a.iter().zip(b).map(|(a, b)| (a - ma) * (b - mb)).sum::<f32>()
                };
                let spread = both(&a, mean_a, &a, mean_a) * both(&b, mean_b, &b, mean_b);
                let together = both(&a, mean_a, &b, mean_b) / spread.sqrt();
                assert!(together.abs() < 0.25, "{together}");
            }
        }
    }

    #[test]
    fn no_world_has_the_numbers_of_another() {
        let mut seen: Vec<Vec<f32>> = Vec::new();
        for (seed, field) in (0..64).flat_map(|seed| FIELDS.map(|field| (seed, field))) {
            let places = (1..12).map(|i| field(seed, i as f32 * 2300.0, i as f32 * 1700.0)).collect();
            assert!(!seen.contains(&places), "seed {seed}");
            seen.push(places);
        }
    }

    #[test]
    fn they_change_slowly_also_across_the_seam() {
        for field in FIELDS {
            let line: Vec<_> = (0..=AROUND / 100).map(|i| field(3, i as f32 * 100.0, 700.0)).collect();
            assert!(line.windows(2).all(|w| (w[0] - w[1]).abs() < 0.15));
            assert!((line[0] - line[line.len() - 1]).abs() < 0.001);
        }
    }

    #[test]
    fn what_is_kept_of_squares_is_as_good_as_exact() {
        for i in -500..500 {
            let (x, z) = (i as f32 * 31.7, i as f32 * -17.3);
            let (kept, exact) = (Form::at(5, x, z), Form::new(steepness(5, x, z), frequency(5, x, z)));
            assert!((kept.steep - exact.steep).abs() < 0.002 && (kept.jagged - exact.jagged).abs() < 0.002, "{x} {z}");
        }
    }

    #[test]
    fn smooth_land_is_higher_than_jagged_land_that_is_as_steep() {
        let [smooth, jagged] = [0.0, 1.0].map(|jagged| Form::new(0.5, jagged));
        assert!(smooth.steep == jagged.steep && smooth.tall > 2.0 * jagged.tall);
        assert!(Form::new(1.0, 0.0).tall <= TALLEST);
    }
}
