//! Where animals and players were not long ago. What a player sees is always a bit late, so what they hit goes by where the
//! others were in what they saw.

use crate::damage::Victim;
use crate::hash::HashMap;
use crate::{PlayerId, Point, Sim, TICK};
use glam::Vec3;
use std::collections::VecDeque;

/// How many ticks back it goes. If a player sees the world any later, they have to aim ahead.
pub(crate) const MOST: u32 = 18;
/// Only of animals this close to a player, in blocks: more than an arrow gets in that time.
const NEAR: f32 = 64.0;

/// Where everyone was after a tick.
#[derive(Default)]
struct Then {
    /// By tag.
    animals: HashMap<u32, Point>,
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
        let near = self.entities.animals.iter().filter(|a| a.tag != 0 && crowd.distance(a.pos.xz()) < NEAR);
        then.animals.extend(near.map(|a| (a.tag, a.pos)));
        // Not where the dead lie: they may start again elsewhere.
        then.players = self.those_up().map(|p| (p.id, p.body().pos)).collect();
        self.past.0.push_back(then);
    }

    /// From where they were so many ticks ago to where someone is now. If that isn't known of an animal, it went on as it does.
    pub(crate) fn moved_since(&self, who: Victim, ago: u32) -> Vec3 {
        let Some(then) = self.past.ago(ago).filter(|_| ago > 0) else { return Vec3::ZERO };
        let moved = match who {
            Victim::Animal(i) => {
                let animal = &self.entities.animals[i];
                // Geese that were just taken out of their flock weren't among those.
                let was = then.animals.get(&animal.tag);
                Some(was.map_or_else(|| flown_since(animal.velocity, ago), |was| animal.pos - *was))
            }
            Victim::Player(id) => {
                let was = then.players.iter().find(|p| p.0 == id).map(|p| p.1);
                was.and_then(|was| Some(self.someone(id)?.body().pos - was))
            }
        };
        moved.unwrap_or(Vec3::ZERO)
    }
}

/// The same for what flies straight on at this speed.
pub(crate) fn flown_since(velocity: Vec3, ago: u32) -> Vec3 {
    velocity * ago as f32 * TICK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::{Animal, made};

    #[test]
    fn it_is_known_where_an_animal_was_but_not_from_too_long_ago() {
        let mut sim = made::sim(1, 1);
        let mut deer = Animal::at(Kind::Deer, sim.entities.me.player.pos);
        deer.tag = 7;
        sim.entities.animals = vec![deer];
        for _ in 0..3 * MOST {
            sim.entities.animals[0].pos += Vec3::X * 0.125;
            sim.remember();
        }
        let since = |ago: u32| sim.moved_since(Victim::Animal(0), ago).x;
        assert_eq!([0, 1, 8, MOST].map(since), [0.0, 0.125, 1.0, MOST as f32 * 0.125]);
        assert_eq!(since(MOST + 1), 0.0);
    }

    #[test]
    fn who_starts_again_is_not_hit_where_they_lay() {
        let mut sim = made::sim(1, 1);
        let lay = sim.entities.me.player.pos;
        sim.entities.me.death = Some(crate::vitals::FROZE);
        (0..20).for_each(|_| sim.remember());
        sim.entities.me.death = None;
        sim.entities.me.player.pos = lay + Vec3::X * 30.0;
        assert_eq!(sim.moved_since(Victim::Player(sim.entities.me.id), 10), Vec3::ZERO);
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
        assert!(matches!(hit, Some((Victim::Animal(_), _))));
    }

    #[test]
    fn who_was_in_reach_of_what_a_player_saw_is_hit() {
        let mut sim = made::sim(1, 1);
        let start = sim.entities.me.player.pos + Vec3::X * 2.0;
        let mut deer = Animal::at(Kind::Deer, start);
        deer.tag = 7;
        sim.entities.animals = vec![deer];
        for _ in 0..20 {
            sim.remember();
            sim.entities.animals[0].pos += Vec3::Z * 0.2;
        }
        sim.entities.me.player.look_at(start + Vec3::Y);
        assert_eq!([0, MOST].map(|ago| sim.victim_seen(ago)), [None, Some(Victim::Animal(0))]);
    }
}
