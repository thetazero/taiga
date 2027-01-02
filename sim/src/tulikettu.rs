//! Tulikettu, the fire fox. It lets nobody catch up with it, but waits for whoever follows. Its tail throws sparks off the snow
//! as it runs, and they light up the sky: the farther it runs, the brighter the northern lights are for all around.

use crate::animals::{Animal, Kind, STAMINA};
use crate::senses::Creature;
use crate::{Material, Point, Setting, Sim, TICK, Turn, World};
use glam::Vec3;

/// From how far off it sees who may follow it, in blocks, if it's awake.
const SEES: f32 = 32.0;
/// It waits for who's this far off, in blocks, and runs as fast as it can from who's that close.
const WAITS: f32 = 10.0;
const CLOSE: f32 = 4.0;
/// It doesn't bother to go slower than this, in blocks per second.
const SLOWEST: f32 = 0.8;

/// How far it runs over snow until the sky is as bright as it gets, in blocks, and how many seconds that takes to fade.
const LIGHTS_UP: f32 = 80.0;
const FADES: f32 = 90.0;
/// How far off the sky isn't lit anymore, in blocks.
const LIT: f32 = 512.0;

/// How far it goes from one spark to the next, in blocks, and how many seconds those last.
const SPARK_EVERY: f32 = 0.12;
pub const SPARKS_LAST: f32 = 1.3;
/// How far behind its middle its tail brushes the snow, in blocks.
const TAIL: f32 = 0.8;

/// How fast it goes from someone who's so far off, in blocks per second. So it ends up as fast as they are, just ahead.
fn keeps_ahead(distance: f32, fastest: f32) -> f32 {
    let speed = fastest * ((WAITS - distance) / (WAITS - CLOSE)).clamp(0.0, 1.0);
    if speed < SLOWEST { 0.0 } else { speed }
}

/// How bright it makes the sky after another tick, 0 to 1, in which it ran so far over snow.
fn brightens(lights: f32, ran: f32) -> f32 {
    (lights + ran / LIGHTS_UP - TICK / FADES).clamp(0.0, 1.0)
}

/// How bright the sky is, 0 to 1, for someone so far from one that lights it up.
fn lit_from(lights: f32, distance: f32) -> f32 {
    lights * (1.0 - distance / LIT).max(0.0)
}

/// How far it ran over snow in this tick, in blocks.
fn ran_over_snow(world: &World, animal: &Animal) -> f32 {
    let is_on_snow = || Material::underfoot(world, animal.pos) == Some(Material::Snow);
    let ran = animal.moved().with_y(0.0).length();
    if ran > 0.0 && !animal.is_dead() && is_on_snow() { ran } else { 0.0 }
}

impl Turn<'_> {
    /// `feared` are all that prey fears, players too.
    pub(crate) fn tick_tulikettu(&mut self, fox: &mut Animal, feared: &[Creature]) {
        // It never gets tired.
        fox.stamina = STAMINA;
        // Even while it's afraid, it keeps ahead of who's close.
        let far = if fox.fear > 0.0 { WAITS } else { SEES };
        let sees =
            |c: &Creature| c.as_player().is_some() && c.pos.distance(fox.pos) < far && (!fox.asleep || fox.fears(c));
        let follower = fox.nearest(feared, sees);
        let others: Vec<_> = feared.iter().filter(|c| c.as_player().is_none()).copied().collect();
        if fox.hears_any(&others).is_some() {
            // From whoever is nearest, players too.
            return self.tick_prey(fox, feared);
        }
        let Some(follower) = follower else {
            return self.tick_prey(fox, &others);
        };
        fox.fear = (fox.fear - fox.since_it_decided()).max(0.0);
        (fox.asleep, fox.doing, fox.is_idle, fox.skipped) = (false, None, false, 0);
        let speed = keeps_ahead(follower.pos.distance(fox.pos), fox.speed());
        if speed > 0.0 {
            let way = fox.flee(&self.around.world, follower.pos, speed, &mut self.around.animals.random);
            fox.step(&self.world, way, fox.hops);
        } else {
            fox.route = None;
            fox.step(&self.world, Vec3::ZERO, false);
            fox.turn_to((follower.pos - fox.pos).with_y(0.0));
        }
    }
}

impl Sim {
    pub(crate) fn light_up_sky(&mut self) {
        for fox in self.entities.animals.iter_mut().filter(|a| a.kind == Kind::Tulikettu) {
            fox.lights = brightens(fox.lights, ran_over_snow(&self.around.world, fox));
        }
    }

    /// How bright they make the northern lights for the player whose turn it is, in a dark, clear sky, 0 to 1.
    pub(crate) fn fox_fires(&self) -> f32 {
        let at = self.entities.me.player.pos;
        let foxes = self.entities.animals.iter().filter(|a| a.kind == Kind::Tulikettu);
        foxes.map(|fox| lit_from(fox.lights, fox.pos.distance(at))).fold(0.0, f32::max)
    }
}

/// Something that its tail struck off the snow.
pub struct Spark {
    pub from: Point,
    /// The `Sim::time` when it did.
    pub since: f64,
}

/// The sparks in the air. Only a client has any.
#[derive(Default)]
pub struct Sparks(Vec<Spark>);

impl Setting {
    pub fn sparks(&self) -> &[Spark] {
        &self.sparks.0
    }

    /// As time has gone by, and animals have moved.
    pub(crate) fn strike_sparks(&mut self, animals: &[Animal]) {
        let (now, world) = (self.time, &self.world);
        // Time may also have been set back.
        self.sparks.0.retain(|spark| (0.0..f64::from(SPARKS_LAST)).contains(&(now - spark.since)));
        for fox in animals.iter().filter(|a| a.kind == Kind::Tulikettu) {
            let ran = ran_over_snow(world, fox);
            if ran <= 0.0 {
                continue;
            }
            let moved = fox.moved().with_y(0.0);
            let [before, after] = [fox.walked - ran, fox.walked].map(|walked| (walked / SPARK_EVERY).floor());
            for i in 0..(after - before).clamp(0.0, 8.0) as u32 {
                let back = moved.normalize_or_zero() * (TAIL + i as f32 * SPARK_EVERY);
                let at = fox.pos + -back;
                let from = at + Vec3::Y * (world.on_snow(at) - at.y);
                self.sparks.0.push(Spark { from, since: now });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, DAY, TICK_RATE, made};
    use glam::IVec3;

    const FASTEST: f32 = 13.0;

    #[test]
    fn it_runs_faster_the_closer_someone_is_and_waits_for_who_falls_behind() {
        let speeds = [3.0, 5.0, 7.0, 9.0].map(|distance| keeps_ahead(distance, FASTEST));
        assert!(speeds[0] == FASTEST && speeds.is_sorted_by(|a, b| a > b), "{speeds:?}");
        assert_eq!([WAITS, 20.0].map(|distance| keeps_ahead(distance, FASTEST)), [0.0; 2]);
    }

    #[test]
    fn the_sky_gets_brighter_as_it_runs_over_snow_and_fades() {
        let after = |seconds: f32, speed: f32, from: f32| {
            (0..(seconds * TICK_RATE as f32) as u32).fold(from, |lights, _| brightens(lights, speed * TICK))
        };
        assert!(after(5.0, 6.0, 0.0) > 0.2 && after(30.0, 6.0, 0.0) > 0.99);
        assert!((0.4..0.6).contains(&after(FADES / 2.0, 0.0, 1.0)));
        assert_eq!(after(FADES + 1.0, 0.0, 1.0), 0.0);
        assert_eq!([0.0, LIT].map(|distance| lit_from(1.0, distance)), [1.0, 0.0]);
    }

    /// One on level ground of this, whom the player goes after this fast for some seconds, and how close they got. It may
    /// have been hit so often that others would be tired.
    fn followed(on: Block, seconds: f32, speed: f32, was_hit: bool) -> (Sim, f32) {
        let mut sim = made::sim(1, 2);
        (sim.animals.spawning, sim.time) = (false, 14.0 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-22..=22).flat_map(|x| (-22..=22).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), on);
            (0..6).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        let at = Point::from(top.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut fox = Animal::at(Kind::Tulikettu, at);
        if was_hit {
            (fox.fear, fox.flees_from, fox.stamina) = (6.0, at + Vec3::X, 0.0);
        }
        sim.entities.animals = vec![fox].into();
        sim.entities.me.player.pos = at + Vec3::X * 6.0;
        let mut closest = f32::MAX;
        for _ in 0..(seconds * TICK_RATE as f32) as u32 {
            sim.ticks += 1;
            sim.entities.animals.iter_mut().for_each(|a| a.previous_pos = a.pos);
            let way = (sim.entities.animals[0].pos - sim.entities.me.player.pos).with_y(0.0);
            sim.entities.me.player.pos += way.normalize_or_zero() * speed * TICK;
            sim.tick_animals();
            sim.light_up_sky();
            let Sim { entities, around } = &mut sim;
            around.strike_sparks(&entities.animals);
            closest = closest.min(way.length());
        }
        (sim, closest)
    }

    #[test]
    fn nobody_on_foot_catches_it_and_it_lights_up_the_sky_from_snow_only() {
        let (sim, closest) = followed(Block::PackedSnow, 3.0, 4.5, false);
        assert!(closest > 3.0, "{closest}");
        assert!(sim.entities.me.player.pos.distance(sim.entities.animals[0].pos) < WAITS + 1.0);
        assert!(sim.fox_fires() > 0.05 && !sim.sparks().is_empty());
        let (sim, _) = followed(Block::Stone, 1.0, 4.5, false);
        assert!(sim.fox_fires() == 0.0 && sim.sparks().is_empty());
    }

    #[test]
    fn nobody_who_runs_catches_it_after_hitting_it() {
        let (_, closest) = followed(Block::PackedSnow, 2.5, 7.0, true);
        assert!(closest > 3.0, "{closest}");
    }
}
