//! Craters, where meteorites hit: a handful in the whole world, each with a lot of iron ore in its middle.
//!
//! Rivers go around them, so whether there's water in one comes of where it is: it's flooded if its floor is lower than the
//! big lakes.

use crate::generate::{self, WATER_LEVEL};
use crate::noise::{fractal, hash, hash01, place_hash01, smoothstep};
use crate::plan::{bend, plan, short};
use crate::torus::{AROUND, closest};
use glam::{Vec2, Vec3};
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, OnceLock};

/// How many there are in the world.
const COUNT: RangeInclusive<u32> = 5..=10;
/// How many places are tried for each, until it fits one.
const TRIES: u32 = 200;
/// How far it is from the middle to the rim, in blocks, of the smallest and the biggest.
const RADII: [f32; 2] = [26.0, 120.0];
/// How many times longer than wide one is at most: some came in at a slant.
const LONGEST: f32 = 1.7;
/// From how far across on one has a peak in the middle, where the ground sprang back.
const PEAKS: f32 = 62.0;
/// How far from the middle land is shaped by one, where the rim is at 1.
const OUT: f32 = 1.9;
/// How far the edge goes in and out at most, in the same way.
const RAGGED: f32 = 0.3;
/// How far apart the middles of two are at least, in blocks.
const APART: f32 = 1500.0;
/// How much of the rock is ore in the middle of what's left of a meteorite.
const DENSE: f32 = 0.75;

#[derive(Clone, Debug)]
pub struct Crater {
    /// Its middle, along x and z. It's a whole number of blocks, so that it's exactly as far from things as seen from
    /// around the world.
    pub middle: Vec2,
    /// The same in the plan of the world's water.
    planned: Vec2,
    /// How far it is from the middle to the rim, if it were round.
    pub radius: f32,
    /// How many times longer than wide it is, and which way that is.
    long: f32,
    way: Vec2,
    /// How much its edge goes in and out, 0 to 1.
    ragged: f32,
    /// How far the floor is below the land that was there, and how far the rim is above it, in blocks.
    deep: f32,
    rim: f32,
    /// How much of it is flat, 0 to 1.
    flat: f32,
    /// How high the peak in its middle is, over the floor.
    peak: f32,
    /// The y of the floor.
    pub floor: f32,
    salt: u32,
}

/// All that there are in the world.
pub fn all(seed: u32) -> Arc<Vec<Crater>> {
    /// Whoever needs those of one world doesn't wait for those of another.
    type Known = Vec<(u32, Arc<OnceLock<Arc<Vec<Crater>>>>)>;
    static KNOWN: Mutex<Known> = Mutex::new(Vec::new());
    thread_local! {
        static LAST: RefCell<Option<(u32, Arc<Vec<Crater>>)>> = const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if let Some((_, craters)) = last.as_ref().filter(|l| l.0 == seed) {
            return craters.clone();
        }
        let slot = {
            let mut known = KNOWN.lock().unwrap();
            let found = known.iter().find(|k| k.0 == seed).map(|k| k.1.clone());
            found.unwrap_or_else(|| {
                known.push((seed, Arc::default()));
                known[known.len() - 1].1.clone()
            })
        };
        let craters = slot.get_or_init(|| Arc::new(scatter(seed))).clone();
        *last = Some((seed, craters.clone()));
        craters
    })
}

fn scatter(seed: u32) -> Vec<Crater> {
    plan(seed).craters.iter().map(|c| c.clone().settle(seed)).collect()
}

/// How high over the big lakes the land around one is at least, in blocks.
const LOWEST: f32 = 3.0;
/// How much higher its rim may be on one side than on another, for each block that it's deep.
const STEEPEST: f32 = 0.8;

/// Choose where they are, before there are rivers, given how much room there is around a place in the plan, in blocks. How
/// high they are isn't known yet. `lie` is about how high the land will be somewhere, if that's no mountain.
pub(crate) fn sites(seed: u32, lie: impl Fn(Vec2) -> Option<f32>, room: impl Fn(Vec2) -> f32) -> Vec<Crater> {
    let count = COUNT.start() + hash(seed ^ 0xC7A7, 0, 0) % (COUNT.end() - COUNT.start() + 1);
    let mut craters: Vec<Crater> = Vec::new();
    for i in 0..count as i32 {
        let place = |t: i32| {
            let random = |salt: i32| ((hash01(seed ^ 0xC7A8, i, 2 * t + salt) - 0.5) * AROUND as f32).floor();
            Vec2::new(random(0), random(1))
        };
        let crater = Crater::new(hash(seed ^ 0xC7A9, i, 0));
        let is_apart = |p: &Vec2| craters.iter().all(|c| c.off(*p).length() > APART);
        let reach = crater.radius * crater.long.sqrt();
        let fits = |&(_, q): &(Vec2, Vec2)| {
            let ring = |far: f32| (0..16).map(move |i| q + Vec2::from_angle(i as f32 / 16.0 * TAU) * far * reach);
            // Neither in the ocean, nor where that's too steep for it to hold together.
            let is_dry = || ring(1.45).chain([q]).all(|q| lie(q).is_some_and(|l| l > LOWEST));
            room(q) > 2.0 * reach && is_dry() && {
                let rim = || ring(1.0).map(|q| lie(q).unwrap_or(0.0));
                let (low, high) = (rim().fold(f32::INFINITY, f32::min), rim().fold(0.0, f32::max));
                low > LOWEST && high - low < crater.deep * STEEPEST
            }
        };
        let found = (0..TRIES as i32).map(place).filter(is_apart).map(|p| (p, bend(seed, p))).find(fits);
        craters.extend(found.map(|(middle, planned)| Crater { middle, planned, ..crater.clone() }));
    }
    craters
}

/// Whether a place in the plan is in one of them, or this close.
pub(crate) fn is_by(craters: &[Crater], q: Vec2, far: f32) -> bool {
    craters.iter().any(|c| c.away(q) < far)
}

impl Crater {
    /// What one is like, before it's anywhere.
    fn new(salt: u32) -> Self {
        let random = |i: i32| hash01(salt, i, 0xC7A);
        // The bigger, the rarer.
        let radius = RADII[0] * (RADII[1] / RADII[0]).powf(random(0).powf(1.3));
        let deep = 1.7 * radius.powf(0.57) * (0.8 + 0.45 * random(1));
        let big = smoothstep(RADII[0], RADII[1], radius);
        Self {
            middle: Vec2::ZERO,
            planned: Vec2::ZERO,
            radius,
            long: 1.0 + (LONGEST - 1.0) * random(2).powi(2),
            way: Vec2::from_angle(random(3) * TAU),
            ragged: 0.25 + 0.75 * random(4),
            deep,
            rim: deep * (0.12 + 0.2 * random(5)),
            flat: 0.12 + 0.3 * big + 0.1 * random(6),
            peak: if radius > PEAKS { deep * (0.3 + 0.25 * random(7)) } else { 0.0 },
            floor: 0.0,
            salt,
        }
    }

    /// Find how high it is.
    fn settle(mut self, seed: u32) -> Self {
        let rim = (0..16).filter_map(|i| {
            let p = self.middle + Vec2::from_angle(i as f32 / 16.0 * TAU) * self.radius * self.long.sqrt();
            generate::dry_land(seed, p.x, p.y)
        });
        let (sum, count) = rim.fold((0.0, 0.0), |(sum, count), height| (sum + height, count + 1.0));
        self.floor = sum / f32::max(count, 1.0) - self.deep;
        self
    }

    /// How far a place in the plan is from its rim, less than 0 inside.
    pub(crate) fn away(&self, q: Vec2) -> f32 {
        short(q - self.planned).length() - self.radius * self.long.sqrt() * (1.0 + RAGGED)
    }

    /// How far a place is from the middle along x and z, the short way around the world.
    fn off(&self, p: Vec2) -> Vec2 {
        p - Vec2::new(closest(self.middle.x, p.x), closest(self.middle.y, p.y))
    }

    /// How far out a place is: 0 in the middle, 1 at the rim, which is ragged. There's nothing of it from `OUT` on.
    fn out(&self, off: Vec2) -> f32 {
        // As if it were round.
        let round = Vec2::new(off.dot(self.way) / self.long.sqrt(), off.dot(self.way.perp()) * self.long.sqrt());
        let out = round.length() / self.radius;
        if out > OUT + RAGGED {
            return out;
        }
        let across = self.radius * 0.9;
        let ragged = fractal(self.salt, off.x / across, off.y / across, 3);
        out + (RAGGED * self.ragged * ragged * smoothstep(0.0, 0.8, out)).clamp(-RAGGED, RAGGED)
    }

    /// How high it makes the land somewhere, given how high that'd be.
    fn shape(&self, off: Vec2, out: f32, height: f32) -> f32 {
        let uneven = |salt: u32, across: f32| fractal(self.salt ^ salt, off.x / across, off.y / across, 2);
        // What was thrown out is higher in some places than in others.
        let rim = self.rim * (1.0 + 0.9 * uneven(1, self.radius * 0.6)).max(0.1);
        if out >= 1.0 {
            return height + rim * ((OUT - out) / (OUT - 1.0)).clamp(0.0, 1.0).powi(3);
        }
        let floor = self.floor + 1.2 * uneven(2, 14.0);
        // What was there before shows only in how high the rim is.
        let top = self.floor + self.deep;
        let top = top + (height - top) * smoothstep(0.4, 1.0, out) + rim;
        let wall = ((out - self.flat) / (1.0 - self.flat)).max(0.0).powf(1.7);
        let peak = self.peak * smoothstep(0.26, 0.0, out + 0.05 * uneven(3, 9.0));
        floor + (top - floor) * wall + peak
    }

    /// How far what's left of the meteorite reaches from the middle, in blocks.
    fn core(&self) -> f32 {
        (self.radius * 0.15).clamp(6.0, 13.0)
    }
}

/// The crater that a place is in or by, if any, with how far it is from its middle, as `Crater::off` and `out`.
fn at(seed: u32, p: Vec2) -> Option<(Crater, Vec2, f32)> {
    let craters = all(seed);
    craters.iter().find_map(|c| {
        let off = c.off(p);
        if off.length() > c.radius * LONGEST.sqrt() * (OUT + RAGGED) {
            return None;
        }
        let out = c.out(off);
        (out < OUT).then(|| (c.clone(), off, out))
    })
}

/// How high the land is with craters in it, given how high it is without them.
pub(crate) fn shape(seed: u32, x: f32, z: f32, height: f32) -> f32 {
    at(seed, Vec2::new(x, z)).map_or(height, |(crater, off, out)| crater.shape(off, out, height))
}

/// How much of the cliffs and the like of mountains is left somewhere, 0 to 1.
pub(crate) fn spares(seed: u32, x: f32, z: f32) -> f32 {
    at(seed, Vec2::new(x, z)).map_or(1.0, |(_, _, out)| smoothstep(1.1, OUT, out))
}

/// Whether a place is within the rim of one.
pub(crate) fn is_in(seed: u32, x: f32, z: f32) -> bool {
    at(seed, Vec2::new(x, z)).is_some_and(|(_, _, out)| out < 1.0)
}

/// Whether a place is in a crater and as low as the big lakes, given how high it is there. The water is level with them.
pub(crate) fn is_flooded(seed: u32, x: f32, z: f32, height: f32) -> bool {
    height < WATER_LEVEL as f32 && is_in(seed, x, z)
}

/// Whether a column is where the meteorite hit: it's bare rock.
pub(crate) fn is_core(seed: u32, x: i32, z: i32) -> bool {
    let p = Vec2::new(x as f32, z as f32);
    at(seed, p).is_some_and(|(c, off, _)| off.length() + 2.0 * place_hash01(seed ^ 0xC7B, x, z) < c.core())
}

/// How likely rock is ore, so far from the middle of a meteorite, where its edge is at 1.
fn density(away: f32) -> f32 {
    DENSE * smoothstep(1.0, 0.5, away)
}

/// The heights at which what's rock in a column is iron ore, up to the top of the ground.
pub(crate) fn ore(seed: u32, x: i32, z: i32, top: i32) -> Vec<i32> {
    let Some((crater, off, _)) = at(seed, Vec2::new(x as f32, z as f32)) else { return Vec::new() };
    let core = crater.core();
    if off.length() > core {
        return Vec::new();
    }
    // It's as much in the peak as under it.
    let middle = crater.floor + crater.peak * 0.5;
    let high = core * 0.9 + crater.peak * 0.5;
    let is_ore = |y: &i32| {
        let away = Vec3::new(off.x / core, (*y as f32 - middle) / high, off.y / core).length();
        place_hash01(seed ^ 0xC7C ^ (*y as u32) << 12, x, z) < density(away)
    };
    ((middle - high) as i32..=top).filter(is_ore).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, ChunkPos};

    /// Fewer than there are plans kept of, so that other tests needn't plan their world again.
    const SEEDS: std::ops::Range<u32> = 1..4;

    /// Animals far away go by a quicker look, which has to be right about craters and islands.
    #[test]
    fn what_seems_deep_is() {
        let (mut flooded, mut islands) = (0, 0);
        for seed in SEEDS {
            let plan = plan(seed);
            let middles = plan.lakes.iter().filter(|l| l.lake.is_huge()).map(|l| (l.lake.middle, 700));
            let middles = middles.map(|(q, far)| (crate::plan::unbend(seed, q, None), far, false));
            let low = all(seed).iter().map(|c| (c.middle, c.radius as i32, true)).collect::<Vec<_>>();
            for (middle, far, is_crater) in middles.chain(low) {
                let steps = || (-far..=far).step_by(far as usize / 8);
                for (dx, dz) in steps().flat_map(|x| steps().map(move |z| (x, z))) {
                    let (x, z) = (middle.x as i32 + dx, middle.y as i32 + dz);
                    let p = Vec2::new(x as f32, z as f32);
                    let mut lakes = plan.lakes_by(bend(seed, p));
                    // Not pools of bogs around them.
                    if !is_in(seed, p.x, p.y) && !lakes.any(|(_, l, away)| l.lake.is_big() && away < 0.0) {
                        continue;
                    }
                    let height = generate::rough_height(seed, x, z) as i32;
                    let is_deep = height <= WATER_LEVEL - 3;
                    let lay = generate::glimpse(seed, x, z);
                    assert_eq!(generate::is_deep_lake(seed, x, z, 3), is_deep && lay.is_wet(), "{seed} {x} {z}");
                    flooded += u32::from(is_crater && is_deep);
                    islands += u32::from(!is_crater && !lay.is_wet());
                }
            }
        }
        assert!(flooded > 0 && islands > 0, "{flooded} {islands}");
    }

    #[test]
    fn they_are_on_dry_land_that_is_not_steep() {
        let mut bad = Vec::new();
        for seed in 0..5 {
            let plan = plan(seed);
            for c in all(seed).iter() {
                let ring = (0..16).map(|i| Vec2::from_angle(i as f32 / 16.0 * TAU) * c.radius * c.long.sqrt());
                let rim: Vec<_> = ring.map(|by| c.middle + by).collect();
                let is_wet = |p: &Vec2| {
                    let q = bend(seed, *p);
                    plan.land(q) < 0.0 || plan.lakes_by(q).any(|(_, l, away)| l.lake.is_big() && away < 0.0)
                };
                // In bogs, there may be pools, which are as good as level.
                let level = WATER_LEVEL as f32;
                let height = |p: &Vec2| generate::dry_land(seed, p.x, p.y).unwrap_or(level).max(level);
                let (low, high) =
                    rim.iter().map(height).fold((f32::INFINITY, 0.0_f32), |(a, b), h| (a.min(h), b.max(h)));
                if rim.iter().any(is_wet) || high - low > c.deep * 1.6 {
                    bad.push(format!("{seed}: at {}, {} deep, from {low} to {high}", c.middle, c.deep));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn there_are_a_few_in_each_world() {
        for seed in SEEDS {
            let craters = all(seed);
            assert!((5..=10).contains(&craters.len()), "{} in {seed}", craters.len());
            let radii = craters.iter().map(|c| c.radius);
            let (least, most) = radii.fold((f32::INFINITY, 0.0_f32), |(a, b), r| (a.min(r), b.max(r)));
            assert!(most > least * 1.4, "{least} {most} in {seed}");
        }
    }

    #[test]
    fn some_are_flooded_and_some_are_not() {
        let is_wet = |seed: u32, c: &Crater| {
            let near = (0..16).map(|i| c.middle + Vec2::from_angle(i as f32 / 16.0 * TAU) * c.radius * 0.3);
            near.filter(|p| generate::glimpse(seed, p.x as i32, p.y as i32).is_wet()).count() >= 8
        };
        let craters: Vec<_> = (1..4).flat_map(|s| all(s).iter().map(|c| is_wet(s, c)).collect::<Vec<_>>()).collect();
        let wet = craters.iter().filter(|w| **w).count();
        assert!(wet >= 2 && craters.len() - wet >= 5, "{wet} of {}", craters.len());
    }

    #[test]
    fn one_is_a_hollow_with_a_rim() {
        for c in (0..50).map(|i| Crater { floor: 60.0, ..Crater::new(hash(i, 0, 0)) }) {
            let before = c.floor + c.deep;
            let height = |off: Vec2| c.shape(off, c.out(off), before);
            let ways = || (0..24).map(|i| Vec2::from_angle(i as f32 / 24.0 * TAU));
            for way in ways() {
                let line: Vec<_> = (0..500).map(|i| height(way * i as f32)).collect();
                assert!(line.iter().copied().fold(0.0, f32::max) > before);
                // It's nowhere a wall that can't be climbed, nor is there a step at its end.
                assert!(line.windows(2).all(|w| (w[0] - w[1]).abs() < 2.5), "{c:?}");
                assert_eq!(line[499], before);
            }
            assert!(ways().all(|way| height(way * c.radius * 0.3) < before - c.deep * 0.4), "{c:?}");
        }
    }

    #[test]
    fn the_middle_is_mostly_iron_ore() {
        let c = all(1)[0].clone();
        let (x, z) = (c.middle.x as i32, c.middle.y as i32);
        let chunk = crate::chunk_manager::generated_for_a_test(1, ChunkPos::of_block(x, z));
        let top = generate::ground(1, x, z);
        let ore = (top - 6..top).filter(|&y| chunk.at(glam::IVec3::new(x, y, z)) == Block::IronOre).count();
        assert!(ore >= 2, "{ore}");
        assert_eq!((density(0.0), density(1.0)), (DENSE, 0.0));
        assert!(ore_in(&c, 0.0) > 0.5 && ore_in(&c, 1.5) == 0.0);
    }

    /// How much of the ground is ore this far from the middle, where what's left of the meteorite ends at 1.
    fn ore_in(c: &Crater, far: f32) -> f32 {
        let at = c.middle.as_ivec2() + glam::IVec2::new((far * c.core()) as i32, 0);
        let (low, high) = (c.floor as i32 - 2, c.floor as i32 + 1);
        let columns = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (at.x + x, at.y + z)));
        let found: usize = columns.map(|(x, z)| ore(1, x, z, high).into_iter().filter(|y| *y > low).count()).sum();
        found as f32 / (9 * (high - low)) as f32
    }
}
