//! What a blow does to an animal, besides hurt it: for a moment, it does nothing. What it was about to do, it does after that. Those
//! who hit fast win time with it, but heavy animals take it better.

use crate::animals::{Animal, Kind};
use crate::damage::budges;
use crate::{TICK, World};
use glam::Vec3;

/// For how many seconds one flinches that's shoved by all of a blow. That's less than it takes until the next: see `HIT_INTERVAL`.
const FLINCHES: f32 = 0.3;

/// How much is left of a flinch this long after the blow, 1 to 0, for one that budges this much.
fn left(since: f32, budges: f32) -> f32 {
    (1.0 - since / (FLINCHES * budges)).max(0.0)
}

impl Animal {
    /// How much is left of its flinch, 1 to 0, `t` (0 to 1) of the way from the last tick to this one. It does nothing until that's
    /// over: so what's seen of it is what's so.
    pub fn flinch(&self, t: f32) -> f32 {
        let since = (self.since_hit - TICK * (1.0 - t)).max(0.0);
        if self.was_struck && !self.is_dead() { left(since, budges(self)) } else { 0.0 }
    }

    /// Whether a blow can make it flinch. Not what flies or swims, or it would fall or sink, nor what hangs on to a trunk.
    pub(crate) fn can_flinch(&self) -> bool {
        let is_up =
            self.flight.is_some() || self.climb.is_some() || (self.kind == Kind::IceDragon && self.airborne > 0.0);
        !(is_up || self.kind.swims() || self.kind == Kind::Bat)
    }

    /// What a blow does.
    pub fn flinch_now(&mut self) {
        (self.since_hit, self.was_struck) = (0.0, self.can_flinch());
    }

    /// Flinch for a tick.
    pub(crate) fn reel(&mut self, world: &World) {
        (self.goes_on, self.is_idle, self.asleep, self.skipped) = (None, false, false, 0);
        if self.kind == Kind::CaveSpider {
            // It holds on.
            self.hold_still();
            self.velocity = Vec3::ZERO;
            self.since_hit += TICK;
        } else {
            // It's shoved, and slides to a stop.
            self.step(world, Vec3::ZERO, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::HIT_INTERVAL;
    use crate::{Input, made};

    #[test]
    fn heavy_ones_flinch_less_and_all_are_over_it_before_the_next_blow() {
        let takes = |kind: Kind| {
            let mut animal = Animal::at(kind, Vec3::Y * 70.0);
            animal.flinch_now();
            (0..).find(|&i| left(i as f32 * TICK, budges(&animal)) == 0.0).unwrap() as f32 * TICK
        };
        assert!(Kind::ALL.into_iter().all(|kind| takes(kind) < 0.7 * HIT_INTERVAL));
        assert!(takes(Kind::IceDragon) < takes(Kind::Bear) && takes(Kind::Bear) < 0.5 * takes(Kind::Wolf));
    }

    /// Everything that flinches, right next to the player for a second, and whether it's hit all the time. Returns how much the
    /// player is hurt, and who turned or began to attack.
    fn beside_all(hit: bool) -> (f32, Vec<Kind>) {
        let mut sim = made::sim(1, 1);
        sim.animals.spawning = false;
        made::settle(&mut sim);
        let at = sim.entities.me.player.pos;
        let all = Kind::ALL.into_iter().map(|kind| Animal::at(kind, at + Vec3::X * 0.9));
        sim.entities.animals = all.filter(Animal::can_flinch).collect::<Vec<_>>().into();
        sim.entities.animals.iter_mut().for_each(|animal| animal.food = 0.1);
        let before: Vec<_> = sim.entities.animals.iter().map(|a| a.yaw).collect();
        for _ in 0..60 {
            if hit {
                sim.entities.animals.iter_mut().for_each(Animal::flinch_now);
            }
            sim.tick(&Input::default());
        }
        let acts = sim.entities.animals.iter().zip(before).filter(|(a, yaw)| a.yaw != *yaw || a.attack.is_some());
        (100.0 - sim.entities.me.player.health, acts.map(|(a, _)| a.kind).collect())
    }

    #[test]
    fn what_flinches_does_nothing_whatever_it_is() {
        let (hurt, acted) = beside_all(false);
        assert!(hurt > 10.0 && acted.len() > 3, "they'd hurt by {hurt}, and these move: {acted:?}");
        assert_eq!(beside_all(true), (0.0, vec![]));
    }
}
