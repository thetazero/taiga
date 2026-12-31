//! Regions change as chunks do: a dam splits a lake in two, and a canal joins two of them. Only the square that a chunk is in
//! is split again, and only the regions in it that have some of that chunk. All others stay as they are.
//!
//! What was in those is divided by what each chunk can have of it, or added up, so there's as much in all as before. Only food
//! that grew where there's no such ground any more, or no water, is gone. Animals from there go to the rest of their region.
//! Where nothing was before, it has yet to grow. Loaded land has its own part of that: see `parts`.

use super::kinds::{BEAVER, FOOD, Food, Layer};
use super::parts::Loaded;
use super::reading::seen_in;
use super::real::all_likes;
use super::{
    ALL, CHUNKS, KINDS, NONE, Region, Regions, SIDE, Spot, beside, chunk, chunks_in, grows_on, is_by_water, most,
    spots, spread, square_of,
};
use crate::chunk::ChunkPos;
use crate::hash::{HashMap, HashSet};
use crate::ways::{Look, Was, Ways};
use std::collections::{BTreeMap, BTreeSet};

/// The chunks that changed in a square, and what they were like.
type Changed = BTreeMap<usize, Was>;
/// What each region became that isn't there anymore, or that was changed. That's nothing if none of it is left.
type Became = HashMap<u32, Option<u32>>;

/// How much of what's in a region was in some of its chunks.
#[derive(Clone, Copy)]
struct Part {
    chunks: f32,
    has: [f32; ALL],
}

impl Default for Part {
    fn default() -> Self {
        Self { chunks: 0.0, has: [0.0; ALL] }
    }
}

impl Part {
    fn add(&mut self, other: &Self) {
        self.chunks += other.chunks;
        self.has.iter_mut().zip(other.has).for_each(|(has, more)| *has += more);
    }

    /// Which share of something that is, 0 to 1.
    fn of(&self, all: &Self, what: usize) -> f32 {
        if all.has[what] > 0.0 { self.has[what] / all.has[what] } else { self.chunks / all.chunks.max(1.0) }
    }
}

/// A piece of land or water, as it is now.
#[derive(Default)]
struct Piece {
    spots: Vec<Spot>,
    /// What it has of each region that was there, on what isn't loaded and what is.
    of: BTreeMap<u32, [Part; 2]>,
}

/// The chunks of a square, in rows from the north.
pub(super) fn chunks_of(square: usize) -> impl Iterator<Item = usize> + Clone {
    let (side, across) = (SIDE as usize, (CHUNKS / SIDE) as usize);
    let corner = square / across * side * CHUNKS as usize + square % across * side;
    (0..side * side).map(move |place| corner + place / side * CHUNKS as usize + place % side)
}

/// A square, and those beside it, always in the same order.
pub(super) fn squares_around(square: usize) -> [usize; 5] {
    let across = CHUNKS / SIDE;
    let (x, z) = (square as i32 % across, square as i32 / across);
    [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
        .map(|(dx, dz)| ((z + dz).rem_euclid(across) * across + (x + dx).rem_euclid(across)) as usize)
}

impl Regions {
    /// How much of each food there can be in a chunk, of `most`.
    pub(super) fn fits_at(&self, i: usize) -> [f32; FOOD] {
        self.fits.at(i, is_by_water(&self.ways, i))
    }

    #[cfg(test)]
    pub(crate) fn see(&mut self, pos: ChunkPos, chunk: &crate::chunk::Chunk) -> Vec<u32> {
        self.look_at(pos, Look::at(chunk))
    }

    /// This is what a chunk is like now. Returns the regions that changed.
    pub(crate) fn look_at(&mut self, pos: ChunkPos, look: Look) -> Vec<u32> {
        let i = super::index(pos.x, pos.z);
        let (was, links, dry) = (self.ways.as_it_is(pos), self.ways.links(pos), self.dry_around(i));
        self.ways.put(pos, look);
        let mut changed = Vec::new();
        let is_same = links == self.ways.links(pos);
        if !is_same {
            self.grow_by_water(&dry);
            changed = self.split_again(square_of(i), &[(i, was)].into());
        } else if self.ways.knows_better(pos, &was) {
            self.unsaved.insert(square_of(i) as u32);
        }
        if !self.is_real(pos) {
            let forgot = self.ways.forget_edges(pos);
            self.unsaved.extend(forgot.into_iter().map(|i| square_of(i) as u32));
        }
        changed
    }

    /// Animals can go other ways from now on.
    pub fn change(&mut self, ways: Ways) {
        let mut all: Vec<_> = self.ways.differ(&ways).collect();
        all.sort_unstable();
        all.dedup();
        let dry: Vec<_> = all.iter().flat_map(|&i| self.dry_around(i)).collect();
        let mut squares: BTreeMap<usize, Changed> = BTreeMap::new();
        for i in all {
            squares.entry(square_of(i)).or_default().insert(i, self.ways.as_it_is(chunk(i)));
        }
        self.ways = ways;
        self.grow_by_water(&dry);
        squares.iter().for_each(|(&square, changed)| _ = self.split_again(square, changed));
    }

    /// The chunks around one, and whether each isn't by water.
    fn dry_around(&self, i: usize) -> Vec<(usize, bool)> {
        beside(i).into_iter().chain([i]).map(|i| (i, !is_by_water(&self.ways, i))).collect()
    }

    /// Other things grow where there's water now, or no longer, near these chunks. That's only for land that isn't loaded: on
    /// loaded land, plants are what's really there.
    fn grow_by_water(&mut self, was_dry: &[(usize, bool)]) {
        let mut done = HashSet::default();
        for &(i, was_dry) in was_dry {
            let by_water = is_by_water(&self.ways, i);
            let Some(region) = self.region_of(Layer::Land, (i, 0)).filter(|_| was_dry == by_water && done.insert(i))
            else {
                continue;
            };
            let [before, now] = [!by_water, by_water].map(|by_water| self.fits.at(i, by_water));
            let is_real = self.real.contains(&i);
            for food in (0..FOOD).filter(|food| Food::ALL[*food].layer() == Layer::Land && before[*food] != now[*food])
            {
                let more = (now[food] - before[food]) * most(food);
                let here = self.loaded.get_mut(&region).filter(|_| is_real);
                if here.is_some() && seen_in(Layer::Land).any(|seen| seen == food) {
                    continue;
                }
                let out = &mut self.all[region];
                let (full, has) = match here {
                    Some(here) => (&mut here.full[food], &mut here.has[food]),
                    None => (&mut out.full[food], &mut out.has[food]),
                };
                *full = (*full + more).max(0.0);
                *has = has.min(*full);
            }
            if !is_real {
                let (before, now) = (all_likes(&before), all_likes(&now));
                let its = &mut self.all[region];
                for kind in 0..KINDS.len() {
                    if its.suits(kind) {
                        its.room[kind] += now[kind] - before[kind];
                    }
                }
            }
            self.unsaved.insert(square_of(i) as u32);
        }
    }

    /// Split a square again after some of its chunks changed. Returns the regions that did.
    fn split_again(&mut self, square: usize, was: &Changed) -> Vec<u32> {
        let mut all = Vec::new();
        for layer in [Layer::Land, Layer::Water] {
            if layer == Layer::Land && was.iter().all(|(&i, was)| was.walk == self.ways.can_walk(chunk(i))) {
                continue;
            }
            if layer == Layer::Land {
                // What was born or died since the day began is only in the regions, and those are counted again.
                self.size_herds();
            }
            let near: BTreeSet<u32> = self.in_layer(square, layer).flat_map(|r| self.around_it(r)).collect();
            let became = self.split_layer(square, layer, was);
            self.find_borders_of(square, layer, near, &became);
            all.extend(became.iter().flat_map(|(was, now)| [Some(*was), *now]).flatten());
            all.extend(self.in_layer(square, layer));
            if layer == Layer::Land {
                for i in squares_around(square) {
                    self.find_around_of(i);
                }
                self.keep_herds(|region| became.get(&region).copied().unwrap_or(Some(region)));
                self.find_doors_in(square);
            }
        }
        self.find_waters_of(square);
        self.unsaved.insert(square as u32);
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The regions in a square of those that walk, or those that swim.
    fn in_layer(&self, square: usize, layer: Layer) -> impl Iterator<Item = u32> {
        self.in_square[square].iter().copied().filter(move |&r| self.all[r as usize].layer == layer)
    }

    fn around_it(&self, region: u32) -> impl Iterator<Item = u32> {
        self.all[region as usize].beside.iter().map(|b| b.0)
    }

    fn split_layer(&mut self, square: usize, layer: Layer, was: &Changed) -> Became {
        let before = |was: &Was| if layer == Layer::Water { was.waters } else { u8::from(was.walk) };
        // Those that had some of what changed.
        let had = was.iter().flat_map(|(&i, was)| (0..before(was)).map(move |water| (i, water)));
        let mut gone: BTreeSet<u32> = had.filter_map(|spot| self.region_of(layer, spot)).map(|r| r as u32).collect();
        let pieces = self.pieces_in(square, layer, was, &gone);
        gone.extend(pieces.iter().flat_map(|piece| piece.of.keys()));
        let lost = self.lost(layer, was);
        // Take those apart.
        for i in chunks_of(square) {
            let of = &mut self.of_chunk[layer as usize][i];
            if gone.contains(of) || was.contains_key(&i) {
                *of = NONE;
            }
            if layer == Layer::Water {
                (1..crate::ways::MOST as u8).for_each(|water| {
                    if self.more_waters.get(&(i, water)).is_some_and(|r| gone.contains(r)) {
                        self.more_waters.remove(&(i, water));
                    }
                });
            }
        }
        self.in_square[square].retain(|r| !gone.contains(r));
        let mut were: BTreeMap<u32, (Region, Loaded)> = BTreeMap::new();
        for &region in &gone {
            let was = std::mem::replace(&mut self.all[region as usize], Region::none(layer));
            were.insert(region, (was, self.loaded.remove(&(region as usize)).unwrap_or_default()));
        }
        let ids = self.name(&pieces, &gone);
        let mut in_all: BTreeMap<u32, [Part; 2]> = lost;
        for (region, parts) in pieces.iter().flat_map(|piece| &piece.of) {
            in_all.entry(*region).or_default().iter_mut().zip(parts).for_each(|(all, part)| all.add(part));
        }
        let mut became: HashMap<u32, (f32, u32)> = HashMap::default();
        for (piece, &id) in pieces.iter().zip(&ids) {
            let (mut new, mut here) = self.measure(layer, piece);
            for (from, parts) in &piece.of {
                let ((was, was_here), all) = (&were[from], &in_all[from]);
                // If all of it is loaded, what's left of it elsewhere is less than one animal.
                let out = if all[0].chunks > 0.0 { 0 } else { 1 };
                for what in 0..ALL {
                    if what < FOOD || new.suits(what - FOOD) {
                        new.has[what] += was.has[what] * parts[out].of(&all[out], what);
                    }
                    if what >= FOOD || layer == Layer::Water || !seen_in(Layer::Land).any(|food| food == what) {
                        here.has[what] += was_here.has[what] * parts[1].of(&all[1], what);
                    }
                }
                new.bank += was.bank * parts[out].of(&all[out], FOOD + BEAVER);
                let chunks = parts[0].chunks + parts[1].chunks;
                let most = became.entry(*from).or_default();
                if chunks > most.0 {
                    *most = (chunks, id);
                }
            }
            (0..FOOD).for_each(|food| new.has[food] = new.has[food].min(new.full[food]));
            (0..FOOD).for_each(|food| here.has[food] = here.has[food].min(here.full[food]));
            // It's about as cold as where most of it was.
            let chunks = |parts: &[Part; 2]| parts[0].chunks + parts[1].chunks;
            let most = piece.of.iter().max_by(|a, b| chunks(a.1).total_cmp(&chunks(b.1)));
            if let Some((from, _)) = most {
                (new.burns, new.robbed) = (were[from].0.burns, were[from].0.robbed);
            }
            new.square = square;
            if here.size > 0 {
                self.loaded.insert(id as usize, here);
            }
            for &(i, water) in &piece.spots {
                if water == 0 {
                    self.of_chunk[layer as usize][i] = id;
                } else {
                    self.more_waters.insert((i, water), id);
                }
            }
            let first = piece.spots.iter().map(|&(i, water)| super::first_of(i, water)).min();
            self.firsts[id as usize] = first.unwrap_or(NONE);
            self.all[id as usize] = new;
            self.in_square[square].push(id);
        }
        self.in_square[square].sort_unstable();
        self.free.extend(gone.iter().filter(|r| !ids.contains(r)));
        self.leave_gone(&were, &became, &gone)
    }

    /// Where nothing is left of a region, its animals go to the one beside it that had the longest border.
    fn leave_gone(
        &mut self,
        were: &BTreeMap<u32, (Region, Loaded)>,
        became: &HashMap<u32, (f32, u32)>,
        gone: &BTreeSet<u32>,
    ) -> Became {
        let mut all = Became::default();
        for &region in gone {
            let now = |region: u32| became.get(&region).map(|b| b.1);
            let was = &were[&region].0;
            let to = now(region).or_else(|| {
                let beside = was.beside.iter().filter_map(|&(to, long)| {
                    let to = if gone.contains(&to) { now(to)? } else { to };
                    Some((long, to))
                });
                beside.max().map(|b| b.1)
            });
            if let Some(to) = to.filter(|_| now(region).is_none()) {
                let to = &mut self.all[to as usize];
                (0..KINDS.len()).filter(|k| was.suits(*k)).for_each(|k| to.has[FOOD + k] += was.count(k));
                to.bank += was.bank;
            }
            all.insert(region, to);
        }
        all
    }

    /// The pieces that there are now of these regions and of what changed.
    fn pieces_in(&self, square: usize, layer: Layer, was: &Changed, gone: &BTreeSet<u32>) -> Vec<Piece> {
        let mut seen: HashSet<Spot> = HashSet::default();
        let mut pieces = Vec::new();
        for start in chunks_of(square).flat_map(|i| (0..spots(&self.ways, layer, i)).map(move |water| (i, water))) {
            let changed = was.contains_key(&start.0)
                || self.region_of(layer, start).is_some_and(|region| gone.contains(&(region as u32)));
            if !changed || !seen.insert(start) {
                continue;
            }
            let mut piece = Piece { spots: vec![start], of: BTreeMap::new() };
            spread(&self.ways, layer, &mut piece.spots, |_, to| square_of(to.0) == square && seen.insert(to));
            for &spot in &piece.spots {
                let part = self.part_of(layer, spot);
                for region in self.regions_before(layer, spot, was) {
                    piece.of.entry(region).or_default()[usize::from(self.real.contains(&spot.0))].add(&part);
                }
            }
            pieces.push(piece);
        }
        pieces
    }

    /// The food of each region that was where there's neither its land nor its water any more.
    fn lost(&self, layer: Layer, was: &Changed) -> BTreeMap<u32, [Part; 2]> {
        let mut lost: BTreeMap<u32, [Part; 2]> = BTreeMap::new();
        for (&i, was) in was.iter().filter(|(i, _)| spots(&self.ways, layer, **i) == 0) {
            let count = if layer == Layer::Water { was.waters } else { u8::from(was.walk) };
            let mut part = Part { chunks: 0.0, has: self.can_have(layer, i, count) };
            part.has[FOOD..].fill(0.0);
            for region in (0..count).filter_map(|water| self.region_of(layer, (i, water))) {
                lost.entry(region as u32).or_default()[usize::from(self.real.contains(&i))].add(&part);
            }
        }
        lost
    }

    /// The regions that were where a spot is now.
    fn regions_before(&self, layer: Layer, (i, water): Spot, was: &Changed) -> Vec<u32> {
        let waters = match was.get(&i) {
            None => 1 << water,
            Some(was) if layer == Layer::Water => self.ways.were(chunk(i), was, water),
            Some(was) => u8::from(was.walk),
        };
        let mut all: Vec<_> = (0..u8::BITS as u8)
            .filter(|water| waters >> water & 1 == 1)
            .filter_map(|water| Some(self.region_of(layer, (i, water))? as u32))
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// How much there can be of everything in a spot.
    fn part_of(&self, layer: Layer, (i, _): Spot) -> Part {
        Part { chunks: 1.0, has: self.can_have(layer, i, spots(&self.ways, layer, i)) }
    }

    /// The same if a chunk has so many of them, which share what grows there.
    fn can_have(&self, layer: Layer, i: usize, count: u8) -> [f32; ALL] {
        let fits = self.fits_at(i);
        let mut all = [0.0; ALL];
        all[..FOOD].copy_from_slice(&grows_on(&fits, layer, count));
        all[FOOD..].copy_from_slice(&all_likes(&fits));
        all
    }

    /// Which region each piece is from now on: the one that it has the most of, or else a new one.
    fn name(&mut self, pieces: &[Piece], gone: &BTreeSet<u32>) -> Vec<u32> {
        let mut most: Vec<_> = (0..pieces.len())
            .flat_map(|n| {
                pieces[n].of.iter().map(move |(region, parts)| (parts[0].chunks + parts[1].chunks, *region, n))
            })
            .collect();
        most.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let (mut left, mut names) = (gone.clone(), vec![None; pieces.len()]);
        for (_, region, n) in most {
            if names[n].is_none() && left.remove(&region) {
                names[n] = Some(region);
            }
        }
        let new = |name: Option<u32>| {
            name.or_else(|| self.free.pop()).unwrap_or_else(|| {
                self.all.push(Region::none(Layer::Land));
                self.firsts.push(NONE);
                self.all.len() as u32 - 1
            })
        };
        names.into_iter().map(new).collect()
    }

    /// How big a piece is, and how much there can be in it: in all of it, and in what's loaded.
    fn measure(&self, layer: Layer, piece: &Piece) -> (Region, Loaded) {
        let (mut new, mut here) = (Region::none(layer), Loaded::default());
        for &(i, water) in &piece.spots {
            let part = self.part_of(layer, (i, water));
            let full = if self.real.contains(&i) { &mut here.full } else { &mut new.full };
            full.iter_mut().zip(part.has).for_each(|(full, more)| *full += more);
        }
        let chunks = chunks_in(&piece.spots);
        new.size = chunks.len() as u32;
        if layer == Layer::Land {
            seen_in(Layer::Land).for_each(|food| here.full[food] = 0.0);
        }
        for i in chunks {
            if self.real.contains(&i) {
                new.real += 1;
                here.size += 1;
                if let Some(sight) = self.sights.get(&i).filter(|_| layer == Layer::Land) {
                    for food in seen_in(Layer::Land) {
                        let (full, has) = sight.there(food);
                        (here.full[food], here.has[food]) = (here.full[food] + full, here.has[food] + has);
                    }
                }
            } else {
                let likes = all_likes(&self.fits_at(i));
                for kind in 0..KINDS.len() {
                    if new.suits(kind) {
                        new.room[kind] += likes[kind];
                    }
                }
            }
        }
        (new, here)
    }

    /// Where the regions in a square touch others. `near` is what they did before.
    fn find_borders_of(&mut self, square: usize, layer: Layer, mut near: BTreeSet<u32>, became: &Became) {
        let mut borders: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        chunks_of(square).for_each(|i| self.each_border(layer, i, |border| *borders.entry(border).or_default() += 1));
        let its: BTreeSet<u32> = self.in_layer(square, layer).collect();
        near.extend(borders.keys().map(|b| b.1));
        for &there in near.difference(&its) {
            // It's as long from the other side.
            let new = its.iter().filter_map(|&r| Some((r, *borders.get(&(r, there))?)));
            let region = &mut self.all[there as usize];
            if region.size == 0 {
                continue;
            }
            let others = region.beside.iter().copied().filter(|b| !its.contains(&b.0) && !became.contains_key(&b.0));
            let mut now: Vec<_> = others.chain(new).collect();
            now.sort_unstable();
            if region.beside != now {
                region.beside = now;
                self.unsaved.insert(region.square as u32);
            }
        }
        for &region in &its {
            let its = borders.range((region, 0)..=(region, NONE)).map(|((_, to), long)| (*to, *long));
            self.all[region as usize].beside = its.collect();
        }
    }

    fn find_waters_of(&mut self, square: usize) {
        for &region in &self.in_square[square] {
            self.all[region as usize].waters.clear();
        }
        chunks_of(square).for_each(|i| self.find_waters_by(i));
    }
}

#[cfg(test)]
impl Regions {
    /// A new world that's `GOOD_LAND` but for these ways. All of a world takes a while to split, so only the first square is,
    /// and those where its ways are others. What `fits` only matters there, and for land, only where some can't be walked on.
    pub(crate) fn on_good_land_with(ways: Ways, fits: super::lie::Fits) -> Self {
        let mut world = super::GOOD_LAND.clone();
        world.fits = fits;
        world.change(ways);
        // Its land is only split if some of that changed.
        let mut was = world.ways.as_it_is(chunk(0));
        was.walk = false;
        world.split_again(0, &Changed::from([(0, was)]));
        // As in a new world, all that can grow there does.
        world.all.iter_mut().for_each(|r| r.has[..FOOD].copy_from_slice(&r.full));
        world
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{DEER, Food, PERCH};
    use super::super::{GOOD_LAND, index};
    use super::*;
    use crate::Block;
    use crate::chunk::{Chunk, all_columns};
    use crate::regions::lie::Fits;
    use crate::ways::tests::{lake, river};
    use std::sync::LazyLock;

    const GRASS: usize = Food::Grass as usize;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    /// Everything that's in regions, but in no order, as a new world may have them in another.
    fn all(world: &Regions) -> Vec<(String, Vec<f32>)> {
        let name = |region: u32| world.firsts[region as usize];
        let there = (0..world.all.len()).filter(|&i| world.all[i].size > 0);
        let mut all: Vec<_> = there
            .map(|i| {
                let region = &world.all[i];
                let mut beside: Vec<_> = region.beside.iter().map(|b| (name(b.0), b.1)).collect();
                let mut around: Vec<_> = region.around.iter().map(|b| (name(b.0), b.1)).collect();
                let mut waters: Vec<_> = region.waters.iter().map(|b| name(*b)).collect();
                (beside.sort_unstable(), around.sort_unstable(), waters.sort_unstable());
                let (layer, size, square) = (region.layer, region.size, region.square);
                let text = format!("{} {square} {layer:?} {size} {beside:?} {around:?} {waters:?}", name(i as u32));
                (text, region.full.into_iter().chain(region.room).collect())
            })
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// Adding up in another order gives slightly other numbers.
    fn assert_same(a: &Regions, b: &Regions) {
        let (a, b) = (all(a), all(b));
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(&b) {
            let is_near = |(a, b): (&f32, &f32)| (a - b).abs() <= b.abs().max(1.0) * 1e-4;
            assert!(a.0 == b.0 && a.1.iter().zip(&b.1).all(is_near), "{a:?} {b:?}");
        }
    }

    /// How good the land is differs from chunk to chunk in the squares that have the lakes.
    fn fits() -> Fits {
        let lakes = [0, SIDE].map(|x| square_of(index(x, 0)));
        Fits::by(move |i| [if lakes.contains(&square_of(i)) { 0.5 + (i / 5 % 7) as f32 / 14.0 } else { 1.0 }; FOOD])
    }

    /// Two lakes in the first two squares, with land in between.
    static LAKES: LazyLock<Regions> = LazyLock::new(|| {
        let mut ways = Ways::all_land();
        for x in (2..8).chain(14..26) {
            (2..12).for_each(|z| ways.see(pos(x, z), &lake(0)));
        }
        Regions::on_good_land_with(ways, fits())
    });

    #[test]
    fn regions_that_changed_bit_by_bit_are_those_of_a_world_that_was_always_so() {
        let mut world = LAKES.clone();
        let mut ways = world.ways.clone();
        // A canal, a dam that's thinner than a chunk, one at the border between squares, some land that's filled in, and
        // an island.
        let dug = (8..14).map(|x| (pos(x, 5), river(None)));
        let dams = [(pos(10, 5), river(Some(7))), (pos(20, 4), river(Some(0)))];
        let filled = (2..12).map(|z| (pos(17, z), Chunk::default()));
        let flooded = (-1..4).map(|z| (pos(30, z), lake(0)));
        let changes: Vec<_> = dug.chain(dams).chain(filled).chain(flooded).collect();
        for (pos, chunk) in &changes {
            ways.see(*pos, chunk);
            world.see(*pos, chunk);
        }
        assert_same(&world, &Regions::with_caves(ways, fits(), GOOD_LAND.holes.clone()));
        // And back.
        world.change(LAKES.ways.clone());
        assert_same(&world, &LAKES);
        assert!(world.free.iter().all(|r| world.all[*r as usize].size == 0));
    }

    #[test]
    fn a_dam_divides_what_is_in_a_lake_and_a_canal_adds_it_up() {
        let mut world = LAKES.clone();
        let perch = |world: &Regions| [3, 15].map(|x| world.all[world.of_chunk[1][index(x, 5)] as usize].count(PERCH));
        let shrimp = |world: &Regions| world.all.iter().map(|r| r.has[Food::Shrimp as usize]).sum::<f32>();
        world.at(pos(3, 5), true).unwrap().set_count(PERCH, 100.0);
        world.at(pos(15, 5), true).unwrap().set_count(PERCH, 20.0);
        world.at(pos(3, 5), true).unwrap().has[Food::Shrimp as usize] *= 0.5;
        let before = shrimp(&world);
        (8..14).for_each(|x| _ = world.see(pos(x, 5), &river(None)));
        assert!(perch(&world).iter().all(|count| (count - 120.0).abs() < 0.01), "they're one: {:?}", perch(&world));
        assert!((shrimp(&world) / before - 1.0).abs() < 1e-3);
        world.see(pos(10, 5), &river(Some(7)));
        let [west, east] = perch(&world);
        assert!(west > 40.0 && east > 40.0 && (west + east - 120.0).abs() < 0.01, "{west} {east}");
        assert!((shrimp(&world) / before - 1.0).abs() < 1e-3);
    }

    #[test]
    fn loaded_land_keeps_its_own_part_when_its_region_is_cut_in_two() {
        let mut world = GOOD_LAND.clone();
        world.at(pos(0, 0), false).unwrap().set_count(HARES, 80.0);
        // The west half is loaded, with all of its animals.
        let half = || (0..SIDE / 2).flat_map(|x| (0..SIDE).map(move |z| pos(x, z)));
        let mut real = 0.0;
        for pos in half() {
            real += world.load(pos, |_| true).iter().map(|head| head.makes).sum::<f32>();
            let foods = |share: f32| std::array::from_fn(|food| most(food) * share);
            world.read_chunk(pos, foods(0.25), || foods(1.0));
        }
        world.sum_up();
        world.set_share(0, Food::Nuts as usize, 0.5);
        // Someone digs a moat through it.
        (0..SIDE).for_each(|x| _ = world.see(pos(x, 10), &lake(0)));
        let [north, south] = [5, 15].map(|z| world.region_of(Layer::Land, (index(3, z), 0)).unwrap());
        assert_ne!(north, south);
        let left = |z: i32, x: i32, food: Food| world.left(pos(x, z), food).unwrap();
        for z in [5, 15] {
            assert!((left(z, 3, Food::Grass) - 0.25).abs() < 1e-3 && (left(z, 15, Food::Grass) - 1.0).abs() < 1e-3);
            assert!((left(z, 3, Food::Nuts) - 0.5).abs() < 1e-3 && (left(z, 15, Food::Nuts) - 1.0).abs() < 1e-3);
        }
        let numbers = || world.all[north].count(HARES) + world.all[south].count(HARES);
        assert!(real > 20.0 && (numbers() + real - 80.0).abs() < 0.01, "{real} {}", numbers());
        assert_eq!(world.all[north].real + world.all[south].real, 190);
        // It all adds up once it unloads.
        half().for_each(|pos| world.unload(pos, []));
        assert!(world.loaded.is_empty());
        let full = world.all[north].full[GRASS] + world.all[south].full[GRASS];
        assert!((full / most(GRASS) / 380.0 - 1.0).abs() < 1e-3, "{}", full / most(GRASS));
    }

    const HARES: usize = super::super::kinds::HARE;

    #[test]
    fn animals_of_a_pond_that_is_filled_in_go_to_the_water_beside_it() {
        let mut ways = Ways::all_land();
        // The last chunk of a river that begins in the square before.
        (SIDE - 5..=SIDE).for_each(|x| ways.see(pos(x, 5), &river(None)));
        let mut world = Regions::on_good_land_with(ways, Fits::by(|_| [1.0; FOOD]));
        world.at(pos(SIDE, 5), true).unwrap().set_count(PERCH, 7.0);
        world.see(pos(SIDE, 5), &Chunk::default());
        assert!(world.at(pos(SIDE, 5), true).is_none());
        assert_eq!(world.at(pos(SIDE - 1, 5), true).unwrap().count(PERCH), 7.0);
    }

    #[test]
    fn a_herd_stays_where_it_is_when_its_region_is_cut_in_two() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 50.0);
        world.count_herds();
        (0..SIDE).for_each(|x| _ = world.see(pos(x, 7), &lake(0)));
        let herd = &world.herds[0];
        assert_eq!((herd.size, world.count(DEER)), (50.0, 50.0));
        assert_eq!(world.region_of(Layer::Land, (herd.spot, 0)), Some(herd.at()));
    }

    #[test]
    fn a_herd_that_lost_some_today_does_not_get_them_back_when_land_changes_elsewhere() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 0, 50.0);
        world.count_herds();
        world.all[0].set_count(DEER, 46.0);
        world.see(pos(500, 500), &lake(0));
        assert_eq!((world.count(DEER), world.herds[0].size), (46.0, 46.0));
    }

    #[test]
    fn fish_do_not_get_past_a_dam_that_is_made_wider_nor_into_a_new_pond() {
        // Water in these columns of a chunk, from west to east.
        let wet = |columns: &[std::ops::Range<i32>]| {
            let mut chunk = lake(0);
            for (x, z) in all_columns().filter(|(x, _)| !columns.iter().any(|some| some.contains(x))) {
                (1..5).for_each(|y| chunk.set(x, y, z, Block::Mud));
            }
            chunk
        };
        let (both, west, east) = (wet(&[0..7, 9..16]), wet(&[0..7]), wet(&[9..16]));
        let mut ways = Ways::all_land();
        [(4, &lake(0)), (5, &both), (6, &lake(0))].iter().for_each(|(x, chunk)| ways.see(pos(*x, 5), chunk));
        let mut world = Regions::on_good_land_with(ways, Fits::by(|_| [1.0; FOOD]));
        let count = |world: &Regions, x: i32| world.all[world.of_chunk[1][index(x, 5)] as usize].count(PERCH);
        // Only of loaded chunks is it known where exactly the water is.
        world.load(pos(5, 5), |_| false);
        world.see(pos(5, 5), &both);
        world.at(pos(6, 5), true).unwrap().set_count(PERCH, 40.0);
        world.see(pos(5, 5), &west);
        assert_eq!([4, 6].map(|x| count(&world, x)), [0.0, 40.0], "the pond in the east is smaller now");
        // It's dug again, with nothing of the lake in the west in it. That's without the chunk beside it.
        world.see(pos(6, 5), &Chunk::default());
        world.at(pos(4, 5), true).unwrap().set_count(PERCH, 30.0);
        world.see(pos(5, 5), &both);
        assert_eq!((count(&world, 4), world.count(PERCH)), (30.0, 30.0));
        world.see(pos(5, 5), &east);
        assert_eq!(count(&world, 4), 30.0);
    }

    #[test]
    fn plants_that_need_water_grow_along_a_canal() {
        let (mut world, shore) = (GOOD_LAND.clone(), Food::ShorePlants as usize);
        let guess = |_, by_water| if by_water { [1.0; FOOD] } else { [0.0; FOOD] };
        world.fits = Fits::guessed(guess);
        world.all.iter_mut().for_each(|r| (r.full, r.has) = ([0.0; FOOD], [0.0; ALL]));
        (5..8).for_each(|x| _ = world.see(pos(x, 0), &river(None)));
        let full =
            |world: &Regions, z: i32| world.all[world.of_chunk[0][index(6, z)] as usize].full[shore] / most(shore);
        // Three chunks with water, the ones at its ends, and those along it, some of which are in the next square.
        assert_eq!([0, -1].map(|z| full(&world, z).round()), [8.0, 3.0]);
        (5..8).for_each(|x| _ = world.see(pos(x, 0), &Chunk::default()));
        assert_eq!([0, -1].map(|z| full(&world, z).round()), [0.0, 0.0]);
    }

    #[test]
    fn a_square_is_split_again_quickly() {
        let mut world = LAKES.clone();
        let (dam, open) = (river(Some(7)), river(None));
        (8..14).for_each(|x| _ = world.see(pos(x, 5), &open));
        let start = std::time::Instant::now();
        const TIMES: u32 = 50;
        (0..TIMES).for_each(|i| assert!(!world.see(pos(10, 5), if i % 2 == 0 { &dam } else { &open }).is_empty()));
        // It takes less than a tick by far, which is 16 ms. CI is slow.
        let each = start.elapsed() / TIMES;
        assert!(each.as_millis() < 10, "{each:?}");
        println!("{each:?}");
    }
}
