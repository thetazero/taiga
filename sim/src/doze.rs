//! While everyone sleeps, so do most animals, or a night would take as long as when they're up: those that no player could
//! tell it of stay where they are, and only live on in the long steps of `ecology`.
//!
//! Those that doze come first in `Entities::animals`. They're put aside for most ticks, so that nothing goes over them, and are
//! there again in each that has a `Job` that goes over all of them, and between ticks.

use crate::animals::{Animal, Kind};
use crate::players::Crowd;
use crate::ranks::Sorts;
use crate::{Entities, Sim, jobs};

/// Animals this close to a player who sleeps go on as always, in blocks.
const NEAR: f32 = 32.0;

impl Animal {
    /// Whether it stays where it is while everyone sleeps, if the nearest player is this far away.
    fn may_doze(&self, far: f32, time: f64) -> bool {
        // They may be out to get someone, or warm or cool what's around them.
        let is_wild =
            !self.life.is_kept() && !matches!(self.kind, Kind::IceDragon | Kind::FrostWalker | Kind::Skeleton);
        let is_busy = self.fear > 0.0 || self.flight.is_some();
        far > NEAR && is_wild && !is_busy && !self.is_dead() && !self.is_after_players(time)
    }

    /// Whether it dozes when it would be out to eat. Then it isn't to get hungry.
    pub(crate) fn misses_meals(&self, hour: f32) -> bool {
        self.dozes && !self.hibernating && !self.kind.sleeps(hour, self.habit)
    }
}

impl Entities {
    /// Find out which doze now, and put those first.
    fn settle_down(&mut self, sleepers: &Crowd, time: f64) {
        for animal in &mut self.animals {
            animal.dozes = animal.may_doze(sleepers.distance(animal.pos.xz()), time);
            if animal.dozes {
                animal.hold_still();
            }
        }
        // The others stay in order.
        self.animals.sort_by_rank(|a| !a.dozes);
    }

    /// Take out those that doze.
    fn put_aside(&mut self) {
        self.aside = self.animals.split_off(self.animals.partition_point(|a| a.dozes));
        self.animals.swap_all(&mut self.aside);
    }

    /// Whether some are missing in `animals` right now.
    pub(crate) fn are_aside(&self) -> bool {
        !self.aside.is_empty()
    }
}

impl Sim {
    /// Before a tick: put those aside that doze, if they aren't needed in this one.
    pub(crate) fn let_doze(&mut self) {
        if !self.all_sleep() {
            // They come first.
            self.entities.animals.iter_mut().take_while(|a| a.dozes).for_each(|a| a.dozes = false);
        } else if !jobs::need_all_animals(self.ticks) {
            self.entities.put_aside();
        }
    }

    /// After what's done with all animals, and before each does something.
    pub(crate) fn settle_animals(&mut self) {
        if !self.entities.are_aside() && self.all_sleep() && jobs::need_all_animals(self.ticks) {
            let sleepers = self.entities.me.whereabouts();
            self.entities.settle_down(&sleepers, self.around.time);
            self.entities.put_aside();
        }
    }

    /// After a tick, all are there.
    pub(crate) fn bring_back(&mut self) {
        let Entities { animals, aside, .. } = &mut self.entities;
        if !aside.is_empty() {
            animals.swap_all(aside);
            animals.extend(aside.drain(..));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, DAY, TICK_RATE, made};
    use glam::{IVec3, Vec3};

    fn made_with(kind: Kind, change: impl Fn(&mut Animal)) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        change(&mut animal);
        animal
    }

    const FAR: f32 = 100.0;
    const NIGHT: f64 = 0.95 * DAY;

    #[test]
    fn those_that_matter_to_a_sleeper_stay_awake() {
        let dozes = |kind, far, change: fn(&mut Animal)| made_with(kind, change).may_doze(far, NIGHT);
        assert!(dozes(Kind::Hare, FAR, |_| {}) && !dozes(Kind::Hare, NEAR / 2.0, |_| {}));
        assert!(!dozes(Kind::Hare, FAR, |a| a.fear = 1.0));
        assert!(!dozes(Kind::Hare, FAR, |a| a.health = 0.0));
        assert!(!dozes(Kind::Hare, FAR, |a| a.life.tame = true));
        assert!(!dozes(Kind::IceDragon, FAR, |_| {}));
        assert!(dozes(Kind::Wolf, FAR, |a| a.food = 0.9));
        assert!(dozes(Kind::Bear, FAR, |a| a.food = 0.3), "it sleeps at night");
        assert!(!dozes(Kind::Wolf, FAR, |a| a.food = 0.3), "hungry ones roam, and may find them");
    }

    #[test]
    fn only_those_that_would_be_out_to_eat_miss_meals() {
        let dozes = |kind| made_with(kind, |a| a.dozes = true);
        assert!(dozes(Kind::Wolf).misses_meals(1.0) && !dozes(Kind::Hare).misses_meals(1.0));
        assert!(!Animal::at(Kind::Wolf, Vec3::ZERO).misses_meals(1.0));
    }

    #[test]
    fn far_animals_stay_where_they_are_until_everyone_is_up() {
        let mut sim = made::sim(1, 4);
        sim.animals.spawning = false;
        while !sim.is_night() {
            sim.time += DAY / 24.0;
        }
        let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Z * 2;
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        sim.go_to_sleep(foot);
        for away in [6.0, 45.0] {
            let at = sim.world.place_to_stand(sim.entities.me.player.pos + Vec3::X * away).unwrap();
            sim.entities.animals.push(Animal::at(Kind::Hare, at));
        }
        let mut dozed = Vec::new();
        for _ in 0..TICK_RATE as u32 {
            let before: Vec<_> = sim.entities.animals.iter().filter(|a| a.dozes).map(|a| (a.id, a.pos)).collect();
            sim.heal();
            sim.pass();
            assert!(sim.all_sleep() && sim.entities.animals.len() == 2 && !sim.entities.are_aside());
            for (id, pos) in &before {
                assert!(sim.entities.animals.iter().any(|a| a.id == *id && a.pos == *pos));
            }
            dozed.push(before.len());
        }
        assert_eq!(dozed.last(), Some(&1));
        sim.entities.me.sleep = None;
        sim.pass();
        assert!(sim.entities.animals.iter().all(|a| !a.dozes));
    }
}
