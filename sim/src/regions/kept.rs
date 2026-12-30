//! The numbers of a world that's being played, as they're saved. Which regions there are is in `squares`. Older saves don't
//! have that. So each region is known by its first chunk, see `Regions::firsts`, and if the land was changed since, what was in
//! it is in the one that has that chunk now.

use super::bank::STORES;
use super::herds::{Herd, day_of, is_in_herds};
use super::kinds::{BEAVER, FOOD, FOODS, KINDS, Layer, SALMON, layer_of};
use super::reading::seen_in;
use super::real::REAL;
use super::{CHUNKS, Region, Regions, YEAR_DAYS, each_piece};
use crate::animals::Kind;
use crate::ranks::Sorts;
use crate::save::{SavedHerd, SavedNumbers, SavedRegion};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Which of some that have names each of those is that a save has.
pub(super) fn known<T>(
    saved: &[Cow<'static, str>],
    all: &[T],
    name: impl Fn(&T) -> &'static str,
) -> Vec<Option<usize>> {
    saved.iter().map(|saved| all.iter().position(|a| name(a) == saved)).collect()
}

/// How much is left of a food source where several regions are one now, 0 to 1, from how much is left in each and how much
/// there can be. So there's as much in all as before, as in `Regions::change`. `None` if there can't be any.
fn joined(shares: impl Iterator<Item = (f32, f32)>) -> Option<f32> {
    let (has, full) = shares.fold((0.0, 0.0), |(has, sum), (share, full)| (has + share * full, sum + full));
    (full > 0.0).then(|| has / full)
}

/// How much is left of a food source, by its number in the save, on what isn't loaded of regions that are one now, and on
/// what is.
fn left(saved: &[(usize, &SavedRegion)], food: usize) -> (Option<f32>, Option<f32>) {
    // An older save doesn't tell how much there can be, so there it's the same for all, but a part without any food is one that
    // there's nothing of, as all of the region was loaded.
    let part = |shares: &[f32], full: &[f32], is_there: bool| {
        Some((*shares.get(food)?, full.get(food).copied().unwrap_or(f32::from(is_there))))
    };
    let has_some = |r: &SavedRegion| r.food.iter().any(|share| *share > 0.0);
    (
        joined(saved.iter().filter_map(|(_, r)| part(&r.food, &r.full, has_some(r)))),
        joined(saved.iter().filter_map(|(_, r)| part(&r.loaded, &r.loaded_full, true))),
    )
}

/// The migration heuristic of each kind that was added since worlds were saved without it: how many belong in a region that
/// it can live in, where things grow this well on average. A region gets that many when a save that doesn't list the kind is
/// loaded. It's `None` for those that every save has. Those that live in herds come as whole herds instead: see
/// `Regions::add_new_herds`.
fn belong(kind: usize, region: &Region, grows: f32) -> Option<f32> {
    match REAL[kind] {
        // They live alone and eat what grows everywhere, so an old world has room for as many as a new one.
        Kind::Moose => Some(region.count_in_new(kind, grows)),
        _ => None,
    }
}

impl Regions {
    /// How much of each food is left in the loaded part of a region if it unloads now, 0 to 1. If there's none, that's empty.
    /// For real plants, it can be less than 0 or over 1: see `Sight::gives_back`.
    pub(super) fn shares_to_save(&self, region: usize) -> Vec<f32> {
        let Some(here) = self.loaded.get(&region) else { return Vec::new() };
        let mut shares = here.shares();
        let (full, gives_back) = self.share_of_land(region);
        for food in seen_in(self.all[region].layer).filter(|food| full[*food] > 0.0) {
            shares[food] = gives_back[food] / full[food];
        }
        shares.to_vec()
    }

    /// How much there can be of each food whose plants are really there, and is, if what's loaded of a region unloads now.
    fn share_of_land(&self, region: usize) -> ([f32; FOOD], [f32; FOOD]) {
        let (mut full, mut has) = ([0.0; FOOD], [0.0; FOOD]);
        let layer = self.all[region].layer;
        for (i, part) in self.read_in(region) {
            for food in seen_in(layer) {
                full[food] += self.sights[&i].full[food] * part;
                has[food] += self.sights[&i].gives_back(food) * part;
            }
        }
        (full, has)
    }

    fn loaded_full_to_save(&self, region: usize) -> Vec<f32> {
        let Some(here) = self.loaded.get(&region) else { return Vec::new() };
        let mut full = here.full;
        let of_land = self.share_of_land(region).0;
        seen_in(self.all[region].layer).for_each(|food| full[food] = of_land[food]);
        full.to_vec()
    }

    pub(crate) fn saved(&self) -> SavedNumbers {
        let regions = self.all.iter().zip(&self.firsts).enumerate().map(|(i, (region, &chunk))| SavedRegion {
            chunk,
            swims: region.layer == Layer::Water,
            cave: region.layer == Layer::Caves,
            food: (0..FOOD).map(|f| if region.full[f] > 0.0 { region.has[f] / region.full[f] } else { 0.0 }).collect(),
            animals: (0..KINDS.len()).map(|k| region.count(k)).collect(),
            loaded: self.shares_to_save(i),
            full: region.full.to_vec(),
            loaded_full: self.loaded_full_to_save(i),
            bank: Some(region.bank),
        });
        let herds = self.herds.iter().map(|herd| SavedHerd {
            kind: KINDS[herd.kind].name.into(),
            tag: herd.tag,
            size: herd.size,
            route: herd.route.iter().map(|&r| self.firsts[r as usize]).collect(),
            along: herd.along as u32,
            spot: Some(herd.spot as u32),
        });
        let mut real: Vec<_> = self.real.iter().map(|&i| i as u32).collect();
        real.sort_unstable();
        SavedNumbers {
            foods: FOODS.iter().map(|f| f.0.into()).collect(),
            kinds: KINDS.iter().map(|k| k.name.into()).collect(),
            regions: regions.collect(),
            herds: herds.collect(),
            real,
            next_tag: self.next_tag,
            steps: self.steps as u32,
            mapped: true,
            rules: self.fits.rules,
            halved: true,
            halved_small: true,
            ..SavedNumbers::default()
        }
    }

    /// Have what a save has, in a new world with the same seed where nothing is loaded yet.
    pub(crate) fn restore(&mut self, saved: &SavedNumbers) {
        let foods = known(&saved.foods, &FOODS, |f| f.0);
        let kinds = known(&saved.kinds, &KINDS, |k| k.name);
        let of = |layer: Layer, chunk: u32| {
            let all = (CHUNKS * CHUNKS) as u32;
            Some(self.region_of(layer, ((chunk % all) as usize, (chunk / all) as u8))? as u32)
        };
        let layer = |r: &SavedRegion| match r.cave {
            true => Layer::Caves,
            false if r.swims => Layer::Water,
            false => Layer::Land,
        };
        let mut regions: Vec<_> =
            saved.regions.iter().filter_map(|r| Some((of(layer(r), r.chunk)? as usize, r))).collect();
        // Several can be one now.
        regions.sort_by_rank(|(at, _)| *at);
        let herds = saved.herds.iter().filter_map(|herd| {
            // Salmon used to be in herds. They're also counted where they are.
            let kind = KINDS.iter().position(|k| k.name == herd.kind).filter(|k| is_in_herds(*k))?;
            let layer = layer_of(kind);
            let at = of(layer, *herd.route.get(herd.along as usize)?)?;
            let route: Option<Vec<_>> = herd.route.iter().map(|&chunk| of(layer, chunk)).collect();
            // Where the way that it went is gone, it finds another.
            let (route, along) = route.map_or((vec![at], 0), |route| (route, herd.along as usize));
            let spot = herd.spot.map(|spot| spot as usize).filter(|spot| *spot < (CHUNKS * CHUNKS) as usize);
            Some((Herd { kind, tag: herd.tag, size: herd.size, route, along, spot: 0, from: 0, here: 0 }, spot))
        });
        let herds: Vec<_> = herds.collect();
        self.herds.clear();
        for (mut herd, spot) in herds {
            herd.spot = spot.unwrap_or_else(|| self.find_spot(herd.kind, herd.at()));
            herd.from = herd.spot;
            self.herds.push(herd);
        }
        // Those that aren't known were cut off another since, and that one has their animals.
        // But an older save counted those in caves with the land over them, so all caves are as in a new world then.
        let has_caves = saved.regions.iter().any(|r| r.cave);
        let known = self.all.iter_mut().filter(|region| has_caves || region.layer != Layer::Caves);
        let counted: Vec<_> = kinds.iter().flatten().copied().collect();
        known.for_each(|region| counted.iter().for_each(|kind| region.has[FOOD + kind] = 0.0));
        for (at, _) in &regions {
            // Food that the save doesn't know of is as in a new world.
            foods.iter().flatten().for_each(|food| self.all[*at].has[*food] = 0.0);
        }
        for saved in regions.chunk_by(|a, b| a.0 == b.0) {
            let region = &mut self.all[saved[0].0];
            for (i, food) in foods.iter().enumerate().filter_map(|(i, food)| Some((i, (*food)?))) {
                // If all of it was loaded, what's joined to it now has as much.
                let (out, loaded) = left(saved, i);
                region.has[food] = region.full[food] * out.or(loaded).unwrap_or(0.0);
            }
        }
        self.all.iter_mut().for_each(|region| region.bank = 0.0);
        for &(at, saved) in &regions {
            let region = &mut self.all[at];
            region.bank += saved.bank.unwrap_or(0.0);
            for (kind, count) in kinds.iter().zip(&saved.animals).filter_map(|(k, count)| Some(((*k)?, count))) {
                let all = region.count(kind) + count;
                region.set_count(kind, all);
            }
        }
        self.add_new_kinds(&kinds);
        // Those in the part of them that's loaded are real.
        if !has_caves {
            let mut real: BTreeMap<usize, u32> = BTreeMap::new();
            let caves = saved.real.iter().filter_map(|&i| self.region_of(Layer::Caves, (i as usize, 0)));
            caves.for_each(|cave| *real.entry(cave).or_default() += 1);
            for (cave, chunks) in real {
                let cave = &mut self.all[cave];
                let out = 1.0 - chunks as f32 / cave.size as f32;
                cave.has[FOOD..].iter_mut().for_each(|count| *count *= out);
            }
        }
        (self.next_tag, self.steps) = (saved.next_tag, saved.steps as usize);
        let real = saved.real.iter().map(|&i| i as usize).filter(|i| *i < (CHUNKS * CHUNKS) as usize);
        real.for_each(|i| self.note_loaded(i));
        for saved in regions.chunk_by(|a, b| a.0 == b.0) {
            for (i, food) in foods.iter().enumerate().filter_map(|(i, food)| Some((i, (*food)?))) {
                // Where the save has none, as much is left there as in the rest of the region.
                if let Some(share) = left(saved, i).1 {
                    self.set_share(saved[0].0, food, share);
                }
            }
        }
        self.add_new_herds(&kinds);
    }

    /// As many of the kinds that a save doesn't know of live in each region as `belong` there.
    fn add_new_kinds(&mut self, known: &[Option<usize>]) {
        let growth = self.average_growth();
        for kind in (0..KINDS.len()).filter(|kind| !known.contains(&Some(*kind))) {
            for region in self.all.iter_mut().filter(|region| region.size > 0 && region.suits(kind)) {
                if let Some(count) = belong(kind, region, region.grows(growth[region.row()])) {
                    region.set_count(kind, count);
                }
            }
        }
    }

    /// Herds of kinds that a save doesn't know of are as in a new world.
    fn add_new_herds(&mut self, known: &[Option<usize>]) {
        let before = self.herds.len();
        self.add_herds_of(|kind| !known.contains(&Some(kind)));
        (0..KINDS.len()).filter(|k| is_in_herds(*k) && !known.contains(&Some(*k))).for_each(|kind| {
            self.all.iter_mut().for_each(|region| region.set_count(kind, 0.0));
        });
        self.count_new_herds(before);
    }

    /// Count the herds that were added since there were so many. The others already are.
    fn count_new_herds(&mut self, before: usize) {
        for herd in &self.herds[before..] {
            let here = &mut self.all[herd.at()];
            here.set_count(herd.kind, here.count(herd.kind) + herd.size);
        }
    }

    /// As many of a kind come to what isn't loaded of each region as are missing there of those in a new world. Of those in
    /// herds, as many herds come as it takes for all that are missing in the whole world: how many are real has to be counted
    /// just before, see `count_here`. They come to where such herds are at that time of the year. Salmon only come to water that they get to from where there still are some.
    pub(crate) fn fill_up(&mut self, kind: usize, time: f64) {
        if is_in_herds(kind) {
            let before = self.herds.len();
            self.add_herds_of(|k| k == kind);
            let day = day_of(self.steps, time) % YEAR_DAYS;
            (before..self.herds.len()).for_each(|i| self.send_out(i, day));
            self.count_new_herds(before);
            return;
        }
        let reached = (kind == SALMON).then(|| self.reached_by(kind));
        let (growth, out) = (self.average_growth(), self.shares_out(kind));
        for i in 0..self.all.len() {
            let region = &self.all[i];
            if region.size == 0 || !region.suits(kind) || reached.as_ref().is_some_and(|reached| !reached[i]) {
                continue;
            }
            let new = out[i] * self.whole(i).count_in_new(kind, region.grows(growth[region.row()]));
            let come = new - region.count(kind);
            if come > 0.0 {
                self.all[i].set_count(kind, new);
                if kind == BEAVER {
                    // As in a new world, or they'd starve in their first winter.
                    self.all[i].bank += come * STORES;
                }
            }
        }
    }

    /// Which regions a kind that swims gets to from where there are some of it, loaded or not.
    fn reached_by(&self, kind: usize) -> Vec<bool> {
        let mut reached = vec![false; self.all.len()];
        each_piece(
            &self.ways,
            Layer::Water,
            |_, _| true,
            |water| {
                let mut regions: Vec<_> = water.iter().filter_map(|&spot| self.region_of(Layer::Water, spot)).collect();
                regions.sort_unstable();
                regions.dedup();
                if regions.iter().any(|&region| self.whole(region).count(kind) > 0.0) {
                    regions.into_iter().for_each(|region| reached[region] = true);
                }
            },
        );
        reached
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{BEETLE, DEER, Food, GOOSE, HARE, MOOSE, SALMON, SHEEP, SQUIRREL};
    use super::super::{CAVES, SIDE, SQUARES, index};
    use super::*;
    use crate::DAY;
    use crate::chunk::ChunkPos;
    use crate::regions::GOOD_LAND;
    use crate::regions::lie::Fits;
    use crate::ways::Ways;
    use crate::ways::tests::river;

    #[test]
    fn numbers_are_the_same_after_saving() {
        let mut new = GOOD_LAND.clone();
        new.count_real();
        let mut world = new.clone();
        world.all[7].set_count(HARE, 40.25);
        world.add_herd(DEER, 7, 30.0);
        world.herds[0].route = vec![7, 8];
        world.count_herds();
        let pos = ChunkPos::new(7 * SIDE, 0);
        world.load(pos, |_| true);
        world.eaten(pos, Food::SmallSeeds, 1e6);
        let mut again = new;
        again.restore(&world.saved());
        assert_eq!([HARE, DEER].map(|k| again.count(k)), [HARE, DEER].map(|k| world.count(k)));
        assert_eq!((again.herds[0].tag, &again.herds[0].route), (world.herds[0].tag, &vec![7, 8]));
        assert_eq!(again.herds[0].spot, world.herds[0].spot);
        assert!((again.left(pos, Food::SmallSeeds).unwrap() - world.left(pos, Food::SmallSeeds).unwrap()).abs() < 1e-5);
        let there = ChunkPos::new(7 * SIDE + 1, 0);
        assert!(
            world.left(pos, Food::SmallSeeds) < world.left(there, Food::SmallSeeds)
                && again.left(there, Food::SmallSeeds) == Some(1.0)
        );
        assert!(again.is_real(pos) && again.load(pos, |_| true).is_empty(), "they're real already");
    }

    #[test]
    fn those_in_caves_are_saved_by_cave_and_an_older_save_gets_new_ones() {
        let caves = |world: &Regions| {
            CAVES.map(|cave| world.all[world.region_of(Layer::Caves, (cave[0], 0)).unwrap()].count(BEETLE))
        };
        let set = |world: &mut Regions, counts: [f32; 2]| {
            for (cave, count) in CAVES.iter().zip(counts) {
                let region = world.region_of(Layer::Caves, (cave[0], 0)).unwrap();
                world.all[region].set_count(BEETLE, count);
            }
        };
        let mut world = GOOD_LAND.clone();
        set(&mut world, [5.0, 2.0]);
        CAVES[0][..2].iter().for_each(|&i| _ = world.load(super::super::chunk(i), |_| false));
        let mut saved = world.saved();
        drop(world);
        let mut new = GOOD_LAND.clone();
        new.restore(&saved);
        assert_eq!(caves(&new), [5.0, 2.0]);
        new = GOOD_LAND.clone();
        set(&mut new, [9.0, 9.0]);
        saved.regions.retain(|region| !region.cave);
        new.restore(&saved);
        assert!((caves(&new)[0] - 3.0).abs() < 1e-3 && caves(&new)[1] == 9.0, "two thirds of the first are loaded");
    }

    #[test]
    fn a_kind_that_an_older_save_does_not_know_lives_there_as_in_a_new_world() {
        let mut world = GOOD_LAND.clone();
        world.all[7].set_count(HARE, 40.0);
        let mut saved = world.saved();
        let last = SQUIRREL;
        saved.kinds.truncate(last);
        saved.regions.iter_mut().for_each(|region| region.animals.truncate(last));
        let mut new = GOOD_LAND.clone();
        new.all[7].set_count(HARE, 9.0);
        new.all[7].set_count(last, 12.0);
        new.restore(&saved);
        assert_eq!([HARE, last].map(|kind| new.all[7].count(kind)), [40.0, 12.0]);
    }

    #[test]
    fn only_those_that_are_missing_come_to_a_world() {
        let mut world = GOOD_LAND.clone();
        world.all[7].set_count(HARE, 1e4);
        world.fill_up(HARE, 0.0);
        let hares = [7, 8].map(|at| world.all[at].count(HARE));
        assert!(hares[0] == 1e4 && hares[1] > 50.0, "{hares:?}");
        assert_eq!(world.count(SQUIRREL), 0.0, "only the kind that was asked for");
        world.fill_up(HARE, 0.0);
        assert_eq!([7, 8].map(|at| world.all[at].count(HARE)), hares, "none are missing any more");
    }

    #[test]
    fn only_the_herds_that_are_missing_come_to_a_world() {
        let mut world = GOOD_LAND.clone();
        world.fill_up(DEER, 0.0);
        let (herds, deer) = (world.herds.len(), world.count(DEER));
        assert!(herds > 2 && deer > 100.0, "{herds} {deer}");
        world.split_herds();
        world.count_herds();
        assert!(world.herds.len() >= 2 * herds, "a new herd is big enough for two");
        // Half of the deer are gone, but there are still as many herds as in a new world.
        world.herds.truncate(world.herds.len() / 2);
        // All of one herd are real, so they aren't missing.
        let first = &mut world.herds[0];
        first.here = std::mem::take(&mut first.size).round() as u32;
        let real = f64::from(first.here);
        world.count_herds();
        world.fill_up(DEER, 0.0);
        let now = world.count(DEER) + real;
        assert!((now - deer).abs() <= 33.0, "{now} of {deer}");
        world.fill_up(DEER, 0.0);
        assert_eq!(world.count(DEER) + real, now, "none are missing any more");
    }

    #[test]
    fn as_many_come_to_what_is_not_loaded_of_a_region_as_to_any_other_land() {
        let mut world = GOOD_LAND.clone();
        world.count_real();
        // Half of the first square.
        (0..SIDE / 2).for_each(|x| (0..SIDE).for_each(|z| world.note_loaded(index(x, z))));
        assert_eq!(world.all[0].out() * 2, world.all[0].size);
        [HARE, MOOSE].iter().for_each(|&kind| {
            world.fill_up(kind, 0.0);
            let [half, all] = [0, 1].map(|at| world.all[at].count(kind));
            assert!(all > 0.0 && (half * 2.0 / all - 1.0).abs() < 0.01, "{half} {all}");
        });
    }

    #[test]
    fn fewer_come_to_a_region_if_what_they_like_of_it_is_loaded() {
        // Only the first quarter of each square has what beavers eat.
        let is_good = |i: usize| i as i32 % CHUNKS % SIDE < SIDE / 4;
        let mut world = Regions::of(Ways::all_land(), Fits::by(move |i| [if is_good(i) { 1.0 } else { 0.0 }; FOOD]));
        (0..SIDE / 4).for_each(|x| (0..SIDE).for_each(|z| world.note_loaded(index(x, z))));
        world.fill_up(BEAVER, 0.0);
        let [dry, all] = [0, 1].map(|at| world.all[at].count(BEAVER));
        assert!(all > 1.0 && dry < all * 0.05, "{dry} {all}");
        assert!((world.all[1].bank / (all * STORES) - 1.0).abs() < 1e-3, "they have food for the winter");
    }

    #[test]
    fn geese_that_come_in_winter_are_where_it_is_warm() {
        let at_home = |day: usize| {
            let mut world = GOOD_LAND.clone();
            world.fill_up(GOOSE, day as f64 * DAY);
            let is_home = |h: &&Herd| world.is_cold(GOOSE, h.at() as u32);
            let geese: f32 = world.herds.iter().map(|h| h.size).sum();
            assert!((f64::from(geese) - world.count(GOOSE)).abs() < 1.0, "they're counted where they are");
            (world.herds.iter().filter(is_home).count(), world.herds.len())
        };
        let ((summer, all), (winter, _)) = (at_home(0), at_home(12));
        assert!(summer > 0 && winter == 0, "{summer} and {winter} of {all}");
    }

    #[test]
    fn deer_that_come_on_the_day_that_herds_leave_still_know_their_summer_place() {
        let mut world = GOOD_LAND.clone();
        world.fill_up(DEER, 5.0 * DAY);
        assert!(world.herds.iter().all(|herd| herd.along == 0), "they have yet to leave");
        assert!(world.herds.iter().any(|herd| herd.route.len() > 1), "they know where to");
    }

    #[test]
    fn herds_do_not_come_to_loaded_land() {
        let home =
            GOOD_LAND.all.iter().find(|r| r.layer == Layer::Land && r.grows(GOOD_LAND.average_growth()[r.row()]) > 0.5);
        let row = home.unwrap().row() as i32 * SIDE;
        // There's only land for one herd, and most of it is loaded.
        let (mut ways, long) = (Ways::all_land(), 14 * SIDE);
        for i in 0..(CHUNKS * CHUNKS) as usize {
            let pos = super::super::chunk(i);
            let is_land = pos.x.rem_euclid(CHUNKS) < long && (row..row + SIDE).contains(&pos.z.rem_euclid(CHUNKS));
            ways.set(pos, is_land, false);
        }
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        let some = (0..long - SIDE / 2).flat_map(|x| (row..row + SIDE).map(move |z| index(x, z)));
        some.for_each(|i| world.note_loaded(i));
        world.fill_up(DEER, 0.0);
        assert_eq!(world.herds.len(), 1);
        assert!(!world.real.contains(&world.herds[0].spot));
    }

    #[test]
    fn salmon_only_come_back_to_water_that_they_can_get_to() {
        let mut ways = Ways::all_land();
        // Two rivers, each through several squares.
        for z in [5, 5 + 2 * SIDE] {
            (0..3 * SIDE).for_each(|x| ways.set(ChunkPos { x, z }, true, true));
        }
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        world.fill_up(SALMON, 0.0);
        assert_eq!(world.count(SALMON), 0.0);
        let in_river = |x: i32, z: i32| ChunkPos { x: x * SIDE, z };
        world.at(in_river(0, 5), true).unwrap().set_count(SALMON, 0.1);
        world.fill_up(SALMON, 0.0);
        let there = [in_river(0, 5), in_river(2, 5), in_river(0, 5 + 2 * SIDE)];
        let there = there.map(|pos| world.at(pos, true).unwrap().count(SALMON));
        assert!(there[0] > 0.1 && there[1] > 0.1 && there[2] == 0.0, "{there:?}");
    }

    #[test]
    fn salmon_do_not_come_past_a_dam_in_the_middle_of_a_chunk() {
        let (mut ways, at) = (Ways::all_land(), |x: i32| ChunkPos { x, z: 5 });
        (2..9).for_each(|x| ways.see(at(x), &river((x == 5).then_some(7))));
        assert_eq!(ways.waters(at(5)), 2);
        for (from, beyond) in [(3, 7), (7, 3)] {
            let mut world = Regions::of(ways.clone(), Fits::by(|_| [1.0; FOOD]));
            world.at(at(from), true).unwrap().set_count(SALMON, 0.01);
            world.fill_up(SALMON, 0.0);
            let there = [from, beyond].map(|x| world.at(at(x), true).unwrap().count(SALMON));
            assert!(there[0] > 0.01 && there[1] == 0.0, "{there:?}");
        }
    }

    #[test]
    fn a_new_animal_has_a_heuristic_for_old_worlds() {
        // Every save has the kinds up to sheep, or they aren't numbers. Never raise this: a new animal needs a heuristic in
        // `belong`, or, if it lives in herds, in `herds::ALL_HABITS`.
        let is_new = |kind: &Kind| *kind as u8 > Kind::Sheep as u8;
        // The undead aren't in any population.
        for kind in Kind::ALL.into_iter().filter(is_new).filter(|kind| kind.lives()) {
            let has_one = |k| is_in_herds(k) || belong(k, &GOOD_LAND.all[0], 1.0).is_some();
            assert!(crate::regions::real::number(kind).is_some_and(has_one), "{kind:?} never comes to old worlds");
        }
    }

    #[test]
    fn an_older_save_gets_the_herds_of_kinds_that_it_does_not_know() {
        let mut world = GOOD_LAND.clone();
        world.add_herd(DEER, 7, 30.0);
        world.count_herds();
        world.unsaved.extend(0..SQUARES as u32);
        let squares = world.take_changed();
        let mut saved = world.saved();
        for knows in [true, false] {
            if !knows {
                saved.kinds.truncate(SHEEP);
                saved.regions.iter_mut().for_each(|region| region.animals.truncate(SHEEP));
            }
            let mut again = Regions::on_good_land(&saved, &squares).unwrap();
            again.restore(&saved);
            let of = |kind: usize| again.herds.iter().filter(move |h| h.kind == kind);
            assert_eq!((of(DEER).count(), again.count(DEER)), (1, 30.0));
            assert_eq!(of(SHEEP).count() == 0, knows);
            let sheep: f64 = of(SHEEP).map(|h| f64::from(h.size)).sum();
            assert!((again.count(SHEEP) - sheep).abs() < 0.01 * sheep.max(1.0));
            let tags: std::collections::HashSet<_> = again.herds.iter().map(|h| h.tag).collect();
            assert!(tags.len() == again.herds.len() && tags.iter().all(|tag| *tag < again.next_tag));
        }
    }

    #[test]
    fn as_much_is_left_on_loaded_land_as_beside_it_in_an_older_save() {
        let mut new = GOOD_LAND.clone();
        new.count_real();
        let pos = ChunkPos::new(7 * SIDE, 0);
        let mut world = new.clone();
        world.eaten(pos, Food::Grass, world.all[7].full[Food::Grass as usize] / 2.0);
        world.load(pos, |_| true);
        let mut saved = world.saved();
        // It didn't say, and it was all told as one.
        saved.regions.iter_mut().for_each(|region| region.loaded.clear());
        new.restore(&saved);
        let left = [pos, ChunkPos::new(7 * SIDE + 1, 0)].map(|pos| new.left(pos, Food::Grass).unwrap());
        assert!(new.is_real(pos) && left.iter().all(|left| (left - 0.5).abs() < 1e-3), "{left:?}");
    }

    #[test]
    fn as_much_food_is_left_where_a_loaded_region_became_part_of_a_bigger_one() {
        // A river cuts off some of the first square, and all of that is loaded.
        const RIVER: i32 = 14;
        let mut ways = Ways::all_land();
        (0..SIDE).for_each(|x| ways.set(ChunkPos { x, z: RIVER }, false, true));
        let mut world = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        let (here, there) = (ChunkPos { x: 3, z: RIVER + 1 }, ChunkPos { x: 3, z: 3 });
        let seeds = world.at(here, false).unwrap().full[Food::SmallSeeds as usize];
        (RIVER + 1..SIDE).for_each(|z| (0..SIDE).for_each(|x| _ = world.load(ChunkPos { x, z }, |_| false)));
        world.eaten(here, Food::SmallSeeds, seeds / 2.0);
        let check = |saved: &SavedNumbers, expected: [f32; 2]| {
            // The river is gone.
            let mut again = GOOD_LAND.clone();
            again.restore(saved);
            let left = [here, there].map(|pos| again.left(pos, Food::SmallSeeds).unwrap());
            assert!(left.iter().zip(expected).all(|(left, share)| (left - share).abs() < 1e-3), "{left:?}");
        };
        let mut saved = world.saved();
        check(&saved, [0.5, 1.0]);
        let mut older = saved.clone();
        older.regions.iter_mut().for_each(|region| (region.full, region.loaded_full) = Default::default());
        check(&older, [0.5, 1.0]);
        // What it's joined to wasn't in any region.
        saved.regions.retain(|region| !region.loaded.is_empty());
        check(&saved, [0.5, 0.5]);
    }

    #[test]
    fn food_that_was_all_eaten_is_still_gone_after_an_older_save() {
        let (grass, twigs) = (Food::Grass as usize, Food::Twigs as usize);
        let mut region = SavedRegion { food: vec![0.8; FOOD], loaded: vec![0.8; FOOD], ..SavedRegion::default() };
        (region.loaded[grass], region.food[twigs]) = (0.0, 0.0);
        assert_eq!(left(&[(0, &region)], grass), (Some(0.8), Some(0.0)));
        assert_eq!(left(&[(0, &region)], twigs), (Some(0.0), Some(0.8)));
    }

    #[test]
    fn regions_that_are_one_now_have_as_much_food_as_before_in_all() {
        // 100 of 1000 kcal.
        assert_eq!(joined([(1.0, 100.0), (0.0, 900.0)].into_iter()), Some(0.1));
        // None of it can be in the second one.
        assert_eq!(joined([(1.0, 100.0), (0.0, 0.0)].into_iter()), Some(1.0));
        assert_eq!(joined([(0.0, 0.0)].into_iter()), None);
    }

    #[test]
    fn salmon_saved_in_a_herd_are_still_there_and_find_food() {
        let mut ways = Ways::all_land();
        ways.set(ChunkPos { x: 5, z: 5 }, false, true);
        let mut new = Regions::of(ways, Fits::by(|_| [1.0; FOOD]));
        let lake = new.of_chunk[1][index(5, 5)] as usize;
        let mut old = new.clone();
        old.all[lake].set_count(SALMON, 30.0);
        let mut saved = old.saved();
        let route = vec![index(5, 5) as u32];
        saved.herds = vec![SavedHerd { kind: "salmon".into(), tag: 0, size: 30.0, route, along: 0, spot: None }];
        saved.foods[Food::Shrimp as usize] = "small sea life".into();
        new.restore(&saved);
        assert!(new.herds.is_empty() && new.all[lake].count(SALMON) == 30.0);
        assert_eq!(new.all[lake].has[Food::Shrimp as usize], new.all[lake].full[Food::Shrimp as usize]);
        new.pass();
        assert!(new.all[lake].count(SALMON) > 0.0);
    }
}
