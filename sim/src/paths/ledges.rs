//! Animals hop down onto ledges that they can't get back up from. One that's hungry there looks for food everywhere that it
//! can walk to, and if there's none, it jumps off by the lowest drop, also if that kills it.

use super::{Aim, Gait, Ground, MOST, MOST_AROUND, Reach, center, fits};
use crate::animals::{Animal, FINDS_NOTHING};
use crate::forage::{FINDS, FINDS_UP};
use crate::overland::ShutIn;
use crate::places::PlaceSet;
use crate::{FLAT_SIDES, Point, Setting, TICK_RATE, World};
use glam::{IVec3, Vec3};

/// How well fed one is that stays on its ledge. Below that, they eat all that they can, also bark.
const STAYS: f32 = 0.6;
/// After how many ticks it gives up on getting somewhere there. That's time for over 300 blocks.
const GIVES_UP: u32 = 5 * 60 * TICK_RATE as u32;

/// Whether one that looked for food from some points has looked at a cell.
fn is_searched(from: &[Point], p: IVec3) -> bool {
    from.iter().map(|from| center(p) - *from).any(|to| to.with_y(0.0).length() < FINDS && to.y.abs() < FINDS_UP)
}

impl Reach {
    /// All that an animal can walk to, if it can't walk away from there, and how much it looked at to tell. If that's a lot
    /// of land, it isn't stuck.
    fn ledge(world: &World, gait: &Gait, animal: &Animal) -> (Option<Self>, usize) {
        let ground = Ground::new(world, gait);
        let Some(start) = ground.start(animal.pos, animal.size().0) else { return (None, 0) };
        let Some(area) = ground.treads.area(start) else { return (None, 0) };
        // By areas first: that's quick where the land goes on, as it mostly does.
        let ShutIn { shut, looked, .. } = world.shut_in(gait, std::iter::once(area), (MOST_AROUND, MOST_AROUND));
        if !shut.contains(&area) {
            return (None, looked);
        }
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.steps(from, &none, None, go);
        let reach = Self::spread(gait, (animal.pos, start), (None, 0), |_| false, MOST, steps);
        let looked = looked + reach.looked;
        (Some(reach).filter(|r| r.knows), looked)
    }

    /// The lowest drop from here to where it can't walk, and the nearest of those: from which cell, and to which.
    fn lowest_drop(&self, world: &World, gait: &Gait) -> Option<(IVec3, IVec3)> {
        let ground = Ground::new(world, gait);
        let mut lowest = None;
        for &from in &self.seen {
            let Some(here) = ground.treads.at(from) else { continue };
            for beside in FLAT_SIDES.map(|side| from + side) {
                for spot in ground.treads.column(beside.x, beside.z) {
                    let (to, falls) = (beside.with_y(spot.y()), -here.rise(*spot));
                    let is_off = falls > 0.0 && fits(here.clearance(*spot), gait.tall) && !self.nodes.contains_key(&to);
                    if is_off && ground.cost(to).is_some() && lowest.is_none_or(|(least, _)| falls < least) {
                        lowest = Some((falls, (from, to)));
                    }
                }
            }
        }
        lowest.map(|l| l.1)
    }
}

impl Setting {
    /// An animal found no food where it is. If it's hungry, and can't walk away from this land, it sets off to look on the
    /// rest of it, or jumps off once it has looked everywhere.
    pub(crate) fn look_off_ledge(&self, animal: &mut Animal) {
        if animal.food >= STAYS || animal.pull.is_some() || animal.is_in_the_air() {
            return;
        }
        let (world, gait) = (&self.world, animal.gait());
        let (ledge, looked) = Reach::ledge(world, &gait, animal);
        self.animals.looks.set(self.animals.looks.get() + looked);
        let Some(ledge) = ledge else { return animal.searched.clear() };
        let route = |to| ledge.route(world, &gait, Aim::Ledge, to, self.ticks + GIVES_UP);
        animal.searched.push(animal.pos);
        if let Some(next) = ledge.seen.iter().copied().find(|p| !is_searched(&animal.searched, *p)) {
            animal.route = Some(route(next));
            // Also if it doesn't get right there, or it would try forever.
            animal.searched.push(center(next));
            return;
        }
        animal.searched.clear();
        if let Some((from, to)) = ledge.lowest_drop(world, &gait) {
            let mut off = route(from);
            off.points.push(to);
            // Or it would count as there while it's still on the edge, over deep snow.
            off.goal = Some(to);
            animal.route = Some(off);
        }
    }

    /// An animal goes on around the ledge that it's stuck on, or off that, if it is: how it moves.
    pub(crate) fn leave_ledge(&self, animal: &mut Animal) -> Option<Vec3> {
        // Someone may have fed it since.
        let is_off = animal.food < STAYS && animal.pull.is_none();
        let goes_on = is_off && animal.is_on_time(Aim::Ledge, self.ticks, GIVES_UP);
        if !goes_on {
            // Or it would stroll on along that.
            animal.route.take_if(|r| r.aim == Aim::Ledge);
        }
        goes_on.then(|| animal.walk(&self.world, animal.strolls(&self.world)))
    }

    /// The same for one that finds nothing to eat right now, but doesn't look for that with `find_meal`: now and then, it finds
    /// out whether it's stuck.
    pub(crate) fn hunts_in_vain(&self, animal: &mut Animal) -> Option<Vec3> {
        let is_off = animal.is_under_way(Aim::Ledge);
        let looks = &mut animal.looked[Aim::Meal as usize];
        if !is_off && self.ticks >= *looks && !self.have_looked_enough() {
            *looks = self.ticks + ((1.0 + animal.habit) * FINDS_NOTHING) as u32;
            self.look_off_ledge(animal);
        }
        self.leave_ledge(animal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sim;
    use crate::animals::{Doing, Kind};
    use crate::food::{Batch, Stored};
    use crate::{Block, ChunkPos, Item, made};
    use std::ops::RangeInclusive;

    /// A floor of stone in the sky, so many blocks to each side of the cell that's returned. Nothing grows there.
    fn floor(half: i32) -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        sim.world.prepare(0, 0);
        let middle = IVec3::new(0, made::GROUND + 40, 0);
        lay(&mut sim, middle, (-half..=half, -half..=half));
        (sim, middle)
    }

    /// Lay stone for cells to stand in, by how far they are from one.
    fn lay(sim: &mut Sim, at: IVec3, (xs, zs): (RangeInclusive<i32>, RangeInclusive<i32>)) {
        let all = xs.flat_map(|x| zs.clone().map(move |z| at + IVec3::new(x, -1, z)));
        all.for_each(|p| sim.world.put(p, Block::Stone));
    }

    fn hungry(kind: Kind, at: IVec3) -> Animal {
        let mut animal = Animal::at(kind, center(at));
        animal.food = 0.4;
        animal
    }

    /// Where it's off to, once it found nothing to eat, from the middle.
    fn sets_off(sim: &Sim, animal: &mut Animal, middle: IVec3) -> Option<IVec3> {
        animal.route = None;
        sim.look_off_ledge(animal);
        animal.route.as_ref().and_then(|r| r.end()).map(|to| crate::torus::off(to, middle))
    }

    #[test]
    fn a_hungry_one_that_is_stuck_takes_the_lowest_drop_also_if_that_kills_it() {
        let (mut sim, middle) = floor(2);
        lay(&mut sim, middle - IVec3::Y * 19, (-6..=-3, -2..=2));
        lay(&mut sim, middle - IVec3::Y * 16, (3..=6, -2..=2));
        for kind in [Kind::Hare, Kind::Deer, Kind::Wolf] {
            let mut animal = hungry(kind, middle - IVec3::X);
            let to = sets_off(&sim, &mut animal, middle).expect("it's stuck");
            assert_eq!((to.x, to.y), (3, -16), "{kind:?}");
            assert!(sim.leave_ledge(&mut animal).is_some());
            animal.food = 0.7;
            assert!(sim.leave_ledge(&mut animal).is_none() && animal.route.is_none(), "it was fed on its way");
            assert_eq!(sets_off(&sim, &mut animal, middle), None, "a fed one may stay");
        }
    }

    #[test]
    fn one_that_can_walk_away_is_not_stuck() {
        let (mut sim, middle) = floor(2);
        let ground = IVec3::new(8, made::GROUND + 1, 8);
        assert_eq!(sets_off(&sim, &mut hungry(Kind::Hare, ground), middle), None, "flat land goes on");
        // Stairs of three blocks each, all the way down.
        (1..=13).for_each(|i| lay(&mut sim, middle - IVec3::Y * (3 * i), (2 + i..=2 + i, 0..=0)));
        assert_eq!(sets_off(&sim, &mut hungry(Kind::Hare, middle), middle), None);
    }

    #[test]
    fn it_looks_everywhere_on_the_ledge_first() {
        let (sim, middle) = floor(12);
        let mut hare = hungry(Kind::Hare, middle);
        let looks = (0..30).find(|_| match sets_off(&sim, &mut hare, middle) {
            Some(to) if to.y == 0 => {
                hare.pos = center(middle + to);
                false
            }
            off => off.is_some(),
        });
        assert!(looks.is_some_and(|looks| looks >= 4), "{looks:?}");
    }

    #[test]
    fn a_hungry_animal_gets_off_a_ledge_by_itself() {
        let mut stuck = Vec::new();
        let kinds = [Kind::Hare, Kind::Wolf, Kind::Deer, Kind::Moose, Kind::Bear];
        for (kind, snow) in kinds.into_iter().flat_map(|kind| [(kind, 0), (kind, 2)]) {
            let (mut sim, middle) = floor(1);
            lay(&mut sim, middle - IVec3::Y * 6, (-8..=8, -8..=8));
            let below = (-8..=8).flat_map(|x| (-8..=8).map(move |z| middle + IVec3::new(x, -6, z)));
            below.for_each(|p| (0..snow).for_each(|y| sim.world.put(p + IVec3::Y * y, Block::Snow)));
            let mut animal = hungry(kind, middle);
            let gets_off = (0..15 * TICK_RATE as u32).any(|_| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                if kind == Kind::Wolf {
                    sim.turn().tick_wolf(&mut animal, &[], &[], &[], &[]);
                } else {
                    sim.turn().tick_prey(&mut animal, &[]);
                }
                animal.pos.y < middle.y as f32 - 3.0
            });
            stuck.extend((!gets_off).then_some((kind, snow, animal.pos - center(middle), animal.doing)));
        }
        assert!(stuck.is_empty(), "{stuck:?}");
    }

    #[test]
    fn a_wolf_that_would_not_hunt_stays_on_a_ledge_also_if_it_was_on_its_way_off() {
        for was_hungry in [false, true] {
            let (mut sim, middle) = floor(1);
            lay(&mut sim, middle - IVec3::Y * 6, (-8..=8, -8..=8));
            let mut wolf = hungry(Kind::Wolf, middle);
            let mut tick = |wolf: &mut Animal| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                sim.turn().tick_wolf(wolf, &[], &[], &[], &[]);
            };
            if was_hungry {
                let is_off = |wolf: &Animal| wolf.route.as_ref().is_some_and(|r| r.aim == Aim::Ledge);
                assert!((0..TICK_RATE as u32).any(|_| {
                    tick(&mut wolf);
                    is_off(&wolf)
                }));
            }
            wolf.food = 0.55;
            (0..15 * TICK_RATE as u32).for_each(|_| tick(&mut wolf));
            assert!(wolf.pos.y > middle.y as f32 - 1.0, "{was_hungry}");
        }
    }

    #[test]
    fn a_tame_one_with_hay_stays_though_it_does_not_get_to_what_grows_nearer() {
        let (mut sim, middle) = floor(6);
        let (shrub, hay) = (middle + IVec3::X * 3, middle - IVec3::X * 4);
        sim.world.set(shrub, Block::Shrub);
        let around = crate::paths::columns(FLAT_SIDES.map(|side| shrub + side), 0, 2);
        around.into_iter().for_each(|p| sim.world.set(p, Block::Stone));
        sim.world.find_plants(ChunkPos::of_block(shrub.x, shrub.z));
        sim.world.set(hay, Block::Crate);
        let mut stored = Stored::new(Item::Fiber);
        stored.pile.add(Batch { rot: 0.0, count: 60 });
        sim.crates.insert(hay, stored);
        let mut deer = hungry(Kind::Deer, middle);
        deer.life.tame = true;
        for _ in 0..15 * TICK_RATE as u32 {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.turn().tick_prey(&mut deer, &[]);
            assert!(deer.route.as_ref().is_none_or(|r| r.aim != Aim::Ledge), "it sets off");
        }
        assert!(sim.crates[&hay].pile.count() < 60);
    }

    #[test]
    fn it_goes_on_around_the_ledge_from_where_it_found_nothing() {
        let (mut sim, middle) = floor(12);
        let mut hare = hungry(Kind::Hare, middle);
        assert!(sets_off(&sim, &mut hare, middle).is_some());
        let first = hare.route.as_ref().and_then(|r| r.end()).expect("it has a way");
        // It just got there.
        (hare.pos, hare.route.as_mut().expect("it has a way").until) = (center(first), sim.ticks);
        hare.doing = Some(Doing::LeavesLedge);
        sim.ticks += 1;
        hare.did_at = sim.ticks;
        sim.animals.looks.set(0);
        sim.turn().tick_prey(&mut hare, &[]);
        let next = hare.route.as_ref().filter(|r| r.aim == Aim::Ledge).and_then(|r| r.end());
        assert!(next.is_some_and(|next| next != first), "{:?} {next:?}", hare.doing);
        assert_eq!(hare.doing, Some(Doing::LeavesLedge));
    }
}
