//! Animals hop down where they can't get up again, and some of the land that they get to like that leads nowhere. One that's
//! hungry there looks for food everywhere that it can walk to, and if there's none, jumps off, by the lowest drop. If that
//! would kill it, it only does once it's starving.

use super::{Aim, Gait, Ground, MOST, MOST_AROUND, Reach, center, fits};
use crate::animals::{Animal, FINDS_NOTHING, RESTLESS};
use crate::ecology::HUNGRY;
use crate::places::PlaceSet;
use crate::vitals::{SAFE_FALL, fall_damage};
use crate::{FLAT_SIDES, Sim, TICK_RATE, World};
use glam::{IVec3, Vec3};

/// How fast one walks around a ledge, and off it.
const WALKS: f32 = 1.2;
/// After how many ticks it gives up on getting somewhere there. That's time for over 300 blocks.
const GIVES_UP: u32 = 5 * 60 * TICK_RATE as u32;

/// Whether one jumps down so many blocks, with this much food and health.
fn dares(falls: f32, food: f32, health: f32) -> bool {
    food < if fall_damage(falls) < health { HUNGRY } else { RESTLESS }
}

impl Reach {
    /// All that an animal can walk to, if it can't walk away from there, and how much it looked at to tell. It's `None` if
    /// there's a lot of land, or it goes on where nothing is loaded.
    fn ledge(world: &World, gait: &Gait, animal: &Animal) -> (Option<Self>, usize) {
        let ground = Ground::new(world, gait);
        let Some(start) = ground.start(animal.pos, animal.size().0) else { return (None, 0) };
        let Some(area) = ground.treads.area(start) else { return (None, 0) };
        // By areas first: that's quick where the land goes on, as it mostly does.
        let (shut, looked) = world.shut_in(gait, std::iter::once(area), MOST_AROUND);
        if !shut.contains(&area) {
            return (None, looked);
        }
        let none = PlaceSet::default();
        let steps = |from, go: &mut dyn FnMut(IVec3, u32)| ground.steps(from, &none, None, go);
        let reach = Self::spread(gait, (animal.pos, start), (None, 0), |_| false, MOST, steps);
        let looked = looked + reach.looked;
        (Some(reach).filter(|r| r.knows), looked)
    }

    /// The lowest drop from here to where it can't walk, and the nearest of those: how far, from which cell, and
    /// to which. It floats up in loose snow, and lands on that.
    fn lowest_drop(&self, world: &World, gait: &Gait, floats_deep: f32) -> Option<(f32, IVec3, IVec3)> {
        let ground = Ground::new(world, gait);
        let snow = |p: IVec3| world.snow_blocks_over(p - IVec3::Y);
        let mut lowest: Option<(f32, IVec3, IVec3)> = None;
        for &from in &self.seen {
            let Some(here) = ground.treads.at(from) else { continue };
            for beside in FLAT_SIDES.map(|side| from + side) {
                let below = ground.treads.column(beside.x, beside.z).iter().rev().find(|s| s.height() < here.height());
                let Some(spot) = below else { continue };
                let (to, falls) = (beside.with_y(spot.y()), -here.rise(*spot));
                let is_open = fits(here.clearance(*spot), gait.tall) && (gait.fits_flaps || !spot.is_flap());
                let is_off = falls > SAFE_FALL && !self.nodes.contains_key(&to);
                if !is_open || !is_off || ground.cost(to).is_none() {
                    continue;
                }
                let falls = falls + (snow(from) - floats_deep).max(0.0) - snow(to);
                if lowest.is_none_or(|l| falls < l.0) {
                    lowest = Some((falls, from, to));
                }
            }
        }
        lowest
    }
}

impl Sim {
    /// An animal looked for food where it is, and found none. If it's hungry, and can't walk away from this land, it sets off
    /// to look on the rest of it, or jumps off once it has looked everywhere. Returns whether it's to look again as soon as
    /// it's there.
    pub(crate) fn finds_itself_stuck(&self, animal: &mut Animal) -> bool {
        if animal.food >= HUNGRY || animal.pull.is_some() || animal.is_in_the_air() {
            return false;
        }
        let (world, gait) = (&self.world, animal.gait());
        let (ledge, looked) = Reach::ledge(world, &gait, animal);
        self.animals.looks.set(self.animals.looks.get() + looked);
        let Some(ledge) = ledge else {
            animal.searched.clear();
            return false;
        };
        let is_searched = |all: &[_], p: IVec3| all.iter().any(|from| world.finds_plants_at(*from, p));
        if !is_searched(&animal.searched, ledge.start) {
            animal.searched.push(animal.pos);
        }
        let until = self.ticks + GIVES_UP;
        let route = |to| ledge.route(world, &gait, Aim::Ledge, to, until);
        if let Some(next) = ledge.seen.iter().copied().find(|p| !is_searched(&animal.searched, *p)) {
            animal.route = Some(route(next));
            // Also if it doesn't get right there, or it would try forever.
            animal.searched.push(center(next));
            return true;
        }
        // If it stays, something may have grown by the next time.
        animal.searched.clear();
        if let Some((falls, from, to)) = ledge.lowest_drop(world, &gait, animal.floats_deep())
            && dares(falls, animal.food, animal.health)
        {
            let mut off = route(from);
            off.points.push(to);
            animal.route = Some(off);
        }
        false
    }

    /// An animal goes on with what it does about being stuck on a ledge, if it is: how it moves.
    pub(crate) fn leave_ledge(&self, animal: &mut Animal) -> Option<Vec3> {
        let goes_on = animal.pull.is_none() && animal.is_on_time(Aim::Ledge, self.ticks, GIVES_UP);
        goes_on.then(|| animal.walk(&self.world, WALKS))
    }

    /// Whether an animal is at the end of its way to somewhere on a ledge, where it looks for food before anything else.
    pub(crate) fn is_there_on_ledge(&self, animal: &Animal) -> bool {
        animal.pull.is_none() && animal.route.as_ref().is_some_and(|r| r.aim == Aim::Ledge && r.next().is_none())
    }

    /// What `leave_ledge` does, for one that finds no food right now, but doesn't look for plants: now and then, it finds out whether it's
    /// stuck.
    pub(crate) fn look_off_ledge(&self, animal: &mut Animal) -> Option<Vec3> {
        let goes_on = self.leave_ledge(animal);
        if goes_on.is_some() || self.ticks < animal.looked[Aim::Ledge as usize] || self.has_to_wait(animal) {
            return goes_on;
        }
        let looks_on = self.finds_itself_stuck(animal);
        let gives_up = self.ticks + ((1.0 + animal.habit) * FINDS_NOTHING) as u32;
        animal.looked[Aim::Ledge as usize] = if looks_on { 0 } else { gives_up };
        self.leave_ledge(animal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Block, made};
    use glam::Vec3Swizzles;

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
    fn lay(sim: &mut Sim, at: IVec3, (xs, zs): (std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>)) {
        let all = xs.flat_map(|x| zs.clone().map(move |z| at + IVec3::new(x, -1, z)));
        all.for_each(|p| sim.world.put(p, Block::Stone));
    }

    fn hungry(kind: Kind, at: IVec3) -> Animal {
        let mut animal = Animal::at(kind, center(at));
        animal.food = 0.5;
        animal
    }

    #[test]
    fn it_looks_for_food_where_it_gets_to_before_its_mother_calls_it_back() {
        let (mut sim, middle) = floor(12);
        let mut deer = hungry(Kind::Deer, middle);
        sim.finds_itself_stuck(&mut deer);
        let to = deer.route.as_ref().and_then(|r| r.end()).unwrap();
        deer.pos = center(to);
        assert!(sim.leave_ledge(&mut deer).is_some() && sim.is_there_on_ledge(&deer));
        deer.life.age = 0.0;
        deer.mother_at = Some(center(middle));
        deer.on_ground = true;
        sim.tick_prey(&mut deer, &[]);
        assert!(deer.finds_nothing && !deer.following, "it looked, and goes on to the next place");
        assert_ne!(deer.route.as_ref().and_then(|r| r.end()), Some(to));
    }

    /// Where it's off to, once it found nothing to eat.
    fn sets_off(sim: &Sim, animal: &mut Animal) -> Option<IVec3> {
        animal.route = None;
        sim.finds_itself_stuck(animal);
        animal.route.as_ref().and_then(|r| r.end())
    }

    #[test]
    fn one_that_is_stuck_jumps_off_by_the_lowest_drop_once_its_hungry() {
        let (mut sim, middle) = floor(2);
        // Two more floors below: one it would see first, and a higher one on the other side.
        lay(&mut sim, middle - IVec3::Y * 9, (-6..=-3, -2..=2));
        lay(&mut sim, middle - IVec3::Y * 6, (3..=6, -2..=2));
        for kind in [Kind::Hare, Kind::Deer, Kind::Wolf, Kind::Moose] {
            let mut animal = hungry(kind, middle - IVec3::X);
            animal.health = 20.0;
            let off = sets_off(&sim, &mut animal).expect("it's stuck");
            let off = crate::torus::off(off, middle);
            assert_eq!((off.x, off.y), (3, -6), "{kind:?}");
            animal.food = 0.8;
            assert_eq!(sets_off(&sim, &mut animal), None, "a fed one may stay");
        }
        // It gets to one of them by a step in between, and looks for food there first.
        lay(&mut sim, middle - IVec3::Y * 3, (3..=3, 0..=0));
        let next = sets_off(&sim, &mut hungry(Kind::Hare, middle)).expect("the lower floor leads nowhere either");
        assert!([3, 6].contains(&(middle.y - next.y)), "{next}");
    }

    #[test]
    fn it_only_takes_a_deadly_drop_once_its_starving() {
        let hare = Kind::Hare.health();
        assert!(dares(5.0, 0.7, hare) && !dares(5.0, 0.8, hare));
        assert!(!dares(9.0, 0.7, hare) && dares(9.0, 0.2, hare));
        assert!(dares(9.0, 0.7, Kind::Deer.health()));
    }

    #[test]
    fn it_minds_how_high_it_is_on_snow_and_stays_in_harness() {
        let (mut sim, middle) = floor(0);
        lay(&mut sim, middle - IVec3::Y * 5, (-3..=3, -3..=3));
        let mut hare = hungry(Kind::Hare, middle);
        assert!(sets_off(&sim, &mut hare).is_some() && sim.leave_ledge(&mut hare).is_some());
        hare.pull = Some(1.0);
        assert_eq!(sim.leave_ledge(&mut hare), None);
        hare.pull = None;
        (0..2).for_each(|y| sim.world.put(middle + IVec3::Y * y, Block::Snow));
        assert_eq!(sets_off(&sim, &mut hare), None, "it would fall farther");
        // Deep snow on one side, though the ground there is lower.
        lay(&mut sim, middle - IVec3::Y * 6, (1..=1, 0..=0));
        sim.world.put(middle + IVec3::new(1, -6, 0), Block::Snow);
        (-6..-2).for_each(|y| sim.world.put(middle + IVec3::new(1, y, 0), Block::Snow));
        assert_eq!(sets_off(&sim, &mut hare).map(|to| to.xz()), Some((middle + IVec3::X).xz()));
    }

    #[test]
    fn one_that_can_walk_away_is_not_stuck() {
        let (mut sim, middle) = floor(2);
        let ground = IVec3::new(8, made::GROUND + 1, 8);
        assert_eq!(sets_off(&sim, &mut hungry(Kind::Hare, ground)), None, "flat land goes on");
        // Stairs of three blocks each, all the way down.
        for i in 1..=13 {
            lay(&mut sim, middle - IVec3::Y * (3 * i), (2 + i..=2 + i, 0..=0));
        }
        assert_eq!(sets_off(&sim, &mut hungry(Kind::Hare, middle)), None);
    }

    #[test]
    fn it_looks_everywhere_on_the_ledge_first() {
        let (sim, middle) = floor(12);
        let mut hare = hungry(Kind::Hare, middle);
        let mut looks_around = |food| {
            hare.food = food;
            for looks in 0..30 {
                match sets_off(&sim, &mut hare) {
                    Some(to) if to.y == middle.y => hare.pos = center(to),
                    off => return (looks, off),
                }
            }
            panic!("it never ends");
        };
        let (looks, off) = looks_around(0.5);
        assert!(looks >= 8 && off.is_none(), "{looks}: it would die");
        let (looks, off) = looks_around(0.2);
        assert!(looks >= 8 && off.is_some(), "{looks}: something may have grown since");
        let (mut near, far) = (hungry(Kind::Hare, middle), middle + IVec3::X * 9);
        assert!(!sim.world.finds_plants_at(near.pos, far));
        near.pos = center(far);
        assert!(sim.world.finds_plants_at(near.pos, far));
    }

    #[test]
    fn a_hungry_animal_gets_off_a_ledge_by_itself() {
        for kind in [Kind::Deer, Kind::Wolf] {
            let (mut sim, middle) = floor(1);
            lay(&mut sim, middle - IVec3::Y * 6, (-8..=8, -8..=8));
            let mut animal = hungry(kind, middle);
            let gets_off = (0..10 * TICK_RATE as u32).any(|_| {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                if kind == Kind::Wolf {
                    sim.tick_wolf(&mut animal, false, &[], &[], &[], &[]);
                } else {
                    sim.tick_prey(&mut animal, &[]);
                }
                animal.on_ground && animal.pos.y < middle.y as f32 - 5.0
            });
            assert!(gets_off, "{kind:?} is at {}", animal.pos);
            assert!((1.5..2.5).contains(&(animal.fell - SAFE_FALL)), "{}", animal.fell);
        }
    }
}
