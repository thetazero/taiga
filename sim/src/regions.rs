//! Animals across the whole world, as numbers: how many of each kind there are in each region.
//!
//! The world is split into squares, and each square into regions: each piece of land in it that animals can walk through is
//! one, and each piece of water. So two lakes in one square are apart, and a bridge or a canal joins what it touches. Where
//! those are is told by `Ways`, which knows what players changed. As they change more, so do the regions there: see `changes`.
//! They're saved with the world: see `squares`. Each cave is a region too: see `caves`.
//!
//! What's in a region works like springs. There's one number for each food source, in kcal, and one for each kind of animal:
//!
//! - eaten = how well it eats that × how much of that there is per chunk × how many eat it, but no more than they can
//! - animals change by: how much of it they keep × kcal they get out of what they ate / kcal in one − how fast they die
//!   without food, which is faster the colder it is, by as much as real ones use up more food: see `cold` − those that are
//!   eaten − those that freeze, below the same temperature as real ones: see `cold`
//! - food sources change by: growth × (1 − how full they are) − what's eaten − berries that freeze − tall grass that does, or
//!   that snow takes: see `frost`
//! - some go to regions beside theirs that are better: how good one is, is how fast one animal would grow in number there
//! - in winter, those that hibernate do none of that: they don't eat, aren't eaten, stay where they are, and die more slowly, by
//!   as much as they need less then
//!
//! Each region is either loaded or not: one that's only partly loaded is two, beside each other. On loaded land, animals are
//! real, and set out for better regions by the same rule. See `parts`, `real` and `fares`. What there is on it is told by the
//! real land, and read as the same numbers: see `reading`.
//!
//! That's the same for all of them, but deer and geese go in herds instead: see `herds`. Only where those go is left to
//! chance. Birds live on land, and get to all land around theirs. Those on land that eat fish get them from the water that
//! touches it.

pub(crate) mod caves;
mod changes;
pub mod fares;
mod frost;
pub mod herds;
mod kept;
pub(crate) mod kinds;
mod lie;
mod parts;
mod reading;
pub mod real;
pub mod record;
mod shared;
mod squares;

pub use kinds::{FOODS, KINDS, Kind, Layer};
pub use shared::Shared;

use crate::background::spawn_in;
use crate::bank::{banked, full_for_one};
use crate::chunk::{ChunkPos, SIZE};
use crate::climate::{Season, Weather, YEAR, day_of_year, season};
use crate::generate::WATER_LEVEL;
use crate::hash::{HashMap, HashSet};
use crate::latitude::latitude_warmth;
use crate::metrics::count_far_animals;
use crate::noise::Random;
use crate::overview::Progress;
use crate::plants::TREE;
use crate::save::Squares;
use crate::ways::{CHUNKS, SIDES, Ways};
use crate::{DAY, Flat, Land};
use kinds::{BEAVER, FOOD, Food, GETS, Goes, HUNTERS, SALMON, layer_of};
use lie::{Fits, Survey};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How wide the squares are, in chunks.
pub const SIDE: i32 = 20;
const _: () = assert!(CHUNKS % SIDE == 0);

pub const YEAR_DAYS: usize = (YEAR / DAY) as usize;
/// How many steps a day is worked out in.
pub(crate) const STEPS: usize = 8;
const STEP: f32 = 1.0 / STEPS as f32;
/// How many days of summer it takes for most food sources to grow as much as there can be of them, and how many a year has,
/// about: see `grows_back`.
pub(crate) const GROWS_BACK: f32 = 8.0;
/// The same for grass.
const GRASS_GROWS_BACK: f32 = GROWS_BACK / 1.5;
/// The same in caves, where it's always as warm. It takes long, so that few animals live there, but big ones.
pub(crate) const GROWS_BACK_BELOW: f32 = 12.0;
const SUMMER: f32 = 13.0;
/// How cold it is when nothing grows, and how much warmer for things to grow as well as they can, in °C.
const FROZEN: f32 = -9.0;
const WARMER: f32 = 10.0;
/// How much of all food is left in a new world, as animals have lived there for long.
const LEFT_OVER: f32 = 0.7;
/// Fewer of a kind than this in a region, or in a herd, are none, if they're getting fewer. There can be less than one, which
/// is one that's there some of the time, but they'd never die out in a place otherwise. More can be on their way there.
const NONE_LEFT: f32 = 0.005;
/// How many rows of squares are in each band that what becomes of animals is counted by, and how many bands there are.
const BAND: usize = 10;
/// How many squares there are.
const SQUARES: usize = ((CHUNKS / SIDE) * (CHUNKS / SIDE)) as usize;
const BANDS: usize = (CHUNKS / SIDE) as usize / BAND;
/// In how many threads it's worked out, at most.
const THREADS: usize = 8;

/// How many numbers a region has: first those of `FOODS`, then those of `KINDS`.
const ALL: usize = FOOD + KINDS.len();

/// A piece of land or water, all of which can be reached without leaving its square, or a cave.
#[derive(Clone)]
pub struct Region {
    /// Which square it's in, from the north, starting at the origin. For a cave, that's its first chunk's.
    pub square: usize,
    pub layer: Layer,
    /// How many chunks it has.
    pub size: u32,
    /// How much of each food source there can be on what isn't loaded of it, in kcal.
    full: [f32; FOOD],
    /// How much there is of each food source, in kcal, and how many of each kind of animal.
    has: [f32; ALL],
    /// If it's land: how many fish those on it found in the water before they ate.
    was: [f32; KINDS.len()],
    /// The regions beside it, and how many chunks long the border is.
    beside: Vec<(u32, u32)>,
    /// If it's land: the same for those that fly, which get over water, and the water that touches it.
    around: Vec<(u32, u32)>,
    waters: Vec<u32>,
    /// If it's a cave: the holes that it is, and the way out of it, if there's one.
    spots: Arc<[Spot]>,
    doors: Arc<[caves::Door]>,
    /// How many of its chunks are loaded, so that what's in them is real and none of these numbers: see `real`.
    real: u32,
    /// How many times as much food each kind uses up as where it's warm: see `burns`.
    burns: [f32; KINDS.len()],
    /// What beavers banked for when they don't find enough, in kcal: see `bank`.
    pub bank: f32,
    /// How much each kind likes all others together.
    room: [f32; KINDS.len()],
    /// Which share of its honey was eaten in the last step.
    robbed: f32,
}

#[derive(Clone)]
pub struct Regions {
    pub ways: Ways,
    /// How much of each food source there can be in each chunk, of `most`: see `lie`.
    fits: Fits,
    pub all: Shared,
    /// Which region the land of each chunk is part of, and its water.
    of_chunk: [Vec<u32>; 2],
    /// The dark holes in chunks, and which region each is part of.
    holes: caves::Holes,
    in_cave: HashMap<Spot, u32>,
    /// The caves that changed since the last step passed.
    remade: HashSet<usize>,
    /// Which region the other waters of a chunk are part of, if it has several: `of_chunk` is that of the largest.
    more_waters: HashMap<Spot, u32>,
    /// How well things grow in each row of squares on each day of the year, 0 to 1.
    grows: Vec<[f32; YEAR_DAYS]>,
    frost: Arc<frost::Frost>,
    pub herds: Vec<herds::Herd>,
    next_tag: u32,
    random: Random,
    /// What the weather is by, if it isn't told.
    seed: u32,
    pub day: usize,
    /// Whether it's winter, so that some hibernate.
    winter: bool,
    /// How many steps passed while it was played.
    steps: usize,
    /// The chunks that are loaded: see `real`.
    real: HashSet<usize>,
    /// The loaded parts of `all`, which has the rest.
    loaded: BTreeMap<usize, parts::Loaded>,
    /// What's known of the plants in each of `real`.
    sights: BTreeMap<usize, reading::Sight>,
    /// The first chunk of each of `all`. If its water is only the nth in every chunk it has, that many worlds of chunks are
    /// added to it.
    firsts: Vec<u32>,
    /// The numbers of the regions in each square, in order.
    in_square: Vec<Vec<u32>>,
    /// Those of `all` that no longer are a region, for new ones.
    free: Vec<u32>,
    /// The squares that changed since they were saved, and those that are already written out for that.
    unsaved: HashSet<u32>,
    packed: Squares,
    /// What became of animals since this was last taken, for each band of `BAND` rows of squares.
    tallies: Vec<Tally>,
}

/// What became of animals, by kind.
#[derive(Clone)]
struct Tally {
    /// How much each ate of each food source and kind, in kcal.
    ate: Vec<[f64; ALL]>,
    /// How many more there were where they had enough to eat, and how many fewer where they hadn't. Those that were eaten
    /// aren't in that.
    grew: [f64; KINDS.len()],
    starved: [f64; KINDS.len()],
    froze: [f64; KINDS.len()],
    /// How many there were in each step, summed up, and the same times how much more food they used in the cold.
    lived: [f64; KINDS.len()],
    burnt: [f64; KINDS.len()],
}

impl Tally {
    fn none() -> Self {
        let none = [0.0; KINDS.len()];
        Self { ate: vec![[0.0; ALL]; KINDS.len()], grew: none, starved: none, froze: none, lived: none, burnt: none }
    }

    fn add(&mut self, other: &Self) {
        let add = |to: &mut [f64], from: &[f64]| to.iter_mut().zip(from).for_each(|(to, from)| *to += from);
        self.ate.iter_mut().zip(&other.ate).for_each(|(to, from)| add(to, from));
        add(&mut self.grew, &other.grew);
        add(&mut self.starved, &other.starved);
        add(&mut self.froze, &other.froze);
        add(&mut self.lived, &other.lived);
        add(&mut self.burnt, &other.burnt);
    }

    /// How many of a kind were eaten.
    fn eaten(&self, kind: usize) -> f64 {
        self.ate.iter().map(|ate| ate[FOOD + kind]).sum::<f64>() / f64::from(KINDS[kind].kcal)
    }
}

const NONE: u32 = u32::MAX;

fn chunk(i: usize) -> ChunkPos {
    ChunkPos { x: i as i32 % CHUNKS, z: i as i32 / CHUNKS }
}

pub(crate) fn index(x: i32, z: i32) -> usize {
    (z.rem_euclid(CHUNKS) * CHUNKS + x.rem_euclid(CHUNKS)) as usize
}

fn square_of(i: usize) -> usize {
    (i / CHUNKS as usize / SIDE as usize) * (CHUNKS / SIDE) as usize + i % CHUNKS as usize / SIDE as usize
}

fn beside(i: usize) -> [usize; 4] {
    let ChunkPos { x, z } = chunk(i);
    [index(x + 1, z), index(x - 1, z), index(x, z + 1), index(x, z - 1)]
}

/// A chunk, and which of the waters in it, see `Ways::waters`, or of its dark holes. For those that walk it's always the first.
type Spot = (usize, u8);

fn spots(ways: &Ways, layer: Layer, i: usize) -> u8 {
    if layer == Layer::Water { ways.waters(chunk(i)) } else { u8::from(ways.can_walk(chunk(i))) }
}

/// Whether there's water in a chunk or beside it.
fn is_by_water(ways: &Ways, i: usize) -> bool {
    ways.can_swim(chunk(i)) || beside(i).iter().any(|&to| ways.can_swim(chunk(to)))
}

/// What `Regions::firsts` has if a region's first spot is this one.
fn first_of(i: usize, water: u8) -> u32 {
    i as u32 + u32::from(water) * (CHUNKS * CHUNKS) as u32
}

/// Where those that walk or swim get to from a spot, in the chunks beside it.
fn spots_beside(ways: &Ways, layer: Layer, (i, water): Spot) -> impl Iterator<Item = Spot> {
    let ChunkPos { x, z } = chunk(i);
    (0..SIDES.len()).flat_map(move |side| {
        let to = index(x + SIDES[side].0, z + SIDES[side].1);
        let there = if layer == Layer::Water {
            ways.swims_to(chunk(i), water, side)
        } else {
            u8::from(ways.can_walk(chunk(to)))
        };
        (0..u8::BITS as u8)
            .take_while(move |w| there >> w > 0)
            .filter(move |w| there >> w & 1 == 1)
            .map(move |w| (to, w))
    })
}

/// Go on from what a piece has to all that's beside it, as long as that's `new`: that's asked with where it's reached from.
fn spread(ways: &Ways, layer: Layer, piece: &mut Vec<Spot>, mut new: impl FnMut(Spot, Spot) -> bool) {
    let mut next = 0;
    while let Some(&spot) = piece.get(next) {
        next += 1;
        let mut reach = |to: Spot| {
            if new(spot, to) {
                piece.push(to);
            }
        };
        if layer == Layer::Water {
            spots_beside(ways, layer, spot).for_each(reach);
        } else {
            // The same, but quicker.
            let there = beside(spot.0).into_iter().filter(|&to| ways.can_walk(chunk(to)));
            there.for_each(|to| reach((to, 0)));
        }
    }
}

/// The chunks that a piece is in. One that has several of its waters is only one.
fn chunks_in(piece: &[Spot]) -> Vec<usize> {
    let mut chunks: Vec<usize> = piece.iter().map(|spot| spot.0).collect();
    if piece.iter().any(|spot| spot.1 > 0) {
        chunks.sort_unstable();
        chunks.dedup();
    }
    chunks
}

/// How much of each food there can be in one of the `count` lands or waters of a chunk where so much fits. They share it.
fn grows_on(fits: &[f32; FOOD], layer: Layer, count: u8) -> [f32; FOOD] {
    let share = 1.0 / f32::from(count.max(1));
    std::array::from_fn(|food| if Food::ALL[food].layer() == layer { fits[food] * most(food) * share } else { 0.0 })
}

/// All that can be reached from each other, for those that walk or swim, if chunks that are `joined` count as connected. `see`
/// gets one piece at a time, as all at once would take much memory.
fn each_piece(ways: &Ways, layer: Layer, joined: impl Fn(usize, usize) -> bool, mut see: impl FnMut(&[Spot])) {
    // Which spots of each chunk, as bits.
    let mut seen = vec![0u8; (CHUNKS * CHUNKS) as usize];
    let mut piece = Vec::new();
    for start in 0..seen.len() {
        for water in 0..spots(ways, layer, start) {
            if seen[start] >> water & 1 == 1 {
                continue;
            }
            seen[start] |= 1 << water;
            piece.clear();
            piece.push((start, water));
            spread(ways, layer, &mut piece, |from, to| {
                let is_new = seen[to.0] >> to.1 & 1 == 0 && joined(from.0, to.0);
                seen[to.0] |= u8::from(is_new) << to.1;
                is_new
            });
            see(&piece);
        }
    }
}

impl Regions {
    /// Those of a new world.
    pub fn new(land: &Land) -> Self {
        Self::on(land, &Self::unsaved(land.seed()), &Progress::default(), |_, _| ()).expect("nobody cancels it")
    }

    /// Where what's found out about the land of a world that isn't saved is kept.
    pub(crate) fn unsaved(seed: u32) -> PathBuf {
        std::env::temp_dir().join(format!("taiga-{seed}.survey"))
    }

    /// Where it's kept for the world in this file.
    pub(crate) fn beside(world: &Path) -> PathBuf {
        world.with_extension("survey")
    }

    /// Those of a new world, once `see` has changed where animals can go. What takes long to find out is kept in a file. It's
    /// `None` if it was cancelled.
    pub(crate) fn on(
        land: &Land,
        file: &Path,
        progress: &Progress,
        see: impl FnOnce(&mut Ways, &mut caves::Holes),
    ) -> Option<Self> {
        let mut regions = Self::settled(land.seed(), Survey::kept(land, file, progress, |_| ())?, see);
        regions.pack();
        Some(regions)
    }

    /// Those of a new world that's like this.
    fn settled(seed: u32, survey: Survey, see: impl FnOnce(&mut Ways, &mut caves::Holes)) -> Self {
        let wet = lie::wet(&survey);
        let (mut ways, fits, mut holes) = lie::fits(survey);
        see(&mut ways, &mut holes);
        let big = lie::joined_to(&ways, |i| wet.get(i));
        let mut regions = Self::with_caves(ways, fits, holes);
        regions.set_seed(seed);
        let grows = regions.average_growth();
        for region in &mut regions.all {
            region.settle(region.grows(grows[region.row()]));
            region.has[..FOOD].iter_mut().for_each(|food| *food *= LEFT_OVER);
            // Nobody else fells trees.
            if !region.has_any(kinds::BEAVER) {
                region.has[Food::Trees as usize] = region.full[Food::Trees as usize];
            }
        }
        regions.keep_salmon_in(&big);
        regions.add_herds();
        regions
    }

    /// How well things grow in each row of squares on average over a year, 0 to 1.
    fn average_growth(&self) -> Vec<f32> {
        self.grows.iter().map(|g| g.iter().sum::<f32>() / YEAR_DAYS as f32).collect()
    }

    /// What only goes by the seed.
    fn set_seed(&mut self, seed: u32) {
        (self.random, self.seed) = (Random(seed.wrapping_mul(0x9E37_79B9)), seed);
        self.frost = Arc::new(frost::Frost::of(seed, &self.grows, &self.fits.tall));
    }

    /// In a new world, salmon are only in some chunks of water. They get to others once those are joined.
    fn keep_salmon_in(&mut self, some: &[bool]) {
        let mut has = vec![false; self.all.len()];
        for (&region, _) in self.of_chunk[1].iter().zip(some).filter(|(region, some)| **region != NONE && **some) {
            has[region as usize] = true;
        }
        self.all.iter_mut().zip(has).filter(|(_, has)| !has).for_each(|(region, _)| region.set_count(SALMON, 0.0));
    }

    /// Without any animals or caves, where there can be this much of each food in each chunk, of `most`.
    #[cfg(test)]
    fn of(ways: Ways, fits: Fits) -> Self {
        Self::with_caves(ways, fits, caves::Holes::default())
    }

    /// The same with these caves.
    fn with_caves(ways: Ways, fits: Fits, holes: caves::Holes) -> Self {
        let mut regions = Self::empty(ways.clone(), fits);
        regions.holes = holes;
        regions.split(ways);
        regions
    }

    /// Before it's split into regions.
    fn empty(ways: Ways, fits: Fits) -> Self {
        Self {
            ways,
            fits,
            all: Shared::default(),
            of_chunk: Default::default(),
            holes: caves::Holes::default(),
            in_cave: HashMap::default(),
            remade: HashSet::default(),
            more_waters: HashMap::default(),
            grows: (0..CHUNKS / SIDE).map(|row| growing(warmth(row as usize))).collect(),
            frost: Arc::default(),
            herds: Vec::new(),
            next_tag: 0,
            random: Random(1),
            seed: 1,
            day: 0,
            winter: false,
            steps: 0,
            real: HashSet::default(),
            loaded: BTreeMap::new(),
            sights: BTreeMap::new(),
            firsts: Vec::new(),
            in_square: vec![Vec::new(); SQUARES],
            free: Vec::new(),
            unsaved: HashSet::default(),
            packed: Squares::new(),
            tallies: vec![Tally::none(); BANDS],
        }
    }

    /// Split the world into regions, without animals.
    fn split(&mut self, ways: Ways) {
        // They're needed while regions are added.
        self.ways = ways.clone();
        self.all.clear();
        self.more_waters.clear();
        self.in_cave.clear();
        self.of_chunk = std::array::from_fn(|_| vec![NONE; (CHUNKS * CHUNKS) as usize]);
        for layer in [Layer::Land, Layer::Water] {
            let first = self.all.len();
            let in_one_square = |a: usize, b: usize| square_of(a) == square_of(b);
            each_piece(&ways, layer, in_one_square, |piece| self.add_region(layer, piece));
            let mut borders: HashMap<(u32, u32), u32> = HashMap::default();
            for i in 0..(CHUNKS * CHUNKS) as usize {
                self.each_border(layer, i, |border| *borders.entry(border).or_default() += 1);
            }
            borders.into_iter().for_each(|((from, to), long)| self.all[from as usize].beside.push((to, long)));
            // Always in the same order.
            self.all.iter_mut().skip(first).for_each(|r| r.beside.sort_unstable());
        }
        (0..SQUARES).for_each(|square| self.find_around_of(square));
        (0..(CHUNKS * CHUNKS) as usize).for_each(|i| self.find_waters_by(i));
        self.firsts = vec![NONE; self.all.len()];
        self.add_caves();
        self.count_real();
        self.unsaved.extend(0..SQUARES as u32);
    }

    /// Tell of each border between regions in a chunk: from which to which. While several squares change, some of what's beside
    /// it may not have a region yet.
    fn each_border(&self, layer: Layer, i: usize, mut tell: impl FnMut((u32, u32))) {
        let here = self.region_at(layer, (i, 0));
        // In the middle of a region there's none.
        let several = |i: usize| layer == Layer::Water && self.more_waters.contains_key(&(i, 1));
        if here == NONE
            || beside(i).iter().all(|&to| self.region_at(layer, (to, 0)) == here && !several(to)) && !several(i)
        {
            return;
        }
        for spot in (0..spots(&self.ways, layer, i)).map(|water| (i, water)) {
            let Some(from) = self.region_of(layer, spot) else { continue };
            let to = spots_beside(&self.ways, layer, spot).filter_map(|to| self.region_of(layer, to));
            to.filter(|&to| to != from).for_each(|to| tell((from as u32, to as u32)));
        }
    }

    /// These spots are a region, without animals.
    fn add_region(&mut self, layer: Layer, piece: &[Spot]) {
        let (region, mut full) = (self.all.len() as u32, [0.0; FOOD]);
        for &(i, water) in piece {
            if water == 0 {
                self.of_chunk[layer as usize][i] = region;
            } else {
                self.more_waters.insert((i, water), region);
            }
            let grows = grows_on(&self.fits_at(i), layer, spots(&self.ways, layer, i));
            full.iter_mut().zip(grows).for_each(|(full, more)| *full += more);
        }
        let (square, size) = (square_of(piece[0].0), chunks_in(piece).len() as u32);
        let mut has = [0.0; ALL];
        has[..FOOD].copy_from_slice(&full);
        self.in_square[square].push(region);
        self.all.push(Region { square, size, full, has, ..Region::none(layer) });
    }

    /// Which region a spot of the world is part of.
    fn region_at(&self, layer: Layer, (i, water): Spot) -> u32 {
        if water == 0 { self.of_chunk[layer as usize][i] } else { self.more_waters[&(i, water)] }
    }

    /// The same, or `None` if there's none.
    fn region_of(&self, layer: Layer, (i, nth): Spot) -> Option<usize> {
        let region = match layer {
            Layer::Caves => self.in_cave.get(&(i, nth)),
            _ if nth == 0 => self.of_chunk[layer as usize].get(i),
            Layer::Water => self.more_waters.get(&(i, nth)),
            Layer::Land => None,
        };
        region.filter(|r| **r != NONE).map(|r| *r as usize)
    }

    /// Those that fly get to all land in the squares beside theirs, and in their own.
    fn find_around_of(&mut self, square: usize) {
        let land = |square: usize| {
            self.in_square[square].iter().copied().filter(|&r| self.all[r as usize].layer == Layer::Land)
        };
        let near = changes::squares_around(square).into_iter().flat_map(land);
        let near: Vec<_> = near.map(|to| (to, parts::wide(self.all[to as usize].size))).collect();
        let its: Vec<_> = land(square).collect();
        for region in its {
            self.all[region as usize].around = near.iter().copied().filter(|to| to.0 != region).collect();
        }
    }

    /// The water in a chunk and beside it touches the land there, if it's in the same square.
    fn find_waters_by(&mut self, i: usize) {
        let Some(land) = self.region_of(Layer::Land, (i, 0)) else { return };
        let near = beside(i).into_iter().filter(|to| square_of(*to) == square_of(i)).chain([i]);
        let waters: Vec<_> = near
            .flat_map(|to| (0..spots(&self.ways, Layer::Water, to)).map(move |water| (to, water)))
            .filter_map(|spot| self.region_of(Layer::Water, spot))
            .collect();
        let land = &mut self.all[land].waters;
        waters.into_iter().map(|w| w as u32).for_each(|water| {
            if !land.contains(&water) {
                land.push(water);
            }
        });
    }

    /// The region of land or water that a chunk is part of.
    pub fn at(&mut self, pos: ChunkPos, swims: bool) -> Option<&mut Region> {
        self.all.get_mut(self.of_chunk[usize::from(swims)][index(pos.x, pos.z)] as usize)
    }

    /// How many of a kind there are.
    pub fn count(&self, kind: usize) -> f64 {
        self.all.iter().filter(|r| r.suits(kind)).map(|r| f64::from(r.count(kind))).sum()
    }

    /// How many of each kind there are, in the order of `KINDS`.
    pub(crate) fn counts(&self) -> [f64; KINDS.len()] {
        let mut counts = [0.0; KINDS.len()];
        self.all.iter().for_each(|region| region.add_to(&mut counts));
        counts
    }

    /// Let a day pass.
    pub fn pass(&mut self) {
        for step in 0..STEPS {
            let time = (self.day as f64 + step as f64 / STEPS as f64) * DAY;
            self.live(&Weather::new(self.seed, time));
            self.day += (step + 1) / STEPS;
            self.move_herds(step + 1);
        }
    }

    /// What it takes to work out what happens in one of the `STEPS` of a day, in this weather. That takes a while, so it's
    /// done elsewhere, and what becomes of it is for `pass_numbers`.
    pub(crate) fn next_step(&mut self, weather: Weather) -> Step {
        // It knows of what changed until now.
        self.remade.clear();
        Step { weather, all: self.all_out(), grows: self.grows.clone(), frost: self.frost.clone() }
    }

    /// Let that step pass.
    #[cfg(test)]
    pub(crate) fn pass_step(&mut self, passed: &Passed) {
        self.pass_numbers(passed);
        self.pass_herds();
    }

    /// Let that step pass, but for what herds do then: that's for `pass_herds`. What real animals did since it was begun
    /// counts too.
    pub(crate) fn pass_numbers(&mut self, Passed { time, more, burns, robbed, banks, moves }: &Passed) {
        let remade = std::mem::take(&mut self.remade);
        let all = self.all.iter_mut().zip(more).zip(burns).zip(robbed).zip(banks).enumerate();
        // Here, as going over all regions takes a while. Where they go from here on, there are as many.
        let mut counts = [0.0; KINDS.len()];
        for (i, ((((region, more), burns), robbed), bank)) in all {
            if !remade.contains(&i) {
                (region.burns, region.robbed) = (*burns, *robbed);
                region.bank = (region.bank + bank).max(0.0);
                // Some that were eaten or left in it may have become real meanwhile.
                region.has.iter_mut().zip(more).for_each(|(has, more)| *has = (*has + more).max(0.0));
                // Or it loaded.
                region.has.iter_mut().zip(region.full).for_each(|(has, full)| *has = has.min(full));
            }
            region.add_to(&mut counts);
        }
        count_far_animals(&counts);
        // Not from or to one that isn't what it was, or nobody is left in, as they became real.
        let is_same = |m: &&caves::Move| !remade.contains(&m.from) && !remade.contains(&m.to);
        moves.iter().filter(is_same).for_each(|one| one.go(&mut self.all));
        let day = (time.rem_euclid(YEAR) / DAY) as usize % YEAR_DAYS;
        for (&region, here) in &mut self.loaded {
            here.grow(self.all[region].grows(self.grows[self.all[region].row()][day]));
        }
        self.steps += 1;
        self.day = herds::day_of(self.steps, *time);
    }

    /// What herds do once a step has passed. How many of each are real has to be counted just before: see `count_here`.
    pub(crate) fn pass_herds(&mut self) {
        self.move_herds(self.steps);
    }

    /// Which share of the honey on land around a chunk that isn't loaded was eaten in the last step.
    pub(crate) fn robbed(&self, pos: ChunkPos) -> f32 {
        self.region_of(Layer::Land, (index(pos.x, pos.z), 0)).map_or(0.0, |region| self.all[region].robbed)
    }

    /// It's this late now, so some may hibernate.
    pub(crate) fn note_season(&mut self, time: f64) {
        self.winter = is_winter(time);
    }

    /// What happens in a step in this weather.
    fn live(&mut self, weather: &Weather) {
        self.note_season(weather.time);
        let tallies = live(&mut self.all, &self.grows, &self.frost, weather);
        caves::flow(&self.all, weather).iter().for_each(|one| one.go(&mut self.all));
        tallies.iter().for_each(|some| self.tallies.iter_mut().zip(some).for_each(|(all, some)| all.add(some)));
    }
}

/// One of the `STEPS` of a day that's about to pass.
pub(crate) struct Step {
    weather: Weather,
    /// As they are before it.
    all: Shared,
    grows: Vec<[f32; YEAR_DAYS]>,
    frost: Arc<frost::Frost>,
}

/// What becomes of one.
pub(crate) struct Passed {
    time: f64,
    /// How much more there is of each food source and kind in each region.
    more: Vec<[f32; ALL]>,
    /// How cold it was, as in `Region`.
    burns: Vec<[f32; KINDS.len()]>,
    /// The same for which share of its honey was eaten.
    robbed: Vec<f32>,
    /// How much more beavers have banked.
    banks: Vec<f32>,
    /// Who goes from cave to cave after that.
    moves: Vec<caves::Move>,
}

impl Step {
    pub fn work_out(mut self) -> Passed {
        let before: Vec<_> = self.all.iter().map(|r| r.has).collect();
        let banked: Vec<_> = self.all.iter().map(|r| r.bank).collect();
        live(&mut self.all, &self.grows, &self.frost, &self.weather);
        let more = self.all.iter().zip(&before).map(|(region, before)| {
            // Fish are only noted on land while those there eat them.
            let is_there = |what: usize| what < FOOD || region.suits(what - FOOD);
            std::array::from_fn(|what| if is_there(what) { region.has[what] - before[what] } else { 0.0 })
        });
        let burns = self.all.iter().map(|r| r.burns).collect();
        let robbed = self.all.iter().map(|r| r.robbed).collect();
        let banks = self.all.iter().zip(banked).map(|(r, before)| r.bank - before).collect();
        let (more, moves) = (more.collect(), caves::flow(&self.all, &self.weather));
        Passed { time: self.weather.time, more, burns, robbed, banks, moves }
    }
}

/// What happens in all regions in a step in this weather, given how well things grow. What each of some threads tallied is
/// returned.
fn live(all: &mut Shared, grows: &[[f32; YEAR_DAYS]], frost: &frost::Frost, weather: &Weather) -> Vec<Vec<Tally>> {
    let (day, winter) = (day_of_year(weather.time) as usize % YEAR_DAYS, is_winter(weather.time));
    fish_from_land(all, false);
    let threads = all.len().div_ceil(THREADS).max(1);
    let tallies: Vec<_> = std::thread::scope(|scope| {
        let some = all.parts_mut(threads).map(|some| {
            spawn_in(scope, move || {
                let mut tallies = vec![Tally::none(); BANDS];
                for region in some {
                    let tally = &mut tallies[region.row() / BAND];
                    let before = region.has;
                    let outdoors = weather.outdoors(region.middle().with_y(WATER_LEVEL as f32));
                    for k in 0..KINDS.len() {
                        let (cold, count) = (burns(k, outdoors, false), f64::from(region.count(k)));
                        region.burns[k] = cold * hibernation_uses(k, winter);
                        tally.lived[k] += count;
                        tally.burnt[k] += count * f64::from(cold);
                    }
                    region.pass(region.grows(grows[region.row()][day]), winter, tally);
                    frost.pass(region.row(), weather.time, &mut region.has[..FOOD]);
                    region.freeze(outdoors, tally);
                    for k in 0..KINDS.len() {
                        if region.suits(k) {
                            region.set_count(k, left_of(before[FOOD + k], region.count(k)));
                        }
                    }
                }
                tallies
            })
        });
        some.collect::<Vec<_>>().into_iter().map(|t| t.join().expect("it's only sums")).collect()
    });
    fish_from_land(all, true);
    flow(all, winter);
    tallies
}

/// Those on land find the fish in the water that touches it, as if they were spread over both. Before they eat, that's
/// counted, and `ate` is once they have.
fn fish_from_land(all: &mut Shared, ate: bool) {
    for i in 0..all.len() {
        if all[i].waters.is_empty() {
            continue;
        }
        let waters = std::mem::take(&mut all[i].waters);
        let size = all[i].out() as f32;
        let share = size / (size + waters.iter().map(|&w| all[w as usize].out() as f32).sum::<f32>()).max(1.0);
        for fish in (0..KINDS.len()).filter(|k| KINDS[*k].goes == Goes::Swims) {
            let there: f32 = waters.iter().map(|&w| all[w as usize].has[FOOD + fish]).sum();
            if ate {
                let left = 1.0 - (all[i].was[fish] - all[i].has[FOOD + fish]) / there.max(1e-6);
                waters.iter().for_each(|&w| all[w as usize].has[FOOD + fish] *= left.max(0.0));
            } else {
                all[i].has[FOOD + fish] = there * share;
                all[i].was[fish] = there * share;
            }
        }
        all[i].waters = waters;
    }
}

/// Some of each kind go to better regions beside theirs.
fn flow(all: &mut Shared, winter: bool) {
    let threads = all.len().div_ceil(THREADS).max(1);
    let regions = &*all;
    let good: Vec<[f32; KINDS.len()]> = std::thread::scope(|scope| {
        let good = |r: &Region| std::array::from_fn(|k| if r.suits(k) { r.good(k, winter) } else { 0.0 });
        let some = regions.parts(threads).map(|some| spawn_in(scope, move || some.map(good).collect::<Vec<_>>()));
        some.collect::<Vec<_>>().into_iter().flat_map(|t| t.join().expect("it's only sums")).collect()
    });
    let go: Vec<_> = std::thread::scope(|scope| {
        let good = &good;
        let some = (0..regions.len()).step_by(threads).map(|first| {
            spawn_in(scope, move || {
                let some = regions.iter().enumerate().skip(first).take(threads);
                let mut go = Vec::new();
                some.for_each(|(from, region)| region.leave(from, good, winter, &mut go));
                go
            })
        });
        some.collect::<Vec<_>>().into_iter().flat_map(|t| t.join().expect("it's only sums")).collect()
    });
    for (from, to, k, count) in go {
        if k == FOOD + BEAVER {
            // They take their share of the bank along.
            let share = all[from].bank * (count / all[from].has[k].max(count)).min(1.0);
            all[from].bank -= share;
            all[to].bank += share;
        }
        all[from].has[k] -= count;
        all[to].has[k] += count;
    }
}

impl Region {
    /// Without anything in it.
    fn none(layer: Layer) -> Self {
        Self {
            square: 0,
            layer,
            size: 0,
            full: [0.0; FOOD],
            has: [0.0; ALL],
            was: [0.0; KINDS.len()],
            beside: Vec::new(),
            around: Vec::new(),
            waters: Vec::new(),
            spots: Arc::default(),
            doors: Arc::default(),
            real: 0,
            burns: [1.0; KINDS.len()],
            bank: 0.0,
            room: [0.0; KINDS.len()],
            robbed: 0.0,
        }
    }

    /// Whether a kind can live here.
    fn suits(&self, kind: usize) -> bool {
        layer_of(kind) == self.layer
    }

    /// Whether any of a kind live here.
    pub fn has_any(&self, kind: usize) -> bool {
        self.suits(kind) && self.count(kind) > 0.0
    }

    /// Where a kind can go from here, and how many chunks long the border is.
    fn ways(&self, kind: usize) -> &[(u32, u32)] {
        if KINDS[kind].goes == Goes::Flies { &self.around } else { &self.beside }
    }

    /// Who leaves for better regions in a step, as where from, where to, what and how many, given how good all are.
    fn leave(&self, from: usize, good: &[[f32; KINDS.len()]], winter: bool, go: &mut Vec<(usize, usize, usize, f32)>) {
        // From cave to cave they go by another rule.
        if self.layer == Layer::Caves {
            return;
        }
        for (k, kind) in KINDS.iter().enumerate() {
            if kind.flows == 0.0 || !self.suits(k) || self.count(k) <= 0.0 || hibernates(k, winter) {
                continue;
            }
            let share =
                |(to, long): (u32, u32)| leaves(k, long, self.spread() as u32, good[to as usize][k] - good[from][k]);
            // No more leave than there are.
            let most = self.ways(k).iter().map(|b| share(*b)).sum::<f32>().max(1.0);
            let leave = |b: &(u32, u32)| (from, b.0 as usize, FOOD + k, self.count(k) * share(*b) / most);
            go.extend(self.ways(k).iter().map(leave).filter(|x| x.3 > 0.0));
        }
    }

    /// The middle of the square that it's in.
    fn middle(&self) -> Flat {
        let (square, squares) = (self.square as i32, CHUNKS / SIDE);
        let middle = |v: i32| ((v * SIDE + SIDE / 2) * SIZE) as f32;
        Flat::new(middle(square % squares), middle(square / squares))
    }

    /// Some freeze in a step, if it's this warm here.
    fn freeze(&mut self, temperature: f32, tally: &mut Tally) {
        for (k, kind) in real::REAL.iter().enumerate() {
            let froze = if self.suits(k) { self.count(k) * kind.freezes(temperature, STEP) } else { 0.0 };
            self.set_count(k, self.count(k) - froze);
            tally.froze[k] += f64::from(froze);
        }
    }

    /// Which row of squares it's in.
    fn row(&self) -> usize {
        self.square / (CHUNKS / SIDE) as usize
    }

    pub fn count(&self, kind: usize) -> f32 {
        self.has[FOOD + kind]
    }

    /// Add how many of each kind there are.
    fn add_to(&self, counts: &mut [f64; KINDS.len()]) {
        for (kind, count) in counts.iter_mut().enumerate().filter(|(kind, _)| self.suits(*kind)) {
            *count += f64::from(self.count(kind));
        }
    }

    pub fn set_count(&mut self, kind: usize, count: f32) {
        self.has[FOOD + kind] = count;
    }

    /// Give it the animals of a new world, where things grow this well on average: about as many as live there after some
    /// years.
    fn settle(&mut self, grows: f32) {
        for k in (0..KINDS.len()).filter(|k| !herds::is_in_herds(*k)) {
            if self.suits(k) {
                self.has[FOOD + k] = self.count_in_new(k, grows);
            }
        }
        self.bank = self.full_bank();
    }

    /// How many of a kind that can live here there are in a new world, where things grow this well on average.
    fn count_in_new(&self, k: usize, grows: f32) -> f32 {
        KINDS[k].starts * self.wide() * self.thrives(k, grows)
    }

    /// How well a kind can live here, where things grow this well on average: 0 to about 1, or more where more plants grow than
    /// `most`.
    fn thrives(&self, k: usize, grows: f32) -> f32 {
        let kind = &KINDS[k];
        // Hunters live where their prey does, if there's enough of it for them.
        let prey = kind.hunts.iter().map(|h| kind.lives_on(h) * self.thrives(h.0, grows)).fold(0.0, f32::max);
        let there = |food: Food| self.full[food as usize] / self.wide();
        let finds: f32 = kind.eats.iter().map(|(food, well)| well * there(*food) * GETS).sum();
        // How many times what it needs it finds when nothing is eaten.
        let times = kind.keeps * finds / (kind.kcal * kind.dies);
        let best = |food: Food| there(food) / most(food as usize);
        let share = kind.eats.iter().map(|e| best(e.0) * real::matters(k, e)).fold(0.0, f32::max);
        prey.max(share * grows * (1.0 - 1.0 / times.max(1.0)))
    }

    /// How much there is of a food source or a kind of animal, per chunk. Those that hibernate are none.
    fn per_chunk(&self, what: usize, winter: bool) -> f32 {
        let is_none = what >= FOOD && hibernates(what - FOOD, winter);
        if is_none { 0.0 } else { self.has[what] / self.spread() }
    }

    /// How many of its chunks aren't loaded.
    fn out(&self) -> u32 {
        self.size.saturating_sub(self.real)
    }

    /// How well things grow here where they grow this well outdoors: as well all year in caves.
    fn grows(&self, outdoors: f32) -> f32 {
        if self.layer == Layer::Caves { 1.0 } else { outdoors }
    }

    /// How many chunks all of it would fill, before any of it is loaded. In caves, only their floor counts.
    fn wide(&self) -> f32 {
        if self.layer == Layer::Caves { self.floor().max(f32::MIN_POSITIVE) } else { self.size as f32 }
    }

    /// Over how many chunks what's in it is.
    fn spread(&self) -> f32 {
        if self.layer == Layer::Caves { self.wide() } else { self.out().max(1) as f32 }
    }

    /// How much is banked once the bank is full, in kcal.
    fn full_bank(&self) -> f32 {
        self.count(BEAVER) * full_for_one()
    }

    /// How much each beaver lacks until the bank is full, in kcal.
    fn lacks(&self, kind: usize) -> f32 {
        if kind != BEAVER || self.count(BEAVER) <= 0.0 {
            return 0.0;
        }
        (full_for_one() - self.bank / self.count(BEAVER)).max(0.0)
    }

    /// How much one of a kind could get out of what it finds to eat in a day here, in kcal.
    fn finds(&self, kind: usize, winter: bool) -> f32 {
        if hibernates(kind, winter) {
            return 0.0;
        }
        KINDS[kind].meals().map(|(what, well)| well * self.per_chunk(what, winter) * gets(what)).sum()
    }

    /// How many of a kind die in a day here if there's no food, of all.
    fn dies(&self, kind: usize) -> f32 {
        KINDS[kind].dies * self.burns[kind]
    }

    /// How much one of a kind has to get in a day, in kcal, for there to be no fewer of them.
    fn needs(&self, kind: usize) -> f32 {
        self.dies(kind) * KINDS[kind].kcal / KINDS[kind].keeps
    }

    /// How much it takes in a day at most: what it eats, and what its bank lacks.
    fn takes_at_most(&self, kind: usize) -> f32 {
        KINDS[kind].eats_at_most(self.burns[kind]) + self.lacks(kind) / STEP
    }

    /// How much of what it finds it takes, 0 to 1: no more than it can.
    fn appetite(&self, kind: usize, winter: bool) -> f32 {
        (self.takes_at_most(kind) / self.finds(kind, winter).max(f32::MIN_POSITIVE)).min(1.0)
    }

    /// How well one of a kind is fed here: how much more of them there'd be in a day for each there is, if none were eaten.
    fn feeds(&self, kind: usize, winter: bool) -> f32 {
        let mut ate = self.finds(kind, winter).min(self.takes_at_most(kind));
        if kind == BEAVER && self.count(BEAVER) > 0.0 {
            let bank = self.bank / self.count(BEAVER);
            ate -= banked(ate * STEP, self.needs(kind) * STEP, (bank, full_for_one())) / STEP;
        }
        KINDS[kind].keeps * ate / KINDS[kind].kcal - self.dies(kind)
    }

    /// How good it is here for a kind: how much more of them there'd be in a day for each there is, even if there are none.
    fn good(&self, kind: usize, winter: bool) -> f32 {
        if hibernates(kind, winter) {
            return self.feeds(kind, winter);
        }
        let hunts = |(k, well): &(usize, f32)| well * self.per_chunk(FOOD + k, winter) * self.appetite(*k, winter);
        self.feeds(kind, winter) - HUNTERS[kind].iter().map(hunts).sum::<f32>()
    }

    /// What passes in a step here, where things grow this well. What becomes of animals is added to `tally`.
    fn pass(&mut self, grows: f32, winter: bool, tally: &mut Tally) {
        let before = self.has;
        let appetites: [f32; KINDS.len()] =
            std::array::from_fn(|k| if self.suits(k) { self.appetite(k, winter) } else { 0.0 });
        // Those that hibernate neither eat nor are eaten.
        let is_out = |k: usize| !hibernates(k, winter);
        for (food, full) in self.full.into_iter().enumerate().filter(|(_, full)| *full > 0.0) {
            self.has[food] += regrown(food, full, before[food], grows);
        }
        let honey = self.has[Food::Honey as usize];
        for (k, kind) in KINDS.iter().enumerate() {
            if !self.suits(k) {
                continue;
            }
            let many = before[FOOD + k];
            let eaters = if is_out(k) { many } else { 0.0 };
            let mut ate = 0.0;
            for (what, well) in kind.meals() {
                let there = if what >= FOOD && !is_out(what - FOOD) { 0.0 } else { before[what] };
                // There's no more than that.
                let eaten = (well * there / self.spread() * eaters * appetites[k] * STEP).min(self.has[what].max(0.0));
                self.has[what] -= eaten;
                ate += eaten * gets(what);
                tally.ate[k][what] += f64::from(eaten * kcal(what));
            }
            if k == BEAVER {
                let banks = banked(ate, many * self.needs(k) * STEP, (self.bank, many * full_for_one()));
                (self.bank, ate) = (self.bank + banks, ate - banks);
            }
            let more = kind.keeps * ate / kind.kcal - many * self.dies(k) * STEP;
            self.has[FOOD + k] += more;
            *if more > 0.0 { &mut tally.grew[k] } else { &mut tally.starved[k] } += f64::from(more.abs());
        }
        self.robbed = if honey > 0.0 { 1.0 - self.has[Food::Honey as usize] / honey } else { 0.0 };
    }
}

/// How many days of summer it takes for a food source to grow as much as there can be of it. Trees take as long as real ones
/// where beavers felled some: those count again once they're young trees, halfway to being full-grown.
fn grows_back(food: usize) -> f32 {
    match Food::ALL[food] {
        Food::Trees => TREE.days / 2.0,
        Food::Grass => GRASS_GROWS_BACK,
        food if food.layer() == Layer::Caves => GROWS_BACK_BELOW,
        _ => GROWS_BACK,
    }
}

/// How many are left of what were so many before a step.
fn left_of(before: f32, now: f32) -> f32 {
    if now < NONE_LEFT && now < before { 0.0 } else { now }
}

fn is_winter(time: f64) -> bool {
    season(time) == Season::Winter
}

/// Whether a kind hibernates now, if it's `winter`. All of them do: they don't eat, aren't hunted, and stay where they are.
fn hibernates(kind: usize, winter: bool) -> bool {
    winter && real::REAL[kind].hibernates()
}

/// How many times as much food as where it's warm a kind uses up if it's this warm outdoors: more in the cold, and less while
/// it hibernates, as real ones do.
fn burns(kind: usize, outdoors: f32, winter: bool) -> f32 {
    let real = real::REAL[kind];
    real.burns(real.feels_away(outdoors)) * hibernation_uses(kind, winter)
}

/// How much of what it needs awake a kind uses up now, if it's `winter`: all of it, unless it hibernates.
fn hibernation_uses(kind: usize, winter: bool) -> f32 {
    real::REAL[kind].species().hibernates.as_ref().filter(|_| winter).map_or(1.0, |h| h.uses)
}

/// How much of a food source grows back in a step, where things grow this well.
fn regrown(food: usize, full: f32, has: f32, grows: f32) -> f32 {
    full / grows_back(food) * grows * (1.0 - has / full) * STEP
}

/// Which share of a kind leaves for a region that's better by so much in a step, from one of so many chunks, over a border
/// that's so many chunks long.
fn leaves(kind: usize, long: u32, size: u32, better: f32) -> f32 {
    KINDS[kind].flows * long as f32 / size.max(1) as f32 * better.max(0.0) * STEP
}

/// How much of a food source there can be in a chunk where it grows best, in kcal. Of plants that are counted, that's only
/// what `fits` is a part of, and they may be more.
fn most(food: usize) -> f32 {
    FOODS[food].1 * (SIZE * SIZE) as f32 * grows_back(food) / SUMMER
}

/// How much is in one of what's eaten. Food sources are counted in kcal.
fn kcal(what: usize) -> f32 {
    if what < FOOD { 1.0 } else { KINDS[what - FOOD].kcal }
}

/// How many kcal whatever eats it gets out of one.
fn gets(what: usize) -> f32 {
    if what < FOOD { GETS } else { kcal(what) }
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

/// How many times as much of a food source as there can be would grow back in a year at a z, if it was always eaten bare.
#[cfg(test)]
pub(crate) fn regrows_in_a_year(z: f32) -> f32 {
    growing(latitude_warmth(z)).iter().sum::<f32>() / GROWS_BACK
}

/// The chunks of two caves under the first square of `GOOD_LAND`.
#[cfg(test)]
const CAVES: [[usize; 3]; 2] = [[2, 3, 4], [8, 9, 10]];

/// Good land everywhere, with two caves, without animals. Tests share it, as it takes a while to split into regions.
#[cfg(test)]
pub(crate) static GOOD_LAND: std::sync::LazyLock<Regions> = std::sync::LazyLock::new(|| {
    let halls = caves::halls(&CAVES.map(|cave| cave.to_vec()));
    Regions::with_caves(Ways::all_land(), Fits::by(|_| [1.0; FOOD]), halls)
});

#[cfg(test)]
mod tests {
    use super::kinds::{BEAR, BEETLE, CHIPMUNK, DEER, EAGLE, HARE, OWL, PERCH, RAT, WOLF};
    use super::*;

    const GRASS: usize = Food::Grass as usize;

    /// Good land for all, without any animals.
    fn region(layer: Layer) -> Region {
        let full = std::array::from_fn(|food| if Food::ALL[food].layer() == layer { most(food) * 400.0 } else { 0.0 });
        let mut has = [0.0; ALL];
        has[..FOOD].copy_from_slice(&full);
        Region { size: 400, full, has, ..Region::none(layer) }
    }

    #[test]
    fn a_new_world_hasnt_more_animals_for_much_of_what_they_hardly_eat() {
        let mut land = GOOD_LAND.all[0].clone();
        let before = land.thrives(RAT, 1.0);
        land.full[Food::Berries as usize] *= 8.0;
        assert!((land.thrives(RAT, 1.0) / before - 1.0).abs() < 0.15);
    }

    #[test]
    fn animals_are_counted_over_all_regions_that_suit_them() {
        let (mut land, mut water) = (region(Layer::Land), region(Layer::Water));
        land.set_count(HARE, 2.0);
        land.set_count(PERCH, 7.0);
        water.set_count(PERCH, 3.0);
        let mut counts = [0.0; KINDS.len()];
        [&land, &land, &water].into_iter().for_each(|region| region.add_to(&mut counts));
        assert_eq!([HARE, PERCH, WOLF].map(|kind| counts[kind]), [4.0, 3.0, 0.0]);
    }

    #[test]
    fn some_of_the_calories_eaten_become_animals() {
        let mut here = region(Layer::Land);
        here.set_count(DEER, 50.0);
        here.set_count(WOLF, 5.0);
        let before = here.has;
        here.pass(0.0, false, &mut Tally::none());
        let stay = |kind: usize| before[FOOD + kind] * (1.0 - KINDS[kind].dies * STEP);
        let grew = (here.count(WOLF) - stay(WOLF)) * KINDS[WOLF].kcal;
        let ate: f32 = (0..FOOD).map(|food| before[food] - here.has[food]).sum();
        let lost = stay(DEER) + KINDS[DEER].keeps * GETS * ate / KINDS[DEER].kcal - here.count(DEER);
        assert!(grew > 0.0 && (grew / (lost * KINDS[DEER].kcal) - KINDS[WOLF].keeps).abs() < 0.01, "{grew} {lost}");
    }

    #[test]
    fn only_those_without_shelter_freeze_far_away() {
        let mut here = region(Layer::Land);
        [DEER, HARE, WOLF].into_iter().for_each(|kind| here.set_count(kind, 100.0));
        let mut tally = Tally::none();
        here.freeze(-20.0, &mut tally);
        assert_eq!([DEER, HARE, WOLF].map(|kind| here.count(kind)), [100.0; 3]);
        here.freeze(-47.0, &mut tally);
        let left = [DEER, HARE, WOLF].map(|kind| here.count(kind));
        assert!(left[0] < 97.0 && left[1..] == [100.0; 2], "wolves stand more, and hares have burrows: {left:?}");
        assert!((tally.froze[DEER] - f64::from(100.0 - left[0])).abs() < 1e-3);
    }

    #[test]
    fn far_away_they_need_more_food_in_the_cold_too() {
        let day = |burns: f32, food: f32| {
            let mut here = region(Layer::Land);
            here.burns = [burns; KINDS.len()];
            here.set_count(DEER, 50.0);
            here.has[..FOOD].iter_mut().for_each(|has| *has *= food);
            let before: f32 = here.has[..FOOD].iter().sum();
            (0..STEPS).for_each(|_| here.pass(0.0, false, &mut Tally::none()));
            (here.count(DEER) / 50.0 - 1.0, before - here.has[..FOOD].iter().sum::<f32>())
        };
        let (warm, cold) = (day(1.0, 0.0).0, day(1.5, 0.0).0);
        assert!((cold / warm - 1.5).abs() < 0.02, "without food: {warm} {cold}");
        let (warm, cold) = (day(1.0, 100.0), day(1.5, 100.0));
        assert!((warm.0 - cold.0).abs() < 1e-3 && cold.1 > 1.1 * warm.1, "with more than enough: {warm:?} {cold:?}");
    }

    /// Good land with so many beavers, and so many kcal banked.
    fn beavers(count: f32, bank: f32) -> Region {
        let mut here = region(Layer::Land);
        here.set_count(BEAVER, count);
        here.bank = bank;
        here
    }

    #[test]
    fn beavers_only_have_more_young_once_their_bank_is_full() {
        let pass = |bank: f32| {
            let mut here = beavers(10.0, bank);
            here.pass(0.0, false, &mut Tally::none());
            (here.count(BEAVER) - 10.0, here.bank - bank)
        };
        let full = 10.0 * full_for_one();
        let ((none, banked), (more, nothing)) = (pass(0.0), pass(full));
        assert!(none.abs() < 1e-3 && banked > 0.0, "{none} {banked}");
        assert!(more > 0.0 && nothing.abs() < 1e-3 * full, "{more} {nothing}");
        assert!(beavers(10.0, 0.0).feeds(BEAVER, false).abs() < 1e-4 && beavers(10.0, full).feeds(BEAVER, false) > 0.0);
    }

    #[test]
    fn beavers_live_on_their_bank_when_they_find_too_little_at_any_time_of_year_and_starve_without_one() {
        for winter in [false, true] {
            for bank in [10.0 * full_for_one(), 0.0] {
                let mut here = beavers(10.0, bank);
                here.has[..FOOD].iter_mut().for_each(|has| *has *= 0.01);
                let feeds = here.feeds(BEAVER, winter);
                here.pass(0.0, winter, &mut Tally::none());
                if bank > 0.0 {
                    assert!((here.count(BEAVER) - 10.0).abs() < 1e-3 && here.bank < bank && feeds.abs() < 1e-4);
                } else {
                    assert!(here.count(BEAVER) < 10.0 && feeds < 0.0);
                }
            }
        }
    }

    #[test]
    fn beavers_go_where_there_are_none_yet_as_readily_as_with_a_full_bank() {
        let feeds = |here: Region| here.feeds(BEAVER, false);
        assert!((feeds(beavers(0.0, 0.0)) - feeds(beavers(10.0, 10.0 * full_for_one()))).abs() < 1e-4);
    }

    #[test]
    fn what_became_of_animals_adds_up() {
        let mut here = region(Layer::Land);
        here.set_count(HARE, 200.0);
        here.set_count(WOLF, 5.0);
        let twigs = here.has[Food::Twigs as usize];
        let mut tally = Tally::none();
        here.pass(0.0, false, &mut tally);
        let gone = f64::from(twigs - here.has[Food::Twigs as usize]);
        assert!(gone > 0.0 && (tally.ate[HARE][Food::Twigs as usize] / gone - 1.0).abs() < 0.05);
        assert!(tally.eaten(HARE) > 0.0 && tally.eaten(DEER) == 0.0);
        let hares = 200.0 + tally.grew[HARE] - tally.starved[HARE] - tally.eaten(HARE);
        assert!((hares - f64::from(here.count(HARE))).abs() < 0.001);
    }

    #[test]
    fn in_winter_bears_and_chipmunks_only_slowly_die_off() {
        for (kind, hunter, uses) in [(BEAR, WOLF, 0.32), (CHIPMUNK, OWL, 0.06)] {
            let mut here = region(Layer::Land);
            here.burns = std::array::from_fn(|k| burns(k, 10.0, true));
            here.set_count(kind, 1000.0);
            here.set_count(hunter, 5.0);
            let food = here.has[..FOOD].to_vec();
            (0..STEPS).for_each(|_| here.pass(0.0, true, &mut Tally::none()));
            assert_eq!(here.has[..FOOD], food, "they don't eat");
            let died = 1.0 - here.count(kind) / 1000.0;
            assert!((died / (KINDS[kind].dies * uses) - 1.0).abs() < 0.02, "nothing eats them: {died}");
            assert_eq!(here.finds(hunter, true), 0.0);
            assert!(here.good(kind, false) > 0.0 && here.good(kind, true) < 0.0);
        }
    }

    #[test]
    fn those_that_hibernate_need_more_in_the_cold_too() {
        for kind in [BEAR, CHIPMUNK] {
            let [warm, cold] = [10.0, -20.0].map(|outdoors| burns(kind, outdoors, true));
            assert!(warm < cold && cold < 1.0, "{warm} {cold}");
            let awake = burns(kind, -20.0, false) / burns(kind, 10.0, false);
            assert!((cold / warm - awake).abs() < 1e-5, "as much more as when they're awake");
        }
        assert_eq!(burns(DEER, -20.0, true), burns(DEER, -20.0, false));
    }

    #[test]
    fn those_that_hibernate_dont_go_elsewhere() {
        for (winter, goes) in [(false, true), (true, false)] {
            let mut world = Regions::empty(Ways::all_land(), Fits::by(|_| [0.0; FOOD]));
            let (mut bare, mut rich) = (region(Layer::Land), region(Layer::Land));
            bare.has[..FOOD].fill(0.0);
            bare.set_count(BEAR, 50.0);
            (bare.beside, rich.beside) = (vec![(1, 20)], vec![(0, 20)]);
            world.all = [bare, rich].into_iter().collect();
            flow(&mut world.all, winter);
            assert_eq!(world.all[1].count(BEAR) > 0.0, goes);
        }
    }

    #[test]
    fn a_new_world_has_animals_only_where_enough_grows_for_them() {
        let start = |food: f32, grows: f32| {
            let mut here = region(Layer::Land);
            here.full.iter_mut().for_each(|full| *full *= food);
            here.settle(grows);
            [HARE, WOLF].map(|k| here.count(k))
        };
        let [hares, wolves] = start(1.0, 1.0);
        assert!(hares > 10.0 * wolves && wolves >= 1.0, "{hares} {wolves}");
        assert!(start(1.0, 0.5)[0] < hares);
        assert_eq!(start(1.0, 0.0), [0.0, 0.0]);
        assert_eq!(start(0.05, 1.0), [0.0, 0.0]);
    }

    #[test]
    fn however_much_there_is_to_eat_animals_only_grow_so_fast() {
        let mut here = region(Layer::Land);
        here.set_count(DEER, 2.0);
        here.has[GRASS] *= 100.0;
        let food = here.has[GRASS];
        assert!((here.good(DEER, false) - KINDS[DEER].grows).abs() < 0.001);
        (0..STEPS).for_each(|_| here.pass(0.0, false, &mut Tally::none()));
        let grew = here.count(DEER) / 2.0 - 1.0;
        assert!((grew - KINDS[DEER].grows).abs() < 0.001, "{grew}");
        // The rest is still there.
        let ate = food - here.has[GRASS];
        assert!(ate > 0.0 && ate < 2.1 * KINDS[DEER].eats_at_most(1.0) / GETS, "{ate}");
    }

    #[test]
    fn those_that_eat_the_same_leave_less_for_each_other() {
        let deer = |hares: f32| {
            let mut here = region(Layer::Land);
            here.set_count(DEER, 60.0);
            here.set_count(HARE, hares);
            (0..YEAR_DAYS * STEPS).for_each(|_| here.pass(0.5, false, &mut Tally::none()));
            here.count(DEER)
        };
        assert!(deer(6000.0) < 0.9 * deer(0.0));
    }

    #[test]
    fn less_than_one_lives_by_the_same_rules_as_more() {
        let after_a_day = |count: f32, food: f32| {
            let mut here = region(Layer::Land);
            here.has[..FOOD].iter_mut().for_each(|has| *has *= food);
            [HARE, BEAR].iter().for_each(|k| here.set_count(*k, count));
            (0..STEPS).for_each(|_| here.pass(0.0, false, &mut Tally::none()));
            [HARE, BEAR].map(|k| here.count(k) / count)
        };
        for food in [1.0, 0.0] {
            let (few, more) = (after_a_day(0.5, food), after_a_day(2.0, food));
            assert!(
                (0..2).all(|k| (few[k] - more[k]).abs() < 0.01 && (few[k] > 1.0) == (food > 0.0)),
                "{few:?} {more:?}"
            );
        }
    }

    #[test]
    fn animals_die_out_in_a_place_once_hardly_any_are_left_and_getting_fewer() {
        assert_eq!([left_of(0.5, 0.4), left_of(0.0051, 0.0049), left_of(0.001, 0.0011)], [0.4, 0.0, 0.0011]);
    }

    #[test]
    fn animals_go_where_its_better_for_them_even_if_none_are_there() {
        let mut world = Regions::empty(Ways::all_land(), Fits::by(|_| [0.0; FOOD]));
        let (mut bare, mut rich) = (region(Layer::Land), region(Layer::Land));
        bare.has[Food::Twigs as usize] *= 0.1;
        bare.set_count(HARE, 50.0);
        (bare.beside, rich.beside) = (vec![(1, 20)], vec![(0, 20)]);
        world.all = [bare, rich].into_iter().collect();
        flow(&mut world.all, false);
        let there = world.all[1].count(HARE);
        assert!(there > 0.0 && (world.all[0].count(HARE) + there - 50.0).abs() < 0.01);
        // Nobody goes back to where it's worse.
        flow(&mut world.all, false);
        assert!(world.all[1].count(HARE) > there);
    }

    #[test]
    fn beavers_that_go_elsewhere_take_their_share_of_the_bank_along() {
        let mut world = Regions::empty(Ways::all_land(), Fits::by(|_| [0.0; FOOD]));
        let (mut bare, mut rich) = (beavers(50.0, 5000.0), region(Layer::Land));
        bare.has[..FOOD].iter_mut().for_each(|has| *has *= 0.1);
        (bare.beside, rich.beside) = (vec![(1, 20)], vec![(0, 20)]);
        world.all = [bare, rich].into_iter().collect();
        flow(&mut world.all, false);
        let [left, there] = [0, 1].map(|i| (world.all[i].count(BEAVER), world.all[i].bank));
        assert!(there.0 > 0.0 && (left.1 + there.1 - 5000.0).abs() < 0.1);
        assert!((left.1 / left.0 - 100.0).abs() < 0.1 && (there.1 / there.0 - 100.0).abs() < 0.1, "{left:?} {there:?}");
    }

    #[test]
    fn those_in_a_cave_are_in_the_same_one_after_it_was_loaded_and_when_land_changes() {
        let mut world = GOOD_LAND.clone();
        let count = |world: &Regions| {
            CAVES.map(|cave| world.all[world.region_of(Layer::Caves, (cave[0], 0)).unwrap()].count(BEETLE))
        };
        let here = world.region_of(Layer::Caves, (CAVES[0][0], 0)).unwrap();
        world.all[here].set_count(BEETLE, 30.0);
        let square: Vec<_> = (0..SIDE).flat_map(|x| (0..SIDE).map(move |z| ChunkPos { x, z })).collect();
        let heads: Vec<_> = square.iter().flat_map(|pos| world.load(*pos, |_| true)).collect();
        let is_in = |head: &real::Head| {
            let pos = ChunkPos::of_block(head.at.x.floor() as i32, head.at.z.floor() as i32);
            CAVES[0].contains(&index(pos.x, pos.z))
        };
        assert!(heads.len() == 30 && heads.iter().all(is_in));
        square.iter().for_each(|pos| world.unload(*pos, []));
        heads.into_iter().for_each(|head| world.leave(head));
        assert_eq!(count(&world), [30.0, 0.0]);
        let mut ways = Ways::all_land();
        (0..CHUNKS).for_each(|x| ways.set(ChunkPos { x, z: 5 }, true, true));
        world.change(ways);
        assert_eq!(count(&world), [30.0, 0.0]);
    }

    #[test]
    fn a_change_leaves_as_much_food_as_there_was() {
        let mut world = GOOD_LAND.clone();
        world.all.iter_mut().for_each(|r| r.has[GRASS] *= 0.25);
        let grass = |world: &Regions| world.all.iter().map(|r| f64::from(r.has[GRASS])).sum::<f64>();
        let before = grass(&world);
        let mut ways = Ways::all_land();
        (0..CHUNKS).for_each(|x| ways.set(ChunkPos { x, z: 5 }, true, true));
        world.change(ways);
        assert!((grass(&world) / before - 1.0).abs() < 0.001);
    }

    #[test]
    fn trees_grow_back_as_fast_as_real_ones_are_young_trees() {
        let days = |food: Food| {
            let grown = |days: &i32| {
                let steps = 0..days * STEPS as i32;
                steps.fold(0.0, |has, _| has + regrown(food as usize, 1.0, has, 1.0)) > 0.63
            };
            (1..100).find(grown).unwrap() as f32
        };
        assert!(
            (days(Food::Trees) - TREE.days / 2.0).abs() <= 1.0 && (days(Food::Grass) - GRASS_GROWS_BACK).abs() <= 1.0
        );
    }

    #[test]
    fn those_on_land_eat_fish_from_the_water_that_touches_it() {
        let mut ways = Ways::all_land();
        (5..10).for_each(|x| ways.set(ChunkPos { x, z: 5 }, false, true));
        let mut world = Regions::of(ways, Fits::by(|_| [0.0; FOOD]));
        let (land, water) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 5, z: 5 });
        world.at(water, true).unwrap().set_count(PERCH, 100.0);
        world.at(land, false).unwrap().set_count(EAGLE, 10.0);
        fish_from_land(&mut world.all, false);
        let found = world.at(land, false).unwrap().count(PERCH);
        assert!((found - 100.0 * 395.0 / 400.0).abs() < 0.1, "{found}");
        world.at(land, false).unwrap().pass(0.0, false, &mut Tally::none());
        let ate = found - world.at(land, false).unwrap().count(PERCH);
        fish_from_land(&mut world.all, true);
        let left = world.at(water, true).unwrap().count(PERCH);
        assert!(ate > 0.0 && (100.0 - ate - left).abs() < 0.01, "{ate} {left}");
        assert_eq!(world.count(PERCH), f64::from(left), "each is only counted once");
    }

    #[test]
    fn what_real_animals_did_while_a_step_was_worked_out_still_counts() {
        let mut world = GOOD_LAND.clone();
        world.all[7].set_count(HARE, 50.0);
        let mut other = world.clone();
        let weather = Weather::new(1, DAY);
        let passed = world.next_step(weather.clone()).work_out();
        other.live(&weather);
        // Without that, it's as if it had been done at once.
        let mut same = world.clone();
        same.pass_step(&passed);
        assert!((same.all[7].count(HARE) - other.all[7].count(HARE)).abs() < 0.001);
        assert!((same.all[7].has[GRASS] / other.all[7].has[GRASS] - 1.0).abs() < 0.001);
        // Five of them became real meanwhile.
        world.all[7].set_count(HARE, 45.0);
        world.pass_step(&passed);
        assert!((other.all[7].count(HARE) - world.all[7].count(HARE) - 5.0).abs() < 0.001);
        // There's never less than none.
        world.all[7].has = [0.0; ALL];
        world.pass_step(&passed);
        assert!(world.all[7].has.iter().all(|has| *has >= 0.0));
    }

    #[test]
    fn birds_get_over_water_and_others_dont() {
        let mut ways = Ways::all_land();
        (0..CHUNKS).for_each(|z| ways.set(ChunkPos { x: SIDE, z }, false, true));
        let mut world = Regions::of(ways, Fits::by(|_| [0.0; FOOD]));
        let here = world.at(ChunkPos { x: 0, z: 0 }, false).unwrap().clone();
        let there = world.of_chunk[0][index(SIDE + 1, 0)];
        let gets = |kind: usize| here.ways(kind).iter().any(|b| b.0 == there);
        assert!(gets(EAGLE) && !gets(HARE));
    }

    #[test]
    fn a_new_world_has_salmon_in_big_waters_and_what_is_joined_to_them() {
        let pos = |x: i32, z: i32| ChunkPos { x, z };
        let mut ways = Ways::all_land();
        // A big lake with a river to the next square, and a pond.
        (2..12).for_each(|x| (2..12).for_each(|z| ways.set(pos(x, z), false, true)));
        (12..40).for_each(|x| ways.set(pos(x, 5), true, true));
        (50..58).for_each(|x| (2..12).for_each(|z| ways.set(pos(x, z), false, true)));
        let big = lie::joined_to(&ways, |i| i == index(3, 3));
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        world.all.iter_mut().for_each(|r| r.settle(1.0));
        world.keep_salmon_in(&big);
        let salmon = [5, 30, 55].map(|x| world.at(pos(x, 5), true).unwrap().count(SALMON));
        assert!(salmon[0] > 10.0 && salmon[1] >= 1.0 && salmon[2] == 0.0, "{salmon:?}");
        assert!(world.at(pos(55, 5), true).unwrap().count(PERCH) > 1.0);
    }

    #[test]
    fn a_canal_brings_fish_to_an_empty_lake_and_a_dam_keeps_them_out() {
        let pos = |x: i32, z: i32| ChunkPos { x, z };
        let mut ways = Ways::all_land();
        for x in (2..12).chain(50..60) {
            (2..12).for_each(|z| ways.set(pos(x, z), false, true));
        }
        let mut world = Regions::of(ways.clone(), Fits::by(|_| [1.0; FOOD]));
        let [full, empty] = [pos(5, 5), pos(55, 5)];
        world.at(full, true).unwrap().set_count(PERCH, 4000.0);
        let after = |world: &mut Regions, days: usize| {
            (0..days).for_each(|_| world.pass());
            world.at(empty, true).unwrap().count(PERCH)
        };
        assert_eq!(after(&mut world, 2), 0.0);
        (12..50).for_each(|x| ways.set(pos(x, 5), true, true));
        world.change(ways.clone());
        let there = world.at(full, true).unwrap().count(PERCH);
        assert!(there > 10.0, "digging doesn't kill them: {there}");
        assert!(after(&mut world, 3) > 0.0);
        ways.set(pos(49, 5), true, false);
        world.change(ways);
        world.at(empty, true).unwrap().set_count(PERCH, 0.0);
        assert_eq!(after(&mut world, 2), 0.0);
    }

    #[test]
    fn a_dam_thinner_than_a_chunk_splits_a_river() {
        use crate::ways::tests::river;
        let pos = |x: i32| ChunkPos { x, z: 5 };
        let mut ways = Ways::all_land();
        (2..12).for_each(|x| ways.see(pos(x), &river((x == 4).then_some(7))));
        let fits = Fits::by(|i| if (index(2, 5)..index(12, 5)).contains(&i) { [1.0; FOOD] } else { [0.0; FOOD] });
        let mut world = Regions::of(ways.clone(), fits);
        let part = |world: &mut Regions, x: i32| {
            let part = world.at(pos(x), true).unwrap();
            (part.size, part.beside.len(), part.count(PERCH).round())
        };
        let food = |world: &Regions| world.all.iter().map(|r| r.full[Food::WaterLife as usize]).sum::<f32>();
        world.at(pos(11), true).unwrap().set_count(PERCH, 90.0);
        assert_eq!([2, 11].map(|x| part(&mut world, x)), [(3, 0, 0.0), (8, 0, 90.0)]);
        let before = food(&world);
        ways.see(pos(8), &river(Some(7)));
        world.change(ways);
        // Nobody gets over the first one by that.
        assert_eq!([2, 6, 11].map(|x| part(&mut world, x)), [(3, 0, 0.0), (5, 0, 50.0), (4, 0, 40.0)]);
        assert!((food(&world) / before - 1.0).abs() < 0.001, "what grows in a chunk is shared");
        // Those on land get at all of them.
        assert_eq!(world.at(pos(0), false).unwrap().waters.len(), 3);
    }
}
