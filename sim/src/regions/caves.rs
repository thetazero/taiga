//! Caves among the regions. Each cave is one: all the dark holes that are joined, whoever dug them: see `dark`. Food grows on their
//! floors at one rate, all year.
//!
//! At dusk, some of those in a cave go to another with more food for each of them, if they can get there in a night: over land for
//! those that walk, or through the air. What it takes them is only told by how far one way out is from the other, and those that
//! walk need one land under both. Nothing gets into or out of a cave without a way out.

use super::kinds::{Goes, KINDS, Layer, layer_of};
use super::parts::Part;
use super::{FOOD, Food, NONE, Region, Regions, SIDE, Shared, Spot, chunk, index, most, square_of};
use crate::chunk::{ChunkPos, SIZE};
use crate::dark::Hole;
use crate::forage::Plant;
use crate::hash::{HashMap, HashSet};
use crate::noise::hash01;
use crate::sun::{beam, sun};
use crate::torus::AROUND;
use crate::ways::SIDES;
use crate::{DAY, Flat, Weather};
use serde::{Deserialize, Serialize};

/// How far one gets in a night, in blocks, on foot and in the air. Neither goes straight there, nor all the time.
const WALKS: f32 = 500.0;
const FLIES: f32 = 2000.0;
/// Which share of them leaves in a night at most, if what's in reach is far better.
const LEAVE: f32 = 0.3;
/// How many cells this wide there are around the world: those in reach are in the ones beside one's own.
const CELLS: i32 = AROUND / FLIES as i32;

/// Whether a step that ends now has dusk in it.
pub(crate) fn is_dusk(time: f64) -> bool {
    beam(sun(time)) == 0.0 && beam(sun(time - DAY / super::STEPS as f64)) > 0.0
}

fn reach(kind: usize) -> f32 {
    if KINDS[kind].goes == Goes::Flies { FLIES } else { WALKS }
}

/// How many chunks so much floor would fill.
fn chunks_of(floor: f32) -> f32 {
    floor / (SIZE * SIZE) as f32
}

/// The dark holes in chunks, by `index`. Most chunks have none.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Holes(HashMap<u32, Vec<Hole>>);

impl Holes {
    pub fn set(&mut self, pos: ChunkPos, holes: &[Hole]) {
        let i = index(pos.x, pos.z) as u32;
        if holes.is_empty() {
            self.0.remove(&i);
        } else {
            self.0.insert(i, brief(holes));
        }
    }

    /// How many blocks of dark floor there are in a chunk.
    #[cfg(test)]
    pub fn floor_at(&self, pos: ChunkPos) -> u32 {
        self.of(index(pos.x, pos.z)).iter().map(|hole| u32::from(hole.floor)).sum()
    }

    pub(super) fn of(&self, i: usize) -> &[Hole] {
        self.0.get(&(i as u32)).map_or(&[], |holes| holes)
    }

    /// The chunks that have some, always in the same order.
    pub(super) fn chunks(&self) -> Vec<usize> {
        let mut all: Vec<_> = self.0.keys().map(|i| *i as usize).collect();
        all.sort_unstable();
        all
    }

    /// Where a hole goes on in the chunks beside it.
    fn beside(&self, (i, nth): Spot) -> Vec<Spot> {
        let hole = &self.of(i)[usize::from(nth)];
        self.meet(i, hole).collect()
    }

    /// The holes in the chunks beside one that a hole in it goes on in.
    fn meet<'a>(&'a self, i: usize, hole: &'a Hole) -> impl Iterator<Item = Spot> + 'a {
        let ChunkPos { x, z } = chunk(i);
        SIDES.iter().enumerate().flat_map(move |(side, (dx, dz))| {
            let to = index(x + dx, z + dz);
            let there = self.of(to).iter().enumerate().filter(move |(_, there)| hole.meets(there, side));
            there.map(move |(nth, _)| (to, nth as u8))
        })
    }

    /// Some holes, by the cave that they're in.
    pub(super) fn joined(&self, some: impl IntoIterator<Item = Spot>) -> Vec<Vec<Spot>> {
        let (mut seen, mut caves) = (HashSet::default(), Vec::new());
        for start in some {
            if !seen.insert(start) {
                continue;
            }
            let (mut cave, mut at) = (vec![start], 0);
            while let Some(&spot) = cave.get(at) {
                at += 1;
                cave.extend(self.beside(spot).into_iter().filter(|to| seen.insert(*to)));
            }
            caves.push(cave);
        }
        caves
    }

    pub(super) fn all(&self) -> Vec<Spot> {
        let holes = |i: usize| (0..self.of(i).len()).map(move |nth| (i, nth as u8));
        self.chunks().into_iter().flat_map(holes).collect()
    }
}

/// What's kept of the holes in a chunk. Which columns they're in only matters if there are several.
fn brief(holes: &[Hole]) -> Vec<Hole> {
    let mut kept = holes.to_vec();
    if let [only] = &mut kept[..] {
        only.floors = Vec::new();
    }
    kept
}

/// Where one gets out of a cave, and which region of land that's on, if it's on any.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Door {
    pub at: Flat,
    pub land: Option<u32>,
}

/// The ways out of all caves, by the cell that they're in, each with whose it is.
pub(super) struct Doors {
    cells: HashMap<(i32, i32), Vec<(usize, Door)>>,
    /// Which land each region is part of: one can walk all over it.
    lands: Vec<u32>,
}

fn cell_of(at: Flat) -> (i32, i32) {
    let cell = |v: f32| ((v / FLIES).floor() as i32).rem_euclid(CELLS);
    (cell(at.x.raw()), cell(at.z.raw()))
}

impl Doors {
    pub fn of(all: &Shared) -> Self {
        let (lands, mut cells) = (label_lands(all), HashMap::<_, Vec<_>>::default());
        for (i, door) in all.iter().enumerate().flat_map(|(i, r)| r.doors.iter().map(move |door| (i, *door))) {
            cells.entry(cell_of(door.at)).or_default().push((i, door));
        }
        Self { cells, lands }
    }

    /// The other caves that a kind gets to in a night from one with these ways out, always in the same order.
    pub fn from(&self, kind: usize, from: usize, doors: &[Door]) -> Vec<usize> {
        let mut all: Vec<_> =
            doors.iter().flat_map(|here| self.from_door(kind, here)).filter(|to| *to != from).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn from_door(&self, kind: usize, here: &Door) -> impl Iterator<Item = usize> {
        let (x, z) = cell_of(here.at);
        let around = (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz)));
        let around = around.map(|(x, z)| (x.rem_euclid(CELLS), z.rem_euclid(CELLS)));
        let flies = KINDS[kind].goes == Goes::Flies;
        let gets_to = move |there: &Door| {
            let land = |door: &Door| door.land.map(|land| self.lands[land as usize]);
            let walks = || land(here).is_some() && land(here) == land(there);
            (flies || walks()) && here.at.distance(there.at) < reach(kind)
        };
        let near = around.filter_map(|cell| self.cells.get(&cell)).flatten();
        near.filter(move |(_, there)| gets_to(there)).map(|(to, _)| *to)
    }
}

/// Which land each region of it is part of.
fn label_lands(all: &Shared) -> Vec<u32> {
    let mut labels = vec![NONE; all.len()];
    for start in 0..labels.len() {
        if labels[start] != NONE || all[start].layer != Layer::Land {
            continue;
        }
        let mut next = vec![start];
        labels[start] = start as u32;
        while let Some(i) = next.pop() {
            for &(to, _) in &all[i].beside {
                if std::mem::replace(&mut labels[to as usize], start as u32) == NONE {
                    next.push(to as usize);
                }
            }
        }
    }
    labels
}

/// Which share of those in a cave goes to one of so many better ones in reach at dusk, given how much food there is for each of them
/// here, and there once one more came.
pub(super) fn goes(here: f32, there: f32, caves: usize) -> f32 {
    LEAVE * ((there - here) / (there + here).max(f32::MIN_POSITIVE)).max(0.0) / caves.max(1) as f32
}

/// One of a kind that goes from a cave to another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Move {
    pub from: usize,
    pub to: usize,
    kind: usize,
}

impl Move {
    /// It goes, if there's still one.
    pub(super) fn go(&self, all: &mut Shared) {
        if all[self.from].count(self.kind) >= 1.0 {
            all[self.from].has[FOOD + self.kind] -= 1.0;
            all[self.to].has[FOOD + self.kind] += 1.0;
        }
    }
}

/// Who goes to where they're better fed in a step, which only happens at dusk. Only whole ones do: in most caves there are few.
pub(super) fn flow(all: &Shared, weather: &Weather) -> Vec<Move> {
    if !is_dusk(weather.time) {
        return Vec::new();
    }
    leave(all, super::is_winter(weather.time), (weather.time / DAY) as i32)
}

fn leave(all: &Shared, winter: bool, day: i32) -> Vec<Move> {
    let doors = Doors::of(all);
    let kinds: Vec<_> = (0..KINDS.len()).filter(|k| layer_of(*k) == Layer::Caves).collect();
    let is_there = |region: &Region| !region.doors.is_empty() && region.out() > 0;
    let mut go = Vec::new();
    for &k in &kinds {
        let each = |more: f32| -> Vec<Option<f32>> {
            all.iter().map(|r| is_there(r).then(|| r.food_for_each(k, more, winter))).collect()
        };
        let (here_now, once_there) = (each(0.0), each(1.0));
        for (from, here) in all.iter().enumerate().filter(|(_, r)| is_there(r) && r.has_any(k)) {
            // However many worse ones there are makes no difference.
            let is_better = |to: &usize| once_there[*to] > here_now[from];
            let ways: Vec<_> = doors.from(k, from, &here.doors).into_iter().filter(is_better).collect();
            let share = |to: usize| goes(here_now[from].unwrap_or(0.0), once_there[to].unwrap_or(0.0), ways.len());
            let each: f32 = ways.iter().map(|to| share(*to)).sum();
            let luck = |n: u32| hash01(k as u32 | n << 8, from as i32, day);
            let leave = (here.count(k) * each.min(1.0) + luck(0)).floor().min(here.count(k).floor());
            for n in 0..leave as u32 {
                let mut left = luck(n + 1) * each;
                let to = ways.iter().find(|to| {
                    left -= share(**to);
                    left < 0.0
                });
                go.extend(to.map(|to| Move { from, to: *to, kind: k }));
            }
        }
    }
    go
}

impl Regions {
    /// The hole that a spot is.
    fn hole(&self, (i, nth): Spot) -> &Hole {
        &self.holes.of(i)[usize::from(nth)]
    }

    /// Make a region of each cave.
    pub(super) fn add_caves(&mut self) {
        for cave in self.holes.joined(self.holes.all()) {
            let (new, at) = (self.cave(cave), self.new_place());
            self.put_cave(at, new);
            self.count_cave(at);
        }
    }

    /// A place in `all` for a new region.
    pub(super) fn new_place(&mut self) -> usize {
        self.free.pop().map_or_else(
            || {
                self.all.push(Region::none(Layer::Land));
                self.firsts.push(NONE);
                self.all.len() - 1
            },
            |free| free as usize,
        )
    }

    /// The land in a square is split in another way: ways out of caves are on other regions of it now.
    pub(super) fn find_doors_in(&mut self, square: usize) {
        let holes =
            super::changes::chunks_of(square).flat_map(|i| (0..self.holes.of(i).len()).map(move |n| (i, n as u8)));
        let caves: HashSet<usize> = holes.filter_map(|spot| self.region_of(Layer::Caves, spot)).collect();
        for cave in caves {
            self.all[cave].doors = self.doors_of(&self.all[cave].spots);
        }
    }

    fn doors_of(&self, spots: &[Spot]) -> std::sync::Arc<[Door]> {
        let door = |&spot: &Spot| {
            let [x, _, z] = self.hole(spot).mouth?;
            let ChunkPos { x: cx, z: cz } = chunk(spot.0);
            let middle = |chunk: i32, v: i16| (chunk * SIZE + i32::from(v)) as f32 + 0.5;
            let land = self.region_of(Layer::Land, (spot.0, 0)).map(|land| land as u32);
            Some(Door { at: Flat::new(middle(cx, x), middle(cz, z)), land })
        };
        spots.iter().filter_map(door).collect()
    }

    /// A cave, full of food and without animals.
    fn cave(&self, mut spots: Vec<Spot>) -> Region {
        spots.sort_unstable();
        let mut new = Region::none(Layer::Caves);
        for &(i, nth) in &spots {
            let grown = grown_in(self.hole((i, nth)));
            new.full.iter_mut().zip(grown).for_each(|(all, here)| *all += here);
        }
        new.has[..FOOD].copy_from_slice(&new.full);
        new.square = square_of(spots[0].0);
        let mut chunks: Vec<_> = spots.iter().map(|spot| spot.0).collect();
        chunks.dedup();
        new.size = chunks.len() as u32;
        new.doors = self.doors_of(&spots);
        new.spots = spots.into();
        new
    }

    /// It's this one of all regions from now on.
    fn put_cave(&mut self, at: usize, new: Region) {
        new.spots.iter().for_each(|spot| _ = self.in_cave.insert(*spot, at as u32));
        self.all[at] = new;
    }

    /// How much floor a cave has in a chunk.
    pub(super) fn floor_in(&self, cave: usize, i: usize) -> f32 {
        let its = |nth: &usize| self.region_of(Layer::Caves, (i, *nth as u8)) == Some(cave);
        let holes = self.holes.of(i);
        (0..holes.len()).filter(its).map(|nth| holes[nth].floor as f32).sum()
    }

    /// The middle of each chunk of a cave that isn't loaded, and which share of the floor of all those it has.
    pub(super) fn shares_of_cave(&self, cave: usize) -> Vec<(Flat, f32)> {
        let out = self.all[cave].spots.iter().filter(|spot| !self.real.contains(&spot.0));
        let floors: Vec<_> =
            out.map(|spot| (spot.0, self.hole(*spot).floor as f32)).filter(|(_, f)| *f > 0.0).collect();
        let all: f32 = floors.iter().map(|(_, floor)| floor).sum();
        floors.into_iter().map(|(i, floor)| (super::herds::middle(i), floor / all)).collect()
    }

    /// How much floor it has in each loaded chunk that it has some in.
    fn loaded_floors(&self, cave: usize) -> Vec<(usize, f32)> {
        let mut real: Vec<_> = self.all[cave].spots.iter().map(|s| s.0).filter(|i| self.real.contains(i)).collect();
        real.dedup();
        real.into_iter().map(|i| (i, self.floor_in(cave, i))).filter(|(_, floor)| *floor > 0.0).collect()
    }

    /// How much of each food there can be in what a cave has of a chunk.
    pub(super) fn grown_in_cave(&self, cave: usize, i: usize) -> [f32; FOOD] {
        let mut all = [0.0; FOOD];
        for (nth, hole) in self.holes.of(i).iter().enumerate() {
            if self.region_of(Layer::Caves, (i, nth as u8)) == Some(cave) {
                all.iter_mut().zip(grown_in(hole)).for_each(|(all, here)| *all += here);
            }
        }
        all
    }

    /// How much of the fungi in a chunk are in a cave, 0 to 1.
    pub(super) fn part_of_fungi(&self, cave: usize, i: usize) -> f32 {
        let all: u32 = self.holes.of(i).iter().map(|hole| hole.fungi).sum();
        let its = self.grown_in_cave(cave, i)[Food::Fungi as usize] / Plant::Fungi.feeds();
        if all > 0 { its / all as f32 } else { f32::from(self.region_of(Layer::Caves, (i, 0)) == Some(cave)) }
    }

    /// Which hole of a chunk is in a column of it, the largest if there are several.
    pub(super) fn hole_at(&self, i: usize, (x, z): (i32, i32)) -> Option<u8> {
        let holes = self.holes.of(i);
        let is_in = |hole: &Hole| hole.floors.iter().any(|p| (i32::from(p[0]), i32::from(p[2])) == (x, z));
        let found = holes.iter().position(is_in).filter(|_| holes.len() > 1);
        (!holes.is_empty()).then_some(found.unwrap_or(0) as u8)
    }

    /// Whether one of the holes in a loaded chunk is in the same cave as a place in it.
    pub(crate) fn is_in_cave_at(&self, pos: ChunkPos, nth: usize, at: Flat) -> bool {
        let here = self.region_of(Layer::Caves, (index(pos.x, pos.z), nth as u8));
        here.is_some() && here == self.cave_here(at)
    }

    pub(super) fn cave_here(&self, at: Flat) -> Option<usize> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let pos = ChunkPos::of_block(x, z);
        let i = index(pos.x, pos.z);
        self.region_of(Layer::Caves, (i, self.hole_at(i, crate::chunk::in_chunk(x, z))?))
    }

    /// These are the holes in a chunk now: one was dug, or filled in, or is lit. Those in the caves that this changes stay about
    /// where they are, and what's new of them has yet to grow food.
    pub(crate) fn set_holes(&mut self, pos: ChunkPos, holes: &[Hole]) {
        let (i, new) = (index(pos.x, pos.z), brief(holes));
        if self.holes.of(i) == new {
            return;
        }
        let was = self.holes.of(i).to_vec();
        let near: Vec<_> = new.iter().flat_map(|hole| self.holes.meet(i, hole)).collect();
        let spots = near.into_iter().chain((0..was.len()).map(|nth| (i, nth as u8)));
        let mut caves: Vec<_> = spots.filter_map(|spot| self.region_of(Layer::Caves, spot)).collect();
        caves.sort_unstable();
        caves.dedup();
        // Each loads again after that.
        let its = caves.iter().flat_map(|cave| self.all[*cave].spots.iter().map(|spot| spot.0));
        let mut real: Vec<_> = its.chain([i]).filter(|i| self.real.contains(i)).collect();
        real.sort_unstable();
        real.dedup();
        real.iter().for_each(|i| self.unload(chunk(*i), []));
        let olds: Vec<_> =
            caves.iter().map(|&cave| std::mem::replace(&mut self.all[cave], Region::none(Layer::Caves))).collect();
        let floors = |world: &Self, spot: Spot| world.hole(spot).floor as f32;
        // How much floor of each of them is where, but for what's in this chunk.
        let others = |old: &Region| old.spots.iter().copied().filter(|spot| spot.0 != i).collect::<Vec<_>>();
        let kept: Vec<Vec<(Spot, f32)>> =
            olds.iter().map(|old| others(old).into_iter().map(|spot| (spot, floors(self, spot))).collect()).collect();
        // And how much of what's in this chunk goes on in each hole that's there now.
        let here: Vec<Vec<f32>> = olds
            .iter()
            .map(|old| {
                let its = old.spots.iter().filter(|spot| spot.0 == i).map(|spot| &was[usize::from(spot.1)]);
                let mut each = vec![0.0; holes.len()];
                for hole in its {
                    each.iter_mut()
                        .zip(goes_on_in(hole, holes))
                        .for_each(|(all, part)| *all += part * hole.floor as f32);
                }
                each
            })
            .collect();
        olds.iter().flat_map(|old| old.spots.iter()).for_each(|spot| _ = self.in_cave.remove(spot));
        self.holes.set(pos, holes);
        let mut some: Vec<Spot> = kept.iter().flatten().map(|kept| kept.0).collect();
        some.extend((0..new.len()).map(|nth| (i, nth as u8)));
        some.sort_unstable();
        let mut free = caves.iter().copied();
        let mut now = Vec::new();
        for cave in self.holes.joined(some) {
            let mut new = self.cave(cave);
            new.has[..FOOD].fill(0.0);
            let at = free.next().unwrap_or_else(|| self.new_place());
            let its: Vec<_> = new.spots.iter().filter(|spot| spot.0 == i).map(|spot| usize::from(spot.1)).collect();
            now.push((at, its));
            self.put_cave(at, new);
        }
        let mut without = [0.0; KINDS.len()];
        for ((old, kept), here) in olds.iter().zip(&kept).zip(here) {
            let mut parts: Vec<f32> = now.iter().map(|(_, its)| its.iter().map(|nth| here[*nth]).sum()).collect();
            for (spot, floor) in kept {
                let at = self.region_of(Layer::Caves, *spot);
                let part = now.iter().position(|(cave, _)| Some(*cave) == at);
                part.into_iter().for_each(|part| parts[part] += floor);
            }
            if parts.iter().all(|part| *part == 0.0) {
                without.iter_mut().zip(&old.has[FOOD..]).for_each(|(all, here)| *all += here);
            }
            let all = parts.iter().sum::<f32>().max(f32::MIN_POSITIVE);
            for ((cave, _), part) in now.iter().zip(parts) {
                let to = &mut self.all[*cave].has;
                to.iter_mut().zip(old.has).for_each(|(to, had)| *to += had * part / all);
            }
        }
        self.free.extend(free.map(|cave| cave as u32));
        self.unsaved.insert(square_of(i) as u32);
        for cave in now.into_iter().map(|now| now.0).chain(caves) {
            let Region { full, has, .. } = &mut self.all[cave];
            has.iter_mut().zip(full).for_each(|(has, full)| *has = has.min(*full));
            self.count_cave(cave);
            // What was worked out for it meanwhile isn't about it anymore.
            self.remade.insert(cave);
        }
        if without.iter().any(|count| *count > 0.0) {
            self.flee(pos, &without);
        }
        real.into_iter().for_each(|i| self.note_loaded(i));
    }

    /// So many of each kind have no cave anymore, and go to the nearest one, if any is near enough.
    fn flee(&mut self, from: ChunkPos, without: &[f32]) {
        // The nearest chunks are first. It may have no way out: while a cave is loaded, parts of it are cut off from it.
        let mut chunks = from.within(WALKS as i32 / SIZE).into_iter().map(|pos| index(pos.x, pos.z));
        if let Some((i, cave)) = chunks.find_map(|i| Some((i, self.region_of(Layer::Caves, (i, 0))?))) {
            self.all[cave].has[FOOD..].iter_mut().zip(without).for_each(|(has, more)| *has += more);
            self.unsaved.insert(square_of(i) as u32);
            self.remade.insert(cave);
        }
    }

    /// Before any of a cave is noted as loaded: how much room there is in it, and which is its first spot.
    pub(super) fn count_cave(&mut self, cave: usize) {
        self.firsts[cave] = self.all[cave].spots.iter().map(|&(i, nth)| super::first_of(i, nth)).min().unwrap_or(NONE);
        let floor: f32 = self.all[cave].spots.iter().map(|spot| self.hole(*spot).floor as f32).sum();
        let region = &mut self.all[cave];
        (0..KINDS.len()).for_each(|k| region.room[k] = if layer_of(k) == Layer::Caves { floor } else { 0.0 });
        region.real = 0;
    }

    /// The parts of caves that a kind gets to at dusk from one: other caves in reach, and what else there is of its own.
    pub(super) fn caves_from(&self, doors: &Doors, kind: usize, from: Part) -> Vec<Part> {
        let others =
            doors.from(kind, from.0, &self.all[from.0].doors).into_iter().flat_map(|to| [(to, false), (to, true)]);
        others.chain([(from.0, !from.1)]).filter(|part| self.size_of(*part) > 0).collect()
    }

    /// Those of them with more food for each, and which share of the kind goes to each of them at dusk.
    pub(super) fn better_caves(&self, doors: &Doors, kind: usize, from: Part) -> Vec<(Part, f32)> {
        let food = |part: Part, more: f32| self.part(part).food_for_each(kind, more, self.winter);
        let here = food(from, 0.0);
        let to = self.caves_from(doors, kind, from).into_iter().map(|to| (to, food(to, 1.0)));
        let better: Vec<_> = to.filter(|(_, there)| *there > here).collect();
        better.iter().map(|(to, there)| (*to, goes(here, *there, better.len()))).collect()
    }

    /// Where one that goes to a part of a cave is headed.
    pub(super) fn door_of(&self, kind: usize, from: usize, to: Part, at: Flat) -> Option<Flat> {
        let is_its = |door: &Flat| {
            let pos = ChunkPos::of_block(door.x.floor() as i32, door.z.floor() as i32);
            let has_floor = || self.floor_in(to.0, index(pos.x, pos.z)) > 0.0;
            to.0 != from && self.is_real(pos) == to.1 && has_floor()
        };
        let doors = self.all[to.0].doors.iter().map(|door| door.at).filter(is_its);
        let nearest = doors.min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        nearest.or_else(|| self.nearest_spot(to, at)).filter(|_| layer_of(kind) == Layer::Caves)
    }

    /// Somewhere in the nearest chunk that a part of a cave has some of.
    fn nearest_spot(&self, (cave, is_loaded): Part, at: Flat) -> Option<Flat> {
        let its = self.all[cave].spots.iter().map(|spot| spot.0).filter(|i| self.real.contains(i) == is_loaded);
        let far = |i: &usize| super::herds::middle(*i).distance(at);
        let i = its.filter(|i| self.floor_in(cave, *i) > 0.0).min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let columns = self.columns_of(cave, i);
        let ChunkPos { x, z } = chunk(i);
        let middle =
            |&(in_x, in_z): &(i32, i32)| Flat::new((x * SIZE + in_x) as f32 + 0.5, (z * SIZE + in_z) as f32 + 0.5);
        Some(columns.get(columns.len() / 2).map_or_else(|| super::herds::middle(i), middle))
    }

    /// The columns of a chunk that count as in a cave: see `hole_at`. None if the cave is all that's dark there, so that any do.
    pub(super) fn columns_of(&self, cave: usize, i: usize) -> Vec<(i32, i32)> {
        let holes = self.holes.of(i);
        if holes.len() < 2 {
            return Vec::new();
        }
        let its = (0..holes.len()).filter(|nth| self.region_of(Layer::Caves, (i, *nth as u8)) == Some(cave));
        let columns =
            its.flat_map(|nth| holes[nth].floors.iter().map(move |p| (nth, (i32::from(p[0]), i32::from(p[2])))));
        // Where one is over another, it's in only one of them.
        columns.filter(|(nth, at)| self.hole_at(i, *at) == Some(*nth as u8)).map(|(_, at)| at).collect()
    }

    /// Those that come to loaded caves at dusk from what isn't loaded.
    pub(super) fn cave_arrivals(&mut self, heads: &mut Vec<super::real::Head>) {
        let loaded: Vec<_> = self.loaded.keys().copied().filter(|i| self.all[*i].layer == Layer::Caves).collect();
        let (mut come, doors) = (Vec::new(), Doors::of(&self.all));
        for kind in (0..KINDS.len()).filter(|k| layer_of(*k) == Layer::Caves) {
            for &to in &loaded {
                let from = doors.from(kind, to, &self.all[to].doors).into_iter().chain([to]);
                for from in from.filter(|from| self.all[*from].out() > 0 && self.all[*from].has_any(kind)) {
                    let better = self.better_caves(&doors, kind, (from, false));
                    let share = better.iter().find(|one| one.0 == (to, true)).map(|one| one.1);
                    come.extend(share.map(|share| (kind, from, to, self.all[from].count(kind) * share)));
                }
            }
        }
        for (kind, from, to, about) in come {
            // As many to each chunk as there's floor in it, and none to where there isn't any.
            let floors = self.loaded_floors(to);
            for _ in 0..(about + self.random.next()).floor() as usize {
                if let Some(i) = pick(&floors, self.random.next()) {
                    let place = self.place_from_afar(kind, from);
                    self.take(kind, from, (i, to), 1.0, &place, heads);
                }
            }
        }
    }
}

/// One of some, given how much each of them weighs and a random number.
fn pick(some: &[(usize, f32)], random: f32) -> Option<usize> {
    let mut left = random * some.iter().map(|one| one.1).sum::<f32>();
    let found = some.iter().find(|one| {
        left -= one.1;
        left < 0.0
    });
    found.or(some.last()).map(|one| one.0)
}

/// Which share of a hole in a chunk goes on in each of those that are there now: by how much they have in common. If that's
/// nothing, it's all of them, by their floor.
fn goes_on_in(old: &Hole, now: &[Hole]) -> Vec<f32> {
    let mut each: Vec<_> = now.iter().map(|hole| old.in_common(hole) as f32).collect();
    if each.iter().all(|part| *part == 0.0) {
        each = now.iter().map(|hole| hole.floor as f32).collect();
    }
    let all = each.iter().sum::<f32>().max(1.0);
    each.into_iter().map(|part| part / all).collect()
}

/// How much of each food there can be in a hole: as many fungi as have a spot, and gnats by how much floor there is.
fn grown_in(hole: &Hole) -> [f32; FOOD] {
    let mut full = [0.0; FOOD];
    full[Food::Fungi as usize] = hole.fungi as f32 * Plant::Fungi.feeds();
    full[Food::Gnats as usize] = chunks_of(hole.floor as f32) * most(Food::Gnats as usize);
    full
}

impl Region {
    /// How much food there is in a cave for each of a kind, once so many more are there, in kcal of what it finds best.
    pub(super) fn food_for_each(&self, kind: usize, more: f32, winter: bool) -> f32 {
        self.finds(kind, winter) * self.spread() / (self.count(kind) + more).max(1.0)
    }

    /// How many chunks the floor of what isn't loaded of a cave would fill.
    pub(super) fn floor(&self) -> f32 {
        self.full[Food::Gnats as usize] / most(Food::Gnats as usize)
    }
}

const _: () = assert!(AROUND % FLIES as i32 == 0 && CELLS > 3 && SIDE > 0);

/// Caves that are all of some chunks, with a way out in the first of each.
#[cfg(test)]
pub(super) fn halls(caves: &[Vec<usize>]) -> Holes {
    use crate::dark::{Span, holes};
    let mut all = Holes::default();
    for cave in caves {
        for &i in cave {
            let spans: Vec<_> =
                crate::chunk::all_columns().map(|at| Span::of(at, [10, 12], i == cave[0] && at == (0, 0))).collect();
            all.set(chunk(i), &holes(1, chunk(i), &spans));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{BAT, BEETLE, CAVE_SPIDER, SALAMANDER};
    use super::super::{CAVES, Fits, GOOD_LAND, STEPS};
    use super::*;
    use crate::ranks::Sorts;
    use crate::ways::CHUNKS;
    use crate::ways::Ways;

    const ALL: [usize; 4] = [BAT, BEETLE, SALAMANDER, CAVE_SPIDER];

    /// Good land with these caves, of which the first has many of each kind, and hardly any food left.
    fn world(caves: &[Vec<usize>], ways: Ways) -> Regions {
        filled(Regions::with_caves(ways, Fits::by(|_| [1.0; FOOD]), halls(caves)), caves)
    }

    /// The same where it's all land, which is much quicker.
    fn on_land(caves: &[Vec<usize>]) -> Regions {
        let mut world = GOOD_LAND.clone();
        CAVES.iter().flatten().for_each(|i| world.set_holes(chunk(*i), &[]));
        let halls = halls(caves);
        caves.iter().flatten().for_each(|i| world.set_holes(chunk(*i), halls.of(*i)));
        world.all.iter_mut().filter(|r| r.layer == Layer::Caves).for_each(|r| r.has[..FOOD].copy_from_slice(&r.full));
        filled(world, caves)
    }

    /// With many animals in the first cave, and little to eat.
    fn filled(mut world: Regions, caves: &[Vec<usize>]) -> Regions {
        let first = cave_at(&world, caves[0][0]);
        ALL.iter().for_each(|k| world.all[first].set_count(*k, 100.0));
        world.all[first].has[..FOOD].iter_mut().for_each(|food| *food *= 0.1);
        world
    }

    fn cave_at(world: &Regions, i: usize) -> usize {
        world.region_of(Layer::Caves, (i, 0)).expect("there's one")
    }

    fn counts(world: &Regions, i: usize) -> [f32; 4] {
        let cave = cave_at(world, i);
        ALL.map(|k| world.all[cave].count(k))
    }

    /// The holes in each chunk of what's generated of a cave.
    fn generated(cave: &crate::caves::Cave) -> Vec<(ChunkPos, Vec<Hole>)> {
        let mut chunks: std::collections::BTreeMap<(i32, i32), Vec<crate::dark::Span>> = Default::default();
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(_, h)| h.dark) {
            let span = crate::dark::Span::of((x, z), [hollow.floor, hollow.ceiling], false);
            chunks.entry((x.div_euclid(SIZE), z.div_euclid(SIZE))).or_default().push(span);
        }
        let holes = |((x, z), spans): ((i32, i32), Vec<_>)| {
            let pos = ChunkPos::new(x, z);
            (pos, crate::dark::holes(1, pos, &spans))
        };
        chunks.into_iter().map(holes).collect()
    }

    #[test]
    fn those_in_a_cave_are_told_from_square_to_square() {
        // It goes on from the last chunk of a square into the next one.
        let world = on_land(&[vec![19, 20, 21]]);
        let places: Vec<_> = world.places_of(BAT).collect();
        assert_eq!(
            places.iter().map(|place| place.0).collect::<Vec<_>>(),
            [19, 20, 21].map(super::super::herds::middle)
        );
        assert!(places.iter().all(|(_, count)| (count - 100.0 / 3.0).abs() < 0.01), "{places:?}");
    }

    #[test]
    fn those_in_caves_that_were_guessed_stay_once_real_ones_replace_them() {
        // Not those that go on far down.
        let both = |i: i32| {
            let told = super::super::lie::cave_in(1.into(), (i % 10, i / 10));
            Some((told, crate::caves::find(1, i % 10, i / 10)?)).filter(|(told, _)| (1..9).contains(&told.len()))
        };
        let (mut stay, mut caves) = (0.0, 0);
        for (told, cave) in (0..100).filter_map(both) {
            let mut world = GOOD_LAND.clone();
            CAVES.iter().flatten().for_each(|i| world.set_holes(chunk(*i), &[]));
            told.iter().for_each(|(i, holes)| world.set_holes(chunk(*i as usize), holes));
            let first = cave_at(&world, told[0].0 as usize);
            world.all[first].set_count(BAT, 50.0);
            let real = generated(&cave);
            let gone = told.iter().map(|(i, _)| chunk(*i as usize)).filter(|pos| real.iter().all(|one| one.0 != *pos));
            for (pos, holes) in real.iter().cloned().chain(gone.map(|pos| (pos, Vec::new()))) {
                world.set_holes(pos, &holes);
            }
            // In all dark parts of the cave, if it has several.
            let there = world.count(BAT) / 50.0;
            (stay, caves) = (stay + there, caves + 1);
        }
        assert!(caves > 5 && stay > 0.99 * f64::from(caves), "{stay} of {caves}");
    }

    fn go(world: &mut Regions) {
        leave(&world.all, false, 0).iter().for_each(|one| one.go(&mut world.all));
    }

    fn days(world: &mut Regions, days: usize) {
        (0..days).for_each(|_| world.pass());
    }

    #[test]
    fn there_is_one_dusk_a_day() {
        for day in [0, 60] {
            let steps = (0..STEPS).map(|step| (day as f64 + step as f64 / STEPS as f64) * DAY);
            assert_eq!(steps.filter(|time| is_dusk(*time)).count(), 1);
        }
    }

    #[test]
    fn at_dusk_whole_animals_go_to_a_cave_where_theyd_be_better_fed() {
        let far = |blocks: i32| index(blocks / SIZE, 0);
        // One near, one that only bats get to, and one that none do.
        let caves = [vec![far(0)], vec![far(160)], vec![far(1600)], vec![far(4800)]];
        let mut world = on_land(&caves);
        go(&mut world);
        let there = counts(&world, caves[1][0]);
        assert!(there[..2].iter().all(|n| *n >= 1.0 && n.fract() == 0.0), "{there:?}");
        assert_eq!(there[2..], [0.0; 2], "what they'd hunt isn't there yet");
        let there = counts(&world, caves[2][0]);
        assert!(there[0] >= 1.0 && there[1..] == [0.0; 3], "{there:?}");
        assert_eq!(counts(&world, caves[3][0]), [0.0; 4]);
    }

    #[test]
    fn caves_and_those_in_them_are_the_same_after_reopening() {
        // One of two chunks that joins a third once that's dug, and another.
        let hall = |x: i32| index(x, 0);
        let mut world = on_land(&[vec![hall(0), hall(1)], vec![hall(10)]]);
        world.pack();
        let mut squares = world.take_changed();
        world.set_holes(chunk(hall(2)), halls(&[vec![hall(1), hall(2)]]).of(hall(2)));
        let changed = world.take_changed();
        assert_eq!(changed.len(), 1, "only the square that was dug in");
        squares.extend(changed);
        let numbers = world.saved();
        let mut again = Regions::on_good_land(&numbers, &squares).unwrap();
        again.restore(&numbers);
        let caves = |world: &Regions| {
            let caves = world.all.iter().filter(|r| r.layer == Layer::Caves && r.size > 0);
            let mut all: Vec<_> = caves.map(|r| (r.spots.clone(), r.doors.clone(), r.full, r.has, r.room)).collect();
            all.sort_by_rank(|cave| cave.0[0]);
            all
        };
        let (before, after) = (caves(&world), caves(&again));
        assert_eq!(before.len(), after.len());
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((&a.0, a.1.len()), (&b.0, b.1.len()));
            let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= b.abs().max(1.0) * 1e-3);
            assert!(near(&a.2, &b.2) && near(&a.3, &b.3) && near(&a.4, &b.4), "{a:?} {b:?}");
        }
        assert_eq!(again.all[cave_at(&again, hall(2))].size, 3);
        // One from before there were caves among them is set up anew.
        let old = crate::save::SavedNumbers { regions: Vec::new(), mapped: true, ..numbers };
        assert!(
            Regions::opened(
                &crate::Land::new(1),
                std::path::Path::new("none"),
                &crate::overview::Progress::default(),
                &old,
                &squares
            )
            .is_none()
        );
    }

    #[test]
    fn those_that_walk_no_longer_get_to_a_cave_once_there_is_water_all_around_it() {
        let [here, there] = [index(8, 8), index(12, 8)];
        let mut world = on_land(&[vec![here], vec![there]]);
        let reach = |world: &Regions, kind: usize| {
            let from = cave_at(world, here);
            Doors::of(&world.all).from(kind, from, &world.all[from].doors)
        };
        let both = |world: &Regions| [BAT, SALAMANDER].map(|kind| reach(world, kind).contains(&cave_at(world, there)));
        assert_eq!(both(&world), [true, true]);
        let mut ways = world.ways.clone();
        let around = (10..=14).flat_map(|x| (6..=10).map(move |z| (x, z)));
        let moat: Vec<_> = around.filter(|(x, z)| (x - 12i32).abs() == 2 || (z - 8i32).abs() == 2).collect();
        moat.iter().for_each(|&(x, z)| ways.set(ChunkPos { x, z }, false, true));
        world.change(ways);
        assert_eq!(both(&world), [true, false]);
    }

    #[test]
    fn as_many_leave_for_a_better_cave_if_there_are_worse_ones_too() {
        let come = |worse: i32| {
            let mut caves = vec![vec![index(2, 0)], vec![index(12, 0)]];
            caves.extend((0..worse).map(|i| vec![index(4 + 2 * (i % 4), 4 + 2 * (i / 4))]));
            let mut world = on_land(&caves);
            caves[2..].iter().for_each(|cave| {
                let cave = cave_at(&world, cave[0]);
                world.all[cave].has[..FOOD].fill(0.0);
            });
            // Near players, too.
            let from = cave_at(&world, caves[0][0]);
            let shares = world.better_caves(&Doors::of(&world.all), BEETLE, (from, false));
            go(&mut world);
            (counts(&world, caves[1][0])[1], shares.iter().map(|to| to.1).sum::<f32>())
        };
        assert!(come(0).0 >= 1.0 && come(0).1 > 0.0);
        assert_eq!(come(0), come(8));
    }

    #[test]
    fn those_that_walk_dont_cross_water_and_nothing_gets_into_a_cave_without_a_way_out() {
        let mut ways = Ways::all_land();
        (0..CHUNKS).for_each(|z| [6, CHUNKS / 2].iter().for_each(|x| ways.set(ChunkPos { x: *x, z }, false, true)));
        let mut world = world(&[vec![index(2, 0)], vec![index(12, 0)]], ways);
        let shut = index(2, 8);
        let mut hole = world.holes.of(index(2, 0)).to_vec();
        hole[0].mouth = None;
        world.set_holes(chunk(shut), &hole);
        go(&mut world);
        let there = counts(&world, index(12, 0));
        assert!(there[0] >= 1.0 && there[1..] == [0.0; 3], "{there:?}");
        assert_eq!(counts(&world, shut), [0.0; 4]);
    }

    #[test]
    fn all_ways_out_of_a_cave_count() {
        // 640 blocks apart, but the first has another way out at its near end.
        let caves = [(0..=20).map(|x| index(x, 0)).collect(), vec![index(40, 0)]];
        let mut world = on_land(&caves);
        let (end, there) = (index(20, 0), index(40, 0));
        go(&mut world);
        assert_eq!(counts(&world, there)[1], 0.0);
        let mut hole = world.holes.of(end).to_vec();
        hole[0].mouth = world.holes.of(index(0, 0))[0].mouth;
        world.set_holes(chunk(end), &hole);
        go(&mut world);
        assert!(counts(&world, there)[1] >= 1.0);
    }

    #[test]
    fn whoever_goes_to_a_cave_that_changed_meanwhile_stays() {
        let caves = [vec![index(0, 0)], vec![index(10, 0)]];
        let mut world = on_land(&caves);
        let [a, b] = [&caves[0], &caves[1]].map(|cave| cave_at(&world, cave[0]));
        let all = |world: &Regions| -> f32 { world.all.iter().map(|r| r.count(BAT)).sum() };
        // At dusk, if anything goes at all.
        let dusk = (1..=STEPS).map(|step| step as f64 / STEPS as f64 * DAY).find(|time| is_dusk(*time)).unwrap();
        for changes in [false, true] {
            let mut passed = world.next_step(Weather::new(1, dusk)).work_out();
            passed.more.iter_mut().for_each(|more| more.fill(0.0));
            assert!(passed.moves.iter().any(|one| (one.from, one.to) == (a, b)));
            if changes {
                world.set_holes(chunk(index(11, 0)), &world.holes.of(index(10, 0)).to_vec());
            }
            let before = (all(&world), counts(&world, index(10, 0))[0]);
            world.pass_step(&passed);
            assert_eq!(all(&world), before.0);
            assert_eq!(counts(&world, index(10, 0))[0] > before.1, !changes);
        }
    }

    #[test]
    fn nothing_gets_from_one_cave_to_another_through_rock() {
        use crate::dark::{Span, holes};
        let mut world = GOOD_LAND.clone();
        let pos = chunk(CAVES[0][2] + 1);
        let line = |x: i32, long: i32| (0..long).map(move |z| Span::of((x, z), [10, 12], z == 0));
        let first = holes(1, pos, &line(8, 9).collect::<Vec<_>>());
        world.set_holes(pos, &first);
        let cave = |world: &Regions, nth: u8| world.region_of(Layer::Caves, (index(pos.x, pos.z), nth)).unwrap();
        let old = cave(&world, 0);
        world.all[old].has[..FOOD].fill(1.0);
        world.all[old].set_count(BEETLE, 9.0);
        // A longer one is dug beside it, bit by bit.
        for long in 5..12 {
            world.set_holes(pos, &holes(1, pos, &line(8, 9).chain(line(2, long)).collect::<Vec<_>>()));
            let counts = [0, 1].map(|nth| world.all[cave(&world, nth)].count(BEETLE));
            assert_eq!(counts, if long > 9 { [0.0, 9.0] } else { [9.0, 0.0] }, "{long}");
        }
    }

    #[test]
    fn those_that_come_to_a_loaded_cave_get_where_there_is_floor() {
        assert_eq!([0.0, 0.2, 0.3, 0.99].map(|random| pick(&[(3, 1.0), (5, 3.0)], random)), [3, 3, 5, 5].map(Some));
        assert_eq!(pick(&[], 0.5), None);
        let mut world = GOOD_LAND.clone();
        let cave = cave_at(&world, CAVES[0][0]);
        let mut bare = world.holes.of(CAVES[0][1]).to_vec();
        (bare[0].floor, bare[0].fungi) = (0, 0);
        world.set_holes(chunk(CAVES[0][1]), &bare);
        CAVES[0].iter().for_each(|i| _ = world.load(chunk(*i), |_| true));
        let floors: Vec<_> = world.loaded_floors(cave_at(&world, CAVES[0][0])).iter().map(|one| one.0).collect();
        assert_eq!(floors, [CAVES[0][0], CAVES[0][2]], "{cave}");
    }

    #[test]
    fn those_of_the_smaller_of_two_caves_in_a_chunk_turn_up_in_it() {
        use crate::dark::{Span, holes};
        let mut world = GOOD_LAND.clone();
        let spans = |x: i32| (0..SIZE).map(move |z| Span::of((x, z), [10, 12], z == 0));
        let spans: Vec<_> = spans(0).chain(spans(1)).chain(spans(8)).collect();
        let pos = ChunkPos::new(20, 0);
        world.set_holes(pos, &holes(1, pos, &spans));
        let i = index(20, 0);
        for nth in 0..2 {
            let cave = world.region_of(Layer::Caves, (i, nth)).unwrap();
            assert!((0..20).all(|_| {
                let at = world.somewhere_in(BAT, (i, cave));
                world.cave_here(at) == Some(cave)
            }));
            assert_eq!(
                world.nearest_spot((cave, false), Flat::new(0.0, 0.0)).and_then(|at| world.cave_here(at)),
                Some(cave)
            );
        }
    }

    #[test]
    fn a_dug_cave_grows_food_and_then_gets_animals_until_its_filled_in() {
        let mut world = GOOD_LAND.clone();
        let first = cave_at(&world, CAVES[0][0]);
        [BAT, BEETLE].iter().for_each(|k| world.all[first].set_count(*k, 60.0));
        let (dug, like) = (index(12, 0), world.holes.of(CAVES[0][0]).to_vec());
        world.set_holes(chunk(dug), &like);
        let food = |world: &Regions| world.all[cave_at(world, dug)].has[Food::Fungi as usize];
        assert_eq!((food(&world), counts(&world, dug)), (0.0, [0.0; 4]));
        days(&mut world, 1);
        assert!(food(&world) > 0.0);
        let has_both = |world: &Regions| counts(world, dug)[..2].iter().all(|n| *n >= 1.0);
        _ = (0..12).find(|_| {
            days(&mut world, 1);
            has_both(&world)
        });
        assert!(counts(&world, dug)[..2].iter().all(|n| *n >= 1.0), "{:?}", counts(&world, dug));
        world.set_holes(chunk(dug), &[]);
        assert!(world.region_of(Layer::Caves, (dug, 0)).is_none());
    }

    /// What lives in halls of 1, 4 and 12 chunks that were dug, in one of 12 that was lived in for some years and then lost all
    /// its animals, and in the biggest natural cave that can be walked to in a night from one with all kinds, once it lost
    /// all of them, too. All are close to that one:
    /// `DAYS=48 cargo test --release report_new_caves -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_new_caves() {
        let number_of = |name: &str, or: usize| std::env::var(name).map_or(or, |v| v.parse().expect("a number"));
        let mut world = Regions::new(&crate::Land::new(number_of("SEED", 1) as u32));
        // As they live once they've settled in.
        days(&mut world, number_of("YEARS", 4) * super::super::YEAR_DAYS);
        let has_all = |world: &Regions, cave: usize| ALL.iter().all(|k| world.all[cave].count(*k) >= 3.0);
        let apart = |a: &[Door], b: &[Door]| {
            let ways = a.iter().flat_map(|a| b.iter().map(move |b| (a, b)));
            let ways = ways.filter(|(a, b)| a.land.is_some() && a.land == b.land);
            ways.map(|(a, b)| a.at.distance(b.at)).fold(f32::INFINITY, f32::min)
        };
        let all: Vec<_> = (0..world.all.len()).filter(|i| has_all(&world, *i)).collect();
        // The biggest cave that those there can walk to.
        let doors = Doors::of(&world.all);
        let pairs = all
            .iter()
            .flat_map(|from| doors.from(BEETLE, *from, &world.all[*from].doors).into_iter().map(move |to| (*from, to)));
        let floor = |to: usize| world.all[to].floor();
        let (from, to) = pairs.max_by(|a, b| floor(a.1).total_cmp(&floor(b.1))).expect("there's one");
        let source = world.all[from].doors.clone();
        println!("{} caves have all kinds", all.len());
        println!("cave,day,fungi,gnats,bat,beetle,salamander,cave spider");
        let years = number_of("YEARS", 4) * super::super::YEAR_DAYS;
        // Each in a world of its own, or they'd share the few hunters that there are.
        let tell = |mut world: Regions, name: &str, spot: Spot| {
            let of = |world: &Regions, spot: Spot| world.region_of(Layer::Caves, spot).unwrap();
            let cave = &world.all[of(&world, spot)];
            println!("# {name}: {:.1} chunks, {:.0} blocks off", cave.floor(), apart(&source, &cave.doors));
            for day in 0..=number_of("DAYS", 48) {
                for (name, spot) in [(name.to_owned(), spot), (format!("source of {name}"), world.all[from].spots[0])] {
                    let cave = &world.all[of(&world, spot)];
                    let left = |food: Food| cave.has[food as usize] / cave.full[food as usize];
                    let count = ALL.map(|k| format!("{:.1}", cave.count(k))).join(",");
                    println!("{name},{day},{:.2},{:.2},{count}", left(Food::Fungi), left(Food::Gnats));
                }
                days(&mut world, 1);
            }
        };
        let empty = |world: &mut Regions, cave: usize| world.all[cave].has.fill(0.0);
        let mut natural = world.clone();
        empty(&mut natural, to);
        tell(natural, "emptied natural", world.all[to].spots[0]);
        let at = source[0].at;
        let ChunkPos { x, z } = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        for (wide, long) in [(1, 1), (2, 2), (3, 4)] {
            let chunks = |x: i32, z: i32| (0..wide).flat_map(move |dx| (0..long).map(move |dz| (x + dx, z + dz)));
            let is_free = |(x, z): &(i32, i32)| {
                let around = (-1..=wide).flat_map(|dx| (-1..=long).map(move |dz| index(x + dx, z + dz)));
                let land = world.region_of(Layer::Land, (index(*x, *z), 0)).map(|land| label_lands(&world.all)[land]);
                around.into_iter().all(|i| world.holes.of(i).is_empty()) && land.is_some() && land == source[0].land
            };
            let around =
                (2..25).flat_map(|r: i32| (-r..=r).flat_map(move |dx| (-r..=r).map(move |dz| (x + dx, z + dz))));
            let (x, z) = around.into_iter().find(is_free).expect("there's room");
            let hall = halls(&[chunks(x, z).map(|(x, z)| index(x, z)).collect()]);
            let mut dug = world.clone();
            for (x, z) in chunks(x, z) {
                dug.set_holes(ChunkPos::new(x, z), hall.of(index(x, z)));
            }
            let spot = (index(x, z), 0);
            // Lived in for some years, and then it loses all of them.
            if wide * long == 12 {
                let mut emptied = dug.clone();
                days(&mut emptied, years);
                let cave = emptied.region_of(Layer::Caves, spot).unwrap();
                println!("# lived in it: {:?}", ALL.map(|k| emptied.all[cave].count(k).round()));
                empty(&mut emptied, cave);
                tell(emptied, &format!("emptied {}", wide * long), spot);
            }
            tell(dug, &format!("dug {}", wide * long), spot);
        }
    }

    #[test]
    fn more_leave_the_more_food_there_is_for_each_elsewhere_and_none_for_less() {
        assert_eq!(goes(2.0, 2.0, 1), 0.0);
        assert_eq!(goes(2.0, 1.0, 1), 0.0);
        assert!(goes(1.0, 8.0, 1) > goes(1.0, 2.0, 1) && goes(0.0, 1.0, 1) <= LEAVE);
        assert_eq!(goes(1.0, 2.0, 4), goes(1.0, 2.0, 1) / 4.0);
    }

    #[test]
    fn a_tunnel_makes_one_cave_of_two_and_a_wall_two_of_one() {
        let mut world = GOOD_LAND.clone();
        let [a, b] = CAVES.map(|cave| cave_at(&world, cave[0]));
        world.all[a].set_count(BEETLE, 30.0);
        world.all[b].set_count(BEETLE, 10.0);
        let hall = world.holes.of(CAVES[0][1]).to_vec();
        // They're 3 chunks apart.
        (CAVES[0][2] + 1..CAVES[1][0]).for_each(|i| world.set_holes(chunk(i), &hall));
        assert_eq!(cave_at(&world, CAVES[0][0]), cave_at(&world, CAVES[1][2]));
        assert!((counts(&world, CAVES[0][0])[1] - 40.0).abs() < 1e-3);
        world.set_holes(chunk(CAVES[0][2] + 1), &[]);
        assert!(cave_at(&world, CAVES[0][0]) != cave_at(&world, CAVES[1][2]));
        let [a, b] = [CAVES[0][0], CAVES[1][2]].map(|i| counts(&world, i)[1]);
        assert!(a > 10.0 && b > a && a + b <= 40.001, "{a} {b}");
    }

    #[test]
    fn part_of_a_cave_that_is_loaded_is_a_cave_of_its_own() {
        let mut world = GOOD_LAND.clone();
        let here = cave_at(&world, CAVES[0][0]);
        world.all[here].set_count(BEETLE, 30.0);
        let came = world.load(chunk(CAVES[0][0]), |_| true).iter().map(|head| head.makes).sum::<f32>();
        assert!((5.0..15.0).contains(&came), "{came}");
        assert!((world.all[here].count(BEETLE) + came - 30.0).abs() < 0.01);
        // Only what's in the other part gets eaten there.
        world.eaten(chunk(CAVES[0][1]), Food::Gnats, 1e9);
        assert_eq!(world.left(chunk(CAVES[0][1]), Food::Gnats), Some(0.0));
        assert!(world.left(chunk(CAVES[0][0]), Food::Gnats).unwrap() > 0.9);
    }
}
