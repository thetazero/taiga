//! How real animals fare by the same rules as numbers: how many are born, and who goes to a better region. The loaded part of
//! a region is one of its own for that: see `parts`.

use super::caves::{Doors, goes};
use super::herds::{is_in_herds, middle};
use super::kinds::{KINDS, Layer, layer_of};
use super::parts::{Borders, Part};
use super::real::number;
use super::{Region, Regions, SIDE, index, leaves};
use crate::Flat;
use crate::animals::Kind;
use crate::chunk::ChunkPos;
use crate::hash::HashMap;

/// How far off a region beside one's own is looked for, in chunks.
const FAR: i32 = 2 * SIDE;

/// How good some parts of regions are for each kind, and how much more of them there'd be in a day for each there is.
#[derive(Default)]
pub struct Fares {
    all: HashMap<Part, Fare>,
    pub(super) borders: Borders,
}

struct Fare {
    good: [f32; KINDS.len()],
    feeds: [f32; KINDS.len()],
}

impl Fares {
    /// How much better it is for a kind in one part than in another, if that's known.
    pub(super) fn better(&self, kind: usize, from: Part, to: Part) -> Option<f32> {
        Some(self.all.get(&to)?.good[kind] - self.all.get(&from)?.good[kind])
    }
}

impl Regions {
    /// How those on loaded land fare, as it was last read, and those in what's beside it.
    pub(crate) fn fares(&self) -> Fares {
        let beside =
            |i: &usize| [&self.all[*i].beside, &self.all[*i].around].into_iter().flatten().map(|b| b.0 as usize);
        let mut all: Vec<usize> = self.loaded.keys().flat_map(|i| beside(i).chain([*i])).collect();
        all.sort_unstable();
        all.dedup();
        let fare = |part: Part| {
            let region = self.part(part);
            let of = |rate: fn(&Region, usize, bool) -> f32| {
                std::array::from_fn(|k| if region.suits(k) { rate(&region, k, self.winter) } else { 0.0 })
            };
            (part, Fare { good: of(Region::good), feeds: of(Region::feeds) })
        };
        let parts = all.into_iter().flat_map(|i| [(i, false), (i, true)]).filter(|part| self.size_of(*part) > 0);
        Fares { all: parts.map(fare).collect(), borders: self.borders() }
    }

    /// The part of a region that one of a kind is in at a place.
    fn part_here(&self, kind: usize, at: Flat) -> Option<Part> {
        let pos = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        Some(self.part_at(self.region_here(kind, at)?, pos))
    }

    /// How much more of a kind there'd be in a day where one is, for each there is: less than 0 if there's too little to eat.
    pub(crate) fn grows(&self, fares: &Fares, kind: Kind, at: Flat) -> Option<f32> {
        let kind = number(kind)?;
        let part = self.part_here(kind, at)?;
        // Animals on land that just loaded aren't read yet, and it's like the rest of its region, if there's any.
        let like = if self.size_of((part.0, false)) > 0 { (part.0, false) } else { part };
        let new = || self.part(like).feeds(kind, self.winter);
        Some(fares.all.get(&part).map_or_else(new, |fare| fare.feeds[kind]))
    }

    /// Where one on loaded land goes that leaves for a better region in a step, if it does: as many do as in
    /// `Region::leave`. Those in caves only do at `dusk`.
    pub(crate) fn sets_out(&mut self, fares: &Fares, kind: Kind, at: Flat) -> Option<Flat> {
        // Herds go together, and those in caves by another rule.
        let kind = number(kind).filter(|k| !is_in_herds(*k) && layer_of(*k) != Layer::Caves)?;
        let from = self.part_here(kind, at).filter(|part| part.1)?;
        let (size, mut left) = (self.size_of(from), self.random.next());
        let ways = self.ways_from(&fares.borders, kind, from.0);
        let (to, _) = ways.into_iter().find(|(to, long)| {
            left -= leaves(kind, *long, size, fares.better(kind, from, *to).unwrap_or(0.0));
            left < 0.0
        })?;
        self.place_in(&fares.borders, kind, from.0, to, at)
    }

    /// Where one that's on its way goes from here on, if it's still better there. Something may be in its way, so it doesn't
    /// always go to the same place.
    pub(crate) fn goes_on(&mut self, fares: &Fares, kind: Kind, at: Flat, to: Flat) -> Option<Flat> {
        let kind = number(kind)?;
        let (from, there) = (self.part_here(kind, at)?, self.part_here(kind, to)?);
        fares.better(kind, from, there).filter(|better| *better > 0.0 && from != there)?;
        self.place_in(&fares.borders, kind, from.0, there, at)
    }

    /// The same for those in loaded caves at dusk, given where they are: as many of them go as in `caves::flow`.
    pub(crate) fn leave_caves(&mut self, all: &[(Kind, Flat)]) -> Vec<Option<Flat>> {
        let doors = Doors::of(&self.all);
        let mut ways: HashMap<(usize, Part), Vec<(Part, f32)>> = HashMap::default();
        let from = |world: &Self, (kind, at): &(Kind, Flat)| {
            let kind = number(*kind).filter(|k| layer_of(*k) == Layer::Caves)?;
            Some((kind, world.part_here(kind, *at).filter(|part| part.1)?))
        };
        for (kind, part) in all.iter().filter_map(|one| from(self, one)) {
            ways.entry((kind, part)).or_insert_with(|| {
                let to = self.caves_from(&doors, kind, part);
                let food = |part: Part, more: f32| self.part(part).food_for_each(kind, more, self.winter);
                let (here, count) = (food(part, 0.0), to.len());
                to.into_iter().map(|to| (to, goes(here, food(to, 1.0), count))).filter(|to| to.1 > 0.0).collect()
            });
        }
        let go = |one: &(Kind, Flat)| {
            let (kind, part) = from(self, one)?;
            let mut left = self.random.next();
            let (to, _) = ways[&(kind, part)].iter().find(|(_, share)| {
                left -= share;
                left < 0.0
            })?;
            self.door_of(kind, part.0, *to, one.1)
        };
        all.iter().map(go).collect()
    }

    /// Whether one that's going to another cave, or another part of its own, is there.
    pub(crate) fn is_in_cave(&self, at: Flat, to: Flat) -> bool {
        let part = |at: Flat| self.part_here(super::kinds::BEETLE, at);
        part(at).is_some() && part(at) == part(to)
    }

    /// The middle of the nearest chunk of a part that one can be in the middle of.
    pub(super) fn nearest_in(&self, kind: usize, part: Part, at: Flat) -> Option<Flat> {
        let from = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        let all = (-FAR..=FAR).flat_map(|x| (-FAR..=FAR).map(move |z| (x, z)));
        let mut all: Vec<_> = all.map(|(x, z)| (x * x + z * z, index(from.x + x, from.z + z))).collect();
        all.sort_unstable();
        all.into_iter().map(|(_, i)| middle(i)).find(|at| self.part_here(kind, *at) == Some(part))
    }
}

#[cfg(test)]
mod tests {
    use super::super::kinds::{FOOD, HARE};
    use super::super::real::Head;
    use super::*;
    use crate::regions::GOOD_LAND;

    fn here() -> Flat {
        Flat::new(100.0, 100.0)
    }

    /// Good land, of which some is loaded where hares are, with so much of all food left there, and all of it elsewhere.
    fn world(left: f32) -> Regions {
        let mut world = GOOD_LAND.clone();
        (0..10).for_each(|x| (0..10).for_each(|z| _ = world.load(ChunkPos { x, z }, |_| false)));
        let region = world.region_here(HARE, here()).unwrap();
        (0..FOOD).for_each(|food| world.set_share(region, food, left));
        world
    }

    fn hares(count: usize) -> impl Iterator<Item = (Kind, Flat, f32)> {
        std::iter::repeat_n((Kind::Hare, here(), 1.0), count)
    }

    #[test]
    fn real_ones_starve_where_the_food_is_gone_and_multiply_no_faster_than_numbers() {
        let grows = |left: f32| {
            let mut world = world(left);
            world.read_animals(hares(5));
            world.grows(&world.fares(), Kind::Hare, here()).unwrap()
        };
        assert!((grows(1.0) - KINDS[HARE].grows).abs() < 1e-6 && (grows(0.0) + KINDS[HARE].dies).abs() < 1e-6);
    }

    #[test]
    fn real_ones_set_out_for_better_land_only() {
        let go = |left: f32| {
            let mut world = world(left);
            world.read_animals(hares(5));
            let fares = world.fares();
            let to: Vec<_> = (0..20_000).filter_map(|_| world.sets_out(&fares, Kind::Hare, here())).collect();
            assert!(to.iter().all(|to| world.goes_on(&fares, Kind::Hare, here(), *to).is_some()));
            to.len()
        };
        assert_eq!(go(1.0), 0);
        assert!(go(0.0) > 20);
    }

    #[test]
    fn hunters_find_real_prey() {
        let mut world = world(1.0);
        let mut grows = |hares: usize| {
            world.read_animals(self::hares(hares).chain([(Kind::Wolf, here(), 1.0)]));
            world.grows(&world.fares(), Kind::Wolf, here()).unwrap()
        };
        assert!(grows(0) < 0.0 && grows(1000) > 0.0);
    }

    #[test]
    fn hunters_find_the_prey_of_their_region_on_land_that_just_loaded() {
        use super::super::kinds::{OWL, RAT};
        let mut world = GOOD_LAND.clone();
        world.all[0].set_count(RAT, 4000.0);
        world.load(ChunkPos { x: 6, z: 6 }, |_| true);
        let grows = world.grows(&Fares::default(), Kind::Owl, here()).unwrap();
        assert!(grows > -KINDS[OWL].dies, "{grows}");
    }

    /// How many hares walk off loaded land in a day, and how many come, with so much food left on it and elsewhere.
    fn cross(here_left: f32, there_left: f32) -> [usize; 2] {
        let mut world = world(here_left);
        world.all[0].has[..FOOD].iter_mut().for_each(|food| *food *= there_left);
        world.all[0].set_count(HARE, 600.0);
        world.read_animals(hares(200));
        let fares = world.fares();
        let mut count = [0; 2];
        for _ in 0..80 {
            let off: Vec<_> = (0..200).filter_map(|_| world.sets_out(&fares, Kind::Hare, here())).collect();
            assert!(off.iter().all(|to| !world.is_real(ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32))));
            let came: Vec<Head> = world.arrivals(&fares, false, |_, _| true);
            (count[0], count[1]) = (count[0] + off.len(), count[1] + came.len());
            // As many as before are there each time.
            world.all[0].set_count(HARE, 600.0);
        }
        count
    }

    #[test]
    fn they_only_cross_the_edge_of_loaded_land_to_where_its_better() {
        let [off, came] = cross(0.05, 0.6);
        assert!(off > 20 && came == 0, "it's eaten bare: {off} {came}");
        let [off, came] = cross(0.6, 0.05);
        assert!(off == 0 && came > 20, "there's more to eat: {off} {came}");
    }

    #[test]
    fn one_in_whose_way_something_is_tries_another_way_off() {
        let mut world = world(0.0);
        world.read_animals(hares(200));
        let fares = world.fares();
        let at = Flat::new(9.5 * 16.0, 5.5 * 16.0);
        let to = middle(index(10, 5));
        let tried = (0..40).map(|_| world.goes_on(&fares, Kind::Hare, at, to).unwrap());
        let mut tried: Vec<_> = tried.map(|to| (to.z.raw() / 16.0) as i32).collect();
        tried.sort_unstable();
        tried.dedup();
        assert_eq!(tried, [4, 5, 6]);
    }
}
