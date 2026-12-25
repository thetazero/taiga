//! Where ice dragons can nest: on mountain peaks all over the world, none too close to another. In a new world, 20 to 30 of
//! those in the far north have a dragon, with spires of ice around it, from all the ice that was breathed there.
//!
//! They're picked once, by what mountains are like without rivers, as working those out takes long and much memory. From then
//! on the world keeps them: see `Land::lairs`.

use crate::climate::latitude;
use crate::dragons;
use crate::generate::{self, WATER_LEVEL};
use crate::hash::HashMap;
use crate::noise::{hash, hash01, noise_over, place_hash01};
use crate::torus::{AROUND, closest};
use crate::{Land, Point, torus};
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// How many have a dragon in a new world.
pub const COUNT: RangeInclusive<u32> = 20..=30;
/// How far north those are: as `latitude`, with a minus sign.
pub(crate) const NORTH: f32 = 0.75;
/// And so by how much their z is, at least and at most.
const ALONG: RangeInclusive<i32> = -10_700..=-5_300;
/// How far apart the places are from where peaks are looked for, in blocks.
const LOOKS: i32 = 400;
/// How far apart two are, at least, in blocks: so that the one that's the closest to a dragon that's out is its own.
const APART: f32 = 2.0 * dragons::RANGE + 50.0;
/// How high over the lakes a peak is, at least, in blocks.
const HIGH: f32 = 110.0;
/// How far the way up a mountain goes at a time, in blocks.
const STEPS: [f32; 6] = [64.0, 32.0, 16.0, 8.0, 4.0, 2.0];
/// How far from the highest point of a mountain the most level place is looked for, and how uneven it may be, in blocks.
const ASIDE: i32 = 9;
const UNEVEN: i32 = 4;
/// How wide the ring of ice around a lair is, how likely a column in it has a spire, and how high those are.
const RING: f32 = 3.5;
const SPIRES: f32 = 0.38;
const SPIRE: (f32, f32) = (1.0, 5.0);

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lair {
    /// Where the dragon lies, on the ground.
    pub at: IVec3,
    /// How old its dragon is in a new world, in years, or 0 if it has none.
    pub age: f32,
}

/// Whether any with ice may be within so many blocks of here. If not, there's no need to find out where they all are.
fn may_be_near(z: i32, far: i32) -> bool {
    let z = torus::wrap(z);
    (ALONG.start() - far..=ALONG.end() + far).contains(&z)
}

/// Pick all that there are in a new world: the highest peaks first, and then those that are far enough from them.
pub(crate) fn pick(seed: u32) -> Vec<Lair> {
    let rows: Vec<i32> = (-AROUND / 2..AROUND / 2).step_by(LOOKS as usize).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut tops: Vec<(i32, IVec2)> = std::thread::scope(|scope| {
        let look = |rows: &[i32]| -> Vec<_> {
            let places = rows.iter().flat_map(|&z| places_in(z));
            places.filter_map(|from| top(seed, from)).collect()
        };
        let all: Vec<_> = rows.chunks(rows.len().div_ceil(threads)).map(|r| scope.spawn(move || look(r))).collect();
        all.into_iter().flat_map(|one| one.join().expect("looking at land doesn't panic")).collect()
    });
    // Not in an order that depends on how many threads there were.
    tops.sort_unstable_by_key(|(high, at)| (-high, at.x, at.y));
    tops.dedup();
    let mut lairs: Vec<Lair> = Vec::new();
    for (_, top) in tops {
        // Whether there's room is slower to tell, so that comes last.
        if is_far(&lairs, top)
            && let Some(at) = room(seed, top).filter(|at| is_far(&lairs, at.xz()))
        {
            lairs.push(Lair { at, age: 0.0 });
        }
    }
    settle(seed, &mut lairs);
    lairs
}

/// Where peaks are looked for from at one z.
fn places_in(z: i32) -> impl Iterator<Item = Vec2> {
    (-AROUND / 2..AROUND / 2).step_by(LOOKS as usize).map(move |x| Vec2::new(x as f32, z as f32))
}

fn is_far(lairs: &[Lair], from: IVec2) -> bool {
    lairs.iter().all(|l| off(from.as_vec2(), l.at).length() > APART)
}

/// Give some in the far north their first dragons.
fn settle(seed: u32, lairs: &mut [Lair]) {
    let count = COUNT.start() + hash(seed ^ 0xD7A6, 0, 0) % (COUNT.end() - COUNT.start() + 1);
    let mut north: Vec<_> = lairs.iter_mut().filter(|l| is_north(l.at)).collect();
    north.sort_by_key(|l| hash(seed ^ 0xD7A7, l.at.x, l.at.z));
    north.truncate(count as usize);
    let count = north.len();
    (0..).zip(north).for_each(|(i, lair)| lair.age = age(seed, i, count));
}

/// How old the dragon of one of so many is, in years. There are some of every age, and the older, the fewer.
fn age(seed: u32, i: i32, count: usize) -> f32 {
    let share = (i as f32 + hash01(seed ^ 0xD7A7, i, -1)) / count as f32;
    dragons::YOUNGEST + (dragons::OLDEST - dragons::YOUNGEST) * share.powf(1.5)
}

fn is_north(p: IVec3) -> bool {
    -latitude(p.z as f32) > NORTH
}

/// How far a place is from a lair along x and z, the short way around the world.
fn off(p: Vec2, lair: IVec3) -> Vec2 {
    p - Vec2::new(closest(lair.x as f32, p.x), closest(lair.z as f32, p.y))
}

fn height(seed: u32, p: Vec2) -> f32 {
    generate::rough_height(seed, p.x as i32, p.y as i32)
}

/// The top of the mountain that a place is on, and its height, if that's high enough.
fn top(seed: u32, from: Vec2) -> Option<(i32, IVec2)> {
    // Not from the lowlands: there are many of those. Whether it's in the mountains at all is much quicker to tell.
    if generate::range(seed, from.x, from.y) < 0.2 {
        return None;
    }
    let mut at = (height(seed, from), from);
    if at.0 - (WATER_LEVEL as f32) < 20.0 {
        return None;
    }
    for step in STEPS {
        loop {
            let ways = (0..8).map(|i| Vec2::from_angle(i as f32 * std::f32::consts::TAU / 8.0) * step);
            let next = ways.map(|way| (at.1 + way).floor()).map(|p| (height(seed, p), p));
            match next.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|next| next.0 > at.0) {
                Some(next) => at = next,
                None => break,
            }
        }
    }
    let is_high = at.0 - (WATER_LEVEL as f32) >= HIGH;
    is_high.then(|| (at.0 as i32, at.1.as_ivec2().map(torus::wrap)))
}

/// The most level place by the top of a mountain, if there's room there for the biggest dragon.
fn room(seed: u32, top: IVec2) -> Option<IVec3> {
    let (x, z) = (top.x, top.y);
    let reach = (dragons::size(dragons::OLDEST) * 1.2).ceil() as i32;
    let square = |far: i32| (-far..=far).flat_map(move |dx| (-far..=far).map(move |dz| (dx, dz)));
    // None is where there's a hole under a bridge: all of it has to be whole.
    let here = |(dx, dz): (i32, i32)| {
        let (height, is_bridge) = generate::rough_shape(seed, x + dx, z + dz);
        ((dx, dz), (!is_bridge).then_some(height as i32))
    };
    let ground: HashMap<_, _> = square(ASIDE + reach).map(here).collect();
    let uneven = square(ASIDE / 3).filter_map(|(dx, dz)| {
        let (dx, dz) = (3 * dx, 3 * dz);
        let heights = square(reach).map(|(x, z)| ground[&(dx + x, dz + z)]);
        let (low, high) =
            heights.map(|y| y.map(|y| (y, y))).reduce(|a, b| Some((a?.0.min(b?.0), a?.1.max(b?.1))))??;
        Some((high - low, -high, IVec3::new(x + dx, high + 1, z + dz)))
    });
    let (uneven, _, at) = uneven.min_by_key(|u| (u.0, u.1))?;
    (uneven <= UNEVEN).then(|| IVec3::new(torus::wrap(at.x), at.y, torus::wrap(at.z)))
}

/// The middle of the bottom of a cell.
pub(crate) fn middle_of(cell: IVec3) -> Point {
    Point::from(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

impl Lair {
    pub(crate) fn middle(&self) -> Point {
        middle_of(self.at)
    }

    /// Whether one of the first dragons lives there in a new world.
    pub(crate) fn is_first(&self) -> bool {
        self.age > 0.0
    }

    /// How far from its dragon's middle there's room for a nest, in blocks: within the ice, if there's any. See `ice`.
    pub(crate) fn beside(&self) -> f32 {
        // Without ice, there's room beside a dragon of any age.
        1.2 + 0.75 * dragons::size(if self.is_first() { self.age } else { dragons::OLDEST })
    }

    /// How high the ice over a column of the ground is, in blocks, as if its dragon had always been this old.
    fn ice(&self, seed: u32, x: i32, z: i32) -> i32 {
        let far = off(Vec2::new(x as f32, z as f32), self.at).length();
        let inside = 2.0 + 1.5 * dragons::size(self.age);
        let (x, z) = (torus::wrap(x), torus::wrap(z));
        if !(inside..inside + RING).contains(&far) || place_hash01(seed ^ 0xD7A8, x, z) > SPIRES {
            return 0;
        }
        // In groups, with gaps between them.
        let thick = (noise_over(seed ^ 0xD7A9, x as f32, z as f32, 7.0) * 1.6 + 0.5).clamp(0.0, 1.0);
        let high = place_hash01(seed ^ 0xD7AA, x, z);
        (thick * (SPIRE.0 + (SPIRE.1 - SPIRE.0) * high * high)).round() as i32
    }
}

/// The ice that dragons left in a square, given its lowest corner, its width and the y of the top of each column: how
/// high it is over the ground, by column.
pub(crate) fn ice(land: &Land, (x, z): (i32, i32), width: i32, top: impl Fn(i32, i32) -> i32) -> Vec<(i32, i32, i32)> {
    const REACH: i32 = 16;
    if !may_be_near(z, REACH + width) {
        return Vec::new();
    }
    let middle = Vec2::new((x + width / 2) as f32, (z + width / 2) as f32);
    let (seed, lairs) = (land.seed(), land.lairs());
    let near = lairs.iter().filter(|l| l.is_first() && off(middle, l.at).abs().max_element() < (REACH + width) as f32);
    let columns = || (0..width).flat_map(move |dx| (0..width).map(move |dz| (x + dx, z + dz)));
    // Not down a cliff.
    let is_level = |l: &Lair, x: i32, z: i32| (top(x, z) + 1 - l.at.y).abs() <= UNEVEN;
    near.flat_map(|l| columns().filter(|c| is_level(l, c.0, c.1)).map(|(x, z)| (x, z, l.ice(seed, x, z))))
        .filter(|c| c.2 > 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_all_over_the_world_and_the_first_dragons_in_the_far_north() {
        let lairs = pick(1);
        for (i, lair) in lairs.iter().enumerate() {
            assert!(is_far(&lairs[..i], lair.at.xz()), "{lair:?}");
            assert!(lair.at.y as f32 > WATER_LEVEL as f32 + HIGH - 2.0 * UNEVEN as f32, "{lair:?}");
        }
        assert!(lairs.iter().any(|l| latitude(l.at.z as f32) > 0.0), "some are in the south");
        let first: Vec<_> = lairs.iter().filter(|l| l.is_first()).collect();
        assert!(COUNT.contains(&(first.len() as u32)) && first.iter().all(|l| is_north(l.at)), "{}", first.len());
        let ages = |from: f32, to: f32| first.iter().filter(|l| (from..to).contains(&l.age)).count();
        assert!(ages(0.0, 30.0) > 2 && ages(30.0, 150.0) > 2 && ages(150.0, dragons::OLDEST) > 2);
    }

    /// How many there are in some worlds, and how long picking them takes:
    /// `cargo test --release report_lairs -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_lairs() {
        for seed in 1..=8 {
            let start = std::time::Instant::now();
            let lairs = pick(seed);
            let took = start.elapsed();
            let north = lairs.iter().filter(|l| is_north(l.at)).count();
            let south = lairs.iter().filter(|l| l.at.z > 0).count();
            let first = lairs.iter().filter(|l| l.is_first()).count();
            println!("seed {seed}: {} in {took:?}, {north} far north, {south} south, {first} first", lairs.len());
        }
    }
}
