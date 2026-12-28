//! Let days go by for the animals on loaded land without the rest of the game: nothing walks, falls, melts or burns. They
//! live by the same rules of `ecology`, `nests` and `populations` as always, in the steps of `ecology`, so a day takes 32
//! steps instead of 57,600 ticks. It's to find out what those rules lead to, and not for the game.
//!
//! What takes walking is left out:
//!
//! - They find what they eat right where they are, as well as what isn't really there: see `Food::is_fake`. Plants of it are
//!   gone from that chunk, and grow as always.
//! - Nothing is caught. Those that hunt are fed anyway.
//! - Birds keep their eggs warm, and get to their nests at once. Geese that fly in or off stay up there.

use crate::ecology::STEP;
use crate::tally::Why;
use crate::{DAY, Sim, TICK_RATE};

/// Ticks from one step to the next. All that's done every so often has its turn in each.
const TICKS: u32 = (STEP as f32 * TICK_RATE) as u32;

/// Plants grow once in so many steps.
const GROWS: u32 = 4;

impl Sim {
    /// Let so many days go by for the animals alone.
    pub fn live_alone(&mut self, days: f64) {
        let waited = std::mem::replace(&mut self.world.waits, true);
        let ticks = self.ticks;
        self.ticks = 0;
        self.animals.alone = true;
        for _ in 0..(days * DAY / STEP).round() as u32 {
            self.time += STEP;
            self.world.time = self.time;
            self.ticks += TICKS;
            // As those do that nobody sees: they sit on their eggs, and go elsewhere at once.
            self.animals.all.iter_mut().for_each(|a| a.dozes = !a.life.tame);
            if self.ticks.is_multiple_of(GROWS * TICKS) {
                self.world.grow_all();
            }
            self.tick_numbers();
            // Land is only read once nests were looked for.
            while self.find_hives() {}
            self.live_bees(STEP as f32);
            self.tick_populations();
            self.tick_nests();
            self.tick_lodges();
            self.bury_dead();
        }
        self.animals.all.iter_mut().for_each(|a| a.dozes = false);
        self.animals.alone = false;
        self.ticks = ticks;
        self.world.waits = waited;
    }

    /// Those that died, or freeze to death in a step, are gone.
    fn bury_dead(&mut self) {
        let mut all = std::mem::take(&mut self.animals.all);
        for animal in &mut all {
            let was_dead = animal.is_dead();
            if !was_dead {
                self.hole_up(animal);
                animal.chill(self.feels(animal.middle()), (STEP / DAY) as f32);
            }
            if let Some(why) = Why::died(animal, was_dead) {
                self.animals.ecology.tally.note_death(animal, why);
            }
        }
        all.retain(|a| !a.is_dead());
        self.animals.all = all;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{Animal, Kind};
    use crate::ecology::DAYS;
    use crate::nests::{Egg, Nest};
    use crate::young::Life;
    use glam::IVec3;

    #[test]
    fn a_step_is_that_of_the_ecology() {
        assert_eq!(f64::from(TICKS), STEP * f64::from(TICK_RATE));
        assert_eq!(f64::from(DAYS) * DAY, STEP);
    }

    #[test]
    fn eggs_hatch_and_the_old_die_without_a_tick() {
        let mut sim = crate::made::sim(1, 2);
        sim.time = 20.5 * DAY;
        let at = sim.player.pos;
        let mut jay = Animal::at(Kind::Jay, at);
        jay.life.id = 1;
        let mut old = Animal::at(Kind::Hare, at);
        old.life = Life::aged(Kind::Hare.species().lives);
        sim.animals.all.extend([jay, old]);
        let warmed = Kind::Jay.species().young.hatches - 0.5 * DAY;
        let place = at.floor().as_ivec3() + IVec3::X * 3;
        sim.animals.ecology.nests.push(Nest { eggs: vec![Egg::warmed(warmed)], ..Nest::at(Kind::Jay, 1, place) });
        let (time, ticks) = (sim.time, sim.ticks);
        sim.live_alone(0.75);
        let tally = &sim.animals.ecology.tally;
        assert_eq!((tally.count(Kind::Jay, Why::Hatched), tally.count(Kind::Hare, Why::Aged)), (1, 1), "{tally:?}");
        assert!(sim.animals.all.iter().all(|a| !a.dozes && a.kind != Kind::Hare));
        assert_eq!((sim.time, sim.ticks), (time + 0.75 * DAY, ticks));
    }
}
