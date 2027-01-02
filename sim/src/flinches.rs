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
    /// How much is left of its flinch, 1 to 0. It does nothing until that's over: so what's seen of it is what's so.
    pub fn flinch(&self) -> f32 {
        if self.was_struck && !self.is_dead() { left(self.since_hit, budges(self)) } else { 0.0 }
    }

    /// Whether a blow can make it flinch. Not what flies or swims, or it would fall or sink, nor what hangs on to a trunk.
    pub(crate) fn can_flinch(&self) -> bool {
        let is_up = self.flight.is_some() || self.climb.is_some() || (self.kind == Kind::IceDragon && self.airborne > 0.0);
        !(is_up || self.kind.swims() || self.kind == Kind::Bat)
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
