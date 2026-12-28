//! While everyone sleeps, so do most animals, or a night would take as long as when they're up: those that no player could
//! tell it of stay where they are, and only live on in the long steps of `ecology`.
//!
//! Those that doze come first in `Animals::all`. They're put aside for most ticks, so that nothing goes over them, and are
//! there again in each that's a multiple of `ROUND` or has a `Job` that goes over all of them, and between ticks.

use crate::animals::{Animal, Animals, DECIDES, Kind};
use crate::ecology::wants_player;
use crate::players::Crowd;
use crate::{Sim, TICK_RATE, jobs};

/// How many ticks there are at most from one in which all animals are there to the next.
pub(crate) const ROUND: u32 = TICK_RATE as u32 / 2;
// Animals that are put aside are gone from what others know of them in that same tick: see `Sim::looks_again`.
const _: () = assert!(ROUND.is_multiple_of(DECIDES));
/// Animals this close to a player who sleeps go on as always, in blocks.
const NEAR: f32 = 32.0;

/// Whether those that doze are there in this tick, too.
fn are_all_there(tick: u32) -> bool {
    tick.is_multiple_of(ROUND) || jobs::need_all_animals(tick)
}

impl Animal {
    /// Whether it stays where it is while everyone sleeps, if the nearest player is this far away.
    fn may_doze(&self, far: f32, time: f64) -> bool {
        // They may be out to get someone, or warm or cool what's around them.
        let is_wild = !self.life.tame && !matches!(self.kind, Kind::IceDragon | Kind::FrostWalker);
        let is_busy = self.fear > 0.0 || self.flight.is_some();
        far > NEAR && is_wild && !is_busy && !self.is_dead() && !wants_player(self, time)
    }

    /// Whether it dozes when it would be out to eat. Then it isn't to get hungry.
    pub(crate) fn misses_meals(&self, hour: f32) -> bool {
        self.dozes && !self.hibernating && !self.kind.sleeps(hour, self.habit)
    }
}

impl Animals {
    /// Find out which doze now, and put those first.
    fn settle_down(&mut self, sleepers: &Crowd, time: f64) {
        for animal in &mut self.all {
            animal.dozes = animal.may_doze(sleepers.distance(animal.pos.xz()), time);
            if animal.dozes {
                animal.previous_pos = animal.pos;
            }
        }
        // The others stay in order.
        self.all.sort_by_key(|a| !a.dozes);
    }

    /// Take out those that doze.
    fn put_aside(&mut self) {
        let awake = self.all.split_off(self.all.partition_point(|a| a.dozes));
        self.aside = std::mem::replace(&mut self.all, awake);
    }

    /// Whether some are missing in `all` right now.
    pub(crate) fn are_aside(&self) -> bool {
        !self.aside.is_empty()
    }
}

impl Sim {
    /// Before a tick: put those aside that doze, if they aren't needed in this one.
    pub(crate) fn let_doze(&mut self) {
        if !self.all_sleep() {
            // They come first.
            self.animals.all.iter_mut().take_while(|a| a.dozes).for_each(|a| a.dozes = false);
        } else if !are_all_there(self.ticks) {
            self.animals.put_aside();
        }
    }

    /// After what's done with all animals, and before each does something.
    pub(crate) fn settle_animals(&mut self) {
        if !self.animals.are_aside() && self.all_sleep() && are_all_there(self.ticks) {
            self.animals.settle_down(&self.whereabouts(), self.time);
            self.animals.put_aside();
        }
    }

    /// After a tick, all are there.
    pub(crate) fn bring_back(&mut self) {
        let Animals { all, aside, .. } = &mut self.animals;
        if !aside.is_empty() {
            aside.append(all);
            std::mem::swap(all, aside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, DAY, made};
    use glam::{IVec3, Vec3};

    fn made_with(kind: Kind, change: impl Fn(&mut Animal)) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        change(&mut animal);
        animal
    }

    const FAR: f32 = 100.0;
    /// In summer, when no bear is desperate.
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
        assert!(!dozes(Kind::Wolf, FAR, |a| a.food = 0.3), "hungry ones come for players");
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
        let foot = sim.player.pos.floor().as_ivec3() + IVec3::Z * 2;
        sim.world.set(foot, Block::Bed);
        sim.world.set(foot - IVec3::Z, Block::BedHead);
        sim.go_to_sleep(foot);
        for away in [6.0, 45.0] {
            let at = sim.world.place_to_stand(sim.player.pos + Vec3::X * away).unwrap();
            sim.animals.all.push(Animal::at(Kind::Hare, at));
        }
        let mut dozed = Vec::new();
        for _ in 0..3 * ROUND {
            let before: Vec<_> = sim.animals.all.iter().filter(|a| a.dozes).map(|a| (a.tag, a.pos)).collect();
            sim.vitals = Default::default();
            sim.pass();
            assert!(sim.all_sleep() && sim.animals.all.len() == 2 && !sim.animals.are_aside());
            for (tag, pos) in &before {
                assert!(sim.animals.all.iter().any(|a| a.tag == *tag && a.pos == *pos));
            }
            dozed.push(before.len());
        }
        assert_eq!(dozed.last(), Some(&1));
        sim.sleep = None;
        sim.pass();
        assert!(sim.animals.all.iter().all(|a| !a.dozes));
    }
}
