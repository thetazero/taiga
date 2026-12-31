//! Animals on loaded land are real, and all others are numbers. Each is only one of the two: once a chunk loads, its share of
//! what lives in its region is real, and once it unloads, those in it are numbers again. So whoever was killed is missing,
//! and whoever was born is there too.
//!
//! Real animals tell what they eat of what grows on loaded land.

use super::fares::Fares;
use super::herds::Herd;
use super::kinds::{FOOD, Food, Goes, KINDS, Layer, layer_of};
use super::{CHUNKS, Region, Regions, STEPS, chunk, herds, hibernates, index, most};
use crate::Flat;
use crate::animals::Kind;
use crate::chunk::{ChunkPos, SIZE, all_columns, in_chunk};
use crate::dragons::Ground;
use crate::ecology::would_hibernate;
use crate::forage::Plant;
use crate::hash::HashMap;
use crate::newcomers::{Body, Place, split};
use crate::ranks::Sorts;
use crate::ways::MOST;
use glam::Vec2;
use std::sync::LazyLock;

/// What ice dragons hunt.
static GAME: LazyLock<Vec<usize>> =
    LazyLock::new(|| (0..KINDS.len()).filter(|k| REAL[*k].is_hunted_by(Kind::IceDragon)).collect());

/// Which kind each of `KINDS` is.
pub(crate) const REAL: [Kind; KINDS.len()] = [
    Kind::Deer,
    Kind::Hare,
    Kind::Wolf,
    Kind::Bear,
    Kind::Beaver,
    Kind::Rat,
    Kind::Chipmunk,
    Kind::Grouse,
    Kind::Jay,
    Kind::GreatTit,
    Kind::Warbler,
    Kind::Chaffinch,
    Kind::Robin,
    Kind::Owl,
    Kind::Eagle,
    Kind::Goose,
    Kind::Perch,
    Kind::Pike,
    Kind::Salmon,
    Kind::Bat,
    Kind::Beetle,
    Kind::Salamander,
    Kind::CaveSpider,
    Kind::Squirrel,
    Kind::Sheep,
    Kind::Moose,
];
/// Of how many that could live in a chunk where one likes it best, how many are where it doesn't like it.
const PASSING: f32 = 0.01;
/// How far off one gets to where it can live, in chunks, if it was somewhere else when it became a number.
const NEAR: i32 = 12;
/// At how many places a herd comes to loaded land.
const COMES_AT: usize = 4;
/// Which of `KINDS` a kind is. Ice dragons and frost walkers aren't among them.
pub fn number(kind: Kind) -> Option<usize> {
    REAL.iter().position(|k| *k == kind)
}

/// Whether a kind goes in herds, all together: see `herds`.
pub(crate) fn goes_in_herds(kind: Kind) -> bool {
    number(kind).is_some_and(herds::is_in_herds)
}

/// Which food a plant is, or else a tree that something other than a beaver eats the bark of.
pub fn grows_as(plant: Option<Plant>) -> Food {
    match plant {
        Some(Plant::Berries) => Food::Berries,
        Some(Plant::Cones) => Food::Cones,
        Some(Plant::Fungi) => Food::Fungi,
        None | Some(Plant::Shrubs) => Food::Twigs,
        Some(Plant::Grass | Plant::Moss | Plant::Mushrooms) => Food::Grass,
    }
}

/// What a kind eats most that isn't an animal.
pub fn eats_most(kind: Kind) -> Option<Food> {
    KINDS[number(kind)?].eats.first().map(|e| e.0)
}

/// How much an ice dragon needs in a day, in kcal: a deer lasts it for over two days, and a bear for five.
const DRAGON_NEEDS: f32 = 60_000.0;

/// How many kcal are in an ice dragon that has just hatched. It's as big as a bear, but far lighter, as it flies.
const HATCHED_DRAGON: f32 = 80_000.0;

/// How many kcal are in one of a kind, to whatever catches it.
pub fn kcal_in(kind: Kind) -> f32 {
    number(kind).map_or(if kind == Kind::IceDragon { HATCHED_DRAGON } else { 0.0 }, |k| KINDS[k].kcal)
}

/// How many kcal are in the biggest that a kind hunts.
pub fn biggest_prey(kind: Kind) -> f32 {
    let hunts = number(kind).map_or(&[][..], |k| KINDS[k].hunts);
    hunts.iter().map(|(prey, _)| KINDS[*prey].kcal).fold(0.0, f32::max)
}

/// How many more of a kind there are in a day at most, for each there is.
#[cfg(test)]
pub(crate) fn grows_at_most(kind: Kind) -> f32 {
    number(kind).map_or(0.0, |k| KINDS[k].grows)
}

/// How many kcal one of a kind needs in a day.
pub fn needs(kind: Kind) -> f32 {
    let of = |k: usize| KINDS[k].dies * KINDS[k].kcal / KINDS[k].keeps;
    number(kind).map_or(if kind == Kind::IceDragon { DRAGON_NEEDS } else { 0.0 }, of)
}

/// How many kcal one of a kind gets out of each in what it eats that isn't an animal.
pub fn gets(kind: Kind) -> f32 {
    number(kind).map_or(1.0, |k| KINDS[k].gets)
}

/// An animal, as it goes from being a number to being real, and back.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Head {
    pub kind: Kind,
    pub at: Flat,
    /// The `Herd::tag` of its herd, if it's in one.
    pub herd: Option<u32>,
    /// How much of a number it is, by the calories in it and its young: see `newcomers`.
    pub makes: f32,
    /// How it is once it's real. What only becomes a number has none.
    pub body: Option<Body>,
    /// The young one with it, which gets its place beside it.
    pub young: Option<Body>,
}

impl Head {
    /// One that becomes real.
    pub(crate) fn real(kind: Kind, at: Flat, herd: Option<u32>, body: Body) -> Self {
        Self { kind, at, herd, makes: body.makes(kind), body: Some(body), young: None }
    }

    /// The same with its young after it, if it has one: see `split`.
    fn family(kind: Kind, at: Flat, herd: Option<u32>, family: &[Body]) -> Self {
        let makes = family.iter().map(|body| body.makes(kind)).sum();
        Self { kind, at, herd, makes, body: family.first().copied(), young: family.get(1).copied() }
    }

    /// It hibernates as real ones do while it waits for room, and its young with it.
    pub(crate) fn hibernate(&mut self, time: f64) {
        let Some(body) = &mut self.body else { return };
        body.hibernating = would_hibernate(self.kind, body.food, body.hibernating, time);
        let hibernating = body.hibernating;
        self.young.iter_mut().for_each(|young| young.hibernating = hibernating);
    }

    /// It and its young, each on its own.
    pub(crate) fn each(self) -> impl Iterator<Item = Self> {
        let young = self.young.map(|young| Self::real(self.kind, self.at, self.herd, young));
        let alone = self.body.filter(|_| young.is_some()).map(|body| Self::real(self.kind, self.at, self.herd, body));
        [Some(alone.unwrap_or(self)), young].into_iter().flatten()
    }

    /// What only becomes a number.
    pub(crate) fn number(kind: Kind, at: Flat, herd: Option<u32>, makes: f32) -> Self {
        Self { kind, at, herd, makes, body: None, young: None }
    }
}

/// Whether there's one to catch out of so many, and how many are left then. If there's less than one, it's by chance.
fn lose_one(there: f32, luck: f32) -> (bool, f32) {
    if there >= 1.0 { (true, there - 1.0) } else { (luck < there, 0.0) }
}

/// How much a food matters to a kind where all grow best, of the one that it eats most of: up to 1.
pub(super) fn matters(kind: usize, food: &(Food, f32)) -> f32 {
    let eats = |(food, finds): &(Food, f32)| finds * most(*food as usize);
    eats(food) / KINDS[kind].eats.iter().map(eats).fold(f32::MIN_POSITIVE, f32::max)
}

pub(super) fn swims(kind: usize) -> bool {
    KINDS[kind].goes == Goes::Swims
}

/// How much a kind likes a chunk that it can be in, of the one that it likes best, if there can be this much of each food.
fn likes(kind: usize, fits: &[f32; FOOD]) -> f32 {
    let eats = KINDS[kind].eats.iter().map(|food| fits[food.0 as usize] * matters(kind, food));
    let eats = eats.fold(0.0, f32::max);
    // Hunters are where their prey is. Fish are wherever there's water.
    let prey = KINDS[kind].hunts.iter().filter(|h| layer_of(h.0) == layer_of(kind));
    prey.map(|h| likes(h.0, fits)).fold(eats, f32::max).max(PASSING)
}

pub(super) fn all_likes(fits: &[f32; FOOD]) -> [f32; KINDS.len()] {
    std::array::from_fn(|kind| likes(kind, fits))
}

impl Regions {
    /// See `likes`.
    fn likes(&self, kind: usize, i: usize) -> f32 {
        likes(kind, &self.fits_at(i))
    }

    fn all_likes(&self, i: usize) -> [f32; KINDS.len()] {
        all_likes(&self.fits_at(i))
    }

    /// The regions that a kind can be in in a chunk. There are several if waters in it are apart.
    fn regions_in(&self, kind: usize, i: usize) -> Vec<usize> {
        let region = |water: u8| self.region_of(layer_of(kind), (i, water));
        let mut regions: Vec<usize> = (0..u8::MAX).map_while(region).collect();
        regions.sort_unstable();
        regions.dedup();
        regions
    }

    /// The region that one of a kind is in at a place, if it can be there.
    pub(super) fn region_here(&self, kind: usize, at: Flat) -> Option<usize> {
        if layer_of(kind) == Layer::Caves {
            return self.cave_here(at);
        }
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let pos = ChunkPos::of_block(x, z);
        let water = if swims(kind) { self.ways.water_at(pos, in_chunk(x, z))? } else { 0 };
        self.region_of(layer_of(kind), (index(pos.x, pos.z), water))
    }

    /// Whether one of a kind could get from one place near another to that: fish don't cross a dam, and those in a cave stay in
    /// it.
    pub fn is_same_place(&self, kind: Kind, a: Flat, b: Flat) -> bool {
        number(kind)
            .is_none_or(|kind| layer_of(kind) == Layer::Land || self.region_here(kind, a) == self.region_here(kind, b))
    }

    /// How many of a kind there are, as numbers, in the region that one would be in at a place.
    #[cfg(test)]
    pub(crate) fn count_at(&self, kind: Kind, at: Flat) -> Option<f32> {
        let kind = number(kind)?;
        Some(self.all[self.region_here(kind, at)?].count(kind))
    }

    /// Whether what's in a chunk is real.
    pub fn is_real(&self, pos: ChunkPos) -> bool {
        self.real.contains(&index(pos.x, pos.z))
    }

    /// Which share of a kind lives in what isn't loaded of each region, by how much it likes the chunks there.
    pub(super) fn shares_out(&self, kind: usize) -> Vec<f32> {
        let mut loaded = vec![0.0; self.all.len()];
        for &i in &self.real {
            for region in self.regions_in(kind, i) {
                let is_cave = layer_of(kind) == Layer::Caves;
                loaded[region] += if is_cave { self.floor_in(region, i) } else { self.likes(kind, i) };
            }
        }
        let share = |(region, loaded): (&super::Region, f32)| {
            let out = region.room[kind].max(0.0);
            if region.out() == 0 || out == 0.0 { 0.0 } else { out / (out + loaded) }
        };
        self.all.iter().zip(loaded).map(share).collect()
    }

    /// Note that a chunk is part of the numbers, or isn't.
    fn count_chunk(&mut self, i: usize, real: bool, likes: &[f32; KINDS.len()]) {
        for region in self.all_in(i) {
            let is_cave = self.all[region].layer == Layer::Caves;
            let floor = if is_cave { self.floor_in(region, i) } else { 0.0 };
            for kind in 0..KINDS.len() {
                if self.all[region].suits(kind) {
                    let likes = if is_cave { floor } else { likes[kind] };
                    self.all[region].room[kind] += if real { -likes } else { likes };
                }
            }
            let chunks = &mut self.all[region].real;
            *chunks = if real { *chunks + 1 } else { chunks.saturating_sub(1) };
        }
    }

    /// A chunk is loaded from now on.
    pub(super) fn note_loaded(&mut self, i: usize) {
        if self.real.insert(i) {
            self.count_chunk(i, true, &self.all_likes(i));
            self.move_food(i, true);
        }
    }

    /// After the regions changed, or were loaded.
    pub(crate) fn count_real(&mut self) {
        for region in &mut self.all {
            (region.room, region.real) = ([0.0; KINDS.len()], 0);
        }
        let mut firsts = vec![super::NONE; self.all.len()];
        let mut last = self.fits_at(0);
        let mut likes = all_likes(&last);
        let mut here = Vec::new();
        for i in 0..(CHUNKS * CHUNKS) as usize {
            here.clear();
            let land = self.region_of(Layer::Land, (i, 0)).map(|region| (region, 0));
            let waters = (0..MOST as u8).map_while(|water| Some((self.region_of(Layer::Water, (i, water))?, water)));
            for (region, water) in waters.chain(land) {
                let first = &mut firsts[region];
                *first = (*first).min(super::first_of(i, water));
                // Several waters can be of one region.
                if !here.contains(&region) {
                    here.push(region);
                }
            }
            // Often the same grows there as in the one before.
            let fits = self.fits_at(i);
            if fits != last {
                (last, likes) = (fits, all_likes(&fits));
            }
            for &region in &here {
                let region = &mut self.all[region];
                for kind in (0..KINDS.len()).filter(|k| layer_of(*k) == region.layer) {
                    region.room[kind] += likes[kind];
                }
            }
        }
        self.firsts = firsts;
        for cave in 0..self.all.len() {
            if self.all[cave].layer == Layer::Caves {
                self.count_cave(cave);
            }
        }
        for i in self.real.clone() {
            self.count_chunk(i, true, &self.all_likes(i));
        }
    }

    /// A chunk loaded: these are real from now on, and in all have as many calories as the numbers have less. If what's in it
    /// is real already, that's none. `is_it` tells which kinds do that.
    pub fn load(&mut self, pos: ChunkPos, is_it: impl Fn(Kind) -> bool) -> Vec<Head> {
        let i = index(pos.x, pos.z);
        if self.real.contains(&i) {
            return Vec::new();
        }
        let mut heads = Vec::new();
        let likes = self.all_likes(i);
        let before = self.before(i);
        for kind in (0..KINDS.len()).filter(|k| is_it(REAL[*k])) {
            if herds::is_in_herds(kind) {
                self.load_herds(kind, i, &before, &mut heads);
                continue;
            }
            for region in self.regions_in(kind, i) {
                let its = if layer_of(kind) == Layer::Caves { self.floor_in(region, i) } else { likes[kind] };
                let share = (its / self.all[region].room[kind].max(PASSING)).min(1.0);
                // The last chunk gets all that are left.
                let count = if self.all[region].real + 1 == self.all[region].size {
                    self.all[region].count(kind)
                } else {
                    self.all[region].count(kind) * share
                };
                let place = self.place(kind, &before[&region], false);
                self.take(kind, region, (i, region), count, &place, &mut heads);
            }
        }
        self.note_loaded(i);
        heads
    }

    /// Somewhere in the part of a chunk that a region has.
    pub(super) fn somewhere_in(&mut self, kind: usize, (i, region): (usize, usize)) -> Flat {
        let corner = chunk(i);
        let mut in_it = Vec2::new(self.random.next(), self.random.next()) * SIZE as f32;
        let columns = if layer_of(kind) == Layer::Caves {
            self.columns_of(region, i)
        } else if swims(kind) && self.ways.waters(corner) > 1 {
            let is_it = |column: &(i32, i32)| {
                let water = self.ways.water_at(corner, *column);
                water.is_some_and(|water| self.region_of(Layer::Water, (i, water)) == Some(region))
            };
            all_columns().filter(is_it).collect()
        } else {
            Vec::new()
        };
        if let Some(&(x, z)) = columns.get((in_it.x / SIZE as f32 * columns.len() as f32) as usize) {
            in_it = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
        }
        (Vec2::new((corner.x * SIZE) as f32, (corner.z * SIZE) as f32) + in_it).into()
    }

    /// What isn't loaded of a region, with all that they find there. Of one that's all loaded, that's what is.
    fn around(&self, region: usize) -> Region {
        self.part((region, self.all[region].out() == 0))
    }

    /// The regions that some can become real out of as a chunk loads, before any do: hunters would find no prey later.
    fn before(&self, i: usize) -> HashMap<usize, Region> {
        let herds = self.herds.iter().filter(|h| h.size > 0.0 && herds::reaches(h.spot, i)).map(Herd::at);
        let mut before = HashMap::default();
        for region in (0..KINDS.len()).flat_map(|kind| self.regions_in(kind, i)).chain(herds) {
            before.entry(region).or_insert_with(|| self.around(region));
        }
        before
    }

    /// What it's like for a kind somewhere, for those of it that become real.
    fn place(&self, kind: usize, around: &Region, from_afar: bool) -> Place {
        let thrives = if hibernates(kind, self.winter) {
            0.0
        } else {
            let feeds = around.feeds(kind, self.winter);
            feeds / if feeds > 0.0 { KINDS[kind].grows } else { KINDS[kind].dies }
        };
        Place { time: self.time, thrives: thrives.clamp(-1.0, 1.0), from_afar }
    }

    /// The same for those that come from a region elsewhere.
    pub(super) fn place_from_afar(&self, kind: usize, region: usize) -> Place {
        self.place(kind, &self.around(region), true)
    }

    /// About so much of a kind in a region becomes real, in the part of a chunk that some region has: see `split`.
    pub(super) fn take(
        &mut self,
        kind: usize,
        region: usize,
        to: (usize, usize),
        about: f32,
        place: &Place,
        heads: &mut Vec<Head>,
    ) {
        let there = self.all[region].count(kind);
        let (families, left) = split(REAL[kind], there, about.min(there), place, &mut self.random);
        self.all[region].set_count(kind, left);
        for family in families {
            let at = self.somewhere_in(kind, to);
            heads.push(Head::family(REAL[kind], at, None, &family));
        }
    }

    /// About so much of a herd becomes real, in a chunk: see `split`.
    fn take_from_herd(&mut self, herd: usize, i: usize, about: f32, place: &Place, heads: &mut Vec<Head>) {
        let (kind, tag, at) = (self.herds[herd].kind, self.herds[herd].tag, self.herds[herd].at());
        let size = self.herds[herd].size;
        let (families, left) = split(REAL[kind], size, about.min(size), place, &mut self.random);
        self.herds[herd].size = left;
        self.herds[herd].here += families.iter().map(Vec::len).sum::<usize>() as u32;
        // What became of them today isn't in the size of the herd yet.
        let all = self.all[at].count(kind) - (size - left);
        self.all[at].set_count(kind, all.max(0.0));
        for family in families {
            let at = self.somewhere_in(kind, (i, at));
            heads.push(Head::family(REAL[kind], at, Some(tag), &family));
        }
    }

    /// The herds that are around a chunk have their share of it there.
    fn load_herds(&mut self, kind: usize, i: usize, before: &HashMap<usize, Region>, heads: &mut Vec<Head>) {
        for herd in 0..self.herds.len() {
            let Herd { kind: its, size, spot, .. } = self.herds[herd];
            // Nearly all of the world's herds are far from here, so that's to be quick to tell.
            if its != kind || size <= 0.0 || !herds::reaches(spot, i) {
                continue;
            }
            let around = self.gathers_in(&self.herds[herd]);
            if !around.contains(&i) {
                continue;
            }
            let others: Vec<_> = around.into_iter().filter(|j| *j != i && !self.real.contains(j)).collect();
            let size = self.herds[herd].size;
            let count = if others.is_empty() {
                size
            } else {
                let likes = self.likes(kind, i);
                let all = likes + others.iter().map(|&j| self.likes(kind, j)).sum::<f32>();
                size * likes / all
            };
            let place = self.place(kind, &before[&self.herds[herd].at()], false);
            self.take_from_herd(herd, i, count, &place, heads);
        }
    }

    /// Herds whose spot is on loaded land come there, all of them, from where they were.
    fn bring_herds(&mut self, real: &[usize], is_it: impl Fn(Kind, ChunkPos) -> bool, heads: &mut Vec<Head>) {
        let edge: Vec<_> =
            real.iter().copied().filter(|&i| super::beside(i).iter().any(|j| !self.real.contains(j))).collect();
        for herd in 0..self.herds.len() {
            let Herd { kind, size, spot, from, .. } = self.herds[herd];
            if size <= 0.0 || !self.real.contains(&spot) || !is_it(REAL[kind], chunk(spot)) {
                continue;
            }
            let far = |i: &usize| herds::middle(*i).distance(herds::middle(from));
            let mut near: Vec<_> = edge.iter().copied().filter(|&i| self.land_of(kind, i).is_some()).collect();
            near.sort_by_rank(far);
            near.truncate(COMES_AT);
            let place = self.place_from_afar(kind, self.herds[herd].at());
            for (n, &i) in near.iter().enumerate() {
                let count = self.herds[herd].size / (near.len() - n) as f32;
                self.take_from_herd(herd, i, count, &place, heads);
            }
        }
    }

    /// There's one less of a kind in a region, and in the biggest herd there, if it's in one. If there's less than one, it's by
    /// chance whether there was any. Returns whether there was.
    fn lose(&mut self, kind: usize, region: usize) -> bool {
        let herd = self.biggest_herd(kind, region);
        let all = self.all[region].count(kind);
        let there = herd.map_or(all, |herd| self.herds[herd].size);
        let (was_there, left) = lose_one(there, self.random.next());
        // If it's in no herd, there are none in any.
        let left = if herd.is_none() && herds::is_in_herds(kind) { 0.0 } else { left };
        herd.into_iter().for_each(|herd| self.herds[herd].size = left);
        self.all[region].set_count(kind, (all - (there - left)).max(0.0));
        was_there
    }

    /// The large animals that ice dragons hunt here, but for those that hibernate, per square block of what isn't loaded.
    /// Where all is loaded, only what's too little for one is left, which is none.
    fn game(&self, region: usize) -> f32 {
        let region = &self.all[region];
        if region.out() == 0 {
            return 0.0;
        }
        let each = GAME.iter().filter(|k| region.suits(**k)).map(|k| region.per_chunk(super::FOOD + k, self.winter));
        each.sum::<f32>() / (SIZE * SIZE) as f32
    }

    /// Everywhere that ice dragons find some.
    pub(crate) fn grounds(&self) -> Vec<Ground> {
        let grounds = (0..self.all.len()).map(|i| Ground { at: self.all[i].middle(), dense: self.game(i) });
        grounds.filter(|g| g.dense > 0.0).collect()
    }

    /// The regions with any of it in the square around a place.
    fn with_game(&self, at: Flat) -> Vec<usize> {
        let pos = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        let square = super::square_of(index(pos.x, pos.z));
        (0..self.all.len()).filter(|&i| self.all[i].square == square && self.game(i) > 0.0).collect()
    }

    /// How much of it there is around a place, per square block.
    pub(crate) fn game_at(&self, at: Flat) -> f32 {
        self.with_game(at).into_iter().map(|i| self.game(i)).sum()
    }

    /// An ice dragon caught one of them there. Returns what that is.
    pub(crate) fn lose_game(&mut self, at: Flat) -> Option<Kind> {
        let mut all = Vec::new();
        for i in self.with_game(at) {
            let here = GAME.iter().filter(|k| self.all[i].has_any(**k) && !hibernates(**k, self.winter));
            all.extend(here.map(|&k| (i, k, self.all[i].count(k))));
        }
        let mut left = self.random.next() * all.iter().map(|a| a.2).sum::<f32>();
        let last = all.len().checked_sub(1)?;
        let picked = all.iter().position(|a| {
            left -= a.2;
            left < 0.0
        });
        let (region, kind, _) = all[picked.unwrap_or(last)];
        // If it turns out that there was none of those, it finds others.
        if self.lose(kind, region) { Some(REAL[kind]) } else { self.lose_game(at) }
    }

    /// A chunk unloaded, with these in it.
    pub fn unload(&mut self, pos: ChunkPos, heads: impl IntoIterator<Item = Head>) {
        let i = index(pos.x, pos.z);
        if self.real.remove(&i) {
            self.count_chunk(i, false, &self.all_likes(i));
            self.move_food(i, false);
        }
        heads.into_iter().for_each(|head| self.leave(head));
    }

    /// All chunks but these are unloaded, with nothing in them.
    pub fn unload_but(&mut self, is_loaded: impl Fn(ChunkPos) -> bool) {
        let real: Vec<_> = self.real.iter().map(|&i| chunk(i)).filter(|pos| !is_loaded(*pos)).collect();
        real.into_iter().for_each(|pos| self.unload(pos, []));
    }

    /// The region that one of a kind is in at a place, or the nearest that it can be in: those by the shore may just be on the
    /// wrong side of it.
    pub(super) fn region_near(&self, kind: usize, at: Flat) -> Option<usize> {
        let pos = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        let near = |far: i32| {
            let around = (-far..=far).flat_map(|x| (-far..=far).map(move |z| index(pos.x + x, pos.z + z)));
            around.filter_map(|i| self.region_of(layer_of(kind), (i, 0))).next()
        };
        self.region_here(kind, at).or_else(|| (0..=NEAR).find_map(near))
    }

    /// One left loaded land, so it's a number.
    pub fn leave(&mut self, head: Head) {
        let Some(kind) = number(head.kind) else { return };
        let Some(region) = self.region_near(kind, head.at) else { return };
        // Those of a herd are where it is, which may be elsewhere by now.
        let region = match herds::is_in_herds(kind) {
            true => self.give_to_herd(kind, region, head.herd, head.makes),
            false => region,
        };
        let count = self.all[region].count(kind) + head.makes;
        self.all[region].set_count(kind, count);
    }

    /// How many of a kind there'd be in some chunks if they were as crowded there as where their regions aren't loaded. A
    /// region that's all loaded counts as if it had none.
    #[cfg(test)]
    pub(crate) fn would_be_in(&self, kind: usize, chunks: impl Iterator<Item = ChunkPos>) -> f32 {
        let in_chunk = |pos: ChunkPos| {
            let i = index(pos.x, pos.z);
            let crowded = |region: usize| match &self.all[region] {
                all if all.real == all.size => 0.0,
                part => part.count(kind) / part.room[kind].max(PASSING),
            };
            let is_cave = layer_of(kind) == Layer::Caves;
            let likes = |region: usize| if is_cave { self.floor_in(region, i) } else { self.likes(kind, i) };
            self.regions_in(kind, i).into_iter().map(|region| likes(region) * crowded(region)).sum::<f32>()
        };
        chunks.map(in_chunk).sum()
    }

    /// Those that come to loaded land in a step of `Regions`: herds, and those that leave for it as it's better there, as
    /// many as in `Region::leave`. At `dusk`, those from other caves do too.
    pub(crate) fn arrivals(&mut self, fares: &Fares, dusk: bool, is_it: impl Fn(Kind, ChunkPos) -> bool) -> Vec<Head> {
        let mut heads = Vec::new();
        let mut real: Vec<_> = self.real.iter().copied().collect();
        real.sort_unstable();
        self.bring_herds(&real, &is_it, &mut heads);
        let goes_alone = |k: &usize, i: usize| !herds::is_in_herds(*k) && is_it(REAL[*k], chunk(i));
        for kind in 0..KINDS.len() {
            for (to, from, long, chunks) in self.ways_in(&fares.borders, kind) {
                let Some(better) = fares.better(kind, (from, false), (to, true)).filter(|better| *better > 0.0) else {
                    continue;
                };
                let share = super::leaves(kind, long, self.size_of((from, false)), better).min(1.0);
                let i = chunks[(self.random.next() * chunks.len() as f32) as usize];
                if goes_alone(&kind, i) {
                    let place = self.place_from_afar(kind, from);
                    self.take(kind, from, (i, to), self.all[from].count(kind) * share, &place, &mut heads);
                }
            }
        }
        if dusk {
            self.cave_arrivals(&mut heads);
        }
        // Those that went to a region that's all loaded.
        let mut around = HashMap::default();
        for &i in &real {
            for kind in (0..KINDS.len()).filter(|k| goes_alone(k, i)) {
                for region in self.regions_in(kind, i) {
                    if self.all[region].out() == 0 && self.all[region].count(kind) > 0.0 {
                        let around = around.entry(region).or_insert_with(|| self.around(region));
                        let place = self.place(kind, around, true);
                        self.take(kind, region, (i, region), 1.0, &place, &mut heads);
                    }
                }
            }
        }
        heads
    }

    /// Real animals eat up to so much food in a chunk that isn't really there, in kcal. Returns how much there was: all of it
    /// where none is counted, see `left`. What's gone of real plants is seen there.
    pub fn eaten(&mut self, pos: ChunkPos, food: Food, kcal: f32) -> f32 {
        self.eaten_in(self.region_of(food.layer(), (index(pos.x, pos.z), 0)), pos, food, kcal)
    }

    /// The same at a place: there may be several caves in a chunk.
    pub(crate) fn eaten_at(&mut self, at: Flat, food: Food, kcal: f32) -> f32 {
        self.eaten_in(self.food_here(at, food), chunk_at(at), food, kcal)
    }

    fn eaten_in(&mut self, region: Option<usize>, pos: ChunkPos, food: Food, kcal: f32) -> f32 {
        let i = index(pos.x, pos.z);
        let Some(region) = region else { return kcal };
        let here = self.loaded.get_mut(&region).filter(|_| self.real.contains(&i));
        if here.is_some() && food.is_seen() {
            return kcal;
        }
        let its = food as usize;
        let (full, has) = match here {
            Some(here) => (here.full[its], &mut here.has[its]),
            None => (self.all[region].full[its], &mut self.all[region].has[its]),
        };
        if full <= 0.0 {
            return kcal;
        }
        let ate = kcal.min(*has).max(0.0);
        *has -= ate;
        ate
    }

    /// How much is left of a food where a chunk is, of all that there can be, 0 to 1. It isn't known where none of it is
    /// counted, as in ponds.
    pub fn left(&self, pos: ChunkPos, food: Food) -> Option<f32> {
        self.left_of(self.region_of(food.layer(), (index(pos.x, pos.z), 0))?, pos, food)
    }

    /// The same at a place.
    pub(crate) fn left_at(&self, at: Flat, food: Food) -> Option<f32> {
        self.left_of(self.food_here(at, food)?, chunk_at(at), food)
    }

    /// The region whose food one eats at a place.
    fn food_here(&self, at: Flat, food: Food) -> Option<usize> {
        let pos = chunk_at(at);
        match food.layer() {
            Layer::Caves => self.cave_here(at),
            layer => self.region_of(layer, (index(pos.x, pos.z), 0)),
        }
    }

    fn left_of(&self, region: usize, pos: ChunkPos, food: Food) -> Option<f32> {
        let (full, has) = self.food_of(self.part_at(region, pos), food as usize);
        // Where the ground was looked at and bears none, there's none.
        let none = (food.is_seen() && self.is_read(pos)).then_some(0.0);
        if full > 0.0 { Some((has / full).clamp(0.0, 1.0)) } else { none }
    }
}

fn chunk_at(at: Flat) -> ChunkPos {
    ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32)
}

const _: () = assert!(STEPS == 8 && FOOD == 19);

#[cfg(test)]
mod tests {
    use super::super::SIDE;
    use super::super::kinds::{DEER, HARE, PERCH, RAT, WOLF};
    use super::*;
    use crate::regions::GOOD_LAND;
    use crate::regions::lie::Fits;
    use crate::ways::Ways;
    use crate::young::Life;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    fn square() -> impl Iterator<Item = ChunkPos> {
        (0..SIDE).flat_map(|x| (0..SIDE).map(move |z| pos(x, z)))
    }

    fn makes(heads: &[Head]) -> f32 {
        heads.iter().map(|head| head.makes).sum()
    }

    /// Whether all of so many came: only what's too little for one may be left.
    fn all_came(world: &Regions, kind: usize, heads: &[Head], count: f32) -> bool {
        let left = world.count(kind) as f32;
        left < 1.0 && (makes(heads) + left - count).abs() < 0.01
    }

    /// Good land with this many of a kind in the first square.
    fn world(kind: usize, count: f32) -> Regions {
        let mut world = GOOD_LAND.clone();
        world.at(pos(0, 0), false).unwrap().set_count(kind, count);
        world
    }

    #[test]
    fn each_of_the_numbers_is_a_kind() {
        for (kind, real) in KINDS.iter().zip(REAL) {
            assert!(real.name().ends_with(kind.name), "{} {real:?}", kind.name);
        }
    }

    #[test]
    fn animals_dont_crowd_where_theres_much_of_what_they_hardly_eat() {
        let with = |food: Food, fits: f32| {
            let mut all = [0.25; FOOD];
            all[food as usize] = fits;
            all
        };
        let fits = Fits::by(move |i| match i {
            1 => with(Food::Berries, 2.0),
            2 => with(Food::Roots, 0.5),
            _ => [0.25; FOOD],
        });
        let world = Regions::of(crate::ways::Ways::all_land(), fits);
        let likes = |i: usize| world.likes(RAT, i) / world.likes(RAT, 0);
        assert!(likes(1) < 1.1 && (likes(2) - 2.0).abs() < 0.01, "{} {}", likes(1), likes(2));
    }

    #[test]
    fn a_day_of_food_is_as_much_for_real_ones_as_for_numbers() {
        for (kind, real) in KINDS.iter().zip(REAL) {
            let needs = needs(real);
            assert!(needs > 0.0 && needs < kind.eats_at_most(1.0), "{real:?} {needs}");
            // All that it's kept alive by goes into as much as dies in a day.
            assert!((needs * kind.keeps / kind.kcal - kind.dies).abs() < 1e-6);
            let fakes = real.species().eats.iter().any(|f| f.is_fake());
            assert!(!fakes || eats_most(real).is_some(), "{real:?}");
        }
    }

    #[test]
    fn prey_is_worth_the_same_near_players_and_far_away() {
        for (k, prey) in KINDS.iter().enumerate() {
            for &(what, _) in prey.hunts {
                let caught = &KINDS[what];
                let (hunter, real) = (REAL[k], REAL[what]);
                // How long one lives on it far away, in days, where that's how many it keeps alive for a day.
                let far = caught.kcal * prey.keeps / (prey.kcal * prey.dies);
                let near = hunter.filled_by_catch(real.worth(&Life::default())) * hunter.species().endures;
                assert!((near / far - 1.0).abs() < 1e-4, "{hunter:?} {real:?}: {near} {far}");
            }
        }
    }

    #[test]
    fn nothing_is_lost_or_made_when_land_loads_and_unloads() {
        let mut world = world(HARE, 60.7);
        let half = || square().filter(|p| p.x < SIDE / 2);
        let real: Vec<_> = half().map(|p| (p, world.load(p, |_| true))).collect();
        let count = real.iter().map(|r| makes(&r.1)).sum::<f32>();
        assert!((15.0..=45.0).contains(&count), "about half of them are in half of it: {count}");
        assert!((world.count(HARE) + f64::from(count) - 60.7).abs() < 0.01);
        assert!(real.iter().all(|(p, heads)| {
            heads.iter().all(|h| ChunkPos::of_block(h.at.x.floor() as i32, h.at.z.floor() as i32) == *p)
        }));
        assert!(half().all(|p| world.load(p, |_| true).is_empty()), "they're real already");
        real.into_iter().for_each(|(p, heads)| world.unload(p, heads));
        assert!((world.count(HARE) - 60.7).abs() < 0.01);
    }

    #[test]
    fn a_dragon_finds_less_than_one_only_by_chance() {
        assert_eq!([0.69, 0.71].map(|luck| lose_one(0.7, luck)), [(true, 0.0), (false, 0.0)]);
        assert_eq!(lose_one(5.5, 0.9), (true, 4.5));
    }

    #[test]
    fn whats_too_little_for_a_thin_one_stays_a_number() {
        for (there, comes) in [(0.9, true), (0.5, false)] {
            let mut world = world(HARE, there);
            let came: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
            assert_eq!(came.len(), usize::from(comes));
            assert!(came.iter().all(|h| h.body.unwrap().food < 0.7));
            assert!((world.count(HARE) as f32 + makes(&came) - there).abs() < 1e-4);
        }
    }

    #[test]
    fn those_that_load_do_as_well_as_there_was_to_eat_before() {
        let mut world = world(HARE, 2000.0);
        world.at(pos(0, 0), false).unwrap().set_count(WOLF, 1.0);
        let i = index(0, 0);
        let region = world.regions_in(WOLF, i)[0];
        let wolves = |world: &Regions, around: &Region| world.place(WOLF, around, false).thrives;
        let before = world.before(i);
        let well = wolves(&world, &before[&region]);
        assert!(well > 0.0, "{well}");
        world.all[region].set_count(HARE, 0.0);
        assert!(wolves(&world, &world.around(region)) < 0.0, "all hares are real by now");
        assert_eq!(wolves(&world, &before[&region]), well);
    }

    #[test]
    fn those_that_come_where_all_is_loaded_find_what_grows_there() {
        let mut world = world(HARE, 1.0);
        let region = world.regions_in(HARE, index(0, 0))[0];
        let before = world.place_from_afar(HARE, region).thrives;
        square().for_each(|p| _ = world.load(p, |_| false));
        assert_eq!(world.all[region].out(), 0);
        let now = world.place_from_afar(HARE, region).thrives;
        assert!(before > 0.0 && (now - before).abs() < 0.1, "{now} {before}");
    }

    #[test]
    fn young_come_together_with_their_mother() {
        let mut world = world(HARE, 400.0);
        let came: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        assert!(came.iter().any(|h| h.young.is_some()) && came.iter().all(|h| !h.body.unwrap().life.is_young()));
        let each: Vec<_> = came.iter().flat_map(|h| h.each()).collect();
        assert_eq!(each.len(), came.len() + came.iter().filter(|h| h.young.is_some()).count());
        assert!((makes(&each) - makes(&came)).abs() < 0.01 && each.iter().all(|h| h.young.is_none()));
    }

    #[test]
    fn those_killed_while_they_were_real_are_missing() {
        let mut world = world(HARE, 60.0);
        let mut real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        assert!(all_came(&world, HARE, &real, 60.0), "all of it is loaded");
        let killed = makes(&real.split_off(real.len() - 3));
        square().for_each(|p| world.unload(p, []));
        real.into_iter().for_each(|head| world.leave(head));
        assert!((world.count(HARE) as f32 + killed - 60.0).abs() < 0.01);
    }

    #[test]
    fn deer_go_back_to_their_herd() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        world.herds[0].spot = index(8, 8);
        world.count_herds();
        let tag = world.herds[0].tag;
        let real: Vec<_> = square().take(200).flat_map(|p| world.load(p, |_| true)).collect();
        assert!(real.len() > 20 && real.iter().all(|h| h.herd == Some(tag)));
        world.count_herds();
        assert!((world.count(DEER) as f32 + makes(&real) - 100.0).abs() < 0.01);
        // It went on meanwhile, and they're with it again.
        (world.herds[0].route, world.herds[0].along) = (vec![5], 0);
        world.count_herds();
        real.into_iter().for_each(|head| world.leave(head));
        assert_eq!(world.herds.len(), 1);
        assert!((world.herds[0].size - 100.0).abs() < 0.01);
    }

    #[test]
    fn those_of_a_herd_that_died_today_stay_dead_when_some_become_real_or_are_caught() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        world.count_herds();
        world.all[0].set_count(DEER, 95.0);
        let mut came = Vec::new();
        world.take_from_herd(0, 0, 0.0, &Place::usual(0.0), &mut came);
        assert_eq!((came.len(), world.count(DEER)), (0, 95.0));
        world.take_from_herd(0, 0, 10.0, &Place::usual(0.0), &mut came);
        assert!(world.lose(DEER, 0));
        let gone = makes(&came) + 1.0;
        assert!((5.0..15.0).contains(&gone) && (world.count(DEER) as f32 + gone - 95.0).abs() < 0.01);
        assert!((world.herds[0].size + gone - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_herd_that_was_all_real_is_one_again() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 30.0);
        world.herds[0].spot = index(8, 8);
        world.count_herds();
        let real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        world.count_herds();
        assert!(all_came(&world, DEER, &real, 30.0) && world.herds.len() == 1, "it's still a herd");
        // As if they had all been killed.
        world.count_here(&HashMap::default());
        world.count_herds();
        assert!(world.herds.iter().all(|herd| herd.size < 1.0), "only what was too little for one is left");
        square().for_each(|p| world.unload(p, []));
        real.into_iter().for_each(|head| world.leave(head));
        world.count_herds();
        assert!(!world.herds.is_empty() && (world.count(DEER) - 30.0).abs() < 1.0, "{}", world.count(DEER));
    }

    #[test]
    fn a_herd_is_all_in_one_place() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        (world.herds[0].spot, world.herds[0].from) = (index(8, 8), index(8, 8));
        world.count_herds();
        let real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        let middle = world.herd_spot(world.herds[0].tag).unwrap();
        assert!(all_came(&world, DEER, &real, 100.0));
        assert!(real.iter().all(|h| h.at.distance(middle) < 60.0));
    }

    #[test]
    fn a_herd_comes_to_loaded_land_from_where_it_was() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        square().filter(|p| p.x < SIDE / 2).for_each(|p| _ = world.load(p, |k| k != Kind::Deer));
        (world.herds[0].size, world.herds[0].from, world.herds[0].spot) = (100.0, index(18, 5), index(2, 5));
        world.count_herds();
        let came = world.arrivals(&Fares::default(), false, |_, _| true);
        assert!(all_came(&world, DEER, &came, 100.0));
        let from = herds::middle(index(SIDE / 2 - 1, 5));
        assert!(came.iter().all(|h| h.at.distance(from) < 60.0), "at the edge, on that side");
    }

    #[test]
    fn a_dragon_takes_one_out_of_what_lives_there() {
        let mut world = world(WOLF, 2.0);
        world.add_herd(DEER, 0, 100.0);
        world.count_herds();
        let grounds = world.grounds();
        let [ground] = grounds[..] else { panic!("{}", grounds.len()) };
        assert!((world.game_at(ground.at) - ground.dense).abs() < 1e-9 && ground.dense > 0.0);
        let caught: Vec<_> = (0..102).map_while(|_| world.lose_game(ground.at)).collect();
        assert_eq!(caught.iter().filter(|k| **k == Kind::Wolf).count(), 2);
        assert_eq!((caught.len(), world.count(WOLF), world.count(DEER)), (102, 0.0, 0.0));
        assert!(world.lose_game(ground.at).is_none() && world.grounds().is_empty());
    }

    #[test]
    fn those_that_wait_for_room_as_winter_starts_hibernate_too() {
        use crate::climate::{SPRING, WINTER};
        let body = |food: f32| Body { food, ..Body::usual(Kind::Bear, &mut crate::noise::Random(1)) };
        for (food, sleeps) in [(1.0, true), (0.3, false)] {
            let mut head = Head::family(Kind::Bear, herds::middle(0), None, &[body(food), body(0.5)]);
            let mut at = |time: f64| {
                head.hibernate(time);
                [head.body, head.young].map(|body| body.unwrap().hibernating)
            };
            assert_eq!(at(WINTER - 100.0), [false; 2]);
            assert_eq!(at(WINTER + 100.0), [sleeps; 2], "{food}");
            assert_eq!(at(SPRING + 100.0), [false; 2]);
        }
    }

    #[test]
    fn dragons_dont_hunt_for_whats_too_little_for_one_where_all_is_loaded() {
        let mut world = world(WOLF, 0.4);
        assert_eq!(world.grounds().len(), 1);
        square().for_each(|p| _ = world.load(p, |_| true));
        assert!(world.count(WOLF) > 0.0 && world.grounds().is_empty());
        assert!(world.lose_game(herds::middle(index(5, 5))).is_none());
    }

    #[test]
    fn hunters_find_as_much_on_what_isnt_loaded_as_before() {
        let mut world = world(HARE, 400.0);
        world.at(pos(0, 0), false).unwrap().set_count(WOLF, 4.0);
        let finds = |world: &mut Regions| world.at(pos(0, 0), false).unwrap().finds(WOLF, false);
        let before = finds(&mut world);
        square().take(200).for_each(|p| _ = world.load(p, |_| true));
        let now = finds(&mut world);
        assert!((now / before - 1.0).abs() < 0.3, "{now} {before}");
    }

    #[test]
    fn others_come_from_around_to_where_all_were_killed() {
        let mut world = world(HARE, 100.0);
        square().filter(|p| p.x < SIDE / 2).for_each(|p| _ = world.load(p, |_| true));
        let before = world.count(HARE);
        // Those that are left would find more there, and nobody hunts them.
        world.at(pos(0, 0), false).unwrap().has[..FOOD].iter_mut().for_each(|food| *food *= 0.2);
        let come = |world: &mut Regions| {
            let fares = world.fares();
            makes(&world.arrivals(&fares, false, |_, _| true))
        };
        let came: f32 = (0..200).map(|_| come(&mut world)).sum();
        assert!(came > 0.0 && (world.count(HARE) + f64::from(came) - before).abs() < 0.01, "{came}");
        assert!(world.count(HARE) >= 0.0);
    }

    #[test]
    fn what_real_animals_eat_is_gone_from_the_region() {
        let mut world = GOOD_LAND.clone();
        assert_eq!(world.left(pos(3, 3), Food::Grass), Some(1.0));
        let full = world.at(pos(3, 3), false).unwrap().full[Food::Grass as usize];
        world.eaten(pos(3, 3), Food::Grass, full / 4.0);
        assert!((world.left(pos(9, 9), Food::Grass).unwrap() - 0.75).abs() < 0.001);
        assert_eq!(world.left(pos(3, 3), Food::WaterLife), None, "there's no water");
        // Nobody gets more than is left.
        let left = world.eaten(pos(3, 3), Food::Grass, 2.0 * full);
        assert!((left / full - 0.75).abs() < 0.001 && world.eaten(pos(3, 3), Food::Grass, 1.0) == 0.0, "{left}");
    }

    #[test]
    fn fish_are_only_in_water() {
        let mut ways = Ways::all_land();
        (5..10).for_each(|x| ways.set(pos(x, 5), false, true));
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        world.at(pos(5, 5), true).unwrap().set_count(PERCH, 50.0);
        assert!(world.load(pos(0, 0), |_| true).is_empty());
        let fish: Vec<_> = (5..10).flat_map(|x| world.load(pos(x, 5), |_| true)).collect();
        assert!(all_came(&world, PERCH, &fish, 50.0));
    }

    #[test]
    fn fish_stay_on_their_side_of_a_dam_while_they_are_real_and_in_a_save() {
        use crate::ways::tests::river;
        let mut ways = Ways::all_land();
        (2..12).for_each(|x| ways.see(pos(x, 5), &river((x == 6).then_some(7))));
        let new = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        let mut world = new.clone();
        // Only above the dam, and none below.
        world.at(pos(11, 5), true).unwrap().set_count(PERCH, 60.0);
        let sides = |world: &mut Regions| [2, 11].map(|x| world.at(pos(x, 5), true).unwrap().count(PERCH));
        let dam = (6 * SIZE + 7) as f32;
        let load = |world: &mut Regions, from: i32| -> Vec<Head> {
            (from..12).flat_map(|x| world.load(pos(x, 5), |k| k == Kind::Perch)).collect()
        };
        let mut again = new;
        again.restore(&world.saved());
        assert_eq!(sides(&mut again), [0.0, 60.0]);
        let mut fish = load(&mut world, 2);
        assert!(
            all_came(&world, PERCH, &fish, 60.0) && fish.iter().all(|f| f.at.x.floor() as i32 > dam as i32),
            "all of it is loaded"
        );
        let at = |x: f32| Flat::from(Vec2::new(x, (5 * SIZE + 7) as f32 + 0.5));
        assert!(world.is_same_place(Kind::Perch, at(dam + 1.5), at(dam + 3.5)));
        assert!(!world.is_same_place(Kind::Perch, at(dam + 1.5), at(dam - 1.5)));
        fish[0].at = at(dam + 1.5);
        (2..12).for_each(|x| world.unload(pos(x, 5), []));
        fish.into_iter().for_each(|f| world.leave(f));
        let [below, above] = sides(&mut world);
        assert!(below == 0.0 && (above - 60.0).abs() < 0.01, "{below} {above}");
        // Others don't come through it either.
        let near = makes(&world.load(pos(6, 5), |k| k == Kind::Perch));
        let left = world.region_of(Layer::Water, (index(7, 5), 0)).unwrap();
        world.all[left].has[..FOOD].iter_mut().for_each(|food| *food *= 0.2);
        let fares = world.fares();
        let came: Vec<_> = (0..200).flat_map(|_| world.arrivals(&fares, false, |k, _| k == Kind::Perch)).collect();
        assert!(!came.is_empty() && came.iter().all(|f| f.at.x.floor() as i32 > dam as i32));
        let [below, above] = sides(&mut world);
        assert!(below == 0.0 && (above + near + makes(&came) - 60.0).abs() < 0.01, "{below} {above}");
    }
}
