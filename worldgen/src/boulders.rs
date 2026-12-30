//! Lone boulders that ice once carried here and left behind, from ones to step over to ones as big as a house.

use crate::caves;
use crate::generate;
use glam::{Vec2, Vec3};
use taiga_matter::noise::{noise_over, place_hash, place_hash01, smoothstep};
use taiga_matter::torus::{AROUND, wrap};

/// They're kept apart by having at most one per square cell this wide.
const CELL: i32 = 40;
const _: () = assert!(AROUND % CELL == 0 && AROUND / 2 % CELL == 0);
/// How far one reaches from its middle, at most.
const REACH: i32 = 8;
/// From the middle of the smallest and of the biggest to their sides, in blocks.
const SIZES: [f32; 2] = [0.8, 6.0];
/// How likely there's one in a cell, where ice left the fewest and the most.
const CHANCE: [f32; 2] = [0.2, 0.65];

/// How big one is, if `random` is this, from 0 to 1. The bigger, the rarer.
fn size(random: f32) -> f32 {
    SIZES[0] + (SIZES[1] - SIZES[0]) * random.powi(3)
}

struct Boulder {
    /// Along x and z.
    middle: Vec2,
    size: f32,
    /// What its shape goes by.
    random: u32,
}

impl Boulder {
    /// The one that would be in a cell.
    fn new(seed: u32, cell_x: i32, cell_z: i32) -> Self {
        let (x, z) = (cell_x * CELL, cell_z * CELL);
        let random = place_hash(seed ^ 0xB01D, x, z);
        let spread = (CELL - 2 * REACH) as u32;
        let along = |corner: i32, random: u32| (corner + REACH + (random % spread) as i32) as f32 + 0.5;
        let middle = Vec2::new(along(x, random), along(z, random / 1024));
        Self { middle, size: size(place_hash01(seed ^ 0xB01E, x, z)), random }
    }

    fn random(&self, salt: u32) -> f32 {
        place_hash01(self.random ^ salt, 0, 0)
    }

    /// Which layers of blocks over the ground it fills at so much from its middle, from the lowest to the highest. The
    /// lowest may be under ground, or over it: they're narrower at the bottom.
    fn layers(&self, off: Vec2) -> Option<[i32; 2]> {
        let turned = Vec2::from_angle(self.random(1) * std::f32::consts::TAU).rotate(off);
        // Wider than high, so that small ones aren't pillars.
        let half = Vec3::new(
            0.3 + self.size * (0.95 + 0.15 * self.random(2)),
            self.size * (0.8 + 0.3 * self.random(3)),
            0.3 + self.size * (0.75 + 0.2 * self.random(4)),
        );
        let middle = half.y * (0.4 + 0.25 * self.random(5));
        // Sides that broke off flat, in the space where it's a ball.
        let flats = [10, 20, 30, 40, 50].map(|salt| {
            let around = Vec2::from_angle(self.random(salt) * std::f32::consts::TAU);
            let side = Vec3::new(around.x, 1.4 * self.random(salt + 1) - 0.2, around.y).normalize();
            (side, 0.65 + 0.3 * self.random(salt + 2))
        });
        let inside = |layer: &i32| {
            let p = Vec3::new(turned.x, *layer as f32 + 0.5 - middle, turned.y) / half;
            // Rather square for a ball.
            let round = p.abs().powf(3.0).element_sum() < 1.0;
            round && flats.iter().all(|(side, far)| side.dot(p) < *far)
        };
        let reach = -REACH..=2 * REACH;
        Some([reach.clone().find(inside)?, reach.rev().find(inside)?])
    }
}

/// The lowest and highest y of the boulder in a column, if there's one. There can be air under its sides.
pub(crate) fn at(seed: u32, x: i32, z: i32) -> Option<[i32; 2]> {
    let (x, z) = (wrap(x), wrap(z));
    let (cell_x, cell_z) = (x.div_euclid(CELL), z.div_euclid(CELL));
    let chance = place_hash01(seed ^ 0xB01F, cell_x * CELL, cell_z * CELL);
    if chance > CHANCE[1] {
        return None;
    }
    let boulder = Boulder::new(seed, cell_x, cell_z);
    let off = Vec2::new(x as f32 + 0.5, z as f32 + 0.5) - boulder.middle;
    // Looking at the ground takes longer, so that's last.
    if off.length() > REACH as f32 {
        return None;
    }
    let [low, high] = boulder.layers(off)?;
    let Vec2 { x: mx, y: mz } = boulder.middle;
    let many = smoothstep(-0.3, 0.4, noise_over(seed ^ 0xB020, mx, mz, 600.0));
    if chance > CHANCE[0] + (CHANCE[1] - CHANCE[0]) * many {
        return None;
    }
    // All of it would be, not only what's over the hole.
    if caves::opens_near(seed, mx.floor() as i32, mz.floor() as i32, boulder.size) {
        return None;
    }
    let base = generate::boulder_lies(seed, mx.floor() as i32, mz.floor() as i32, boulder.size)?;
    let ground = generate::bare_ground(seed, x, z);
    let [low, high] = [base + 1 + low, base + 1 + high];
    (high > ground).then_some([low.max(ground + 1), high])
}

#[cfg(test)]
mod tests {
    use super::*;
    use taiga_matter::grid::grid;

    fn of_size(size: f32) -> impl Iterator<Item = Boulder> {
        (0..200).map(move |random| Boulder { middle: Vec2::ZERO, size, random })
    }

    /// Those of its columns that are over flat ground: how many, and how high the highest is.
    fn extent(boulder: &Boulder) -> (usize, i32) {
        let columns = grid(-REACH..=REACH, -REACH..=REACH).map(|(x, z)| Vec2::new(x as f32, z as f32));
        let highest: Vec<_> = columns.filter_map(|c| boulder.layers(c)).map(|l| l[1] + 1).filter(|&h| h > 0).collect();
        (highest.len(), highest.into_iter().max().unwrap_or(0))
    }

    #[test]
    fn they_are_from_small_to_as_big_as_a_house() {
        for boulder in of_size(size(0.0)) {
            let (columns, high) = extent(&boulder);
            assert!((1..=5).contains(&columns) && high == 1, "{columns} {high}");
        }
        for boulder in of_size(size(1.0)) {
            let (columns, high) = extent(&boulder);
            assert!(columns > 50 && (5..=11).contains(&high), "{columns} {high}");
        }
    }

    #[test]
    fn most_are_small() {
        assert!(size(0.5) < 2.0 && size(0.9) > 4.0);
    }

    /// Those in the next cell wouldn't know of it.
    #[test]
    fn they_stay_in_their_cell_and_on_the_ground() {
        for boulder in of_size(SIZES[1]) {
            for i in 0..64 {
                let side = Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU) * REACH as f32;
                assert_eq!(boulder.layers(side), None);
            }
            assert!(boulder.layers(Vec2::ZERO).is_some_and(|[low, high]| low < 0 && high > 0));
        }
    }
}
