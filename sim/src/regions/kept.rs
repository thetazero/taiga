//! The numbers of a world that's being played, as they're saved. What follows from the seed isn't: how well things grow, and
//! which regions there are. So each region is known by its first chunk, see `Regions::firsts`, and if the land was
//! changed since, what was in it is in the one that has that chunk now.

use super::herds::{Herd, is_in_herds};
use super::kinds::{FOOD, FOODS, Goes, KINDS};
use super::{CHUNKS, Regions};
use crate::save::{SavedHerd, SavedNumbers, SavedRegion};
use std::borrow::Cow;

/// Which of some that have names each of those is that a save has.
fn known<T>(saved: &[Cow<'static, str>], all: &[T], name: impl Fn(&T) -> &'static str) -> Vec<Option<usize>> {
    saved.iter().map(|saved| all.iter().position(|a| name(a) == saved)).collect()
}

/// How much there is of a food source where several regions are one now, from how much each has and how many chunks it's in.
/// `None` if it's in none.
fn mean(shares: impl Iterator<Item = (f32, u32)>) -> Option<f32> {
    let (all, chunks) =
        shares.fold((0.0, 0), |(all, sum), (share, chunks)| (all + share * chunks as f32, sum + chunks));
    (chunks > 0).then(|| all / chunks as f32)
}

/// How many chunks of a saved region weren't loaded, and how many were. An older save doesn't tell, so there each counts as
/// one, but if it has no food at all outside, all of it was loaded.
fn sizes(saved: &SavedRegion) -> (u32, u32) {
    if saved.size + saved.loaded_size > 0 {
        return (saved.size, saved.loaded_size);
    }
    let is_loaded = !saved.loaded.is_empty();
    (u32::from(!is_loaded || saved.food.iter().any(|share| *share > 0.0)), u32::from(is_loaded))
}

/// Which foods can't be in a part of a region, a bit for each, from how much of each there can be in it and in all of the
/// region. What rounding leaves, once all of it is in the other part, is none.
fn barren(part: &[f32; FOOD], whole: &[f32; FOOD]) -> u32 {
    (0..FOOD).filter(|&f| part[f] <= whole[f] * 1e-4).map(|f| 1 << f).sum()
}

/// How much there is of a food source, by its number in the save, on what isn't loaded of regions that are one now, and on
/// what is. Those that it can't be in don't count.
fn left(saved: &[(usize, &SavedRegion)], food: usize) -> (Option<f32>, Option<f32>) {
    let grows = |barren: u32| barren >> food & 1 == 0;
    let out = saved.iter().filter(|(_, r)| grows(r.barren));
    let loaded = saved.iter().filter(|(_, r)| grows(r.loaded_barren));
    (
        mean(out.filter_map(|(_, r)| Some((*r.food.get(food)?, sizes(r).0)))),
        mean(loaded.filter_map(|(_, r)| Some((*r.loaded.get(food)?, sizes(r).1)))),
    )
}

impl Regions {
    pub(crate) fn saved(&self) -> SavedNumbers {
        let regions = self.all.iter().zip(&self.firsts).enumerate().map(|(i, (region, &chunk))| SavedRegion {
            chunk,
            swims: region.swims,
            food: (0..FOOD).map(|f| if region.full[f] > 0.0 { region.has[f] / region.full[f] } else { 0.0 }).collect(),
            animals: (0..KINDS.len()).map(|k| region.count(k)).collect(),
            loaded: self.loaded.get(&i).map_or(Vec::new(), |here| here.shares().to_vec()),
            size: self.size_of((i, false)),
            loaded_size: self.size_of((i, true)),
            barren: barren(&region.full, &self.whole(i).full),
            loaded_barren: self.loaded.get(&i).map_or(0, |here| barren(&here.full, &self.whole(i).full)),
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
            ..SavedNumbers::default()
        }
    }

    /// Have what a save has, in a new world with the same seed.
    pub(crate) fn restore(&mut self, saved: &SavedNumbers) {
        let foods = known(&saved.foods, &FOODS, |f| f.0);
        let kinds = known(&saved.kinds, &KINDS, |k| k.name);
        let of = |swims: bool, chunk: u32| {
            let all = (CHUNKS * CHUNKS) as u32;
            Some(self.region_of(swims, ((chunk % all) as usize, (chunk / all) as u8))? as u32)
        };
        let mut regions: Vec<_> =
            saved.regions.iter().filter_map(|r| Some((of(r.swims, r.chunk)? as usize, r))).collect();
        // Several can be one now.
        regions.sort_by_key(|(at, _)| *at);
        let herds = saved.herds.iter().filter_map(|herd| {
            // Salmon used to be in herds. They're also counted where they are.
            let kind = KINDS.iter().position(|k| k.name == herd.kind).filter(|k| is_in_herds(*k))?;
            let swims = KINDS[kind].goes == Goes::Swims;
            let at = of(swims, *herd.route.get(herd.along as usize)?)?;
            let route: Option<Vec<_>> = herd.route.iter().map(|&chunk| of(swims, chunk)).collect();
            // Where the way that it went is gone, it finds another.
            let (route, along) = route.map_or((vec![at], 0), |route| (route, herd.along as usize));
            let spot = herd.spot.map(|spot| spot as usize).filter(|spot| *spot < self.fits.len());
            Some((Herd { kind, tag: herd.tag, size: herd.size, route, along, spot: 0, from: 0, here: 0 }, spot))
        });
        let herds: Vec<_> = herds.collect();
        self.herds.clear();
        for (mut herd, spot) in herds {
            herd.spot = spot.unwrap_or_else(|| self.find_spot(herd.kind, herd.at()));
            herd.from = herd.spot;
            self.herds.push(herd);
        }
        for (at, _) in &regions {
            // Food that the save doesn't know of is as in a new world.
            foods.iter().flatten().for_each(|food| self.all[*at].has[*food] = 0.0);
            self.all[*at].has[FOOD..].fill(0.0);
        }
        for saved in regions.chunk_by(|a, b| a.0 == b.0) {
            let region = &mut self.all[saved[0].0];
            for (i, food) in foods.iter().enumerate().filter_map(|(i, food)| Some((i, (*food)?))) {
                // If all of it was loaded, what's joined to it now has as much.
                let (out, loaded) = left(saved, i);
                region.has[food] = region.full[food] * out.or(loaded).unwrap_or(0.0);
            }
        }
        for &(at, saved) in &regions {
            let region = &mut self.all[at];
            for (kind, count) in kinds.iter().zip(&saved.animals).filter_map(|(k, count)| Some(((*k)?, count))) {
                let all = region.count(kind) + count;
                region.set_count(kind, all);
            }
        }
        self.real = saved.real.iter().map(|&i| i as usize).filter(|i| *i < self.fits.len()).collect();
        (self.next_tag, self.steps) = (saved.next_tag, saved.steps as usize);
        let mut real: Vec<_> = std::mem::take(&mut self.real).into_iter().collect();
        real.sort_unstable();
        self.count_real();
        real.into_iter().for_each(|i| self.note_loaded(i));
        for saved in regions.chunk_by(|a, b| a.0 == b.0) {
            let Some(here) = self.loaded.get_mut(&saved[0].0) else { continue };
            for (i, food) in foods.iter().enumerate().filter_map(|(i, food)| Some((i, (*food)?))) {
                // Where the save has none, as much is left there as in the rest of the region.
                if let Some(share) = left(saved, i).1 {
                    here.set_share(food, share);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{DEER, Food, HARE, SALMON};
    use super::super::{SIDE, index};
    use super::*;
    use crate::chunk::ChunkPos;
    use crate::regions::GOOD_LAND;
    use crate::ways::Ways;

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
        world.eaten(pos, Food::Grass, 1e6);
        let mut again = new;
        again.restore(&world.saved());
        assert_eq!([HARE, DEER].map(|k| again.count(k)), [HARE, DEER].map(|k| world.count(k)));
        assert_eq!((again.herds[0].tag, &again.herds[0].route), (world.herds[0].tag, &vec![7, 8]));
        assert_eq!(again.herds[0].spot, world.herds[0].spot);
        assert!((again.left(pos, Food::Grass).unwrap() - world.left(pos, Food::Grass).unwrap()).abs() < 1e-5);
        let there = ChunkPos::new(7 * SIDE + 1, 0);
        assert!(
            world.left(pos, Food::Grass) < world.left(there, Food::Grass)
                && again.left(there, Food::Grass) == Some(1.0)
        );
        assert!(again.is_real(pos) && again.load(pos, |_| true).is_empty(), "they're real already");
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
        let mut world = Regions::of(ways, vec![[1.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
        let (here, there) = (ChunkPos { x: 3, z: RIVER + 1 }, ChunkPos { x: 3, z: 3 });
        let grass = world.at(here, false).unwrap().full[Food::Grass as usize];
        (RIVER + 1..SIDE).for_each(|z| (0..SIDE).for_each(|x| _ = world.load(ChunkPos { x, z }, |_| false)));
        world.eaten(here, Food::Grass, grass / 2.0);
        let check = |saved: &SavedNumbers, expected: [f32; 2]| {
            // The river is gone.
            let mut again = GOOD_LAND.clone();
            again.restore(saved);
            let left = [here, there].map(|pos| again.left(pos, Food::Grass).unwrap());
            assert!(left.iter().zip(expected).all(|(left, share)| (left - share).abs() < 1e-3), "{left:?}");
        };
        let mut saved = world.saved();
        check(&saved, [0.5, 1.0]);
        let mut older = saved.clone();
        older.regions.iter_mut().for_each(|region| (region.size, region.loaded_size) = (0, 0));
        check(&older, [0.5, 1.0]);
        // What it's joined to wasn't in any region.
        saved.regions.retain(|region| region.loaded_size > 0);
        check(&saved, [0.5, 0.5]);
    }

    #[test]
    fn land_where_a_food_cant_grow_takes_none_of_it_from_what_its_joined_to() {
        let fungi = Food::Fungi as usize;
        let full = |fungus: f32| std::array::from_fn(|f| if f == fungi { fungus } else { 1.0 });
        // The last has a little that rounding left.
        let [caves, none, rest] = [1.0, 0.0, 1e-6].map(|fungus| barren(&full(fungus), &full(1.0)));
        assert_eq!((caves, none, rest), (0, 1 << fungi, 1 << fungi));
        let region = |share: f32, barren: u32| SavedRegion {
            food: vec![share; FOOD],
            loaded: vec![share; FOOD],
            size: 100,
            loaded_size: 100,
            barren,
            loaded_barren: barren,
            ..SavedRegion::default()
        };
        let (with, without) = (region(1.0, caves), region(0.0, none));
        let both = [(0, &with), (0, &without)];
        assert_eq!(left(&both, fungi), (Some(1.0), Some(1.0)));
        assert_eq!(left(&both, Food::Grass as usize), (Some(0.5), Some(0.5)));
    }

    #[test]
    fn regions_that_are_one_now_have_as_much_food_as_before_in_all() {
        assert_eq!(mean([(1.0, 30), (0.2, 10), (0.0, 0)].into_iter()), Some(0.8));
        assert_eq!(mean([(0.0, 0)].into_iter()), None);
    }

    #[test]
    fn salmon_saved_in_a_herd_are_still_there_and_find_food() {
        let mut ways = Ways::all_land();
        ways.set(ChunkPos { x: 5, z: 5 }, false, true);
        let mut new = Regions::of(ways, vec![[1.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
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
