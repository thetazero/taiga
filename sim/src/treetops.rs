//! Big trees on a slope are beside the ground farther up, so animals that walk get onto them, and in winter snow hides that.
//! From there they often can't get down on foot, and there's nothing to eat. So one that finds nothing digs its way down
//! through the leaves. One that's shut in by them lower down does too.

use crate::animals::{Animal, Kind};
use crate::paths::{Aim, DOWN, Through};
use crate::places::PlaceSet;
use crate::{Block, Sim, World};
use glam::{IVec3, Vec3};

/// How fast it goes, in blocks per second.
const CLIMBS_DOWN: f32 = 1.2;
/// How many ticks until one that can walk away looks again whether it's shut in.
const LOOKS_AGAIN: u32 = 10 * crate::TICK_RATE as u32;
/// How far around it the ground may be that it digs down to, in blocks.
const AROUND: i32 = 2;

impl Kind {
    /// Whether it gets down from a tree only by foot, or by digging.
    fn gets_stranded(self) -> bool {
        self.forages() && !self.flies() && !matches!(self, Kind::Squirrel | Kind::Chipmunk)
    }
}

impl World {
    /// Whether what's here is on the leaves of a tree, or in the snow on those, higher over the ground than one gets
    /// down at once.
    fn is_in_treetop(&self, feet: IVec3) -> bool {
        let holds = |p: &IVec3| self.at(*p).is_none_or(|b| b != Block::Air && !b.is_snow());
        let on = (0..=feet.y).map(|down| feet - IVec3::Y * down).find(holds);
        let on_leaves = on.is_some_and(|p| self.at(p).is_some_and(Block::is_leaves));
        on_leaves && self.ground(feet.x, feet.z).is_some_and(|ground| feet.y - ground - 1 > DOWN)
    }

    /// The cells right over the ground around here, also those in loose snow.
    fn ground_below(&self, feet: IVec3) -> PlaceSet<IVec3> {
        let around = (-AROUND..=AROUND).flat_map(|x| (-AROUND..=AROUND).map(move |z| feet + IVec3::new(x, 0, z)));
        let on_ground = around.filter_map(|p| Some(p.with_y(self.ground(p.x, p.z)? + 1)));
        let is_open = |p: &IVec3| self.at(*p).is_some_and(|b| !b.is_solid() && !b.is_water()) || self.is_loose_snow(*p);
        on_ground.filter(is_open).collect()
    }
}

impl Sim {
    /// Get down from a tree, if there's nothing to eat up there: how it moves.
    pub(crate) fn leave_treetop(&mut self, animal: &mut Animal) -> Option<Vec3> {
        if !animal.finds_nothing || !animal.kind.gets_stranded() {
            return None;
        }
        let feet = (animal.pos + Vec3::Y * 0.1).floor().as_ivec3();
        // Once it's on its way it goes on to the ground, and doesn't stay in the hole that it has begun, or on the edge.
        let is_high = |ground: i32| feet.y > ground + 1;
        let goes_on = animal.is_under_way(Aim::Ground) && self.world.ground(feet.x, feet.z).is_some_and(is_high);
        if !goes_on {
            if self.ticks < animal.looked[Aim::Ground as usize] || self.has_to_wait(animal) {
                return None;
            }
            if !self.world.is_in_treetop(feet) && !self.is_shut_in(animal) {
                animal.looked[Aim::Ground as usize] = self.ticks + LOOKS_AGAIN;
                return None;
            }
        }
        let goals = || self.world.ground_below(feet);
        if self.finds_way(animal, Aim::Ground, (Through::Soft, false), goals) != Some(true) {
            return None;
        }
        let end = animal.route.as_ref()?.end()?;
        self.work_along(animal, Aim::Ground, crate::paths::center(end), CLIMBS_DOWN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;
    use crate::paths::center;

    /// A field with a tree crown of this block 2 blocks over it, so high and with snow on it, and a deer on top that finds
    /// nothing to eat.
    fn on_crown(of: Block, high: i32) -> (Sim, Animal) {
        let mut sim = made::sim(1, 1);
        let foot = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
            (2..high).for_each(|y| sim.world.set(foot + IVec3::new(x, y, z), of));
            sim.world.set(foot + IVec3::new(x, high, z), Block::Snow3);
        }
        let mut deer = Animal::at(Kind::Deer, center(foot + IVec3::Y * high));
        deer.finds_nothing = true;
        (sim, deer)
    }

    /// Whether it gets down on the ground, unhurt, within a minute and a half.
    fn gets_down(sim: &mut Sim, deer: &mut Animal) -> bool {
        let health = deer.health;
        for _ in 0..90 * crate::TICK_RATE as u32 {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            let wanted = sim.leave_treetop(deer).unwrap_or_default();
            deer.step(&sim.world, wanted, deer.hops);
        }
        let ground = sim.world.ground(deer.pos.x.floor() as i32, deer.pos.z.floor() as i32).unwrap();
        deer.pos.y < (ground + 2) as f32 && deer.health == health
    }

    #[test]
    fn a_deer_that_finds_nothing_in_a_treetop_digs_its_way_down() {
        let (mut sim, mut deer) = on_crown(Block::SpruceLeaves, 9);
        assert!(gets_down(&mut sim, &mut deer), "{}", deer.pos);
    }

    #[test]
    fn it_gets_through_leaves_with_snow_in_between() {
        let (mut sim, mut deer) = on_crown(Block::SpruceLeaves, 9);
        let foot = deer.pos.floor().as_ivec3() - IVec3::Y * 9;
        for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
            [0, 1, 3, 4, 6, 7].into_iter().for_each(|y| sim.world.set(foot + IVec3::new(x, y, z), Block::Snow));
        }
        assert!(gets_down(&mut sim, &mut deer), "{}", deer.pos);
    }

    #[test]
    fn it_digs_its_way_out_of_low_branches_that_shut_it_in() {
        let (mut sim, mut deer) = on_crown(Block::SpruceLeaves, DOWN);
        assert!(sim.leave_treetop(&mut deer).is_none(), "it can walk away");
        deer.looked = Default::default();
        let feet = deer.pos.floor().as_ivec3();
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).filter(|at| *at != (0, 0)) {
            (0..3).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::SpruceLeaves));
        }
        assert!(gets_down(&mut sim, &mut deer), "{}", deer.pos);
    }

    #[test]
    fn it_stays_if_it_finds_something_or_isnt_on_leaves_or_high_up() {
        let leaves = |(mut sim, mut deer): (Sim, Animal), finds_nothing| {
            deer.finds_nothing = finds_nothing;
            sim.leave_treetop(&mut deer).is_some()
        };
        assert!(leaves(on_crown(Block::SpruceLeaves, 9), true));
        assert!(!leaves(on_crown(Block::SpruceLeaves, 9), false));
        assert!(!leaves(on_crown(Block::SpruceLeaves, DOWN - 1), true), "it can walk down");
        assert!(!leaves(on_crown(Block::Planks, 9), true), "nobody's roof is dug up");
    }
}
