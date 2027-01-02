//! Where ice dragons can nest: on any level patch of high ground, none too close to another. In a new world, 20 to 30 of
//! those in the far north have a dragon, with spires of ice around it, from all the ice that was breathed there.
//!
//! A new world starts with as many as fit, by what mountains are like without the beds of rivers or boulders, as working those out takes
//! long and much memory. From then on the world keeps them, and corrects them by the real ground wherever that's loaded: see
//! `corrected`.

use crate::generate;
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;
use taiga_matter::by_seed::BySeed;
use taiga_matter::chunk::{ChunkPos, SIZE, in_chunk};
use taiga_matter::latitude::latitude;
use taiga_matter::noise::{hash, hash01, noise_over, place_hash01};
use taiga_matter::ranks::Sorts;
use taiga_matter::torus::{AROUND, closest};
use taiga_matter::{Point, torus};

/// How old dragons get, in years, and how old the youngest and the oldest are in a new world.
pub const LIVES: f32 = 400.0;
pub const YOUNGEST: f32 = 2.0;
pub const OLDEST: f32 = 360.0;
/// How many times as big as a bear the oldest get, and how many years it takes until growing slows down.
const BIGGEST: f32 = 4.5;
const GROWS: f32 = 30.0;
/// How far from its lair one hunts, in blocks.
pub const RANGE: f32 = 600.0;
/// How many have a dragon in a new world.
pub const COUNT: RangeInclusive<u32> = 20..=30;
/// How far north those are: as `latitude`, with a minus sign.
pub const NORTH: f32 = 0.75;
/// And so by how much their z is, at least and at most.
const ALONG: RangeInclusive<i32> = -10_700..=-5_300;
/// How far apart two are, at least, in blocks: so that the one that's the closest to a dragon that's out is its own.
const APART: f32 = 2.0 * RANGE + 50.0;
/// How wide the patch of ground is that one needs, all of it in one chunk, how high its lowest column is at least, and how
/// far the highest is over that at most, in blocks.
const PATCH: i32 = 8;
const HIGH: i32 = 160;
const UNEVEN: i32 = 4;
/// Where mountains are looked for in a new world: how far apart, in chunks, and how high the ground is there at least.
const LOOKS: i32 = 4;
const FOOTHILLS: i32 = 100;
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

/// How big a dragon is that's so many years old, next to a bear. It grows ever slower.
pub fn size(years: f32) -> f32 {
    1.0 + (BIGGEST - 1.0) * (1.0 + years / GROWS).ln() / (1.0 + LIVES / GROWS).ln()
}

/// Whether any with ice may be within so many blocks of here. If not, there's no need to find out where they all are.
fn may_be_near(z: i32, far: i32) -> bool {
    let z = torus::wrap(z);
    (ALONG.start() - far..=ALONG.end() + far).contains(&z)
}

/// The y of the ground in each column of a chunk, by where that is in it.
type Grounds<'a> = &'a dyn Fn(i32, i32) -> i32;

/// How far it is from the lowest to the highest column of a patch, and the y of the highest, if a dragon can nest there.
fn fits(ground: Grounds, (x, z): (i32, i32)) -> Option<(i32, i32)> {
    let inside = 0..=SIZE - PATCH;
    if !inside.contains(&x) || !inside.contains(&z) {
        return None;
    }
    let (mut low, mut high) = (i32::MAX, i32::MIN);
    for (dx, dz) in (0..PATCH).flat_map(|dx| (0..PATCH).map(move |dz| (dx, dz))) {
        let y = ground(x + dx, z + dz);
        (low, high) = (low.min(y), high.max(y));
        if low < HIGH || high - low > UNEVEN {
            return None;
        }
    }
    Some((high - low, high))
}

/// The middle of the most level patch of a chunk where a dragon can nest. It's over the highest column there, as something
/// that big can't get lower.
fn site(pos: ChunkPos, ground: Grounds) -> Option<IVec3> {
    let patches = (0..=SIZE - PATCH).flat_map(|x| (0..=SIZE - PATCH).map(move |z| (x, z)));
    let fit = patches.filter_map(|p| Some((fits(ground, p)?, p)));
    let ((_, high), (x, z)) = fit.min_by_key(|((uneven, _), _)| *uneven)?;
    Some(IVec3::new(pos.x * SIZE + x + PATCH / 2, high + 1, pos.z * SIZE + z + PATCH / 2))
}

/// Pick all that there are in a new world: as many as fit, row by row, as that packs them closely.
pub fn pick(seed: u32) -> Vec<Lair> {
    static KNOWN: BySeed<Vec<Lair>> = BySeed::new(100);
    KNOWN.get(seed, || pick_along(seed, -AROUND / 2..AROUND / 2))
}

/// As many as fit where z is in a range.
pub(crate) fn pick_along(seed: u32, z: Range<i32>) -> Vec<Lair> {
    let rough = |pos: ChunkPos, x: i32, z: i32| generate::rough_height(seed, pos.x * SIZE + x, pos.z * SIZE + z) as i32;
    let (half, step) = (AROUND / SIZE / 2, LOOKS as usize);
    let rows: Vec<i32> = (z.start / SIZE..z.end / SIZE).step_by(step).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Every patch has one of the four columns in the middle of its chunk.
    let is_high = |pos: &ChunkPos| {
        let middle = SIZE / 2;
        [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(x, z)| rough(*pos, middle - x, middle - z) >= HIGH)
    };
    let mut high: Vec<ChunkPos> = std::thread::scope(|scope| {
        let look = |rows: &[i32]| -> Vec<_> {
            let squares = rows.iter().flat_map(|&z| (-half..half).step_by(step).map(move |x| ChunkPos::new(x, z)));
            let hilly = squares.filter(|p| rough(*p, LOOKS * SIZE / 2, LOOKS * SIZE / 2) >= FOOTHILLS);
            let chunks = hilly
                .flat_map(|p| (0..LOOKS).flat_map(move |x| (0..LOOKS).map(move |z| ChunkPos::new(p.x + x, p.z + z))));
            chunks.filter(is_high).collect()
        };
        let all: Vec<_> = rows.chunks(rows.len().div_ceil(threads)).map(|r| scope.spawn(move || look(r))).collect();
        all.into_iter().flat_map(|one| one.join().expect("looking at land doesn't panic")).collect()
    });
    high.sort_by_rank(|p| (p.z, p.x));
    let mut lairs: Vec<Lair> = Vec::new();
    for pos in high {
        // Whether the ground fits is slower to tell, so that comes last.
        if has_room(&lairs, pos) {
            let heights: Vec<i32> = (0..SIZE * SIZE).map(|i| rough(pos, i / SIZE, i % SIZE)).collect();
            lairs.extend(new_in(&lairs, pos, &|x, z| heights[(x * SIZE + z) as usize]));
        }
    }
    settle(seed, &mut lairs);
    lairs
}

/// One in a chunk, if its ground fits and no other is too close.
fn new_in(lairs: &[Lair], pos: ChunkPos, ground: Grounds) -> Option<Lair> {
    let at = site(pos, ground).filter(|at| is_far(lairs, at.xz(), APART))?;
    Some(Lair { at: IVec3::new(torus::wrap(at.x), at.y, torus::wrap(at.z)), age: 0.0 })
}

/// Whether some of a chunk may be far enough from all others.
fn has_room(lairs: &[Lair], pos: ChunkPos) -> bool {
    let middle = IVec2::new(pos.x, pos.z) * SIZE + SIZE / 2;
    is_far(lairs, middle, APART - SIZE as f32)
}

fn is_far(lairs: &[Lair], from: IVec2, far: f32) -> bool {
    lairs.iter().all(|l| off(from.as_vec2(), l.at).length() >= far)
}

/// What becomes of them once the real ground of a chunk is known, if anything does. One stays as long as its patch fits,
/// and if there's none around, there's one here if the ground fits.
pub fn corrected(lairs: &[Lair], pos: ChunkPos, ground: Grounds) -> Option<Vec<Lair>> {
    let is_here = |l: &Lair| torus::wrap_chunk(ChunkPos::of_block(l.at.x, l.at.z)) == torus::wrap_chunk(pos);
    if !lairs.iter().any(is_here) && !has_room(lairs, pos) {
        return None;
    }
    let stays = |l: &Lair| {
        if !is_here(l) {
            return Some(*l);
        }
        let (x, z) = in_chunk(l.at.x, l.at.z);
        let (_, high) = fits(ground, (x - PATCH / 2, z - PATCH / 2))?;
        Some(Lair { at: l.at.with_y(high + 1), ..*l })
    };
    let mut now: Vec<_> = lairs.iter().filter_map(stays).collect();
    now.extend(new_in(&now, pos, ground));
    (now != lairs).then_some(now)
}

/// Give some in the far north their first dragons.
fn settle(seed: u32, lairs: &mut [Lair]) {
    let count = COUNT.start() + hash(seed ^ 0xD7A6, 0, 0) % (COUNT.end() - COUNT.start() + 1);
    let mut north: Vec<_> = lairs.iter_mut().filter(|l| is_north(l.at)).collect();
    north.sort_by_rank(|l| hash(seed ^ 0xD7A7, l.at.x, l.at.z));
    north.truncate(count as usize);
    let count = north.len();
    (0..).zip(north).for_each(|(i, lair)| lair.age = age(seed, i, count));
}

/// How old the dragon of one of so many is, in years. There are some of every age, and the older, the fewer.
fn age(seed: u32, i: i32, count: usize) -> f32 {
    let share = (i as f32 + hash01(seed ^ 0xD7A7, i, -1)) / count as f32;
    YOUNGEST + (OLDEST - YOUNGEST) * share.powf(1.5)
}

fn is_north(p: IVec3) -> bool {
    -latitude(p.z as f32) > NORTH
}

/// How far a place is from a lair along x and z, the short way around the world.
fn off(p: Vec2, lair: IVec3) -> Vec2 {
    p - Vec2::new(closest(lair.x as f32, p.x), closest(lair.z as f32, p.y))
}

/// The middle of the bottom of a cell.
pub(crate) fn middle_of(cell: IVec3) -> Point {
    Point::from(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

impl Lair {
    pub fn middle(&self) -> Point {
        middle_of(self.at)
    }

    /// Whether one of the first dragons lives there in a new world.
    pub fn is_first(&self) -> bool {
        self.age > 0.0
    }

    /// How far from its dragon's middle there's room for a nest, in blocks: within the ice, if there's any. See `ice`.
    pub fn beside(&self) -> f32 {
        // Without ice, there's room beside a dragon of any age.
        1.2 + 0.75 * size(if self.is_first() { self.age } else { OLDEST })
    }

    /// How high the ice over a column of the ground is, in blocks, as if its dragon had always been this old.
    fn ice(&self, seed: u32, x: i32, z: i32) -> i32 {
        let far = off(Vec2::new(x as f32, z as f32), self.at).length();
        let inside = 2.0 + 1.5 * size(self.age);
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

/// Looks up all lairs of a world.
pub type Lairs<'a> = dyn Fn() -> Arc<Vec<Lair>> + 'a;

/// The ice that dragons left in a square, given its lowest corner, its width and the y of the top of each column: how
/// high it is over the ground, by column. `lairs` is only asked for if some may be near.
pub fn ice(
    seed: u32,
    lairs: &Lairs,
    (x, z): (i32, i32),
    width: i32,
    top: impl Fn(i32, i32) -> i32,
) -> Vec<(i32, i32, i32)> {
    const REACH: i32 = 16;
    if !may_be_near(z, REACH + width) {
        return Vec::new();
    }
    let middle = Vec2::new((x + width / 2) as f32, (z + width / 2) as f32);
    let lairs = lairs();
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

    const HERE: ChunkPos = ChunkPos { x: 100, z: -500 };

    #[test]
    fn they_grow_ever_slower_from_a_bear_to_a_house() {
        assert!((size(0.0) - 1.0).abs() < 0.01 && (size(LIVES) - BIGGEST).abs() < 0.01);
        let grows = |from: f32| size(from + 20.0) - size(from);
        assert!(grows(0.0) > 2.0 * grows(60.0) && grows(60.0) > 2.0 * grows(300.0) && grows(300.0) > 0.0);
    }

    #[test]
    fn a_site_is_a_level_patch_that_is_high_and_all_in_one_chunk() {
        // It's as high as this in so many columns, and far lower in the rest.
        let patch = |wide: i32, y: i32| move |x: i32, z: i32| if x.max(z) < wide { y } else { 50 };
        let corner = IVec3::new(HERE.x * SIZE, 0, HERE.z * SIZE);
        assert_eq!(site(HERE, &patch(8, 160)), Some(corner + IVec3::new(4, 161, 4)));
        assert_eq!(site(HERE, &patch(7, 160)), None);
        assert_eq!(site(HERE, &patch(16, 159)), None);
        // Up a slope, by so many blocks from one side of a patch to the other.
        let slope = |up: i32| move |x: i32, _: i32| 200 + x * up / 7;
        assert!(site(HERE, &slope(4)).is_some() && site(HERE, &slope(6)).is_none());
        // It's over the highest column, also once that's known better.
        let hollow = |x: i32, z: i32| if (6..10).contains(&x) && (6..10).contains(&z) { 200 } else { 204 };
        assert_eq!(site(HERE, &hollow).unwrap().y, 205);
        let flat = corrected(&[], HERE, &patch(8, 200)).unwrap();
        let dip = |x: i32, z: i32| if (x, z) == (4, 4) { 200 } else { patch(8, 203)(x, z) };
        assert_eq!(corrected(&flat, HERE, &dip).unwrap()[0].at, flat[0].at.with_y(204));
        // The most level one, wherever that is.
        let ledge = |x: i32, z: i32| if x >= 6 && z >= 5 && x < 14 && z < 13 { 200 } else { 200 + (x + z) % 2 };
        assert_eq!(site(HERE, &ledge), Some(corner + IVec3::new(10, 201, 9)));
    }

    #[test]
    fn the_real_ground_decides_where_they_are() {
        let (high, low) = (|_: i32, _: i32| 200, |_: i32, _: i32| 100);
        let new = corrected(&[], HERE, &high).unwrap();
        assert_eq!(new.len(), 1);
        assert_eq!(corrected(&new, HERE, &high), None, "it's right already");
        assert_eq!(corrected(&new, HERE, &low), Some(Vec::new()));
        assert_eq!(corrected(&[], HERE, &low), None);
        // It lies on the real ground.
        assert_eq!(corrected(&new, HERE, &|_, _| 190).unwrap()[0].at, new[0].at.with_y(191));
        // Another place in the same chunk, if its own doesn't fit.
        let aside = corrected(&new, HERE, &|x, _| if x < 7 { 0 } else { 200 }).unwrap();
        assert!(aside.len() == 1 && aside[0].at.x > new[0].at.x);
        // Only one that's far enough from all others is new, the short way around the world.
        let chunks = (APART / SIZE as f32) as i32;
        let around = AROUND / SIZE;
        for (off, is_new) in [(1, false), (chunks - 1, false), (chunks + 2, true), (around - 1, false)] {
            let now = corrected(&new, ChunkPos::new(HERE.x + off, HERE.z), &high);
            assert_eq!(now.map(|now| now.len()), is_new.then_some(2), "{off}");
        }
        // From the other side of the world, it's the same chunk.
        assert_eq!(corrected(&new, ChunkPos::new(HERE.x + around, HERE.z), &low), Some(Vec::new()));
    }

    #[test]
    fn the_first_dragons_are_in_the_far_north() {
        // Some of them south of there.
        let lairs = pick_along(1, *ALONG.start()..ALONG.end() + 1_500);
        for (i, lair) in lairs.iter().enumerate() {
            assert!(is_far(&lairs[..i], lair.at.xz(), APART) && lair.at.y > HIGH, "{lair:?}");
        }
        assert!(lairs.iter().any(|l| !is_north(l.at)));
        let first: Vec<_> = lairs.iter().filter(|l| l.is_first()).collect();
        assert!(COUNT.contains(&(first.len() as u32)) && first.iter().all(|l| is_north(l.at)), "{}", first.len());
        let ages = |from: f32, to: f32| first.iter().filter(|l| (from..to).contains(&l.age)).count();
        assert!(ages(0.0, 30.0) > 2 && ages(30.0, 150.0) > 2 && ages(150.0, OLDEST) > 2);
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
