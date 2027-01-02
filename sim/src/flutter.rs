//! Those that flutter: they live on the ground, and get away from whoever comes close in short flights, each shorter than the
//! last, until they're out of breath. Then they can only run, which they aren't good at, so that a player can catch one.

use crate::animals::{Animal, Kind, STAMINA};
use crate::noise::Random;
use crate::paths::Aim;
use crate::senses::Creature;
use crate::{Point, Turn, World};
use glam::Vec2;

/// How far it flies, in blocks: out of breath, and with all of it.
const FAR: (f32, f32) = (4.0, 9.0);
/// How much breath a flight takes, in seconds of running.
const COSTS: f32 = 0.7;
/// Seconds that it runs before it flies again.
const RUNS: f32 = 0.5;
/// As in `birds`: it's no good at landing, and comes down hard.
pub(crate) const LANDS: (f32, f32) = (4.0, 2.0);
/// How far to a side of straight away from what scared it, in radians.
const ASIDE: f32 = 0.9;
/// How many places it considers.
const PLACES: u32 = 20;
/// How many blocks up it gets, which is over a fence and onto a ledge, and down.
const UP: f32 = 3.0;
const DOWN: f32 = 12.0;

impl Kind {
    /// Whether it lives on the ground, but has wings that take it a short way.
    pub fn flutters(self) -> bool {
        self.species().flutters
    }

    /// Whether wings break its fall.
    pub(crate) fn has_wings(self) -> bool {
        self.flies() || self.flutters()
    }
}

/// How far it flies with so much breath left, if that's enough.
fn flies_for(stamina: f32) -> Option<f32> {
    (stamina >= COSTS).then(|| FAR.0 + (FAR.1 - FAR.0) * (stamina / STAMINA).min(1.0))
}

impl World {
    /// Somewhere on the ground for it to land, about so far off, away from something.
    fn lands_at(&self, pos: Point, from: Point, far: f32, random: &mut Random) -> Option<Point> {
        (0..PLACES).find_map(|_| {
            let angle = pos.angle_from(from) + random.between(-ASIDE, ASIDE);
            let at = pos.xz() + Vec2::from_angle(angle) * far * random.between(0.8, 1.0);
            self.place_to_stand(at.with_y(0.0)).filter(|to| (-DOWN..=UP).contains(&(*to - pos).y))
        })
    }
}

impl Turn<'_> {
    pub(crate) fn tick_flutterer(&mut self, animal: &mut Animal, threats: &[Creature]) {
        if animal.flight.is_some() {
            return animal.fly(&self.world);
        }
        if !animal.stays_idle(self.ticks) && self.flutters_off(animal, threats) {
            return;
        }
        self.tick_prey(animal, threats);
    }

    /// Returns whether it sets off.
    fn flutters_off(&mut self, animal: &mut Animal, threats: &[Creature]) -> bool {
        animal.until_flight -= animal.since_it_did();
        if animal.until_flight > 0.0 || animal.is_in_the_air() || self.ticks < animal.looked[Aim::Perch as usize] {
            return false;
        }
        let afraid = (animal.fear > 0.0).then(|| animal.warned_of.unwrap_or(animal.flees_from));
        let Some(from) = animal.hears_any(threats).map(|threat| threat.pos).or(afraid) else { return false };
        let Some(far) = flies_for(animal.stamina) else { return false };
        let to = self.around.world.lands_at(animal.pos, from, far, &mut self.around.animals.random);
        let sets_off = to.is_some_and(|to| self.fly_to(animal, to, RUNS, true));
        if sets_off {
            animal.breathe(-COSTS);
            animal.flees_from = from;
        }
        sets_off
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, DAY, Input, Sim, TICK, TICK_RATE, heading, made};
    use glam::{IVec3, Vec3};

    #[test]
    fn each_flight_is_shorter_until_it_is_out_of_breath() {
        let flights: Vec<_> = (0..20).map_while(|n| flies_for(STAMINA - (COSTS + RUNS) * n as f32)).collect();
        assert!((3..=6).contains(&flights.len()), "{flights:?}");
        assert!(flights.is_sorted_by(|a, b| a > b) && flights[0] == FAR.1, "{flights:?}");
    }

    /// One on level, open ground, with the most of that to the east, and someone so far off to the west.
    fn beside(far: f32) -> (Sim, Point) {
        let mut sim = made::sim(1, 2);
        (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-34..=38).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Stone);
            (0..8).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        let at = Point::from(top.as_vec3() + Vec3::new(-23.5, 0.0, 0.5));
        let mut skvader = Animal::at(Kind::Skvader, at);
        skvader.food = 1.0;
        sim.entities.animals = vec![skvader].into();
        sim.entities.me.player.pos = at + Vec3::NEG_X * far;
        (sim, at)
    }

    /// How far it gets within some seconds, and whether it ever flies.
    fn goes((mut sim, at): (Sim, Point), seconds: f32) -> (f32, bool) {
        let mut flew = false;
        for _ in 0..(seconds * TICK_RATE as f32) as u32 {
            sim.ticks += 1;
            sim.tick_animals();
            flew |= sim.entities.animals[0].is_flying();
        }
        let animal = &sim.entities.animals[0];
        assert_eq!(animal.health, Kind::Skvader.health());
        ((animal.pos - at).with_y(0.0).length(), flew)
    }

    #[test]
    fn it_flies_a_short_way_from_who_comes_close_and_only_then() {
        let (far, flew) = goes(beside(1.0), 1.5);
        assert!(flew && (4.0..14.0).contains(&far), "{far}");
        assert!(!goes(beside(40.0), 1.5).1);
    }

    #[test]
    fn out_of_breath_it_stays_on_the_ground() {
        let (mut sim, at) = beside(1.0);
        sim.entities.animals[0].stamina = 0.0;
        assert!(!goes((sim, at), 1.5).1);
    }

    #[test]
    fn a_player_who_runs_after_it_catches_it_but_not_at_once() {
        let (mut sim, _) = beside(8.0);
        let mut seconds = 0.0;
        loop {
            let to = sim.entities.animals[0].pos - sim.entities.me.player.pos;
            if to.with_y(0.0).length() < 2.0 {
                break;
            }
            sim.entities.me.player.yaw = heading::yaw(to);
            sim.tick(&Input { walk: Vec2::Y, run: true, ..Input::default() });
            seconds += TICK;
            assert!(seconds < 20.0, "it's {} away", to.length());
        }
        assert!(seconds > 4.0, "after {seconds} s");
    }
}
