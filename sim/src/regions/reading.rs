//! How loaded land is read as if it were numbers, so that it can be compared with land that isn't loaded, and become numbers
//! again. All that compares the two goes through here.
//!
//! The real land is the truth: nothing here keeps count of what's eaten or grows on it. In each loaded chunk, the plants that
//! stand there now are looked at, and what its ground bears. A plant is worth as many kcal there as anywhere: see
//! `feeding`. What the ground bears is looked at as the chunk loads, and again once a tree comes, goes or grows. So where
//! someone cuts them down, less grows back once nobody is there: see `Sight::bears`. Trees that beavers felled are missed, as
//! others can grow from their stumps.
//!
//! What can be on land that nobody was on is only worked out roughly: see `lie`. Once a chunk was looked at, the numbers have
//! what its ground really bears, with as big a share of it left as they had before. A chunk takes that along as it loads, and
//! gives it back as it unloads, with what became of the plants meanwhile. So going back and forth neither makes food nor loses
//! any, also if not all that its ground bears stands there.
//!
//! Honey is read like that too, from the nests of wild bees: see `bees::honey_by_chunk`.
//!
//! Food that isn't really there, like insects, has no plants to look at, so it's a number on loaded land too. How much there
//! can be of what lives or grows on trees goes by how many of those stand there: see `Food::is_by_woods`. How hungry
//! animals are isn't read.

use super::kinds::{FOOD, Food, Layer};
use super::real::number;
use super::{Regions, SIDE, chunk, index, most, square_of};
use crate::Flat;
use crate::animals::Kind;
use crate::chunk::ChunkPos;
use crate::ways::CHUNKS;

/// How much of each food there is, by its number.
type Foods = [f32; FOOD];

/// What's known of the plants in a loaded chunk.
#[derive(Clone, Default)]
pub(super) struct Sight {
    /// How much there can be here, and how much it took along from its region as it loaded, in kcal.
    pub full: Foods,
    pub taken: Foods,
    /// What its plants were like, once those that were eaten while it wasn't loaded were gone.
    plants: Option<Plants>,
}

/// In kcal.
#[derive(Clone)]
struct Plants {
    /// What the ground bore at first.
    borne: Foods,
    first: Foods,
    now: Foods,
    woods: Woods,
}

/// The trees that food in a chunk goes by.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Woods {
    /// How wooded it is: see `wooded_by`.
    pub wooded: f32,
    /// How many kcal of twigs the bark of those here is.
    pub bark: f32,
    /// Another number once any tree here or in the chunks around comes, goes or grows: branches reach over from those.
    pub trees: u64,
}

/// What's asked for of what a chunk bears.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Of {
    All,
    /// Only what `is_of_trees` has to be right.
    Trees,
}

/// What hangs on trees, or is them. The ground bears the rest without them. What animals ate of that may have left other
/// ground, as moss does, so it's only looked at as a chunk loads.
fn is_of_trees(food: usize) -> bool {
    matches!(Food::ALL[food], Food::Twigs | Food::Trees | Food::Cones | Food::Honey)
}

impl Sight {
    /// How much there is of a food as it unloads, in kcal: what it took along, and what grew there or went since. More may have
    /// stood there than it took along, or less. If that's gone or grew, it's up to the rest of its region, so this can be less
    /// than none, or more than `full`.
    pub fn gives_back(&self, food: usize) -> f32 {
        self.taken[food] + self.plants.as_ref().map_or(0.0, |plants| plants.now[food] - plants.first[food])
    }

    /// The trees bear this much by now, as some came, went or grew. If that's less, as big a share as before is left of the rest,
    /// but for what else became of the plants. What it bears more has yet to grow there, or just did.
    fn bears(&mut self, borne: &Foods) {
        for food in seen().filter(|food| is_of_trees(*food)) {
            let gives = self.gives_back(food);
            let Some(plants) = &mut self.plants else { return };
            if borne[food] < plants.borne[food] {
                let rest = borne[food] / plants.borne[food];
                (self.taken[food], plants.first[food]) = (gives * rest, plants.now[food] * rest);
            }
            (self.full[food], plants.borne[food]) = (borne[food], borne[food]);
        }
    }

    /// How much there can be of a food whose plants are really there, and is, in kcal. Until they're looked at, that's what the
    /// numbers have.
    pub fn there(&self, food: usize) -> (f32, f32) {
        self.plants
            .as_ref()
            .map_or((self.full[food], self.taken[food]), |plants| (plants.borne[food], plants.now[food]))
    }
}

pub(super) fn seen() -> impl Iterator<Item = usize> {
    Food::ALL.into_iter().filter(|food| food.is_seen()).map(|food| food as usize)
}

/// Whether beavers get to the trees in a chunk, by how much of each food there can be.
fn is_for_beavers(fits: &Foods) -> bool {
    fits[Food::ShorePlants as usize] > 0.0
}

/// The same, but only those that grow there.
pub(super) fn seen_in(layer: Layer) -> impl Iterator<Item = usize> {
    seen().filter(move |food| Food::ALL[*food].layer() == layer)
}

impl Regions {
    /// Whether the plants of a loaded chunk were looked at already.
    pub(crate) fn is_read(&self, pos: ChunkPos) -> bool {
        self.sights.get(&index(pos.x, pos.z)).is_some_and(|sight| sight.plants.is_some())
    }

    /// This stands in a loaded chunk now, in kcal, among these trees. `borne` is only asked for all that the ground bears at first,
    /// which takes long, and for what's on trees once those are others.
    pub(crate) fn read_chunk(&mut self, pos: ChunkPos, now: Foods, woods: Woods, borne: impl Fn(Of) -> Foods) {
        let i = index(pos.x, pos.z);
        let mut fits = self.fits_at(i);
        let Some(sight) = self.sights.get_mut(&i) else { return };
        // By water, the numbers may have no trees and be wrong.
        let in_reach_of_beavers = is_for_beavers(&fits);
        let is_out_of_reach = |food: usize| food == Food::Trees as usize && !in_reach_of_beavers;
        let in_reach = |all: Foods| std::array::from_fn(|food| if is_out_of_reach(food) { 0.0 } else { all[food] });
        let is_new = sight.plants.as_ref().is_none_or(|plants| plants.woods != woods);
        if let Some(plants) = sight.plants.as_ref().filter(|_| is_new) {
            let mut all = in_reach(borne(Of::Trees));
            // Shrubs are twigs too, and are as they were when it loaded.
            let twigs = Food::Twigs as usize;
            all[twigs] = (plants.borne[twigs] - plants.woods.bark + woods.bark).max(0.0);
            sight.bears(&all);
        }
        let borne: Foods = sight.plants.as_ref().map_or_else(|| in_reach(borne(Of::All)), |plants| plants.borne);
        // Plants in excess aren't food for the numbers, or losing them would count as less food on land that's still full.
        let now: Foods = in_reach(now);
        let now = std::array::from_fn(|food| now[food].min(borne[food]));
        match &mut sight.plants {
            Some(plants) => (plants.now, plants.woods) = (now, woods),
            none => {
                *none = Some(Plants { borne, first: now, now, woods });
                for food in seen() {
                    let share = if sight.full[food] > 0.0 { Some(sight.taken[food] / sight.full[food]) } else { None };
                    sight.taken[food] = share.map_or(now[food], |share| share * borne[food]);
                    sight.full[food] = borne[food];
                }
            }
        }
        if is_new {
            seen().for_each(|food| fits[food] = borne[food] / most(food));
            self.fits.go_by_woods(i, woods.wooded, &mut fits);
            self.learn(i, fits);
        }
    }

    /// So much of each food there can be in a loaded chunk. Of what isn't seen, as big a share is left as before.
    fn learn(&mut self, i: usize, fits: Foods) {
        let before = self.fits_at(i);
        if !self.fits.learn(i, fits) {
            return;
        }
        self.unsaved.insert(square_of(i) as u32);
        let Some(here) = self.region_of(Layer::Land, (i, 0)).and_then(|region| self.loaded.get_mut(&region)) else {
            return;
        };
        for food in Food::ALL.into_iter().filter(|food| food.is_by_woods()).map(|food| food as usize) {
            let left = here.shares()[food];
            // Where there was none, nobody ate any.
            let left = if here.full[food] > 0.0 { left } else { 1.0 };
            here.full[food] = (here.full[food] + (fits[food] - before[food]) * most(food)).max(0.0);
            here.has[food] = here.full[food] * left;
        }
    }

    /// Once chunks were read: how much there is in the loaded part of each region.
    pub(crate) fn sum_up(&mut self) {
        for (region, here) in &mut self.loaded {
            seen_in(self.all[*region].layer).for_each(|food| (here.full[food], here.has[food]) = (0.0, 0.0));
        }
        let its = self.loaded.keys().filter(|region| self.all[**region].layer != Layer::Water);
        let its: Vec<_> = its.map(|region| (*region, self.read_in(*region))).collect();
        for (region, chunks) in its {
            let here = self.loaded.get_mut(&region).expect("it was just there");
            for (i, part) in chunks {
                for food in seen_in(self.all[region].layer) {
                    let (full, has) = self.sights[&i].there(food);
                    here.full[food] += full * part;
                    here.has[food] += has * part;
                }
            }
        }
    }

    /// How much there is of each food on the land of a chunk, in kcal: what really stands there if it's loaded, or else its share
    /// of what's left in its region.
    pub(super) fn left_in(&self, i: usize) -> impl Fn(Food) -> f32 {
        let (sight, fits) = (self.sights.get(&i), self.fits_at(i));
        move |food| match sight.filter(|_| food.is_seen()) {
            Some(sight) => sight.there(food as usize).1,
            None => fits[food as usize] * most(food as usize) * self.left(chunk(i), food).unwrap_or(0.0),
        }
    }

    /// How much animals left of a food for a chunk that loads at a time, or is about to, 0 to 1. That's what they ate while it
    /// wasn't loaded, so if its plants were already looked at, it's all. What frost and snow took is gone anyway once the
    /// chunk has caught up with the weather.
    pub(crate) fn left_as_it_loads(&self, pos: ChunkPos, food: Food, time: f64) -> f32 {
        let food_at = food as usize;
        if food == Food::Trees && !is_for_beavers(&self.fits_at(index(pos.x, pos.z))) {
            return 1.0;
        }
        let left = match self.sights.get(&index(pos.x, pos.z)) {
            Some(sight) if sight.plants.is_none() && sight.full[food_at] > 0.0 => {
                (sight.taken[food_at] / sight.full[food_at]).min(1.0)
            }
            Some(_) => return 1.0,
            None => self.left(pos, food).unwrap_or(1.0),
        };
        self.frost.left_by_animals(square_of(index(pos.x, pos.z)) / (CHUNKS / SIDE) as usize, time, food, left)
    }

    /// These are all animals on loaded land: each is told by its kind, where it is, and how much of a grown one it is.
    pub(crate) fn read_animals(&mut self, real: impl Iterator<Item = (Kind, Flat, f32)>) {
        self.loaded.values_mut().for_each(|here| here.has[FOOD..].fill(0.0));
        for (kind, at, grown) in real {
            let Some((kind, region)) = number(kind).and_then(|k| Some((k, self.region_here(k, at)?))) else { continue };
            // One may be just off it.
            if let Some(here) = self.loaded.get_mut(&region) {
                here.has[FOOD + kind] += grown;
            }
        }
    }
}

/// Trees that make it this wooded.
#[cfg(test)]
pub(super) fn woods(wooded: f32) -> Woods {
    Woods { wooded, bark: 0.0, trees: u64::from(wooded.to_bits()) }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{DEER, HARE};
    use super::*;
    use crate::chunk_manager::ChunkManager;
    use crate::regions::GOOD_LAND;
    use crate::regions::lie::Fits;
    use crate::ways::Ways;

    const GRASS: usize = Food::Grass as usize;
    const POS: ChunkPos = ChunkPos { x: 3, z: 3 };
    const BESIDE: ChunkPos = ChunkPos { x: 4, z: 3 };

    /// A region with this much of all food left, of which these are loaded.
    fn world(left: f32, loaded: &[ChunkPos]) -> Regions {
        let mut world = GOOD_LAND.clone();
        world.all[0].has[..FOOD].iter_mut().for_each(|has| *has *= left);
        loaded.iter().for_each(|pos| _ = world.load(*pos, |_| false));
        world
    }

    /// So much stands in a chunk, of 100 that its ground bears, which is as much as the numbers have.
    fn see(world: &mut Regions, pos: ChunkPos, stands: f32) {
        let all = |part: f32| std::array::from_fn(|food| most(food) * part / 100.0);
        world.read_chunk(pos, all(stands), woods(1.0), |_| all(100.0));
        world.sum_up();
    }

    fn left(world: &Regions, pos: ChunkPos) -> f32 {
        world.left(pos, Food::Grass).unwrap()
    }

    #[test]
    fn as_much_is_left_on_loaded_land_as_stands_there() {
        let mut world = world(0.7, &[POS, BESIDE]);
        assert!((left(&world, POS) - 0.7).abs() < 1e-3, "nobody looked yet");
        see(&mut world, POS, 40.0);
        assert!((left(&world, POS) - 0.55).abs() < 1e-3, "the other is as before");
        see(&mut world, BESIDE, 20.0);
        assert!((left(&world, POS) - 0.3).abs() < 1e-3);
        // Neither what's eaten nor time change that by themselves.
        world.eaten(POS, Food::Grass, 1e9);
        world.loaded.values_mut().for_each(|here| here.grow(1.0));
        assert!((left(&world, POS) - 0.3).abs() < 1e-3);
        see(&mut world, POS, 500.0);
        assert!((left(&world, POS) - 0.6).abs() < 1e-3, "never more than its ground bears");
    }

    #[test]
    fn going_back_and_forth_neither_makes_food_nor_loses_any() {
        for stands in [0.0, 10.0, 300.0] {
            let mut world = world(0.7, &[]);
            let before = world.all[0].has[GRASS];
            for _ in 0..50 {
                world.load(POS, |_| false);
                see(&mut world, POS, stands);
                world.unload(POS, []);
            }
            assert!((world.all[0].has[GRASS] / before - 1.0).abs() < 1e-3, "{stands}");
        }
    }

    #[test]
    fn what_became_of_plants_counts_once_the_land_unloads() {
        let gives = |then: f32| {
            let mut world = world(0.7, &[POS]);
            let (before, full) = (world.whole(0).has[GRASS], world.loaded[&0].full[GRASS]);
            see(&mut world, POS, 60.0);
            see(&mut world, POS, then);
            let saved = world.shares_to_save(0)[GRASS];
            world.unload(POS, []);
            let more = (world.all[0].has[GRASS] - before) / full;
            assert!((saved - 0.7 - more).abs() < 0.01, "a save has the same");
            more
        };
        assert!((gives(20.0) + 0.4).abs() < 0.01, "that much was cut");
        assert!((gives(80.0) - 0.2).abs() < 0.01, "that much grew");
        assert!((gives(0.0) + 0.6).abs() < 0.01 && (gives(200.0) - 0.4).abs() < 0.01, "it bears no more than 100");
    }

    #[test]
    fn all_thats_eaten_is_gone_where_land_is_richer_than_the_numbers_have_it() {
        let all = |chunks: f32| std::array::from_fn(|food| most(food) * chunks);
        let has = |stands: f32| {
            let mut world = world(0.7, &[POS]);
            [3.5, stands].iter().for_each(|stands| world.read_chunk(POS, all(*stands), woods(1.0), |_| all(5.0)));
            world.unload(POS, []);
            world.all[0].has[GRASS] / most(GRASS)
        };
        assert!((has(3.5) - has(0.5) - 3.0).abs() < 0.01);
    }

    #[test]
    fn as_much_is_left_when_one_comes_back_to_rich_land() {
        let square: Vec<_> = (0..SIDE).flat_map(|x| (0..SIDE).map(move |z| ChunkPos { x, z })).collect();
        let mut world = world(1.0, &square);
        let all = |chunks: f32| std::array::from_fn(|food| most(food) * chunks);
        for _ in 0..3 {
            for pos in &square {
                [5.0, 4.0].iter().for_each(|stands| world.read_chunk(*pos, all(*stands), woods(1.0), |_| all(5.0)));
            }
            square.iter().for_each(|pos| world.unload(*pos, []));
            assert!((left(&world, POS) - 0.8).abs() < 0.01, "{}", left(&world, POS));
            let full = world.all[0].full[GRASS] / most(GRASS) / square.len() as f32;
            assert!((full - 5.0).abs() < 0.01, "it's only learned once: {full}");
            world.all[0].has[GRASS] = world.all[0].full[GRASS];
            square.iter().for_each(|pos| _ = world.load(*pos, |_| false));
        }
    }

    #[test]
    fn plants_in_excess_dont_count() {
        let mut world = world(0.7, &[POS, BESIDE]);
        let before = world.whole(0).has[GRASS];
        see(&mut world, BESIDE, 60.0);
        for stands in [140.0, 100.0] {
            see(&mut world, POS, stands);
            assert!((left(&world, POS) - 0.8).abs() < 1e-3, "nor make up for what's missing beside it");
        }
        [POS, BESIDE].iter().for_each(|pos| world.unload(*pos, []));
        assert!((world.all[0].has[GRASS] / before - 1.0).abs() < 1e-3, "nothing that counts was lost");
    }

    #[test]
    fn theres_none_where_the_ground_bears_none_and_the_rest_keeps_its_share() {
        let mut world = world(0.7, &[POS]);
        let before = world.whole(0).has[GRASS];
        world.sum_up();
        assert!((left(&world, POS) - 0.7).abs() < 1e-3, "nobody looked yet");
        world.read_chunk(POS, [0.0; FOOD], woods(1.0), |_| [0.0; FOOD]);
        world.sum_up();
        assert_eq!(left(&world, POS), 0.0);
        world.unload(POS, []);
        assert!((left(&world, POS) - 0.7).abs() < 1e-3);
        let lost = (before - world.all[0].has[GRASS]) / most(GRASS);
        assert!((lost - 0.7).abs() < 0.01, "only that chunk's: {lost}");
    }

    #[test]
    fn a_plant_is_worth_the_same_wherever_it_grows() {
        // However much the numbers have there.
        for fits in [0.1, 1.0] {
            let mut world = Regions::of(Ways::all_land(), Fits::by(move |_| [fits; FOOD]));
            world.load(POS, |_| false);
            let eats = |stands: f32, world: &mut Regions| {
                world.read_chunk(POS, [stands; FOOD], woods(1.0), |_| [6000.0; FOOD]);
                world.sum_up();
                world.food_of((0, true), GRASS)
            };
            let (full, has) = eats(2400.0, &mut world);
            assert!((full - 6000.0).abs() < 1.0 && (has - 2400.0).abs() < 1.0, "{full} {has}");
            let once_unloaded = |stands: f32| {
                let mut world = world.clone();
                eats(stands, &mut world);
                world.unload(POS, []);
                world.all[0].has[GRASS]
            };
            let one = once_unloaded(2400.0) - once_unloaded(2340.0);
            assert!((one / 60.0 - 1.0).abs() < 0.2, "it's as much less there once that unloads: {one}");
        }
    }

    #[test]
    fn whats_eaten_is_gone_whichever_chunk_of_a_loaded_region_unloads_first() {
        let square: Vec<_> = (0..SIDE).flat_map(|x| (0..SIDE).map(move |z| ChunkPos { x, z })).collect();
        let all = |chunks: f32| std::array::from_fn(|food| most(food) * chunks);
        let left = |first: ChunkPos| {
            let mut world = world(0.7, &square);
            for stands in [15.0, 0.5] {
                world.read_chunk(POS, all(stands), woods(1.0), |_| all(15.0));
            }
            let rest = square.iter().filter(|pos| **pos != first);
            [&first].into_iter().chain(rest).for_each(|pos| world.unload(*pos, []));
            world.all[0].has[GRASS] / most(GRASS)
        };
        let expected = 0.7 * (square.len() - 1) as f32 + 10.5 - 14.5;
        let last = square[square.len() - 1];
        assert!([POS, BESIDE, last].iter().all(|first| (left(*first) - expected).abs() < 0.1), "{}", left(POS));
    }

    #[test]
    fn trees_only_count_and_are_only_felled_by_water() {
        const TREES: usize = Food::Trees as usize;
        for by_water in [0.0, 1.0] {
            // The numbers have no trees there either way.
            let mut fits = [1.0; FOOD];
            (fits[TREES], fits[Food::ShorePlants as usize]) = (0.0, by_water);
            let mut world = Regions::of(Ways::all_land(), Fits::by(move |_| fits));
            (world.all[0].full[TREES], world.all[0].has[TREES]) = (100.0, 40.0);
            let left = world.left_as_it_loads(POS, Food::Trees, 0.0);
            assert_eq!(left, if by_water > 0.0 { 0.4 } else { 1.0 });
            world.load(POS, |_| false);
            see(&mut world, POS, 100.0);
            assert_eq!(world.food_of((0, true), TREES).1 > 0.0, by_water > 0.0);
            assert!(world.food_of((0, true), GRASS).1 > 0.0);
        }
    }

    /// Those that a player cuts leave no stump, so the ground bears fewer.
    #[test]
    fn only_trees_that_beavers_ate_are_missing_where_land_loads() {
        const TREES: usize = Food::Trees as usize;
        for (share, stand, bears, expected) in
            [(1.0, 10.0, 10.0, 1.0), (0.4, 10.0, 70.0, 50.0 / 170.0), (1.0, 40.0, 100.0, 0.7)]
        {
            let mut world = world(share, &[POS, BESIDE]);
            let trees = |n: f32| {
                let mut all = [0.0; FOOD];
                (all[TREES], all[Food::ShorePlants as usize]) = (most(TREES) * n / 100.0, 1.0);
                all
            };
            [POS, BESIDE]
                .iter()
                .for_each(|pos| world.read_chunk(*pos, trees(100.0 * share), woods(1.0), |_| trees(100.0)));
            world.read_chunk(POS, trees(stand), woods(bears / 100.0), |_| trees(bears));
            world.sum_up();
            let saved = world.shares_to_save(0)[TREES];
            assert!((saved - expected).abs() < 0.01, "{saved} rather than {expected}");
            let (full, has) = (world.all[0].full[TREES], world.all[0].has[TREES]);
            [POS, BESIDE].iter().for_each(|pos| world.unload(*pos, []));
            let [full, has] = [world.all[0].full[TREES] - full, world.all[0].has[TREES] - has];
            assert!((has / full - expected).abs() < 0.01, "{has} of {full}");
            assert!((full / most(TREES) - 1.0 - bears / 100.0).abs() < 0.01, "{full}");
        }
    }

    #[test]
    fn moss_that_was_eaten_can_grow_back_also_if_a_tree_is_felled_beside_it() {
        let mut world = world(1.0, &[POS]);
        let full = world.all[0].full[GRASS];
        let all = |part: f32| std::array::from_fn(|food| most(food) * part);
        world.read_chunk(POS, all(1.0), woods(1.0), |_| all(1.0));
        // Where it was, the ground bears none for now.
        world.read_chunk(POS, all(0.5), woods(0.9), |_| all(0.5));
        world.unload(POS, []);
        let [full, has] =
            [world.all[0].full[GRASS] - full, world.all[0].has[GRASS] - full].map(|kcal| kcal / most(GRASS));
        assert!((full - 1.0).abs() < 0.01 && (has - 0.5).abs() < 0.01, "{has} of {full}");
    }

    #[test]
    fn felled_trees_take_only_their_own_twigs_along_and_the_ground_isnt_looked_at_again() {
        const TWIGS: usize = Food::Twigs as usize;
        let mut world = world(1.0, &[POS]);
        let asked = std::cell::RefCell::new(Vec::new());
        let among = |bark: f32, trees| Woods { wooded: 1.0, bark, trees };
        for woods in [among(300.0, 1), among(300.0, 1), among(100.0, 2)] {
            world.read_chunk(POS, [1000.0; FOOD], woods, |of| {
                asked.borrow_mut().push(of);
                [1000.0; FOOD]
            });
        }
        assert_eq!(asked.take(), [Of::All, Of::Trees]);
        assert_eq!(world.sights[&index(POS.x, POS.z)].there(TWIGS), (800.0, 800.0));
    }

    #[test]
    fn trees_that_only_grew_bear_more() {
        const CONES: usize = Food::Cones as usize;
        let mut world = world(1.0, &[]);
        let full = world.all[0].full[CONES];
        world.load(POS, |_| false);
        let all = |part: f32| std::array::from_fn(|food| most(food) * part);
        for (trees, part) in [(1, 0.0), (2, 1.0)] {
            world.read_chunk(POS, all(part), Woods { wooded: 1.0, bark: 0.0, trees }, |_| all(part));
        }
        world.unload(POS, []);
        assert!((world.all[0].full[CONES] / full - 1.0).abs() < 1e-3);
    }

    #[test]
    fn food_on_trees_goes_and_comes_with_them_and_doesnt_grow_back_without() {
        const CONES: usize = Food::Cones as usize;
        const NUTS: usize = Food::Nuts as usize;
        let all = |part: f32| std::array::from_fn(|food| most(food) * part);
        let mut world = world(0.7, &[]);
        let rest = world.all[0].full.map(|full| full * (1.0 - 1.0 / (SIDE * SIDE) as f32));
        for (wooded, stands) in [(1.0, 0.7), (0.5, 0.35), (0.0, 0.0), (1.0, 1.0)] {
            world.load(POS, |_| false);
            // They're as they were when someone left.
            let (was, stood) =
                world.fits.known(index(POS.x, POS.z)).map_or((1.0, 0.7), |fits| (fits[CONES], fits[CONES]));
            world.read_chunk(POS, all(stood), woods(was), |_| all(was));
            world.read_chunk(POS, all(stands), woods(wooded), |_| all(wooded));
            world.unload(POS, []);
            for food in [CONES, NUTS] {
                let here = (world.all[0].full[food] - rest[food]) / most(food);
                assert!((here - wooded).abs() < 0.01, "{wooded}: {here}");
            }
            assert!(world.all[0].has.iter().zip(world.all[0].full).all(|(has, full)| *has <= full * 1.001));
        }
    }

    #[test]
    fn nobody_finds_food_of_trees_where_none_are_left() {
        let mut world = world(1.0, &[POS]);
        for (wooded, finds) in [(1.0, 1.0), (0.0, 0.0)] {
            world.read_chunk(POS, [0.0; FOOD], woods(wooded), |_| [0.0; FOOD]);
            for food in [Food::Buds, Food::Nuts, Food::Acorns, Food::Caterpillars] {
                assert_eq!((world.left(POS, food), world.eaten(POS, food, 1.0)), (Some(finds), finds), "{food:?}");
            }
        }
    }

    #[test]
    fn whats_left_in_a_chunk_is_what_stands_there_or_its_share_of_the_numbers() {
        let mut world = world(0.5, &[POS, BESIDE]);
        let left = |world: &Regions, pos: ChunkPos| world.left_in(index(pos.x, pos.z))(Food::Grass) / most(GRASS);
        let there = ChunkPos::new(SIDE - 1, 0);
        assert!([POS, there].iter().all(|pos| (left(&world, *pos) - 0.5).abs() < 1e-3), "nobody looked yet");
        see(&mut world, POS, 20.0);
        see(&mut world, BESIDE, 90.0);
        assert!(
            [(POS, 0.2), (BESIDE, 0.9), (there, 0.5)].iter().all(|(pos, is)| (left(&world, *pos) - is).abs() < 1e-3)
        );
    }

    #[test]
    fn only_what_was_eaten_while_it_wasnt_loaded_is_gone_as_a_chunk_loads() {
        let mut world = world(0.7, &[POS]);
        see(&mut world, POS, 10.0);
        world.load(BESIDE, |_| false);
        let left = |pos| world.left_as_it_loads(pos, Food::Grass, 0.0);
        let there = ChunkPos::new(SIDE - 1, 0);
        assert!([BESIDE, there].iter().all(|pos| (left(*pos) - 0.7).abs() < 1e-3), "not what's eaten beside it");
        assert_eq!(left(POS), 1.0, "it's gone already");
    }

    #[test]
    fn herds_go_by_real_animals_too() {
        let mut world = world(1.0, &[POS]);
        let at = super::super::herds::middle(index(POS.x, POS.z));
        let good = |world: &Regions| world.whole(0).good(DEER, false);
        let before = good(&world);
        world.read_animals([(Kind::Wolf, at, 1.0), (Kind::Wolf, at, 1.0), (Kind::Hare, at, 0.5)].into_iter());
        assert!(good(&world) < before && world.whole(0).count(HARE) == 0.5);
    }

    /// What stands on new land is about what its ground bears, wherever that is, or it would look as if it was eaten bare.
    #[test]
    fn new_land_is_read_as_full() {
        let mut world = crate::made::world(1, 4);
        world.prepare(0, 0);
        let chunks: &ChunkManager = &world.chunks;
        let (mut stands, mut borne) = ([0.0; FOOD], [0.0; FOOD]);
        for (pos, chunk) in chunks.loaded().map(|pos| (*pos, &chunks[pos])) {
            let add = |all: &mut Foods, some: Foods| all.iter_mut().zip(some).for_each(|(all, some)| *all += some);
            let most = world.borne_in(pos, chunk);
            let some = world.standing_in(pos, chunk);
            add(&mut stands, std::array::from_fn(|food| some[food].min(most[food])));
            add(&mut borne, most);
        }
        let shares = seen().filter(|food| borne[*food] > 0.0).map(|food| (Food::ALL[food], stands[food] / borne[food]));
        let shares: Vec<_> = shares.collect();
        assert!(shares.len() > 1 && shares.iter().all(|(_, share)| *share > 0.6), "{shares:?}");
    }

    /// How much of what the ground bears stands on new land all over a real world, and what looking at it takes:
    /// `cargo test --release report_reading -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_reading() {
        let mut sim = crate::Sim::new(1, 5);
        sim.time = 22.0 * crate::DAY;
        let mut random = crate::noise::Random(77);
        let (mut all, mut took) = ([[0.0; FOOD]; 3], [0.0; 3]);
        let mut chunks = 0;
        for _ in 0..100 {
            let [x, z] = [0, 1].map(|_| random.next() * crate::torus::AROUND as f32);
            (sim.player.pos.x, sim.player.pos.z) = (x.into(), z.into());
            for _ in 0..3 {
                sim.stream();
                while !sim.world.is_settled() {
                    sim.stream();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            let mut here = [[0.0; FOOD]; 2];
            for pos in ChunkPos::containing(sim.player.pos).within(3) {
                let chunk = &sim.world.chunks[&pos];
                chunks += 1;
                for i in 0..2 {
                    let start = std::time::Instant::now();
                    let some = if i == 0 { sim.world.standing_in(pos, chunk) } else { sim.world.borne_in(pos, chunk) };
                    took[i] += start.elapsed().as_secs_f64() * 1e6;
                    for (sum, some) in here[i].iter_mut().zip(some) {
                        *sum += some;
                    }
                }
            }
            let shares = seen().map(|f| format!("{:?} {:.0}/{:.0}", Food::ALL[f], here[0][f], here[1][f]));
            println!("{x:>7.0} {z:>7.0} {}", shares.collect::<Vec<_>>().join("  "));
            let start = std::time::Instant::now();
            let mut new = [0.0; FOOD];
            for pos in ChunkPos::containing(sim.player.pos).within(3) {
                for (x, z) in pos.columns().filter(|(x, z)| x % 4 == 0 && z % 4 == 0) {
                    let some = crate::forage::borne_on_new_land(1, x, z).unwrap_or_default();
                    new.iter_mut().zip(some).for_each(|(sum, some)| *sum += some * 16.0);
                }
            }
            all[2].iter_mut().zip(new).for_each(|(sum, some)| *sum += some);
            took[2] += start.elapsed().as_secs_f64() * 1e6;
            println!("  guess {}", seen().map(|f| format!("{:.0}", new[f])).collect::<Vec<_>>().join("  "));
            (0..2).for_each(|i| (0..FOOD).for_each(|f| all[i][f] += here[i][f]));
        }
        seen().for_each(|f| println!("{:?}: {:.2} of what the ground bears", Food::ALL[f], all[0][f] / all[1][f]));
        seen().for_each(|f| println!("{:?}: guess {:.2}", Food::ALL[f], all[2][f] / all[1][f]));
        println!("{:.1} us a guess", took[2] / f64::from(chunks) / 16.0);
        println!(
            "{:.1} us to see what stands in a chunk, {:.1} us for what it bears",
            took[0] / f64::from(chunks),
            took[1] / f64::from(chunks)
        );
    }
}
