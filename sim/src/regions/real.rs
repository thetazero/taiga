//! Animals on loaded land are real, and all others are numbers. Each is only one of the two: once a chunk loads, its share of
//! what lives in its region is real, and once it unloads, those in it are numbers again. So whoever was killed is missing,
//! and whoever was born is there too.
//!
//! What grows on loaded land is still part of its region, and real animals tell what they eat of it.

use super::herds::Herd;
use super::kinds::{BAT, FOOD, Food, Goes, KINDS};
use super::{CHUNKS, Regions, SIDE, STEPS, chunk, herds, index};
use crate::Flat;
use crate::animals::Kind;
use crate::chunk::{ChunkPos, SIZE, all_columns, in_chunk};
use crate::dragons::Ground;
use crate::forage::Plant;
use crate::hash::HashMap;
use crate::ways::MOST;
use glam::Vec2;
use std::f32::consts::PI;
use std::sync::LazyLock;

/// What ice dragons hunt.
static GAME: LazyLock<Vec<usize>> =
    LazyLock::new(|| (0..KINDS.len()).filter(|k| REAL[*k].is_hunted_by(Kind::IceDragon)).collect());

/// Which kind each of `KINDS` is.
pub(super) const REAL: [Kind; KINDS.len()] = [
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
];
/// Of how many that could live in a chunk where one likes it best, how many are where it doesn't like it.
const PASSING: f32 = 0.01;
/// How far off one gets to where it can live, in chunks, if it was somewhere else when it became a number.
const NEAR: i32 = 12;
/// At how many places a herd comes to loaded land.
const COMES_AT: usize = 4;
/// How far animals wander in a step of `Regions`, in blocks, so how many cross the edge of loaded land.
const WANDERS: f32 = 40.0;
/// How many of those in a chunk that is that cross one side of it in a step.
const CROSSES: f32 = WANDERS / PI / SIZE as f32;

/// Which of `KINDS` a kind is. Ice dragons and frost walkers aren't among them.
pub fn number(kind: Kind) -> Option<usize> {
    REAL.iter().position(|k| *k == kind)
}

/// Which food a plant is, or else a tree that something other than a beaver eats the bark of.
pub fn grows_as(plant: Option<Plant>) -> Food {
    match plant {
        Some(Plant::Berries) => Food::Berries,
        Some(Plant::Fungi) => Food::Fungi,
        None | Some(Plant::Shrubs) => Food::Twigs,
        Some(Plant::Grass | Plant::Moss | Plant::Mushrooms) => Food::Grass,
    }
}

/// What a kind eats most that isn't an animal. For real ones, some of it isn't really there: see `species::Food::is_fake`.
pub fn eats_most(kind: Kind) -> Option<Food> {
    KINDS[number(kind)?].eats.first().map(|e| e.0)
}

/// How many kcal something is that feeds a kind this much, counted like `Item::feeds`. What it needs in a day is as much in
/// both.
pub fn kcal(kind: Kind, feeds: f32) -> f32 {
    number(kind).map_or(0.0, |k| feeds / kind.species().needs * KINDS[k].dies * KINDS[k].kcal / KINDS[k].keeps)
}

/// An animal, as it goes from being a number to being real, and back.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Head {
    pub kind: Kind,
    pub at: Flat,
    /// The `Herd::tag` of its herd, if it's in one.
    pub herd: Option<u32>,
    /// How much of a grown one it is, 0 to 1. Otherwise, being born would make a grown one out of nothing.
    pub grown: f32,
}

/// How many of each of `KINDS` are real in each region, as parts of grown ones.
#[derive(Default)]
pub(crate) struct Real(pub(super) HashMap<usize, [f32; KINDS.len()]>);

/// See `Regions::flows`.
#[derive(Default)]
pub(crate) struct Flows {
    come: Vec<Comes>,
    /// By which of `KINDS`, and the region it's in.
    leave: HashMap<(usize, usize), Leaves>,
}

/// About how many of a kind come from a region to a loaded chunk, and the region that they get to there.
struct Comes {
    kind: usize,
    from: usize,
    to: (usize, usize),
    count: f32,
}

/// Which share of those that can leave the loaded part of a region do, and the chunks beside it that they get to.
#[derive(Default)]
struct Leaves {
    share: f32,
    to: Vec<usize>,
}

/// How many more cross one side of a chunk onto loaded land than off it in a step, if it's this crowded where they come
/// from and where they get to, and they like it there this much.
fn crosses([from, to]: [f32; 2], likes: f32) -> f32 {
    (from - to) * likes * CROSSES
}

/// How many that is, if it's about so many: at least that, and maybe one more.
fn whole(about: f32, luck: f32) -> f32 {
    (about + luck).floor()
}

pub(super) fn swims(kind: usize) -> bool {
    KINDS[kind].goes == Goes::Swims
}

impl Regions {
    /// Where those are that are real. Each is told by its kind, where it is, and how much of a grown one it is.
    pub(crate) fn real_in(&self, all: impl Iterator<Item = (Kind, Flat, f32)>) -> Real {
        let mut real = Real::default();
        for (kind, at, grown) in all {
            if let Some((kind, region)) = number(kind).and_then(|k| Some((k, self.region_here(k, at)?))) {
                real.0.entry(region).or_insert([0.0; KINDS.len()])[kind] += grown;
            }
        }
        real
    }

    /// How much a kind likes a chunk that it can be in, of the one that it likes best.
    pub(super) fn likes(&self, kind: usize, i: usize) -> f32 {
        let finds = |food: &(Food, f32)| self.fits[i][food.0 as usize];
        let eats = KINDS[kind].eats.iter().map(finds).fold(0.0, f32::max);
        // Hunters are where their prey is. Fish are wherever there's water.
        let prey =
            KINDS[kind].hunts.iter().filter(|h| (KINDS[h.0].goes == Goes::Swims) == (KINDS[kind].goes == Goes::Swims));
        prey.map(|h| self.likes(h.0, i)).fold(eats, f32::max).max(PASSING)
    }

    fn all_likes(&self, i: usize) -> [f32; KINDS.len()] {
        std::array::from_fn(|kind| self.likes(kind, i))
    }

    /// The regions that a kind can be in in a chunk. There are several if waters in it are apart.
    fn regions_in(&self, kind: usize, i: usize) -> Vec<usize> {
        let region = |water: u8| self.region_of(swims(kind), (i, water));
        let mut regions: Vec<usize> = (0..MOST as u8).map_while(region).collect();
        regions.sort_unstable();
        regions.dedup();
        regions
    }

    /// The region that one of a kind is in at a place, if it can be there.
    pub(super) fn region_here(&self, kind: usize, at: Flat) -> Option<usize> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let pos = ChunkPos::of_block(x, z);
        let water = if swims(kind) { self.ways.water_at(pos, in_chunk(x, z))? } else { 0 };
        self.region_of(swims(kind), (index(pos.x, pos.z), water))
    }

    /// Whether one of a kind could get from one place in a chunk to another: fish don't cross a dam.
    pub fn is_same_water(&self, kind: Kind, a: Flat, b: Flat) -> bool {
        number(kind).is_none_or(|kind| !swims(kind) || self.region_here(kind, a) == self.region_here(kind, b))
    }

    /// The regions that those that walk or swim get from in one chunk to the one beside it, and those they get to there.
    fn crossings(&self, swims: bool, from: usize, to: usize) -> Vec<(usize, usize)> {
        let waters = (0..MOST as u8).map_while(|water| Some((self.region_of(swims, (from, water))?, water)));
        let crossings = waters.flat_map(|(region, water)| {
            let there = super::spots_beside(&self.ways, swims, (from, water)).filter(|spot| spot.0 == to);
            there.filter_map(move |spot| Some((region, self.region_of(swims, spot)?)))
        });
        let mut crossings: Vec<_> = crossings.collect();
        crossings.sort_unstable();
        crossings.dedup();
        crossings
    }

    /// Whether what's in a chunk is real.
    pub fn is_real(&self, pos: ChunkPos) -> bool {
        self.real.contains(&index(pos.x, pos.z))
    }

    /// Note that a chunk is part of the numbers, or isn't.
    fn count_chunk(&mut self, i: usize, real: bool, likes: &[f32; KINDS.len()]) {
        for n in 0..=MOST as u8 {
            // The land, and then each water.
            let (swims, water) = (n > 0, n.saturating_sub(1));
            let Some(region) = self.region_of(swims, (i, water)) else { if swims { break } else { continue } };
            // Each only once.
            if (0..water).any(|w| self.region_of(swims, (i, w)) == Some(region)) {
                continue;
            }
            for kind in 0..KINDS.len() {
                if self.all[region].suits(kind) {
                    self.all[region].room[kind] += if real { -likes[kind] } else { likes[kind] };
                }
            }
            let chunks = &mut self.all[region].real;
            *chunks = if real { *chunks + 1 } else { chunks.saturating_sub(1) };
        }
    }

    /// After the regions changed, or were loaded.
    pub(crate) fn count_real(&mut self) {
        for region in &mut self.all {
            (region.room, region.real) = ([0.0; KINDS.len()], 0);
        }
        let mut firsts = vec![super::NONE; self.all.len()];
        let mut likes = if self.fits.is_empty() { [0.0; KINDS.len()] } else { self.all_likes(0) };
        for i in 0..self.fits.len() {
            let land = self.region_of(false, (i, 0)).map(|region| (region, 0));
            let waters = (0..MOST as u8).map_while(|water| Some((self.region_of(true, (i, water))?, water)));
            for (region, water) in waters.chain(land) {
                let first = &mut firsts[region];
                *first = (*first).min(i as u32 + u32::from(water) * (CHUNKS * CHUNKS) as u32);
            }
            // Often the same grows there as in the one before.
            if i > 0 && self.fits[i] != self.fits[i - 1] {
                likes = self.all_likes(i);
            }
            self.count_chunk(i, false, &likes);
        }
        self.firsts = firsts;
        for i in self.real.clone() {
            self.count_chunk(i, true, &self.all_likes(i));
        }
    }

    /// A chunk loaded: these are real from now on. If what's in it is real already, that's none. `is_it` tells which
    /// kinds do that.
    pub fn load(&mut self, pos: ChunkPos, is_it: impl Fn(Kind) -> bool) -> Vec<Head> {
        let i = index(pos.x, pos.z);
        if self.fits.len() <= i || self.real.contains(&i) {
            return Vec::new();
        }
        let mut heads = Vec::new();
        for kind in (0..KINDS.len()).filter(|k| is_it(REAL[*k])) {
            if herds::is_in_herds(kind) {
                self.load_herds(kind, i, &mut heads);
                continue;
            }
            for region in self.regions_in(kind, i) {
                let share = (self.likes(kind, i) / self.all[region].room[kind].max(PASSING)).min(1.0);
                let about = self.all[region].count(kind) * share;
                // The last chunk gets all that are left.
                let count = if self.all[region].real + 1 == self.all[region].size {
                    self.all[region].count(kind).floor()
                } else {
                    whole(about, self.random.next())
                };
                self.take(kind, region, (i, region), count, &mut heads);
            }
        }
        self.real.insert(i);
        self.count_chunk(i, true, &self.all_likes(i));
        heads
    }

    /// More kinds become real in a chunk that's loaded, as those that were away for winter.
    pub fn join(&mut self, pos: ChunkPos, is_it: impl Fn(Kind) -> bool) -> Vec<Head> {
        let i = index(pos.x, pos.z);
        let mut heads = Vec::new();
        if !self.real.contains(&i) {
            return heads;
        }
        for kind in (0..KINDS.len()).filter(|k| is_it(REAL[*k])) {
            if herds::is_in_herds(kind) {
                self.load_herds(kind, i, &mut heads);
                continue;
            }
            for region in self.regions_in(kind, i) {
                let likes = self.likes(kind, i);
                let about = self.all[region].count(kind) * likes / (self.all[region].room[kind].max(0.0) + likes);
                let count = whole(about, self.random.next());
                self.take(kind, region, (i, region), count, &mut heads);
            }
        }
        heads
    }

    /// Somewhere in the part of a chunk that a region has.
    fn somewhere_in(&mut self, kind: usize, (i, region): (usize, usize)) -> Flat {
        let corner = chunk(i);
        let mut in_it = Vec2::new(self.random.next(), self.random.next()) * SIZE as f32;
        if swims(kind) && self.ways.waters(corner) > 1 {
            let is_it = |column: &(i32, i32)| {
                let water = self.ways.water_at(corner, *column);
                water.is_some_and(|water| self.region_of(true, (i, water)) == Some(region))
            };
            let columns: Vec<_> = all_columns().filter(is_it).collect();
            if let Some(&(x, z)) = columns.get((in_it.x / SIZE as f32 * columns.len() as f32) as usize) {
                in_it = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            }
        }
        (Vec2::new((corner.x * SIZE) as f32, (corner.z * SIZE) as f32) + in_it).into()
    }

    /// So many of a kind in a region become real, if there are that many, in the part of a chunk that some region has.
    fn take(&mut self, kind: usize, region: usize, to: (usize, usize), count: f32, heads: &mut Vec<Head>) {
        for _ in 0..count.min(self.all[region].count(kind).floor()).max(0.0) as usize {
            let left = self.all[region].count(kind) - 1.0;
            self.all[region].set_count(kind, left);
            let at = self.somewhere_in(kind, to);
            heads.push(Head { kind: REAL[kind], at, herd: None, grown: 1.0 });
        }
    }

    /// So many of a herd become real, in a chunk, if there are that many.
    fn take_from_herd(&mut self, herd: usize, i: usize, count: f32, heads: &mut Vec<Head>) {
        let (kind, tag, at) = (self.herds[herd].kind, self.herds[herd].tag, self.herds[herd].at());
        let count = count.min(self.herds[herd].size.floor()).max(0.0);
        self.herds[herd].size -= count;
        self.herds[herd].here += count as u32;
        let left = (self.all[at].count(kind) - count).max(0.0);
        self.all[at].set_count(kind, left);
        for _ in 0..count as usize {
            let at = self.somewhere_in(kind, (i, at));
            heads.push(Head { kind: REAL[kind], at, herd: Some(tag), grown: 1.0 });
        }
    }

    /// The herds that are around a chunk have their share of it there.
    fn load_herds(&mut self, kind: usize, i: usize, heads: &mut Vec<Head>) {
        for herd in 0..self.herds.len() {
            if self.herds[herd].kind != kind || self.herds[herd].size < 1.0 {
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
                whole(size * likes / all, self.random.next())
            };
            self.take_from_herd(herd, i, count, heads);
        }
    }

    /// Herds whose spot is on loaded land come there, all of them, from where they were.
    fn bring_herds(&mut self, real: &[usize], is_it: impl Fn(Kind, ChunkPos) -> bool, heads: &mut Vec<Head>) {
        let edge: Vec<_> =
            real.iter().copied().filter(|&i| super::beside(i).iter().any(|j| !self.real.contains(j))).collect();
        for herd in 0..self.herds.len() {
            let Herd { kind, size, spot, from, .. } = self.herds[herd];
            if size < 1.0 || !self.real.contains(&spot) || !is_it(REAL[kind], chunk(spot)) {
                continue;
            }
            let far = |i: &usize| herds::middle(*i).distance(herds::middle(from));
            let mut near: Vec<_> = edge.iter().copied().filter(|&i| self.land_of(kind, i).is_some()).collect();
            near.sort_by(|a, b| far(a).total_cmp(&far(b)));
            near.truncate(COMES_AT);
            for (n, &i) in near.iter().enumerate() {
                let count = (self.herds[herd].size / (near.len() - n) as f32).ceil();
                self.take_from_herd(herd, i, count, heads);
            }
        }
    }

    /// There's one less of a kind in a region. Returns the `Herd::tag` of its herd, if it's in one. None is if there was none.
    fn lose(&mut self, kind: usize, region: usize) -> Option<Option<u32>> {
        let herd = if herds::is_in_herds(kind) { Some(self.lose_from_herd(kind, region)?) } else { None };
        let left = self.all[region].count(kind) - 1.0;
        self.all[region].set_count(kind, left);
        Some(herd)
    }

    /// The large animals that ice dragons hunt here, per square block of what isn't loaded.
    fn game(&self, region: usize) -> f32 {
        let region = &self.all[region];
        let each = GAME.iter().filter(|k| region.suits(**k)).map(|k| region.per_chunk(super::FOOD + k));
        each.sum::<f32>() / (SIZE * SIZE) as f32
    }

    /// Everywhere that ice dragons find some.
    pub(crate) fn grounds(&self) -> Vec<Ground> {
        let grounds = (0..self.all.len()).map(|i| Ground { at: self.middle_of(i), dense: self.game(i) });
        grounds.filter(|g| g.dense > 0.0).collect()
    }

    /// The middle of the square that a region is in.
    fn middle_of(&self, region: usize) -> Flat {
        let (square, squares) = (self.all[region].square as i32, CHUNKS / SIDE);
        let middle = |v: i32| ((v * SIDE + SIDE / 2) * SIZE) as f32;
        Flat::new(middle(square % squares), middle(square / squares))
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
            all.extend(GAME.iter().filter(|k| self.all[i].has_any(**k)).map(|&k| (i, k, self.all[i].count(k))));
        }
        let mut left = self.random.next() * all.iter().map(|a| a.2).sum::<f32>();
        let last = all.len().checked_sub(1)?;
        let picked = all.iter().position(|a| {
            left -= a.2;
            left < 0.0
        });
        let (region, kind, _) = all[picked.unwrap_or(last)];
        self.lose(kind, region).map(|_| REAL[kind])
    }

    /// A chunk unloaded, with these in it.
    pub fn unload(&mut self, pos: ChunkPos, heads: impl IntoIterator<Item = Head>) {
        let i = index(pos.x, pos.z);
        if self.real.remove(&i) {
            self.count_chunk(i, false, &self.all_likes(i));
        }
        heads.into_iter().for_each(|head| self.leave(head));
    }

    /// All chunks but these are unloaded, with nothing in them.
    pub fn unload_but(&mut self, is_loaded: impl Fn(ChunkPos) -> bool) {
        let real: Vec<_> = self.real.iter().map(|&i| chunk(i)).filter(|pos| !is_loaded(*pos)).collect();
        real.into_iter().for_each(|pos| self.unload(pos, []));
    }

    /// One left loaded land, so it's a number.
    pub fn leave(&mut self, head: Head) {
        let Some(kind) = number(head.kind) else { return };
        let pos = ChunkPos::of_block(head.at.x.floor() as i32, head.at.z.floor() as i32);
        // Those by the shore may just be on the wrong side of it, and those in caves under a lake.
        let near = |far: i32| {
            let around = (-far..=far).flat_map(|x| (-far..=far).map(move |z| index(pos.x + x, pos.z + z)));
            around.filter_map(|i| self.region_of(swims(kind), (i, 0))).next()
        };
        let Some(region) = self.region_here(kind, head.at).or_else(|| (0..=NEAR).find_map(near)) else { return };
        // Those of a herd are where it is, which may be elsewhere by now.
        let region = match herds::is_in_herds(kind) {
            true => self.give_to_herd(kind, region, head.herd, head.grown),
            false => region,
        };
        let count = self.all[region].count(kind) + head.grown;
        self.all[region].set_count(kind, count);
    }

    /// How animals flow over the edge of loaded land in a step, given those that are real: from where it's more crowded to
    /// where it's less, so that loaded land stays as crowded as what's around it. Some of those can't leave, as eggs.
    /// How good a region is, as `Region::leave` goes by, is the same in both parts of it, so that can't tell them apart.
    pub(crate) fn flows(&self, real: &Real, can_leave: &Real) -> Flows {
        let mut loaded: Vec<_> = self.real.iter().copied().collect();
        // Always in the same order.
        loaded.sort_unstable();
        // How much each kind likes the loaded part of each region.
        let mut room: HashMap<usize, [f32; KINDS.len()]> = HashMap::default();
        for &i in &loaded {
            let likes = self.all_likes(i);
            for swims in [false, true] {
                let mut regions: Vec<_> =
                    (0..MOST as u8).map_while(|water| self.region_of(swims, (i, water))).collect();
                regions.sort_unstable();
                regions.dedup();
                for region in regions {
                    let room = room.entry(region).or_insert([0.0; KINDS.len()]);
                    room.iter_mut().zip(likes).for_each(|(room, likes)| *room += likes);
                }
            }
        }
        let mut flows = Flows::default();
        for &here in &loaded {
            for there in super::beside(here).into_iter().filter(|there| !self.real.contains(there)) {
                let crossings = [false, true].map(|swims| self.crossings(swims, there, here));
                // Herds go together, and nothing goes from one cave to another.
                for kind in (0..BAT).filter(|k| !herds::is_in_herds(*k)) {
                    let likes = (self.likes(kind, here) + self.likes(kind, there)) / 2.0;
                    for &(from, to) in &crossings[usize::from(swims(kind))] {
                        let count = |real: &Real| real.0.get(&to).map_or(0.0, |real| real[kind]);
                        let crowded = [
                            self.all[from].count(kind) / self.all[from].room[kind].max(PASSING),
                            count(real) / room[&to][kind].max(PASSING),
                        ];
                        let come = crosses(crowded, likes);
                        if come > 0.0 {
                            flows.come.push(Comes { kind, from, to: (here, to), count: come });
                        } else if come < 0.0 && count(can_leave) > 0.0 {
                            let leave = flows.leave.entry((kind, to)).or_default();
                            leave.share -= come / count(can_leave);
                            leave.to.push(there);
                        }
                    }
                }
            }
        }
        flows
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
            self.likes(kind, i) * self.regions_in(kind, i).into_iter().map(crowded).sum::<f32>()
        };
        chunks.map(in_chunk).sum()
    }

    /// Those that come from other land to the edge of what's loaded in a step of `Regions`.
    pub(crate) fn arrivals(&mut self, flows: &Flows, is_it: impl Fn(Kind, ChunkPos) -> bool) -> Vec<Head> {
        let mut heads = Vec::new();
        let mut real: Vec<_> = self.real.iter().copied().collect();
        real.sort_unstable();
        self.bring_herds(&real, &is_it, &mut heads);
        for &Comes { kind, from, to, count } in &flows.come {
            if is_it(REAL[kind], chunk(to.0)) {
                let count = whole(count, self.random.next());
                self.take(kind, from, to, count, &mut heads);
            }
        }
        let goes_alone = |k: &usize, i: usize| !herds::is_in_herds(*k) && is_it(REAL[*k], chunk(i));
        // Those that went to a region that's all loaded.
        for &i in &real {
            for kind in (0..KINDS.len()).filter(|k| goes_alone(k, i)) {
                for region in self.regions_in(kind, i) {
                    if self.all[region].real == self.all[region].size {
                        self.take(kind, region, (i, region), 1.0, &mut heads);
                    }
                }
            }
        }
        heads
    }

    /// Where one goes that leaves loaded land in a step because that's more crowded, if it does: over the nearest edge.
    pub(crate) fn makes_room(&mut self, flows: &Flows, kind: Kind, at: Flat) -> Option<Flat> {
        let kind = number(kind)?;
        let leave = flows.leave.get(&(kind, self.region_here(kind, at)?))?;
        if self.random.next() >= leave.share {
            return None;
        }
        let far = |to: &Flat| to.distance(at);
        leave.to.iter().map(|&i| herds::middle(i)).min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// Real animals ate so much of what grows in a chunk, in kcal.
    pub fn eaten(&mut self, pos: ChunkPos, food: Food, kcal: f32) {
        if let Some(region) = self.at(pos, super::FOODS[food as usize].2) {
            region.has[food as usize] = (region.has[food as usize] - kcal).max(0.0);
        }
    }

    /// How much is left of a food where a chunk is, of all that there can be, 0 to 1. It isn't known where none of it is
    /// counted, as in ponds.
    pub fn left(&self, pos: ChunkPos, food: Food) -> Option<f32> {
        let swims = super::FOODS[food as usize].2;
        let region = self.all.get(self.of_chunk[usize::from(swims)][index(pos.x, pos.z)] as usize)?;
        let full = region.full[food as usize];
        (full > 0.0).then(|| (region.has[food as usize] / full).clamp(0.0, 1.0))
    }
}

const _: () = assert!(STEPS == 8 && FOOD == 18);

#[cfg(test)]
mod tests {
    use super::super::kinds::{DEER, HARE, PERCH, WOLF};
    use super::super::{GOOD_LAND, SIDE};
    use super::*;
    use crate::ways::Ways;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    fn square() -> impl Iterator<Item = ChunkPos> {
        (0..SIDE).flat_map(|x| (0..SIDE).map(move |z| pos(x, z)))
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
    fn a_day_of_food_is_as_much_for_real_ones_as_for_numbers() {
        for (kind, real) in KINDS.iter().zip(REAL) {
            let needs = kcal(real, real.species().needs);
            assert!(needs > 0.0 && needs < kind.eats_at_most(), "{real:?} {needs}");
            // All that it's kept alive by goes into as much as dies in a day.
            assert!((needs * kind.keeps / kind.kcal - kind.dies).abs() < 1e-6);
            let fakes = real.species().eats.iter().any(|f| f.is_fake());
            assert!(!fakes || eats_most(real).is_some(), "{real:?}");
        }
    }

    #[test]
    fn nothing_is_lost_or_made_when_land_loads_and_unloads() {
        let mut world = world(HARE, 60.7);
        let half = || square().filter(|p| p.x < SIDE / 2);
        let real: Vec<_> = half().map(|p| (p, world.load(p, |_| true))).collect();
        let count = real.iter().map(|r| r.1.len()).sum::<usize>();
        assert!((15..=45).contains(&count), "about half of them are in half of it: {count}");
        assert!((world.count(HARE) + count as f64 - 60.7).abs() < 0.01);
        assert!(real.iter().all(|(p, heads)| {
            heads.iter().all(|h| ChunkPos::of_block(h.at.x.floor() as i32, h.at.z.floor() as i32) == *p)
        }));
        assert!(half().all(|p| world.load(p, |_| true).is_empty()), "they're real already");
        real.into_iter().for_each(|(p, heads)| world.unload(p, heads));
        assert!((world.count(HARE) - 60.7).abs() < 0.01);
    }

    /// Those that come if none are real.
    fn arrivals(world: &mut Regions, is_it: impl Fn(Kind) -> bool) -> Vec<Head> {
        let flows = flows(world, &[]);
        world.arrivals(&flows, |kind, _| is_it(kind))
    }

    fn flows(world: &Regions, real: &[Head]) -> Flows {
        let real = world.real_in(real.iter().map(|h| (h.kind, h.at, h.grown)));
        world.flows(&real, &real)
    }

    #[test]
    fn loaded_land_gets_as_crowded_as_the_land_around_it() {
        assert_eq!(crosses([0.5, 0.5], 1.0), 0.0);
        assert_eq!(crosses([0.7, 0.2], 1.0), -crosses([0.2, 0.7], 1.0));
        // Of 400 hares in a square, half of which is loaded, too many or too few are real.
        for real in [350, 50] {
            let mut world = world(HARE, 0.0);
            square().filter(|p| p.x < SIDE / 2).for_each(|p| _ = world.load(p, |_| true));
            // The land around has as many.
            world.all.iter_mut().filter(|r| !r.swims).for_each(|r| r.set_count(HARE, 400.0));
            world.at(pos(0, 0), false).unwrap().set_count(HARE, 400.0 - real as f32);
            let hare = |i: usize| {
                let at = Flat::new((i % (SIDE / 2) as usize * SIZE as usize) as f32 + 8.0, (i % 320) as f32);
                Head { kind: Kind::Hare, at, herd: None, grown: 1.0 }
            };
            let mut all: Vec<_> = (0..real).map(hare).collect();
            let before = world.count(HARE) + all.len() as f64;
            for _ in 0..4 * STEPS {
                let flows = flows(&world, &all);
                all.extend(world.arrivals(&flows, |_, _| true));
                let gone = all.extract_if(.., |h| match world.makes_room(&flows, h.kind, h.at) {
                    Some(to) => {
                        h.at = to;
                        true
                    }
                    None => false,
                });
                gone.collect::<Vec<_>>().into_iter().for_each(|h| world.leave(h));
            }
            assert!((world.count(HARE) + all.len() as f64 - before).abs() < 1.0, "none are lost or made");
            assert!((150..250).contains(&all.len()), "{real} {}", all.len());
        }
    }

    #[test]
    fn as_many_make_room_if_some_of_them_cant() {
        let mut world = world(HARE, 0.0);
        square().filter(|p| p.x < SIDE / 2).for_each(|p| _ = world.load(p, |_| true));
        let hares = |count| world.real_in(std::iter::repeat_n((Kind::Hare, Flat::new(8.0, 8.0), 1.0), count));
        let share = |can: usize| world.flows(&hares(200), &hares(can)).leave.values().next().map(|l| l.share);
        assert!((share(100).unwrap() / share(200).unwrap() - 2.0).abs() < 1e-3);
        assert_eq!(share(0), None);
    }

    #[test]
    fn those_killed_while_they_were_real_are_missing() {
        let mut world = world(HARE, 60.0);
        let mut real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        assert_eq!((real.len(), world.count(HARE)), (60, 0.0), "all of it is loaded");
        real.truncate(57);
        real[0].grown = 0.25;
        square().for_each(|p| world.unload(p, []));
        real.into_iter().for_each(|head| world.leave(head));
        assert!((world.count(HARE) - 56.25).abs() < 0.01, "one is young");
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
        assert!((world.count(DEER) + real.len() as f64 - 100.0).abs() < 0.01);
        // It went on meanwhile, and they're with it again.
        (world.herds[0].route, world.herds[0].along) = (vec![5], 0);
        world.count_herds();
        real.into_iter().for_each(|head| world.leave(head));
        assert_eq!(world.herds.len(), 1);
        assert!((world.herds[0].size - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_herd_that_was_all_real_is_one_again() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 30.0);
        world.herds[0].spot = index(8, 8);
        world.count_herds();
        let real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        world.count_herds();
        assert_eq!((real.len(), world.herds.len()), (30, 1), "it's still a herd");
        // As if they had all been killed.
        world.count_here(&HashMap::default());
        world.count_herds();
        assert!(world.herds.is_empty());
        square().for_each(|p| world.unload(p, []));
        real.into_iter().for_each(|head| world.leave(head));
        world.count_herds();
        assert_eq!((world.herds.len(), world.count(DEER)), (1, 30.0));
    }

    #[test]
    fn a_herd_is_all_in_one_place() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        (world.herds[0].spot, world.herds[0].from) = (index(8, 8), index(8, 8));
        world.count_herds();
        let real: Vec<_> = square().flat_map(|p| world.load(p, |_| true)).collect();
        let middle = world.herd_spot(world.herds[0].tag).unwrap();
        assert_eq!(real.len(), 100);
        assert!(real.iter().all(|h| h.at.distance(middle) < 60.0));
    }

    #[test]
    fn a_herd_comes_to_loaded_land_from_where_it_was() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 100.0);
        square().filter(|p| p.x < SIDE / 2).for_each(|p| _ = world.load(p, |k| k != Kind::Deer));
        (world.herds[0].size, world.herds[0].from, world.herds[0].spot) = (100.0, index(18, 5), index(2, 5));
        world.count_herds();
        let came = arrivals(&mut world, |_| true);
        assert_eq!((came.len(), world.count(DEER)), (100, 0.0));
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
    fn hunters_find_as_much_on_what_isnt_loaded_as_before() {
        let mut world = world(HARE, 400.0);
        world.at(pos(0, 0), false).unwrap().set_count(WOLF, 4.0);
        let finds = |world: &mut Regions| world.at(pos(0, 0), false).unwrap().finds(WOLF);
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
        let came: usize = (0..20).map(|_| arrivals(&mut world, |_| true).len()).sum();
        assert!(came > 0 && (world.count(HARE) + came as f64 - before).abs() < 0.01, "{came}");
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
    }

    #[test]
    fn fish_are_only_in_water() {
        let mut ways = Ways::all_land();
        (5..10).for_each(|x| ways.set(pos(x, 5), false, true));
        let mut world = Regions::of(ways, vec![[1.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
        world.at(pos(5, 5), true).unwrap().set_count(PERCH, 50.0);
        assert!(world.load(pos(0, 0), |_| true).is_empty());
        let fish: usize = (5..10).map(|x| world.load(pos(x, 5), |_| true).len()).sum();
        assert_eq!(fish, 50);
    }

    #[test]
    fn fish_stay_on_their_side_of_a_dam_while_they_are_real_and_in_a_save() {
        use crate::ways::tests::river;
        let mut ways = Ways::all_land();
        (2..12).for_each(|x| ways.see(pos(x, 5), &river((x == 6).then_some(7))));
        let new = Regions::of(ways, vec![[0.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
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
        assert!(fish.len() == 60 && fish.iter().all(|f| f.at.x.floor() as i32 > dam as i32), "all of it is loaded");
        let at = |x: f32| Flat::from(Vec2::new(x, (5 * SIZE + 7) as f32 + 0.5));
        assert!(world.is_same_water(Kind::Perch, at(dam + 1.5), at(dam + 3.5)));
        assert!(!world.is_same_water(Kind::Perch, at(dam + 1.5), at(dam - 1.5)));
        fish[0].at = at(dam + 1.5);
        (2..12).for_each(|x| world.unload(pos(x, 5), []));
        fish.into_iter().for_each(|f| world.leave(f));
        assert_eq!(sides(&mut world), [0.0, 60.0]);
        // Others don't come through it either.
        let near = world.load(pos(6, 5), |k| k == Kind::Perch).len() as f32;
        let came: Vec<_> = (0..50).flat_map(|_| arrivals(&mut world, |k| k == Kind::Perch)).collect();
        assert!(!came.is_empty() && came.iter().all(|f| f.at.x.floor() as i32 > dam as i32));
        assert_eq!(sides(&mut world), [0.0, 60.0 - near - came.len() as f32]);
    }
}
