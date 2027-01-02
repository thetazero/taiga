//! Where animals and players were not long ago. What a player sees is always a bit late, so what they hit goes by where the
//! others were in what they saw.

use crate::hash::HashMap;
use crate::hitboxes::Pose;
use crate::{Animal, PlayerId, Point, Sim, Someone, TICK};
use glam::Vec3;
use std::collections::VecDeque;

/// How many ticks back it goes. If a player sees the world any later, they have to aim ahead.
pub(crate) const MOST: u32 = 18;
/// Only of animals this close to a player, in blocks: more than an arrow gets in that time.
const NEAR: f32 = 64.0;

/// Where everyone was after a tick.
#[derive(Default)]
struct Then {
    /// By `id`.
    animals: HashMap<u32, (Point, Pose)>,
    players: Vec<(PlayerId, Point)>,
}

/// The last ticks, the newest at the end.
#[derive(Default)]
pub(crate) struct Hindsight(VecDeque<Then>);

impl Hindsight {
    /// This many ticks before the end of the last one.
    fn ago(&self, ticks: u32) -> Option<&Then> {
        self.0.get(self.0.len().checked_sub(1 + ticks as usize)?)
    }
}

impl Sim {
    /// After each tick.
    pub(crate) fn remember(&mut self) {
        let mut then =
            if self.past.0.len() > MOST as usize { self.past.0.pop_front() } else { None }.unwrap_or_default();
        then.animals.clear();
        let crowd = self.entities.me.whereabouts();
        let near = self.entities.animals.iter().filter(|a| a.id != 0 && crowd.distance(a.pos.xz()) < NEAR);
        then.animals.extend(near.map(|a| (a.id, (a.pos, a.pose(&self.world)))));
        // Not where the dead lie: they may start again elsewhere.
        then.players = self.those_up().map(|p| (p.id, p.body().pos)).collect();
        self.past.0.push_back(then);
    }

    /// From where they were so many ticks ago to where an animal is now. If that isn't known, it went on as it does.
    pub(crate) fn moved_since(&self, animal: &Animal, ago: u32) -> Vec3 {
        let Some(then) = self.past.ago(ago).filter(|_| ago > 0) else { return Vec3::ZERO };
        // Geese that were just taken out of their flock weren't among those.
        then.animals.get(&animal.id).map_or_else(|| flown_since(animal.velocity, ago), |was| animal.pos - was.0)
    }

    /// The same for a player.
    pub(crate) fn player_moved_since(&self, someone: &Someone, ago: u32) -> Vec3 {
        let then = self.past.ago(ago).filter(|_| ago > 0);
        let was = then.and_then(|then| then.players.iter().find(|p| p.0 == someone.id));
        was.map_or(Vec3::ZERO, |was| someone.body().pos - was.1)
    }

    /// How an animal stood or lay so many ticks ago, or does now if that isn't known.
    pub(crate) fn pose_then(&self, animal: &Animal, ago: u32) -> Pose {
        let then = self.past.ago(ago).filter(|_| ago > 0);
        then.and_then(|then| then.animals.get(&animal.id)).map_or_else(|| animal.pose(&self.world), |was| was.1)
    }
}

/// From where something was so many ticks ago to where it is, if it flies straight on at this speed.
pub(crate) fn flown_since(velocity: Vec3, ago: u32) -> Vec3 {
    velocity * ago as f32 * TICK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::senses::Who;
    use crate::{Animal, Block, made};
    use glam::IVec3;

    #[test]
    fn it_is_known_where_an_animal_was_but_not_from_too_long_ago() {
        let mut sim = made::sim(1, 1);
        let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
        deer.id = 7;
        sim.entities.animals = vec![deer].into();
        for _ in 0..3 * MOST {
            sim.entities.animals[0].pos += Vec3::X * 0.125;
            sim.remember();
        }
        let since = |ago: u32| sim.moved_since(&sim.entities.animals[0], ago).x;
        assert_eq!([0, 1, 8, MOST].map(since), [0.0, 0.125, 1.0, MOST as f32 * 0.125]);
        assert_eq!(since(MOST + 1), 0.0);
    }

    #[test]
    fn an_animal_that_turned_or_lay_down_is_hit_as_it_was_seen() {
        let mut sim = made::sim(1, 1);
        let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos + Vec3::Y * 30.0);
        (deer.id, deer.life.age) = (7, 1000.0);
        sim.entities.animals = vec![deer].into();
        (0..20).for_each(|_| sim.remember());
        let hits = |sim: &Sim, from: Vec3, way| {
            let from = sim.entities.animals[0].pos + from;
            [10, 0].map(|ago| sim.first_hit(from, way, ago, |who| who.as_animal().is_none()).is_some())
        };
        // Its head was at -z.
        sim.entities.animals[0].yaw = std::f32::consts::PI;
        assert_eq!(hits(&sim, Vec3::new(0.0, 5.0, -1.0), Vec3::NEG_Y), [true, false]);
        sim.entities.animals[0].yaw = 0.0;
        sim.entities.animals[0].asleep = true;
        assert_eq!(hits(&sim, Vec3::new(-5.0, 1.0, 0.0), Vec3::X), [true, false]);
    }

    #[test]
    fn an_animal_that_leapt_out_of_the_snow_it_slept_in_is_hit_as_it_was_seen() {
        let mut sim = made::sim(1, 1);
        let cell = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 30;
        sim.world.set(cell - IVec3::Y, Block::Planks);
        sim.world.set(cell, Block::Snow6);
        let slept = Point::from(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        let mut deer = Animal::at(Kind::Deer, slept);
        (deer.id, deer.life.age, deer.asleep) = (7, 1000.0, true);
        sim.entities.animals = vec![deer].into();
        (0..20).for_each(|_| sim.remember());
        sim.entities.animals[0].asleep = false;
        sim.entities.animals[0].pos = slept + Vec3::Y * 3.0;
        let from = slept + Vec3::new(-5.0, 1.1, 0.0);
        let hit = |ago| sim.first_hit(from, Vec3::X, ago, |who| who.as_animal().is_none());
        assert!(hit(10).is_some() && hit(0).is_none());
    }

    #[test]
    fn who_starts_again_is_not_hit_where_they_lay() {
        let mut sim = made::sim(1, 1);
        let lay = sim.entities.me.player.pos;
        sim.entities.me.death = Some(crate::death::Hazard::Cold.into());
        (0..20).for_each(|_| sim.remember());
        sim.entities.me.death = None;
        sim.entities.me.player.pos = lay + Vec3::X * 30.0;
        assert_eq!(sim.player_moved_since(&sim.everyone().next().unwrap(), 10), Vec3::ZERO);
    }

    #[test]
    fn a_goose_that_flies_by_is_hit_where_it_was_seen() {
        let mut sim = made::sim(1, 1);
        (0..20).for_each(|_| sim.remember());
        let seen = sim.entities.me.player.pos + Vec3::Y * 30.0;
        let mut goose = Animal::at(Kind::Goose, seen);
        goose.velocity = Vec3::X * 12.0;
        let flown = flown_since(goose.velocity, 15);
        goose.pos += flown;
        sim.animals.flocks = vec![crate::geese::Flock::seen(vec![goose])];
        let middle = seen + Vec3::Y * 0.3;
        let hit = sim.hit_between(middle + Vec3::NEG_Z * 3.0, middle + Vec3::Z * 3.0, 15, |_, _| false);
        assert!(matches!(hit, Some((Who::Animal(_), _))));
    }

    #[test]
    fn who_was_in_reach_of_what_a_player_saw_is_hit() {
        let mut sim = made::sim(1, 1);
        let start = sim.entities.me.player.pos + Vec3::X * 2.0;
        let mut deer = Animal::at(Kind::Deer, start);
        deer.id = 7;
        sim.entities.animals = vec![deer].into();
        for _ in 0..20 {
            sim.remember();
            sim.entities.animals[0].pos += Vec3::Z * 0.2;
        }
        sim.entities.me.player.look_at(start + Vec3::Y);
        assert_eq!([0, MOST].map(|ago| sim.victim_seen(ago)), [None, Some(Who::Animal(sim.entities.animals[0].id))]);
    }
}
