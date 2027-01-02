//! Openings: whoever struck is open for a moment once the blow came down. A hit does more then, and staggers them. So it's worth
//! waiting for one, rather than trading blows. A shield that's raised just in time for a blow makes one too.

use crate::TICK;
use crate::animals::Animal;
use crate::damage::Harm;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// How many times as much a hit hurts someone who's open.
pub(crate) const HURTS: f32 = 1.5;
/// For how many seconds someone staggers, and how many pass until they can again: or hitting fast would keep them from ever
/// striking.
const STAGGERS: f32 = 0.6;
const STEADIES: f32 = 3.5;
/// How hard a shield that's raised in time shoves whoever struck it: away, and up, in blocks per second.
const SHOVES: (f32, f32) = (5.0, 2.0);

/// Seconds until an animal can stagger again. It does in the first of them.
#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Footing(f32);

impl Footing {
    fn pass(&mut self, seconds: f32) {
        self.0 = (self.0 - seconds).max(0.0);
    }

    fn staggers(self) -> bool {
        self.0 > STEADIES - STAGGERS
    }

    /// Lose it. Returns whether that's so, or it's too soon after the last time.
    fn lose(&mut self) -> bool {
        let loses = self.0 <= 0.0;
        if loses {
            self.0 = STEADIES;
        }
        loses
    }
}

impl Animal {
    /// A tick passed, whatever it did.
    pub(crate) fn regain_footing(&mut self) {
        self.footing.pass(TICK);
    }

    /// Whether it does nothing but stand there, as it was just hit at the right time.
    pub(crate) fn staggers(&self) -> bool {
        self.footing.staggers()
    }

    /// Whether its blow came down and it's yet to get ready for anything else, or it staggers.
    pub(crate) fn is_open(&self) -> bool {
        self.staggers() || self.attack.is_some_and(|attack| attack.strike.is_over(attack.time))
    }

    /// Lose its balance, and with that the blow that it was about to strike. Not if it only just did.
    pub(crate) fn stagger(&mut self) {
        if self.footing.lose() {
            self.attack = None;
        }
    }

    /// The same whether or not it only just did: its blow met a shield. It's shoved that way.
    pub(crate) fn thrown_back(&mut self, back: Vec3) {
        (self.footing, self.attack) = (Footing(STEADIES), None);
        self.velocity += back;
    }

    /// How much a hit hurts it, which staggers it if it's open.
    pub(crate) fn caught(&mut self, harm: &Harm) -> f32 {
        let is_open = harm.is_blow() && self.is_open();
        if is_open || harm.staggers {
            self.stagger();
        }
        if is_open { harm.amount * HURTS } else { harm.amount }
    }
}

/// How fast someone is shoved away whose blow, from this way, met a shield just as it was raised.
pub(crate) fn shoved(from: Vec3) -> Vec3 {
    from.with_y(0.0).normalize_or_zero() * SHOVES.0 + Vec3::Y * SHOVES.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point;
    use crate::animals::Kind;
    use crate::dragons::{Attack, Strike};

    /// One that began to strike so many seconds ago.
    fn striking(strike: Strike, time: f32) -> Animal {
        let mut animal = Animal::at(Kind::Skeleton, Point::from(Vec3::ZERO));
        animal.attack = Some(Attack { strike, time, way: Vec3::X });
        animal
    }

    fn hit() -> Harm {
        Harm::weapon(10.0, Point::from(Vec3::X), Vec3::NEG_X)
    }

    #[test]
    fn a_hit_does_more_and_staggers_only_once_the_blow_came_down() {
        let (_, lands, _) = Strike::Pick.times();
        let mut early = striking(Strike::Pick, lands - 0.1);
        assert_eq!(early.caught(&hit()), 10.0);
        assert!(early.attack.is_some() && !early.staggers(), "trading blows doesn't stop it");
        let mut late = striking(Strike::Pick, lands + 0.1);
        assert_eq!(late.caught(&hit()), 10.0 * HURTS);
        assert!(late.attack.is_none() && late.staggers() && late.is_open());
        assert_eq!(striking(Strike::Pick, lands + 0.1).caught(&Harm::new(10.0, None)), 10.0, "fire knows no openings");
        assert!(!striking(Strike::Cold, 2.0).is_open(), "it's still breathing");
    }

    #[test]
    fn a_shield_in_time_always_throws_it_back() {
        let mut animal = striking(Strike::Pick, 0.6);
        animal.stagger();
        (0..60).for_each(|_| animal.regain_footing());
        animal.attack = striking(Strike::Pick, 0.6).attack;
        animal.thrown_back(shoved(Vec3::X * 3.0));
        assert!(animal.staggers() && animal.attack.is_none() && animal.velocity.x > 0.0);
    }

    #[test]
    fn nobody_can_be_kept_staggering() {
        let mut animal = striking(Strike::Pick, 1.0);
        let staggers = (0..(STEADIES / TICK) as u32).filter(|_| {
            animal.caught(&hit());
            animal.regain_footing();
            animal.staggers()
        });
        assert!((staggers.count() as f32 * TICK - STAGGERS).abs() < 0.05);
    }
}
