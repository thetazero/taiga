//! How real animals fare by the same rules as numbers: how many are born, and who goes to a better region. For
//! that, those in a region that are real and those that are numbers count alike.

use super::herds::{is_in_herds, middle};
use super::kinds::{BAT, FOOD, Food, KINDS};
use super::real::{number, swims};
use super::{Region, Regions, SIDE, STEP, index, most};
use crate::Flat;
use crate::animals::Kind;
use crate::chunk::{ChunkPos, SIZE};
use crate::hash::HashMap;

/// How far off a region beside one's own is looked for, in chunks.
const FAR: i32 = 2 * SIDE;
/// How near one is to the middle of the chunk that it wanders off to, at most, in blocks.
const NEXT: f32 = 2.0 * SIZE as f32;

/// How good some regions are for each kind, and how much more of them there'd be in a day for each there is.
#[derive(Default)]
pub struct Fares(HashMap<usize, Fare>);

struct Fare {
    good: [f32; KINDS.len()],
    feeds: [f32; KINDS.len()],
}

impl Regions {
    /// How those in regions with real animals fare, and in those beside them. Each is told by its kind, where it is, and how
    /// much of a grown one it is.
    pub fn fares(&self, real: impl Iterator<Item = (Kind, Flat, f32)>) -> Fares {
        let mut here: HashMap<usize, [f32; KINDS.len()]> = HashMap::default();
        for (kind, at, grown) in real {
            if let Some((kind, region)) = number(kind).and_then(|k| Some((k, self.region_here(k, at)?))) {
                here.entry(region).or_insert([0.0; KINDS.len()])[kind] += grown;
            }
        }
        let beside =
            |i: &usize| [&self.all[*i].beside, &self.all[*i].around].into_iter().flatten().map(|b| b.0 as usize);
        let mut all: Vec<usize> = here.keys().flat_map(|i| beside(i).chain([*i])).collect();
        all.sort_unstable();
        all.dedup();
        let fare = |i: usize| {
            let region = self.whole(i, &here);
            let of = |rate: fn(&Region, usize) -> f32| {
                std::array::from_fn(|k| if region.suits(k) { rate(&region, k) } else { 0.0 })
            };
            (i, Fare { good: of(Region::good), feeds: of(Region::feeds) })
        };
        Fares(all.into_iter().map(fare).collect())
    }

    /// A region as if all in it were numbers.
    fn whole(&self, i: usize, real: &HashMap<usize, [f32; KINDS.len()]>) -> Region {
        let count = |i: usize, k: usize| self.all[i].count(k) + real.get(&i).map_or(0.0, |real| real[k]);
        let mut region = self.all[i].clone();
        region.real = 0;
        let waters = region.waters.iter().map(|&w| w as usize);
        let size = region.size as f32;
        let share = size / (size + waters.clone().map(|w| self.all[w].size as f32).sum::<f32>());
        for k in 0..KINDS.len() {
            region.has[FOOD + k] = match region.suits(k) {
                true => count(i, k),
                // As in `fish_from_land`.
                false if swims(k) => share * waters.clone().map(|w| count(w, k)).sum::<f32>(),
                false => 0.0,
            };
        }
        region
    }

    /// How much more of a kind there'd be in a day where one is, for each there is: less than 0 if there's too little to eat.
    pub(crate) fn grows(&self, fares: &Fares, kind: Kind, at: Flat) -> Option<f32> {
        let kind = number(kind)?;
        let region = self.region_here(kind, at)?;
        Some(fares.0.get(&region).map_or_else(|| self.all[region].feeds(kind), |fare| fare.feeds[kind]))
    }

    /// Where one goes that leaves for a better region in a step, if it does: as many do as in `Region::leave`.
    pub(crate) fn sets_out(&mut self, fares: &Fares, kind: Kind, at: Flat) -> Option<Flat> {
        // Herds go together, and nothing walks from one cave to another.
        let kind = number(kind).filter(|k| !is_in_herds(*k) && *k < BAT)?;
        let from = self.region_here(kind, at)?;
        let mut left = self.random.next();
        let region = &self.all[from];
        let good = |i: usize| fares.0.get(&i).map_or(f32::NEG_INFINITY, |fare| fare.good[kind]);
        let share = |long: u32, to: usize| {
            KINDS[kind].flows * long as f32 / region.size as f32 * (good(to) - good(from)).max(0.0) * STEP
        };
        let to = region.ways(kind).iter().map(|b| (b.0 as usize, share(b.1, b.0 as usize)));
        let to = to.filter(|to| to.1 > 0.0).find(|to| {
            left -= to.1;
            left < 0.0
        })?;
        self.nearest_in(kind, to.0, at)
    }

    /// Whether one that's on its way still goes there: if it's still better than where it is, or if it's just about to get
    /// off loaded land. If those turned back, fewer would wander off than come, and loaded land would fill up.
    pub(crate) fn goes_on(&self, fares: &Fares, kind: Kind, at: Flat, to: Flat) -> bool {
        let there = ChunkPos::of_block(to.x.floor() as i32, to.z.floor() as i32);
        if at.distance(to) < NEXT && !self.is_real(there) {
            return true;
        }
        let region = |at: Flat| number(kind).and_then(|k| self.region_here(k, at).map(|region| (k, region)));
        let Some(((kind, from), (_, to))) = region(at).zip(region(to)) else { return false };
        let good = |i: usize| fares.0.get(&i).map(|fare| fare.good[kind]);
        from != to && good(from).zip(good(to)).is_some_and(|(from, to)| to > from)
    }

    /// The middle of the nearest chunk of a region that one can be in the middle of.
    fn nearest_in(&self, kind: usize, region: usize, at: Flat) -> Option<Flat> {
        let from = ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32);
        let all = (-FAR..=FAR).flat_map(|x| (-FAR..=FAR).map(move |z| (x, z)));
        let mut all: Vec<_> = all.map(|(x, z)| (x * x + z * z, index(from.x + x, from.z + z))).collect();
        all.sort_unstable();
        all.into_iter().map(|(_, i)| middle(i)).find(|at| self.region_here(kind, *at) == Some(region))
    }

    /// How much of a food there can be on all loaded land together, in kcal.
    pub(crate) fn full_here(&self, food: Food) -> f32 {
        let land = self.real.iter().filter(|&&i| self.region_of(false, (i, 0)).is_some());
        land.map(|&i| self.fits[i][food as usize] * most(food as usize)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::super::CHUNKS;
    use super::super::kinds::HARE;
    use super::*;
    use crate::ways::Ways;

    fn here() -> Flat {
        Flat::new(100.0, 100.0)
    }

    /// Good land, with so much of all food left where hares are, and all of it beside that.
    fn world(left: f32) -> Regions {
        let mut world = Regions::of(Ways::all_land(), vec![[1.0; FOOD]; (CHUNKS * CHUNKS) as usize]);
        let here = world.region_here(HARE, here()).unwrap();
        world.all[here].has[..FOOD].iter_mut().for_each(|food| *food *= left);
        world
    }

    fn hares(count: usize) -> impl Iterator<Item = (Kind, Flat, f32)> {
        std::iter::repeat_n((Kind::Hare, here(), 1.0), count)
    }

    #[test]
    fn real_ones_starve_where_the_food_is_gone_and_multiply_no_faster_than_numbers() {
        let grows = |left: f32| {
            let world = world(left);
            world.grows(&world.fares(hares(5)), Kind::Hare, here()).unwrap()
        };
        assert!((grows(1.0) - KINDS[HARE].grows).abs() < 1e-6 && (grows(0.0) + KINDS[HARE].dies).abs() < 1e-6);
    }

    #[test]
    fn real_ones_set_out_for_better_land_only() {
        let go = |left: f32| {
            let mut world = world(left);
            let fares = world.fares(hares(5));
            let to: Vec<_> = (0..20_000).filter_map(|_| world.sets_out(&fares, Kind::Hare, here())).collect();
            assert!(to.iter().all(|to| world.goes_on(&fares, Kind::Hare, here(), *to)));
            to.len()
        };
        assert_eq!(go(1.0), 0);
        assert!(go(0.0) > 20);
    }

    #[test]
    fn one_that_wanders_off_loaded_land_isnt_called_back() {
        let mut world = world(1.0);
        let fares = world.fares(hares(5));
        let next = Flat::new(here().x.raw() + SIZE as f32, here().z.raw());
        assert_eq!(world.region_here(HARE, here()), world.region_here(HARE, next), "it's no better there");
        assert!(world.goes_on(&fares, Kind::Hare, here(), next));
        // Once that's loaded too, it isn't the edge anymore.
        world.load(ChunkPos::of_block(next.x.floor() as i32, next.z.floor() as i32), |_| false);
        assert!(!world.goes_on(&fares, Kind::Hare, here(), next));
    }

    #[test]
    fn hunters_find_real_prey() {
        let world = world(1.0);
        let grows = |hares: usize| {
            let real = self::hares(hares).chain([(Kind::Wolf, here(), 1.0)]);
            world.grows(&world.fares(real), Kind::Wolf, here()).unwrap()
        };
        assert!(grows(0) < 0.0 && grows(1000) > 0.0);
    }
}
