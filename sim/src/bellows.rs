//! Bellows: while they're pumped, or something turns them, the fires next to them burn faster, and give off that much more heat.

use crate::heat::SIDES;
use crate::places::Places;
use crate::{Block, Sim, Sound, TICK};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How many times as fast a fire burns that's blown on by hand, and at most, by something that turns fast.
pub const BLOWN: f32 = 6.0;
pub const MOST_BLOWN: f32 = 20.0;
/// Seconds between strokes while the button is held.
pub(crate) const STROKE: f32 = 0.6;
/// Seconds in which a fire settles back.
pub(crate) const SETTLES: f32 = 3.0;

/// What bellows do to a fire.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Blow {
    /// How much air it gets, next to what someone pumps by hand.
    pub(crate) air: f32,
    /// For how many more seconds that makes a difference.
    pub(crate) left: f32,
}

impl Blow {
    /// How much air there still is of it.
    fn now(self) -> f32 {
        self.air * (self.left / SETTLES).min(1.0)
    }
}

/// How many times as fast as usual a fire burns.
pub(crate) fn burns(all: &Places<IVec3, Blow>, fire: IVec3) -> f32 {
    let air = all.get(&fire).map_or(0.0, |blow| blow.now());
    (1.0 + (BLOWN - 1.0) * air).min(MOST_BLOWN)
}

impl Sim {
    /// How hard a fire is blown on, 0 to 1, which is by hand or harder.
    pub fn blown(&self, fire: IVec3) -> f32 {
        self.blown.get(&fire).map_or(0.0, |blow| blow.now().min(1.0))
    }

    pub(crate) fn burns(&self, fire: IVec3) -> f32 {
        burns(&self.blown, fire)
    }

    /// A stroke of the bellows at a cell.
    pub(crate) fn pump(&mut self, bellows: IVec3) {
        // They only start to settle once the next stroke is late.
        self.blow(bellows, Blow { air: 1.0, left: SETTLES + STROKE + TICK });
        self.hands.until_next_use = STROKE;
        self.hands.swing = Some(0.0);
        self.make_noise(Sound::Pump, bellows.as_vec3() + 0.5);
    }

    /// Blow on the fires next to bellows, which share the air, unless they already get more.
    pub(crate) fn blow(&mut self, bellows: IVec3, blow: Blow) {
        let burns = |p: &IVec3| self.world.at(*p).is_some_and(|b| b.fire() > 0.0);
        let fires: Vec<_> = SIDES.map(|side| bellows + side).into_iter().filter(burns).collect();
        let blow = Blow { air: blow.air / fires.len().max(1) as f32, ..blow };
        for fire in fires {
            let before = self.blown.entry(fire).or_insert(blow);
            if (blow.now(), blow.left) >= (before.now(), before.left) {
                *before = blow;
            }
        }
    }

    pub(crate) fn settle_fires(&mut self) {
        let world = &self.world;
        self.blown.retain(|&p, blow| {
            blow.left -= TICK;
            blow.left > 0.0 && world.at(p).is_some_and(|b: Block| b.fire() > 0.0)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_settle_back_bit_by_bit() {
        let blown = |air: f32, left: f32| burns(&Places::from_iter([(IVec3::ZERO, Blow { air, left })]), IVec3::ZERO);
        let speed = |left: f32| blown(1.0, left);
        assert_eq!([SETTLES + STROKE, SETTLES, 0.0].map(speed), [BLOWN, BLOWN, 1.0]);
        assert!((1.1..BLOWN - 0.1).contains(&speed(SETTLES / 2.0)));
        assert_eq!(burns(&Places::default(), IVec3::ZERO), 1.0);
        assert!(blown(0.5, SETTLES) < BLOWN && blown(2.0, SETTLES) > BLOWN);
        assert_eq!(blown(100.0, SETTLES), MOST_BLOWN);
    }
}
