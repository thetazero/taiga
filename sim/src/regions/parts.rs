//! Each region has a part that's loaded and one that isn't, which are like two regions beside each other: each has its own
//! food, and its own animals, which are real in the one that's loaded. `Regions::all` has what isn't loaded.

use super::kinds::{FOOD, Food, Goes, KINDS, Layer, layer_of};
use super::reading::Sight;
use super::real::swims;
use super::{ALL, Region, Regions, SIDE, Shared, beside, herds, regrown, spots, spots_beside};
use crate::Flat;
use crate::chunk::ChunkPos;
use crate::ranks::Sorts;
use std::collections::BTreeMap;

/// A region, and whether it's the part of it that's loaded.
pub(super) type Part = (usize, bool);

/// How many of the nearest places at the edge of loaded land one picks from to leave it. Something may be in its way.
const NEAREST: usize = 3;

/// The loaded part of a region. What's really there is only read from the land: see `reading`.
#[derive(Clone)]
pub(super) struct Loaded {
    /// How many chunks it has.
    pub(super) size: u32,
    /// How much of each food source there can be, and like `Region::has`, how much there is, and how many animals.
    pub(super) full: [f32; FOOD],
    pub(super) has: [f32; ALL],
    /// What beavers banked: see `Regions::read_banks`.
    pub(super) bank: f32,
}

impl Default for Loaded {
    fn default() -> Self {
        Self { size: 0, full: [0.0; FOOD], has: [0.0; ALL], bank: 0.0 }
    }
}

impl Loaded {
    /// How much is left of each food source, 0 to 1.
    pub(super) fn shares(&self) -> [f32; FOOD] {
        std::array::from_fn(|food| if self.full[food] > 0.0 { self.has[food] / self.full[food] } else { 0.0 })
    }

    /// Some of the food that isn't really there grows back in a step, where things grow this well. Plants grow by themselves.
    pub(super) fn grow(&mut self, grows: f32) {
        let unseen = Food::ALL.into_iter().filter(|food| !food.is_seen()).map(|food| food as usize);
        for food in unseen.filter(|food| self.full[*food] > 0.0) {
            let (has, full) = (&mut self.has[food], self.full[food]);
            *has = (*has + regrown(food, full, *has, grows)).min(full);
        }
    }
}

/// Where the parts of regions touch, as it is now.
#[derive(Default)]
pub(super) struct Borders {
    /// The chunks at both sides of the edge of loaded land, by the region of the loaded one and of the other.
    edge: BTreeMap<(usize, usize), Vec<(usize, usize)>>,
    /// How long the borders between loaded parts are.
    within: BTreeMap<(usize, usize), u32>,
    /// How much of the border between two regions isn't between what isn't loaded of both.
    not_out: BTreeMap<(usize, usize), u32>,
}

/// How long the border with a part of so many chunks is for those that fly.
pub(super) fn wide(size: u32) -> u32 {
    if size == 0 { 0 } else { (size / SIDE as u32).max(1) }
}

fn is_seen(food: usize) -> bool {
    Food::ALL[food].is_seen()
}

impl Regions {
    /// The regions that a chunk has some of.
    pub(super) fn all_in(&self, i: usize) -> Vec<usize> {
        let waters = (0..crate::ways::MOST as u8).map_while(|water| self.region_of(Layer::Water, (i, water)));
        let caves = (0..u8::MAX).map_while(|hole| self.region_of(Layer::Caves, (i, hole)));
        let mut all: Vec<_> = self.region_of(Layer::Land, (i, 0)).into_iter().chain(waters).chain(caves).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// How much there can be of each food source in what a region has of a chunk.
    pub(super) fn grows_in(&self, region: usize, i: usize) -> [f32; FOOD] {
        let layer = self.all[region].layer;
        if layer == Layer::Caves {
            return self.grown_in_cave(region, i);
        }
        let waters = spots(&self.ways, layer, i);
        let its = (0..waters).filter(|water| self.region_of(layer, (i, *water)) == Some(region)).count();
        let share = its as f32 / f32::from(waters.max(1));
        super::grows_on(&self.fits_at(i), layer, 1).map(|grows| grows * share)
    }

    /// So much is left of a food in the loaded part of a region, 0 to 1, as if all of it had just loaded like that.
    pub(super) fn set_share(&mut self, region: usize, food: usize, share: f32) {
        let Some(here) = self.loaded.get_mut(&region) else { return };
        here.has[food] = here.full[food] * share;
        for (i, part) in self.read_in(region) {
            if let Some(sight) = self.sights.get_mut(&i) {
                sight.taken[food] += part * (sight.full[food] * share - sight.taken[food]);
            }
        }
    }

    /// How much of what's seen in a chunk is in a region of its layer, 0 to 1. Caves in one chunk share its fungi.
    fn part_seen(&self, region: usize, i: usize) -> f32 {
        match self.all[region].layer {
            Layer::Caves => self.part_of_fungi(region, i),
            layer => f32::from(self.region_of(layer, (i, 0)) == Some(region)),
        }
    }

    /// The loaded chunks that a region has any of what's seen in, and how much of it.
    pub(super) fn read_in(&self, region: usize) -> Vec<(usize, f32)> {
        self.sights.keys().map(|&i| (i, self.part_seen(region, i))).filter(|(_, part)| *part > 0.0).collect()
    }

    /// Food in a chunk that loads, or unloads, is part of what's loaded, or isn't anymore. As much is left of it as before,
    /// but for what became of real plants: see `reading`.
    pub(super) fn move_food(&mut self, i: usize, loads: bool) {
        let mut sight = if loads { Sight::default() } else { self.sights.remove(&i).unwrap_or_default() };
        for region in self.all_in(i) {
            let grows = self.grows_in(region, i);
            let layer = self.all[region].layer;
            let part = self.part_seen(region, i);
            let others = if loads { Vec::new() } else { self.read_in(region) };
            let is_read = |food: usize| is_seen(food) && Food::ALL[food].layer() == layer;
            let out = &mut self.all[region];
            let here = self.loaded.entry(region).or_default();
            let Region { full, has, size, .. } = out;
            let ((from, from_has), (to, to_has)) = match loads {
                true => ((full, &mut has[..FOOD]), (&mut here.full, &mut here.has[..FOOD])),
                false => ((&mut here.full, &mut here.has[..FOOD]), (full, &mut has[..FOOD])),
            };
            // The last chunk has all that's left.
            let is_last = if loads { here.size + 1 >= *size } else { here.size <= 1 };
            for food in 0..FOOD {
                if !loads && is_read(food) {
                    // The land may have more or less by now than it brought along.
                    let (all, left) = sight.there(food);
                    let [all, left] = [all, left].map(|kcal| kcal * part);
                    (from[food], from_has[food]) = ((from[food] - all).max(0.0), (from_has[food] - left).max(0.0));
                    to[food] += sight.full[food] * part;
                    let has = to_has[food] + sight.gives_back(food) * part;
                    to_has[food] = has.clamp(0.0, to[food]);
                    // What's more, or less than none, is up to the chunks of it that are still loaded.
                    let rest = has - to_has[food];
                    if rest != 0.0
                        && let Some(other) = others.first().and_then(|(j, _)| self.sights.get_mut(j))
                    {
                        other.taken[food] += rest;
                    }
                    continue;
                }
                let share = if is_last { 1.0 } else { (grows[food] / from[food].max(f32::MIN_POSITIVE)).min(1.0) };
                let (all, left) = (from[food] * share, from_has[food] * share);
                (from[food], to[food]) = (from[food] - all, to[food] + all);
                from_has[food] -= left;
                to_has[food] += left;
                if is_read(food) {
                    (sight.full[food], sight.taken[food]) = (sight.full[food] + all, sight.taken[food] + left);
                }
            }
            here.size = if loads { here.size + 1 } else { here.size.saturating_sub(1) };
            if here.size == 0 {
                self.loaded.remove(&region);
            }
        }
        if loads {
            self.sights.insert(i, sight);
        }
    }

    pub(super) fn borders(&self) -> Borders {
        let mut borders = Borders::default();
        let mut real: Vec<_> = self.real.iter().copied().collect();
        real.sort_unstable();
        // Caves have none.
        for (i, layer) in real.into_iter().flat_map(|i| [(i, Layer::Land), (i, Layer::Water)]) {
            for spot in (0..spots(&self.ways, layer, i)).map(|water| (i, water)) {
                let Some(here) = self.region_of(layer, spot) else { continue };
                for to in spots_beside(&self.ways, layer, spot) {
                    let Some(there) = self.region_of(layer, to) else { continue };
                    let is_loaded = self.real.contains(&to.0);
                    if !is_loaded {
                        borders.edge.entry((here, there)).or_default().push((i, to.0));
                    }
                    if here == there {
                        continue;
                    }
                    *borders.not_out.entry((here, there)).or_default() += 1;
                    if is_loaded {
                        *borders.within.entry((here, there)).or_default() += 1;
                    } else {
                        *borders.not_out.entry((there, here)).or_default() += 1;
                    }
                }
            }
        }
        borders
    }

    /// What isn't loaded of each region, with the borders between that.
    pub(super) fn all_out(&self) -> Shared {
        let mut all = self.all.clone();
        for ((from, to), gone) in self.borders().not_out {
            let beside = all[from].beside.iter_mut().filter(|b| b.0 as usize == to);
            beside.for_each(|b| b.1 = b.1.saturating_sub(gone));
        }
        for &region in self.loaded.keys() {
            let long = wide(self.all[region].out());
            for &(from, _) in &self.all[region].around {
                let around = &mut all[from as usize].around;
                around.iter_mut().filter(|b| b.0 as usize == region).for_each(|b| b.1 = long);
            }
        }
        all
    }

    /// How many chunks a part has.
    pub(super) fn size_of(&self, (region, is_loaded): Part) -> u32 {
        if is_loaded { self.loaded.get(&region).map_or(0, |l| l.size) } else { self.all[region].out() }
    }

    /// How much there can be, and is, of a food source in a part, in kcal.
    pub(super) fn food_of(&self, (region, is_loaded): Part, food: usize) -> (f32, f32) {
        let (out, here) = (&self.all[region], self.loaded.get(&region));
        if is_loaded {
            here.map_or((0.0, 0.0), |here| (here.full[food], here.has[food]))
        } else {
            (out.full[food], out.has[food])
        }
    }

    /// How many of a kind there are in a part.
    fn count_in(&self, (region, is_loaded): Part, kind: usize) -> f32 {
        if is_loaded {
            self.loaded.get(&region).map_or(0.0, |here| here.has[FOOD + kind])
        } else {
            self.all[region].count(kind)
        }
    }

    /// A part as a region of its own.
    pub(super) fn part(&self, part: Part) -> Region {
        let (region, is_loaded) = part;
        let mut new = self.all[region].clone();
        (new.size, new.real) = (self.size_of(part), 0);
        if is_loaded {
            let here = self.loaded.get(&region).cloned().unwrap_or_default();
            new.full = here.full;
            new.has = here.has;
            new.bank = here.bank;
        }
        let waters: Vec<Part> = new.waters.iter().map(|&w| (w as usize, is_loaded)).collect();
        let around = new.size + waters.iter().map(|w| self.size_of(*w)).sum::<u32>();
        // As in `fish_from_land`.
        let share = new.size as f32 / around.max(1) as f32;
        for kind in 0..KINDS.len() {
            let there = match new.suits(kind) {
                true => self.count_in(part, kind),
                false if swims(kind) => share * waters.iter().map(|w| self.count_in(*w, kind)).sum::<f32>(),
                false => 0.0,
            };
            new.set_count(kind, there);
        }
        new
    }

    /// A region with all that's in it, loaded or not. Herds don't mind which it is.
    pub(super) fn whole(&self, region: usize) -> Region {
        let mut whole = self.all[region].clone();
        if let Some(here) = self.loaded.get(&region) {
            whole.real = 0;
            whole.full.iter_mut().zip(here.full).for_each(|(all, here)| *all += here);
            whole.has.iter_mut().zip(here.has).for_each(|(all, here)| *all += here);
        }
        whole
    }

    /// The part that a chunk has of a region.
    pub(super) fn part_at(&self, region: usize, pos: ChunkPos) -> Part {
        (region, self.is_real(pos))
    }

    /// The parts beside a loaded one that a kind gets to, and how long the border is.
    pub(super) fn ways_from(&self, borders: &Borders, kind: usize, region: usize) -> Vec<(Part, u32)> {
        if KINDS[kind].goes == Goes::Flies {
            let around = self.all[region].around.iter().map(|b| b.0 as usize);
            let out = around.clone().chain([region]).map(|to| (to, false));
            let parts = out.chain(around.map(|to| (to, true)));
            return parts.map(|to| (to, wide(self.size_of(to)))).filter(|to| to.1 > 0).collect();
        }
        let its = (region, 0)..(region + 1, 0);
        let out = borders.edge.range(its.clone()).map(|(to, chunks)| ((to.1, false), chunks.len() as u32));
        out.chain(borders.within.range(its).map(|(to, long)| ((to.1, true), *long))).collect()
    }

    /// Which chunks at the edge of loaded land a kind comes to from what isn't loaded: by the region that they're part of,
    /// where from, and how long the border is.
    pub(super) fn ways_in(&self, borders: &Borders, kind: usize) -> Vec<(usize, usize, u32, Vec<usize>)> {
        if herds::is_in_herds(kind) || layer_of(kind) == Layer::Caves {
            // See `Regions::cave_arrivals`.
            return Vec::new();
        }
        if KINDS[kind].goes != Goes::Flies {
            let is_its = |to: &(&(usize, usize), &Vec<(usize, usize)>)| self.all[to.0.0].suits(kind);
            let way = |(&(to, from), chunks): (&(usize, usize), &Vec<(usize, usize)>)| {
                (to, from, chunks.len() as u32, chunks.iter().map(|c| c.0).collect())
            };
            return borders.edge.iter().filter(is_its).map(way).collect();
        }
        let mut edges: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &i in self.real.iter().filter(|i| beside(**i).iter().any(|to| !self.real.contains(to))) {
            if let Some(region) = self.region_of(Layer::Land, (i, 0)) {
                edges.entry(region).or_default().push(i);
            }
        }
        let ways = edges.into_iter().flat_map(|(to, mut chunks)| {
            // Always in the same order.
            chunks.sort_unstable();
            let long = wide(self.size_of((to, true)));
            let from = self.all[to].around.iter().map(|b| b.0 as usize).chain([to]);
            from.map(move |from| (to, from, long, chunks.clone()))
        });
        ways.collect()
    }

    /// Where in another part one goes from a place in a loaded one: to what isn't loaded, over one of the nearest edges.
    pub(super) fn place_in(&mut self, borders: &Borders, kind: usize, from: usize, to: Part, at: Flat) -> Option<Flat> {
        let edge = borders.edge.get(&(from, to.0)).filter(|_| !to.1 && KINDS[kind].goes != Goes::Flies);
        let Some(edge) = edge else { return self.nearest_in(kind, to, at) };
        let mut out: Vec<_> = edge.iter().map(|chunks| chunks.1).collect();
        out.sort_unstable();
        out.dedup();
        let far = |i: &usize| herds::middle(*i).distance(at);
        out.sort_by_rank(far);
        out.truncate(NEAREST);
        let i = out[(self.random.next() * out.len() as f32) as usize];
        Some(self.somewhere_in(kind, (i, to.0)))
    }
}

#[cfg(test)]
impl Regions {
    /// How much of a food there is in the part of a region that a chunk of land is in, in kcal.
    pub(crate) fn food_at(&self, pos: ChunkPos, food: Food) -> f32 {
        let region = self.region_of(Layer::Land, (super::index(pos.x, pos.z), 0)).expect("it's land");
        self.food_of(self.part_at(region, pos), food as usize).1
    }

    /// How much beavers banked on loaded land, in kcal.
    pub(crate) fn banked_here(&self) -> f32 {
        self.loaded.values().map(|here| here.bank).sum()
    }

    /// Take away all that beavers banked anywhere.
    pub(crate) fn empty_banks(&mut self) {
        self.all.iter_mut().for_each(|region| region.bank = 0.0);
    }

    /// How much of a food is left where the regions of loaded land aren't loaded, 0 to 1.
    pub(crate) fn left_beside(&self, food: Food) -> f32 {
        let beside = self.loaded.keys().map(|region| self.food_of((*region, false), food as usize));
        let (full, has) = beside.fold((0.0, 0.0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
        has / f32::max(full, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::Food;
    use super::*;
    use crate::regions::GOOD_LAND;
    use crate::regions::index;
    use crate::regions::lie::Fits;
    use crate::ways::Ways;

    /// It isn't really there, so it's a number on loaded land too.
    const SEEDS: Food = Food::SmallSeeds;

    fn pos(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }

    /// The west half of the first square is loaded.
    fn half() -> Regions {
        let mut world = GOOD_LAND.clone();
        (0..SIDE / 2).for_each(|x| (0..SIDE).for_each(|z| _ = world.load(pos(x, z), |_| false)));
        world
    }

    #[test]
    fn what_is_eaten_on_loaded_land_is_only_missing_there_until_it_unloads() {
        let mut world = half();
        let (here, there) = (pos(3, 3), pos(15, 3));
        let full = world.whole(0).full[SEEDS as usize];
        world.eaten(here, SEEDS, full / 4.0);
        let left = |world: &Regions, at| world.left(at, SEEDS).unwrap();
        assert!((left(&world, here) - 0.5).abs() < 1e-3 && (left(&world, there) - 1.0).abs() < 1e-3);
        (0..SIDE / 2).for_each(|x| (0..SIDE).for_each(|z| world.unload(pos(x, z), [])));
        assert!(world.loaded.is_empty());
        assert!(
            (left(&world, here) - 0.75).abs() < 1e-3 && (world.all[0].full[SEEDS as usize] / full - 1.0).abs() < 1e-3
        );
    }

    #[test]
    fn a_region_that_is_all_loaded_has_nothing_left_outside() {
        let mut world = half();
        (SIDE / 2..SIDE).for_each(|x| (0..SIDE).for_each(|z| _ = world.load(pos(x, z), |_| false)));
        assert_eq!((world.all[0].full, world.size_of((0, false))), ([0.0; FOOD], 0));
        assert_eq!(world.size_of((0, true)), (SIDE * SIDE) as u32);
    }

    #[test]
    fn borders_are_split_where_land_is_loaded() {
        let world = half();
        let borders = world.borders();
        // Down the middle of the square, and as much of its other sides as is loaded.
        assert_eq!(borders.edge[&(0, 0)].len(), SIDE as usize);
        let sides: Vec<_> = borders.edge.iter().filter(|(to, _)| to.1 != 0).map(|(_, chunks)| chunks.len()).collect();
        assert_eq!((sides.iter().sum::<usize>(), sides.len()), (2 * SIDE as usize, 3));
        let long = |all: &Shared| all[0].beside.iter().map(|b| b.1).sum::<u32>();
        assert_eq!((long(&world.all), long(&world.all_out())), (4 * SIDE as u32, 2 * SIDE as u32));
    }

    #[test]
    fn food_that_isnt_really_there_grows_back_on_loaded_land() {
        let mut world = half();
        world.set_share(0, SEEDS as usize, 0.5);
        let here = world.loaded.get_mut(&0).unwrap();
        (0..8).for_each(|_| here.grow(1.0));
        let left = here.shares()[SEEDS as usize];
        assert!(left > 0.51 && left < 0.7, "{left}");
        (0..10_000).for_each(|_| here.grow(1.0));
        assert!((here.shares()[SEEDS as usize] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn waters_apart_in_a_chunk_keep_their_own_food() {
        use crate::ways::tests::river;
        let mut ways = Ways::all_land();
        (2..12).for_each(|x| ways.see(pos(x, 5), &river((x == 6).then_some(7))));
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        let i = index(6, 5);
        let was: Vec<_> = world.all_in(i).iter().map(|&r| world.all[r].full).collect();
        world.load(pos(6, 5), |_| false);
        assert_eq!(world.loaded.len(), 3, "the land and both waters");
        world.unload(pos(6, 5), []);
        for (region, was) in world.all_in(i).into_iter().zip(was) {
            assert!(world.all[region].full.iter().zip(was).all(|(now, was)| (now - was).abs() <= was * 1e-3));
        }
    }
}
