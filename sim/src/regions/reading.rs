//! How loaded land is read as if it were numbers, so that it can be compared with land that isn't loaded, and become numbers
//! again. All that compares the two goes through here.
//!
//! The real land is the truth: nothing here keeps count of what's eaten or grows on it. In each loaded chunk, the plants that
//! stand there now are looked at, and what its ground bears. If half of what it bears is there, that's half of the kcal that
//! the numbers have for such a chunk. What the ground bears is only looked at once, as the chunk loads. So where someone cuts
//! the trees down or digs up the bushes after that, there's less.
//!
//! A chunk takes its share of the food of its region along as it loads. As it unloads, that goes back, with what became of the
//! plants meanwhile. So going back and forth neither makes food nor loses any, however well the land and the numbers agreed.
//!
//! Food that isn't really there, like insects, has no plants to look at, so it's a number on loaded land too. How hungry
//! animals are isn't read.

use super::kinds::{FOOD, Food};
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

/// In what they feed.
#[derive(Clone)]
struct Plants {
    /// What the ground bore at first.
    borne: Foods,
    first: Foods,
    now: Foods,
}

impl Sight {
    /// How much there is of a food as it unloads, in kcal: what it took along, and what grew there or went since. That's just
    /// what it took where the ground bears none of it.
    pub fn gives_back(&self, food: usize) -> f32 {
        let of = |plants: &Plants| {
            let grew = (plants.now[food] - plants.first[food]) / plants.borne[food].max(f32::MIN_POSITIVE);
            if plants.borne[food] > 0.0 { grew * self.full[food] } else { 0.0 }
        };
        let grew = self.plants.as_ref().map_or(0.0, of);
        (self.taken[food] + grew).clamp(0.0, self.full[food].max(self.taken[food]))
    }
}

pub(super) fn seen() -> impl Iterator<Item = usize> {
    Food::ALL.into_iter().filter(|food| food.is_seen()).map(|food| food as usize)
}

impl Regions {
    /// Whether the plants of a loaded chunk were looked at already.
    pub(crate) fn is_read(&self, pos: ChunkPos) -> bool {
        self.sights.get(&index(pos.x, pos.z)).is_some_and(|sight| sight.plants.is_some())
    }

    /// This stands in a loaded chunk now, in what it feeds. `borne` is only asked for what the ground bears at first.
    pub(crate) fn read_chunk(&mut self, pos: ChunkPos, now: Foods, borne: impl FnOnce() -> Foods) {
        let Some(sight) = self.sights.get_mut(&index(pos.x, pos.z)) else { return };
        let borne = sight.plants.as_ref().map_or_else(borne, |plants| plants.borne);
        // Plants in excess aren't food for the numbers, or losing them would count as less food on land that's still full.
        let now = std::array::from_fn(|food| now[food].min(borne[food]));
        match &mut sight.plants {
            Some(plants) => plants.now = now,
            none => *none = Some(Plants { borne, first: now, now }),
        }
    }

    /// Once chunks were read: how much there is in the loaded part of each region. Chunks that weren't are like the others.
    pub(crate) fn sum_up(&mut self) {
        for here in self.loaded.values_mut() {
            (here.stands, here.borne, here.read) = Default::default();
        }
        for (&i, sight) in &self.sights {
            let Some(region) = self.region_of(false, (i, 0)) else { continue };
            let (Some(plants), Some(here)) = (&sight.plants, self.loaded.get_mut(&region)) else { continue };
            for food in seen() {
                here.stands[food] += plants.now[food];
                here.borne[food] += plants.borne[food];
                here.read[food] += sight.full[food];
            }
        }
        for here in self.loaded.values_mut() {
            // Where the ground bears none, there's none, whatever the numbers had.
            for food in seen().filter(|food| here.read[*food] > 0.0) {
                here.has[food] = here.full[food] * here.stands[food] / here.borne[food].max(f32::MIN_POSITIVE);
            }
        }
    }

    /// How many kcal of the numbers a plant is that feeds this much, in a loaded chunk, if that's known.
    pub(crate) fn plant_kcal(&self, pos: ChunkPos, food: Food, feeds: f32) -> Option<f32> {
        let here = self.loaded.get(&self.region_of(false, (index(pos.x, pos.z), 0))?)?;
        let (read, borne) = (here.read[food as usize], here.borne[food as usize]);
        (read > 0.0 && borne > 0.0).then(|| feeds * read / borne)
    }

    /// How much there is of a food on the land of a chunk, in kcal of the numbers: what really stands there if it's loaded, or
    /// else its share of what's left in its region.
    pub(super) fn left_in(&self, i: usize, food: Food) -> f32 {
        let pos = chunk(i);
        match self.sights.get(&i).and_then(|sight| sight.plants.as_ref()).filter(|_| food.is_seen()) {
            Some(plants) => self.plant_kcal(pos, food, plants.now[food as usize]).unwrap_or(0.0),
            None => self.fits[i][food as usize] * most(food as usize) * self.left(pos, food).unwrap_or(0.0),
        }
    }

    /// How much animals left of a food for a chunk that loads at a time, or is about to, 0 to 1. That's what they ate while it
    /// wasn't loaded, so if its plants were already looked at, it's all. What frost took is gone anyway once the chunk has
    /// caught up with the weather.
    pub(crate) fn left_as_it_loads(&self, pos: ChunkPos, food: Food, time: f64) -> f32 {
        let food_at = food as usize;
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

#[cfg(test)]
mod tests {
    use super::super::kinds::{DEER, HARE};
    use super::*;
    use crate::chunk_manager::ChunkManager;
    use crate::regions::GOOD_LAND;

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

    fn see(world: &mut Regions, pos: ChunkPos, stands: f32) {
        world.read_chunk(pos, [stands; FOOD], || [100.0; FOOD]);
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
        assert!((left(&world, POS) - 0.4).abs() < 1e-3, "the other is like it");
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
        assert!((gives(0.0) + 0.6).abs() < 0.01 && (gives(200.0) - 0.3).abs() < 0.01, "there's no more than all of it");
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
    fn theres_none_where_the_ground_bears_none_but_the_numbers_keep_theirs() {
        let mut world = world(0.7, &[POS]);
        let before = world.whole(0).has[GRASS];
        world.sum_up();
        assert!((left(&world, POS) - 0.7).abs() < 1e-3, "nobody looked yet");
        world.read_chunk(POS, [0.0; FOOD], || [0.0; FOOD]);
        world.sum_up();
        assert_eq!(left(&world, POS), 0.0);
        world.unload(POS, []);
        assert!((world.all[0].has[GRASS] / before - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_plant_is_worth_its_share_of_what_the_numbers_have() {
        let mut world = world(1.0, &[POS]);
        assert_eq!(world.plant_kcal(POS, Food::Grass, 1.0), None);
        see(&mut world, POS, 100.0);
        let full = world.loaded[&0].full[GRASS];
        assert!((world.plant_kcal(POS, Food::Grass, 25.0).unwrap() / full - 0.25).abs() < 1e-3);
    }

    #[test]
    fn whats_left_in_a_chunk_is_what_stands_there_or_its_share_of_the_numbers() {
        let mut world = world(0.5, &[POS, BESIDE]);
        let left = |world: &Regions, pos: ChunkPos| world.left_in(index(pos.x, pos.z), Food::Grass) / most(GRASS);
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
        let good = |world: &Regions| world.whole(0).good(DEER);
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
        let mut random = crate::animals::Random(77);
        let (mut all, mut took) = ([[0.0; FOOD]; 2], [0.0; 2]);
        let mut chunks = 0;
        for _ in 0..40 {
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
            (0..2).for_each(|i| (0..FOOD).for_each(|f| all[i][f] += here[i][f]));
        }
        seen().for_each(|f| println!("{:?}: {:.2} of what the ground bears", Food::ALL[f], all[0][f] / all[1][f]));
        println!(
            "{:.1} us to see what stands in a chunk, {:.1} us for what it bears",
            took[0] / f64::from(chunks),
            took[1] / f64::from(chunks)
        );
    }
}
