//! Animals across the whole world, as numbers: how many of each kind there are in each region.
//!
//! The world is split into squares, and each square into regions: each piece of land in it that animals can walk through is
//! one, and each piece of water. So two lakes in one square are apart, and a bridge or a canal joins what it touches. Where
//! those are is told by `Ways`, which knows what players changed.
//!
//! What's in a region works like springs. There's one number for each food source, in kcal, and one for each kind of animal:
//!
//! - eaten = how well it eats that × how much of that there is per chunk × how many eat it
//! - animals change by: how much of it they keep × kcal eaten / kcal in one − how fast they die without food − those that are eaten
//! - food sources change by: growth × (1 − how full they are) − what's eaten
//! - some go to regions beside theirs that are better: how good one is, is how fast one animal would grow in number there
//!
//! That's the same for all of them, but deer go in herds instead: see `herds`. Only where those go is left to chance.

pub mod herds;
pub mod record;

use crate::animals::Random;
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::{Weather, YEAR, latitude_warmth};
use crate::hash::HashMap;
use crate::ways::{CHUNKS, Ways};
use crate::{DAY, Land, generate};

/// How wide the squares are, in chunks.
pub const SIDE: i32 = 20;
const _: () = assert!(CHUNKS % SIDE == 0);

pub const YEAR_DAYS: usize = (YEAR / DAY) as usize;
/// How many steps a day is worked out in.
const STEPS: usize = 8;
const STEP: f32 = 1.0 / STEPS as f32;
/// How many days of summer it takes for a food source to grow as much as there can be of it, and how many a year has, about.
const GROWS_BACK: f32 = 8.0;
const SUMMER: f32 = 13.0;
/// How cold it is when nothing grows, and how much warmer for things to grow as well as they can, in °C.
const FROZEN: f32 = -9.0;
const WARMER: f32 = 10.0;
/// How big water is that's salty, in chunks.
const SEA: usize = 5000;

/// Food sources, and about how much of each grows in a year where it grows best, in kcal per square meter.
pub const FOODS: [(&str, f32); 3] = [("grass", 375.0), ("twigs", 150.0), ("small water life", 2.7)];
const FOOD: usize = FOODS.len();
const GRASS: usize = 0;
const TWIGS: usize = 1;
const WATER_LIFE: usize = 2;

pub struct Kind {
    pub name: &'static str,
    pub swims: bool,
    /// How much is in one, in kcal.
    kcal: f32,
    /// How many of the calories that it eats become animals, 0 to 1.
    keeps: f32,
    /// How many of all die in a day if there's no food.
    dies: f32,
    /// What it eats: which of `FOODS`, or after those of `KINDS`, and how well. One eats this much in a day for each that
    /// there is per chunk.
    eats: &'static [(usize, f32)],
    /// How easily they go to a better region beside theirs: how many do in a day, for each chunk of the border, each that
    /// there is per chunk, and each 1 that it's better.
    flows: f32,
    /// How many there are per chunk in a new world, where all that it eats grows as well as it can.
    starts: f32,
}

const DEER: usize = 0;
const HARE: usize = 1;
const PERCH: usize = 3;

/// These numbers are first guesses.
#[rustfmt::skip]
pub static KINDS: [Kind; 5] = [
    Kind { name: "deer", swims: false, kcal: 140_000.0, keeps: 0.5, dies: 0.04, eats: &[(GRASS, 0.5), (TWIGS, 0.2)], flows: 0.0, starts: 0.0 },
    Kind { name: "hare", swims: false, kcal: 3_600.0, keeps: 0.5, dies: 0.08, eats: &[(GRASS, 0.01), (TWIGS, 0.04)], flows: 6.0, starts: 0.2 },
    Kind { name: "wolf", swims: false, kcal: 58_000.0, keeps: 0.25, dies: 0.04, eats: &[(FOOD + DEER, 0.8), (FOOD + HARE, 4.0)], flows: 20.0, starts: 0.005 },
    Kind { name: "perch", swims: true, kcal: 390.0, keeps: 0.5, dies: 0.04, eats: &[(WATER_LIFE, 0.15)], flows: 6.0, starts: 0.4 },
    Kind { name: "pike", swims: true, kcal: 5_200.0, keeps: 0.5, dies: 0.03, eats: &[(FOOD + PERCH, 2.7)], flows: 10.0, starts: 0.02 },
];
/// How many numbers a region has: first those of `FOODS`, then those of `KINDS`.
const ALL: usize = FOOD + KINDS.len();

/// A piece of land or water, all of which can be reached without leaving its square.
#[derive(Clone)]
pub struct Region {
    /// Which square it's in, from the north, starting at the origin.
    pub square: usize,
    pub swims: bool,
    /// How many chunks it has.
    pub size: u32,
    /// How much of each food source there can be, in kcal.
    full: [f32; FOOD],
    /// How much there is of each food source, in kcal, and how many of each kind of animal.
    has: [f32; ALL],
    /// The regions beside it, and how many chunks long the border is.
    beside: Vec<(u32, u32)>,
}

#[derive(Clone)]
pub struct Regions {
    pub ways: Ways,
    /// How well each food source grows in each chunk, 0 to 1.
    fits: Vec<[f32; FOOD]>,
    pub all: Vec<Region>,
    /// Which region each chunk is part of for those that walk, and for those that swim.
    of_chunk: [Vec<u32>; 2],
    /// How well things grow in each row of squares on each day of the year, 0 to 1.
    grows: Vec<[f32; YEAR_DAYS]>,
    pub herds: Vec<herds::Herd>,
    next_tag: u32,
    random: Random,
    pub day: usize,
}

const NONE: u32 = u32::MAX;

fn chunk(i: usize) -> ChunkPos {
    ChunkPos { x: i as i32 % CHUNKS, z: i as i32 / CHUNKS }
}

fn index(x: i32, z: i32) -> usize {
    (z.rem_euclid(CHUNKS) * CHUNKS + x.rem_euclid(CHUNKS)) as usize
}

fn square_of(i: usize) -> usize {
    (i / CHUNKS as usize / SIDE as usize) * (CHUNKS / SIDE) as usize + i % CHUNKS as usize / SIDE as usize
}

fn beside(i: usize) -> [usize; 4] {
    let ChunkPos { x, z } = chunk(i);
    [index(x + 1, z), index(x - 1, z), index(x, z + 1), index(x, z - 1)]
}

fn goes(ways: &Ways, swims: bool, i: usize) -> bool {
    if swims { ways.can_swim(chunk(i)) } else { ways.can_walk(chunk(i)) }
}

/// All chunks that can be reached from each other, for those that walk or swim, if `joined` ones count as connected.
fn pieces(ways: &Ways, swims: bool, joined: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; (CHUNKS * CHUNKS) as usize];
    let mut pieces = Vec::new();
    for start in 0..seen.len() {
        if seen[start] || !goes(ways, swims, start) {
            continue;
        }
        seen[start] = true;
        let (mut piece, mut next) = (vec![start], 0);
        while let Some(&i) = piece.get(next) {
            next += 1;
            for to in beside(i) {
                if !seen[to] && goes(ways, swims, to) && joined(i, to) {
                    seen[to] = true;
                    piece.push(to);
                }
            }
        }
        pieces.push(piece);
    }
    pieces
}

impl Regions {
    /// Those of a new world.
    pub fn new(land: &Land) -> Self {
        let ways = Ways::guess(land);
        let mut salty = vec![false; (CHUNKS * CHUNKS) as usize];
        let seas = pieces(&ways, true, |_, _| true).into_iter().filter(|p| p.len() >= SEA);
        seas.flatten().for_each(|i| salty[i] = true);
        // Looking at some chunks is enough.
        const EVERY: i32 = 4;
        let n = (CHUNKS / EVERY) as usize;
        let look = |p: glam::IVec2| generate::glimpse(land.seed, p.x, p.y);
        let lies = crate::overview::overview((n, n), &std::sync::atomic::AtomicBool::new(false), look);
        let lies = lies.expect("nobody cancels it");
        let fits = (0..salty.len()).map(|i| {
            let ChunkPos { x, z } = chunk(i);
            // That starts at the corner of the world, and this at its middle.
            let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
            let lie = &lies[part(z) * n + part(x)];
            // There's hardly anything high up.
            let low = 1.0 - ((lie.height - generate::WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
            let (bare, woods) = (if lie.top.is_grassy() { 1.0 } else { 0.25 }, lie.wooded.clamp(0.0, 1.0));
            let fresh = if salty[i] { 0.0 } else { 1.0 };
            [low * bare * (1.0 - 0.6 * woods), low * (0.1 + 0.9 * woods), fresh]
        });
        let mut regions = Self::of(ways, fits.collect());
        regions.random = Random(land.seed.wrapping_mul(0x9E37_79B9));
        for region in &mut regions.all {
            region.settle();
        }
        regions.add_herds();
        regions
    }

    /// Without any animals, where each food grows this well in each chunk.
    fn of(ways: Ways, fits: Vec<[f32; FOOD]>) -> Self {
        let mut regions = Self {
            ways: ways.clone(),
            fits,
            all: Vec::new(),
            of_chunk: [Vec::new(), Vec::new()],
            grows: (0..CHUNKS / SIDE).map(|row| growing(warmth(row as usize))).collect(),
            herds: Vec::new(),
            next_tag: 0,
            random: Random(1),
            day: 0,
        };
        regions.split(ways);
        regions
    }

    /// Split the world into regions, without animals.
    fn split(&mut self, ways: Ways) {
        self.ways = ways;
        self.all.clear();
        for swims in [false, true] {
            let mut of_chunk = vec![NONE; (CHUNKS * CHUNKS) as usize];
            let first = self.all.len();
            for piece in pieces(&self.ways, swims, |a, b| square_of(a) == square_of(b)) {
                let mut full = [0.0; FOOD];
                for &i in &piece {
                    of_chunk[i] = self.all.len() as u32;
                    for (food, full) in full.iter_mut().enumerate().filter(|(food, _)| (*food == WATER_LIFE) == swims) {
                        *full += self.fits[i][food] * most(food);
                    }
                }
                let (square, size) = (square_of(piece[0]), piece.len() as u32);
                let mut has = [0.0; ALL];
                has[..FOOD].copy_from_slice(&full);
                self.all.push(Region { square, swims, size, full, has, beside: Vec::new() });
            }
            let mut borders: HashMap<(u32, u32), u32> = HashMap::default();
            for (i, &from) in of_chunk.iter().enumerate().filter(|(_, r)| **r != NONE) {
                for to in beside(i).map(|to| of_chunk[to]).into_iter().filter(|&to| to != from && to != NONE) {
                    *borders.entry((from, to)).or_default() += 1;
                }
            }
            borders.into_iter().for_each(|((from, to), long)| self.all[from as usize].beside.push((to, long)));
            // Always in the same order.
            self.all[first..].iter_mut().for_each(|r| r.beside.sort_unstable());
            self.of_chunk[usize::from(swims)] = of_chunk;
        }
    }

    /// Players changed where animals can go. Those there stay about where they are.
    pub fn change(&mut self, ways: Ways) {
        let (was, was_of) = (std::mem::take(&mut self.all), std::mem::take(&mut self.of_chunk));
        self.split(ways);
        let mut now = vec![(0, None); was.len()];
        for (was_of, now_of) in was_of.iter().zip(&self.of_chunk) {
            let mut shared: HashMap<(u32, u32), u32> = HashMap::default();
            for (&a, &b) in was_of.iter().zip(now_of).filter(|(a, b)| **a != NONE && **b != NONE) {
                *shared.entry((a, b)).or_default() += 1;
            }
            let mut shared: Vec<_> = shared.into_iter().collect();
            shared.sort_unstable();
            for part in shared.chunk_by(|a, b| a.0.0 == b.0.0) {
                let from = &was[part[0].0.0 as usize];
                let size = part.iter().map(|p| p.1).sum::<u32>() as f32;
                for &((from, to), chunks) in part {
                    let most = &mut now[from as usize];
                    *most = (*most).max((chunks, Some(to)));
                }
                for &((_, to), chunks) in part {
                    let (to, share) = (&mut self.all[to as usize], chunks as f32 / size);
                    (FOOD..ALL).for_each(|i| to.has[i] += from.has[i] * share);
                }
            }
        }
        let now: Vec<_> = now.into_iter().map(|n| n.1).collect();
        self.keep_herds(&now);
    }

    /// The region that a chunk is part of.
    pub fn at(&mut self, pos: ChunkPos, swims: bool) -> Option<&mut Region> {
        self.all.get_mut(self.of_chunk[usize::from(swims)][index(pos.x, pos.z)] as usize)
    }

    /// How many of a kind there are. Less than one is none.
    pub fn count(&self, kind: usize) -> f64 {
        self.all.iter().map(|r| r.count(kind)).filter(|n| *n >= 1.0).map(f64::from).sum()
    }

    /// Let a day pass.
    pub fn pass(&mut self) {
        let day = self.day % YEAR_DAYS;
        for _ in 0..STEPS {
            for region in &mut self.all {
                region.pass(self.grows[region.row()][day]);
            }
            self.flow();
        }
        self.day += 1;
        self.move_herds();
    }

    /// Some of each kind go to better regions beside theirs.
    fn flow(&mut self) {
        let good: Vec<[f32; KINDS.len()]> = self.all.iter().map(|r| std::array::from_fn(|k| r.good(k))).collect();
        let mut go = Vec::new();
        for (from, region) in self.all.iter().enumerate() {
            for (k, kind) in KINDS.iter().enumerate().filter(|(k, _)| region.count(*k) > 0.0) {
                let share = |(to, long): (u32, u32)| {
                    kind.flows * long as f32 / region.size as f32
                        * (good[to as usize][k] - good[from][k]).max(0.0)
                        * STEP
                };
                // No more leave than there are.
                let most = region.beside.iter().map(|b| share(*b)).sum::<f32>().max(1.0);
                let leave = |b: &(u32, u32)| (from, b.0 as usize, FOOD + k, region.count(k) * share(*b) / most);
                go.extend(region.beside.iter().map(leave).filter(|x| x.3 > 0.0));
            }
        }
        for (from, to, k, count) in go {
            self.all[from].has[k] -= count;
            self.all[to].has[k] += count;
        }
    }
}

impl Region {
    /// Which row of squares it's in.
    fn row(&self) -> usize {
        self.square / (CHUNKS / SIDE) as usize
    }

    pub fn count(&self, kind: usize) -> f32 {
        self.has[FOOD + kind]
    }

    pub fn set_count(&mut self, kind: usize, count: f32) {
        self.has[FOOD + kind] = count;
    }

    /// Give it the animals of a new world: the more food there can be for them, the more.
    fn settle(&mut self) {
        for (k, kind) in KINDS.iter().enumerate().filter(|(_, kind)| kind.swims == self.swims) {
            let of_best = |food: usize| self.full[food] / (most(food) * self.size as f32);
            let eats = |kind: &Kind| kind.eats.iter().filter(|e| e.0 < FOOD).map(|e| of_best(e.0)).fold(0.0, f32::max);
            // Hunters are where their prey can be.
            let prey = kind.eats.iter().filter(|e| e.0 >= FOOD).map(|e| eats(&KINDS[e.0 - FOOD])).fold(0.0, f32::max);
            self.has[FOOD + k] = kind.starts * self.size as f32 * eats(kind).max(prey);
        }
    }

    /// How much there is of a food source or a kind of animal, per chunk. Less than one animal is none.
    fn per_chunk(&self, what: usize) -> f32 {
        if what >= FOOD && self.has[what] < 1.0 { 0.0 } else { self.has[what] / self.size as f32 }
    }

    /// How well one of a kind is fed here: how much more of them there'd be in a day for each there is, if none were eaten.
    fn feeds(&self, kind: usize) -> f32 {
        let ate: f32 = KINDS[kind].eats.iter().map(|(what, well)| well * self.per_chunk(*what) * kcal(*what)).sum();
        KINDS[kind].keeps * ate / KINDS[kind].kcal - KINDS[kind].dies
    }

    /// How good it is here for a kind: how much more of them there'd be in a day for each there is, even if there are none.
    fn good(&self, kind: usize) -> f32 {
        let hunters = KINDS.iter().enumerate().flat_map(|(k, hunter)| hunter.eats.iter().map(move |e| (k, e)));
        let hunted =
            hunters.filter(|(_, e)| e.0 == FOOD + kind).map(|(k, e)| e.1 * self.per_chunk(FOOD + k)).sum::<f32>();
        self.feeds(kind) - hunted
    }

    /// What passes in a step here, where things grow this well.
    fn pass(&mut self, grows: f32) {
        let before = self.has;
        for (food, full) in self.full.into_iter().enumerate().filter(|(_, full)| *full > 0.0) {
            self.has[food] += full / GROWS_BACK * grows * (1.0 - before[food] / full) * STEP;
        }
        for (k, kind) in KINDS.iter().enumerate() {
            let many = before[FOOD + k];
            // Less than one is none, so it doesn't eat.
            let eaters = if many < 1.0 { 0.0 } else { many };
            let mut ate = 0.0;
            for &(what, well) in kind.eats {
                let there = if what >= FOOD && before[what] < 1.0 { 0.0 } else { before[what] };
                // There's no more than that.
                let eaten = (well * there / self.size as f32 * eaters * STEP).min(self.has[what].max(0.0));
                self.has[what] -= eaten;
                ate += eaten * kcal(what);
            }
            self.has[FOOD + k] += kind.keeps * ate / kind.kcal - many * kind.dies * STEP;
        }
    }
}

/// How much of a food source there can be in a chunk where it grows best, in kcal.
fn most(food: usize) -> f32 {
    FOODS[food].1 * (SIZE * SIZE) as f32 * GROWS_BACK / SUMMER
}

/// How much is in one of what's eaten. Food sources are counted in kcal.
fn kcal(what: usize) -> f32 {
    if what < FOOD { 1.0 } else { KINDS[what - FOOD].kcal }
}

/// How much warmer it usually is in a row of squares than at the start.
fn warmth(row: usize) -> f32 {
    latitude_warmth(((row as i32 * SIDE + SIDE / 2) * SIZE) as f32)
}

/// How well things grow on each day of the year where it's this much warmer than at the start, 0 to 1.
fn growing(warmer: f32) -> [f32; YEAR_DAYS] {
    std::array::from_fn(|day| {
        let morning = Weather::new(0, day as f64 * DAY + DAY * 9.0 / 24.0);
        ((morning.typical(0.0).temperature + warmer - FROZEN) / WARMER).clamp(0.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOLF: usize = 2;

    /// Good land for all, without any animals.
    fn region(swims: bool) -> Region {
        let full = std::array::from_fn(|food| if (food == WATER_LIFE) == swims { most(food) * 400.0 } else { 0.0 });
        let mut has = [0.0; ALL];
        has[..FOOD].copy_from_slice(&full);
        Region { square: 0, swims, size: 400, full, has, beside: Vec::new() }
    }

    #[test]
    fn some_of_the_calories_eaten_become_animals() {
        let mut here = region(false);
        here.set_count(DEER, 50.0);
        here.set_count(WOLF, 5.0);
        let before = here.has;
        here.pass(0.0);
        let stay = |kind: usize| before[FOOD + kind] * (1.0 - KINDS[kind].dies * STEP);
        let grew = (here.count(WOLF) - stay(WOLF)) * KINDS[WOLF].kcal;
        let ate = before[GRASS] + before[TWIGS] - here.has[GRASS] - here.has[TWIGS];
        let lost = stay(DEER) + KINDS[DEER].keeps * ate / KINDS[DEER].kcal - here.count(DEER);
        assert!(grew > 0.0 && (grew / (lost * KINDS[DEER].kcal) - KINDS[WOLF].keeps).abs() < 0.01, "{grew} {lost}");
    }

    #[test]
    fn those_that_eat_the_same_leave_less_for_each_other() {
        let deer = |hares: f32| {
            let mut here = region(false);
            here.set_count(DEER, 20.0);
            here.set_count(HARE, hares);
            (0..YEAR_DAYS * STEPS).for_each(|_| here.pass(0.5));
            here.count(DEER)
        };
        assert!(deer(3000.0) < 0.9 * deer(0.0));
    }

    #[test]
    fn less_than_one_animal_never_becomes_more() {
        let mut here = region(true);
        here.set_count(PERCH, 0.9);
        (0..YEAR_DAYS * STEPS).for_each(|_| here.pass(1.0));
        assert!(here.count(PERCH) < 0.9);
        here.set_count(PERCH, 2.0);
        (0..YEAR_DAYS * STEPS).for_each(|_| here.pass(1.0));
        assert!(here.count(PERCH) > 2.0);
    }

    #[test]
    fn animals_go_where_its_better_for_them_even_if_none_are_there() {
        let mut world = Regions::of(Ways::all_land(), vec![[0.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
        let (mut bare, mut rich) = (region(false), region(false));
        bare.has[GRASS] *= 0.3;
        bare.set_count(HARE, 50.0);
        (bare.beside, rich.beside) = (vec![(1, 20)], vec![(0, 20)]);
        world.all = vec![bare, rich];
        world.flow();
        let there = world.all[1].count(HARE);
        assert!(there > 0.0 && (world.all[0].count(HARE) + there - 50.0).abs() < 0.01);
        // Nobody goes back to where it's worse.
        world.flow();
        assert!(world.all[1].count(HARE) > there);
    }

    #[test]
    fn a_canal_brings_fish_to_an_empty_lake_and_a_dam_keeps_them_out() {
        let pos = |x: i32, z: i32| ChunkPos { x, z };
        let mut ways = Ways::all_land();
        for x in (2..12).chain(50..60) {
            (2..12).for_each(|z| ways.set(pos(x, z), false, true));
        }
        let mut world = Regions::of(ways.clone(), vec![[0.0, 0.0, 1.0]; (CHUNKS * CHUNKS) as usize]);
        let [full, empty] = [pos(5, 5), pos(55, 5)];
        world.at(full, true).unwrap().set_count(PERCH, 40.0);
        let after = |world: &mut Regions, days: usize| {
            (0..days).for_each(|_| world.pass());
            world.at(empty, true).unwrap().count(PERCH)
        };
        assert_eq!(after(&mut world, 10), 0.0);
        (12..50).for_each(|x| ways.set(pos(x, 5), true, true));
        world.change(ways.clone());
        let there = world.at(full, true).unwrap().count(PERCH);
        assert!(there > 10.0, "digging doesn't kill them: {there}");
        assert!(after(&mut world, 10) > 0.0);
        ways.set(pos(49, 5), true, false);
        world.change(ways);
        world.at(empty, true).unwrap().set_count(PERCH, 0.0);
        assert_eq!(after(&mut world, 10), 0.0);
    }
}
