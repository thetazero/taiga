//! Where ice dragons live: 20 to 30 places in the far north of the whole world, each on a mountain peak, or for the young,
//! who fit in there, in a cave. A peak has spires of ice around it, from all the ice that was breathed there.

use crate::caves::Cave;
use crate::climate::latitude;
use crate::dragons::{self, ROOMY};
use crate::generate::{self, WATER_LEVEL};
use crate::hash::HashMap;
use crate::noise::{hash, hash01, noise_over, place_hash01};
use crate::torus::{AROUND, closest};
use crate::{Point, caves, torus};
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// How many there are in the world.
pub const COUNT: RangeInclusive<u32> = 20..=30;
/// How far north they are: as `latitude`, with a minus sign.
pub(crate) const NORTH: f32 = 0.75;
/// And so by how much their z is, at least and at most.
const ALONG: RangeInclusive<i32> = -10_700..=-5_300;
/// How many places are tried for each.
const TRIES: i32 = 400;
/// How far apart two are, at least, in blocks: so that the one that's the closest to a dragon that's out is its own.
const APART: f32 = 2.0 * dragons::RANGE + 50.0;
/// How high over the lakes a peak is, at least, in blocks.
const HIGH: f32 = 110.0;
/// How far the way up a mountain goes at a time, in blocks.
const STEPS: [f32; 6] = [64.0, 32.0, 16.0, 8.0, 4.0, 2.0];
/// How far from the highest point of a mountain the most level place is looked for, and how uneven it may be, in blocks.
const ASIDE: i32 = 9;
const UNEVEN: i32 = 4;
/// How far from a place a cave is looked for, in blocks, and how many places are tried before it's to be a peak.
const CAVE_NEAR: i32 = 128;
const CAVE_TRIES: i32 = 200;
/// How wide the ring of ice around a lair on a peak is, how likely a column in it has a spire, and how high those are.
const RING: f32 = 3.5;
const SPIRES: f32 = 0.38;
const SPIRE: (f32, f32) = (1.0, 5.0);

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lair {
    /// Where the dragon lies, on the ground.
    pub at: IVec3,
    /// If it's in a cave, where to stand in front of that. It's a straight, level way from there.
    pub mouth: Option<IVec3>,
    /// How old its dragon is in a new world, in years.
    pub age: f32,
}

/// All that there are in the world.
pub fn all(seed: u32) -> Arc<Vec<Lair>> {
    static KNOWN: Mutex<Vec<(u32, Arc<Vec<Lair>>)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap();
    if let Some((_, lairs)) = known.iter().find(|k| k.0 == seed) {
        return lairs.clone();
    }
    let lairs = Arc::new(scatter(seed));
    known.push((seed, lairs.clone()));
    lairs
}

/// Whether there may be any within so many blocks of here. If not, there's no need to find out where they all are, which
/// takes a while.
pub(crate) fn may_be_near(z: i32, far: i32) -> bool {
    let z = torus::wrap(z);
    (ALONG.start() - far..=ALONG.end() + far).contains(&z)
}

fn scatter(seed: u32) -> Vec<Lair> {
    let count = COUNT.start() + hash(seed ^ 0xD7A6, 0, 0) % (COUNT.end() - COUNT.start() + 1);
    let mut lairs: Vec<Lair> = Vec::new();
    // Which are left, and how many places were tried for each.
    let mut left: Vec<(i32, i32)> = (0..count as i32).map(|i| (i, 0)).collect();
    while !left.is_empty() {
        // Looking at places is slow, so it's done for all at once. Those that are too close to others look on.
        let found: Vec<_> = std::thread::scope(|scope| {
            let look = |(i, tried): (i32, i32)| {
                let age = age(seed, i, count);
                (tried..TRIES).find_map(|t| Some((lair_at(seed, i, t, age)?, t + 1)))
            };
            let all: Vec<_> = left.iter().map(|&l| scope.spawn(move || look(l))).collect();
            all.into_iter().map(|one| one.join().expect("looking at land doesn't panic")).collect()
        });
        let mut too_close = Vec::new();
        for (&(i, _), found) in left.iter().zip(found) {
            let Some((lair, tried)) = found else { continue };
            if lairs.iter().all(|l| off(lair.at.as_vec3().xz(), l.at).length() > APART) {
                lairs.push(lair);
            } else {
                too_close.push((i, tried));
            }
        }
        left = too_close;
    }
    lairs
}

/// How old the dragon of one of so many is, in years. There are some of every age, and the older, the fewer.
fn age(seed: u32, i: i32, count: u32) -> f32 {
    let share = (i as f32 + hash01(seed ^ 0xD7A7, i, -1)) / count as f32;
    dragons::YOUNGEST + (dragons::OLDEST - dragons::YOUNGEST) * share.powf(1.5)
}

/// The place that's tried for one at some try, if it's any good.
fn lair_at(seed: u32, i: i32, t: i32, age: f32) -> Option<Lair> {
    let random = |n: i32| hash01(seed ^ 0xD7A7, i, 2 * t + n);
    let x = ((random(0) - 0.5) * AROUND as f32).floor();
    let z = ALONG.start() + (random(1) * (ALONG.end() - ALONG.start()) as f32) as i32;
    let at = Vec2::new(x, z as f32);
    let is_small = dragons::size(age) < ROOMY;
    let lair = if is_small && t < CAVE_TRIES { cave(seed, at, age) } else { peak(seed, at, age) };
    lair.filter(|l| is_north(l.at))
}

fn is_north(p: IVec3) -> bool {
    -latitude(p.z as f32) > NORTH
}

/// How far a place is from a lair along x and z, the short way around the world.
fn off(p: Vec2, lair: IVec3) -> Vec2 {
    p - Vec2::new(closest(lair.x as f32, p.x), closest(lair.z as f32, p.y))
}

/// Without rivers, which takes far less time.
fn height(seed: u32, p: Vec2) -> f32 {
    generate::glimpse(seed, p.x as i32, p.y as i32).height
}

/// A lair at the top of the mountain that a place is on, if that's high enough, and there's room to lie.
fn peak(seed: u32, from: Vec2, age: f32) -> Option<Lair> {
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
    if at.0 - (WATER_LEVEL as f32) < HIGH {
        return None;
    }
    let (x, z) = (at.1.x as i32, at.1.y as i32);
    let reach = (dragons::size(age) * 1.2).ceil() as i32;
    let square = |far: i32| (-far..=far).flat_map(move |dx| (-far..=far).map(move |dz| (dx, dz)));
    // None is where there's a hole under a bridge: all of it has to be whole.
    let here = |(dx, dz): (i32, i32)| {
        let is_whole = generate::under_bridge(seed, x + dx, z + dz).is_none();
        ((dx, dz), is_whole.then(|| generate::ground(seed, x + dx, z + dz)))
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
    (uneven <= UNEVEN).then(|| Lair { at: at.with_x(torus::wrap(at.x)), mouth: None, age })
}

/// A lair in a cave by a place, if there's one.
fn cave(seed: u32, near: Vec2, age: f32) -> Option<Lair> {
    if height(seed, near) - (WATER_LEVEL as f32) < 30.0 {
        return None;
    }
    let caves = caves::near(seed, near.x as i32, near.y as i32, CAVE_NEAR);
    // A dragon wouldn't find the way out of a hall that's lower than the mouth.
    let suits = |c: &Rc<Cave>| c.mouth.y - WATER_LEVEL > 20 && c.mouth.y - c.hall.y <= 1;
    let cave = caves.into_iter().find(suits)?;
    let wrap = |p: IVec3| p.with_x(torus::wrap(p.x));
    // Right by the mouth it'd be in the wind.
    Some(Lair { at: wrap(cave.hall), mouth: Some(wrap(cave.mouth)), age })
}

/// The middle of the bottom of a cell.
pub(crate) fn middle_of(cell: IVec3) -> Point {
    Point::from(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

impl Lair {
    pub(crate) fn middle(&self) -> Point {
        middle_of(self.at)
    }

    /// How far from its dragon's middle there's room for a nest, in blocks: within the ice. See `ice`.
    pub(crate) fn beside(&self) -> f32 {
        1.2 + 0.75 * dragons::size(self.age)
    }

    /// How high the ice over a column of the ground is, in blocks, as if its dragon had always been this old.
    fn ice(&self, seed: u32, x: i32, z: i32) -> i32 {
        if self.mouth.is_some() {
            return 0;
        }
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
pub(crate) fn ice(seed: u32, (x, z): (i32, i32), width: i32, top: impl Fn(i32, i32) -> i32) -> Vec<(i32, i32, i32)> {
    const REACH: i32 = 16;
    if !may_be_near(z, REACH + width) {
        return Vec::new();
    }
    let middle = Vec2::new((x + width / 2) as f32, (z + width / 2) as f32);
    let lairs = all(seed);
    let near = lairs.iter().filter(|l| off(middle, l.at).abs().max_element() < (REACH + width) as f32);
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
    use crate::animals::{Animal, Kind};
    use crate::{Block, ChunkPos, Player, Sim, TICK, World};

    #[test]
    fn there_are_some_of_every_age_in_the_far_north() {
        let lairs = all(1);
        assert!(COUNT.contains(&(lairs.len() as u32)), "{}", lairs.len());
        for (i, lair) in lairs.iter().enumerate() {
            assert!(is_north(lair.at), "{lair:?}");
            let p = lair.at.as_vec3().xz();
            assert!(lairs[..i].iter().all(|l| off(p, l.at).length() > 2.0 * dragons::RANGE), "{lair:?}");
            assert!(lair.mouth.is_none() || dragons::size(lair.age) < ROOMY, "{lair:?}");
        }
        let ages = |from: f32, to: f32| lairs.iter().filter(|l| (from..to).contains(&l.age)).count();
        assert!(ages(0.0, 30.0) > 2 && ages(30.0, 150.0) > 2 && ages(150.0, dragons::OLDEST) > 2);
        assert!(lairs.iter().any(|l| l.mouth.is_some()) && lairs.iter().any(|l| l.mouth.is_none()));
    }

    /// Only the dragon gets ticks, on land that's there from the start. If the whole world did, it would go on for longer the
    /// busier the computer is, until all has loaded, and the dragon would be gone by then.
    #[test]
    fn one_gets_out_of_its_cave_and_back() {
        let home = IVec3::new(0, 100, 0);
        let fill = |world: &mut World, from: [i32; 3], to: [i32; 3], block: Block| {
            let (from, to) = (home + IVec3::from(from), home + IVec3::from(to));
            let cells = (from.x..=to.x).flat_map(|x| (from.z..=to.z).map(move |z| (x, z)));
            for p in cells.flat_map(|(x, z)| (from.y..=to.y).map(move |y| IVec3::new(x, y, z))) {
                world.set(p, block);
            }
        };
        let mut world = World::new(1, 2);
        ChunkPos::of_block(0, 0).within(4).into_iter().for_each(|pos| world.chunks.load(pos, Arc::default()));
        // A mountain with a hall in it, and a way there, like `caves` makes them, with snow in it.
        fill(&mut world, [-6, -1, -8], [20, -1, 8], Block::Stone);
        fill(&mut world, [-6, 0, -8], [10, 12, 8], Block::Stone);
        fill(&mut world, [-2, 0, -2], [2, 4, 2], Block::Air);
        fill(&mut world, [3, 0, -1], [10, 3, 1], Block::Air);
        fill(&mut world, [8, 0, -1], [10, 2, 1], Block::Snow);

        let lair = Lair { at: home, mouth: Some(home + IVec3::X * 12), age: dragons::YOUNGEST };
        let mut sim = Sim::empty(world, Player::at(middle_of(home)));
        // It stays in while it's warm.
        sim.time = crate::climate::WINTER + 4.0 * crate::DAY;
        let mut dragon = Animal::at(Kind::IceDragon, lair.middle());
        dragon.lair = Some(lair);
        let mut reach = |sim: &mut Sim, food: f32, there: fn(f32) -> bool| {
            dragon.food = food;
            (0..(20.0 / TICK) as u32).any(|_| {
                sim.tick_dragon(&mut dragon, &[], &[], &[]);
                there(dragon.pos.distance(lair.middle()))
            })
        };
        assert!(reach(&mut sim, 0.5, |far| far > 30.0), "it didn't get out to hunt");
        // A boulder right where it comes down, and more snow.
        fill(&mut sim.world, [14, 0, -1], [16, 5, 1], Block::Stone);
        fill(&mut sim.world, [8, 0, -1], [13, 2, 1], Block::Snow);
        assert!(reach(&mut sim, 1.0, |far| far < 1.5), "it didn't get back in");
    }
}
