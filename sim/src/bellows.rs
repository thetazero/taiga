//! Bellows: while they're pumped, or something turns them, the fires next to them burn faster, and give off that much more heat.

use crate::heat::SIDES;
use crate::places::{Places, same};
use crate::{Block, Setting, Sim, Sound, TICK};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How many times as fast a fire burns that's blown on by hand, and at most, by something that turns fast.
pub const BLOWN: f32 = 6.0;
pub const MOST_BLOWN: f32 = 20.0;
/// Seconds between strokes while the button is held.
pub(crate) const STROKE: f32 = 0.6;
/// Seconds in which a fire settles back.
pub(crate) const SETTLES: f32 = 3.0;

/// What one bellows does to a fire.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) struct Blow {
    /// Where those are.
    pub(crate) from: IVec3,
    /// How much air it gets, next to what someone pumps by hand, and how much it'd be if it didn't have to share it.
    pub(crate) air: f32,
    pub(crate) whole: f32,
    /// For how many more seconds that makes a difference.
    pub(crate) left: f32,
}

impl Blow {
    pub(crate) fn new(from: IVec3, air: f32, left: f32) -> Self {
        Self { from, air, whole: air, left }
    }

    /// How much of its air there still is.
    fn lasts(&self) -> f32 {
        (self.left / SETTLES).min(1.0)
    }
}

/// How much air a fire gets: what all bellows give it, but no more than the strongest would by itself.
fn air(blows: &[Blow]) -> f32 {
    let most = blows.iter().map(|b| b.whole * b.lasts()).fold(0.0, f32::max);
    blows.iter().map(|b| b.air * b.lasts()).sum::<f32>().min(most)
}

/// How many times as fast as usual a fire burns.
pub(crate) fn burns(all: &Places<IVec3, Vec<Blow>>, fire: IVec3) -> f32 {
    let air = all.get(&fire).map_or(0.0, |blows| air(blows));
    (1.0 + (BLOWN - 1.0) * air).min(MOST_BLOWN)
}

impl Setting {
    /// How hard a fire is blown on, 0 to 1, which is by hand or harder.
    pub fn blown(&self, fire: IVec3) -> f32 {
        self.blown.get(&fire).map_or(0.0, |blows| air(blows).min(1.0))
    }

    pub(crate) fn burns(&self, fire: IVec3) -> f32 {
        burns(&self.blown, fire)
    }
}

impl Sim {
    /// A stroke of the bellows at a cell.
    pub(crate) fn pump(&mut self, bellows: IVec3) {
        // They only start to settle once the next stroke is late.
        self.blow(Blow::new(bellows, 1.0, SETTLES + STROKE + TICK));
        self.entities.me.hands.until_next_use = STROKE;
        self.entities.me.hands.swing = Some(0.0);
        self.make_noise(Sound::Pump, bellows.as_vec3() + 0.5);
    }

    /// Blow on the fires next to bellows, which share the air.
    pub(crate) fn blow(&mut self, blow: Blow) {
        let burns = |p: &IVec3| self.world.at(*p).is_some_and(|b| b.fire() > 0.0);
        let fires: Vec<_> = SIDES.map(|side| blow.from + side).into_iter().filter(burns).collect();
        let blow = Blow { air: blow.air / fires.len().max(1) as f32, ..blow };
        for fire in fires {
            let blows = self.blown.entry(fire).or_default();
            blows.retain(|b| !same(b.from, blow.from));
            blows.push(blow);
        }
    }

    pub(crate) fn settle_fires(&mut self) {
        let world = &self.around.world;
        self.around.blown.retain(|&p, blows| {
            blows.iter_mut().for_each(|b| b.left -= TICK);
            blows.retain(|b| b.left > 0.0);
            !blows.is_empty() && world.at(p).is_some_and(|b: Block| b.fire() > 0.0)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fire_gets_the_air_of_all_bellows_but_no_more_than_of_the_strongest() {
        let blow = |air: f32, whole: f32| Blow { whole, ..Blow::new(IVec3::X, air, SETTLES) };
        let (alone, half) = (blow(1.0, 1.0), blow(0.5, 1.0));
        assert_eq!([&[half][..], &[half, half], &[alone, alone], &[alone, half]].map(air), [0.5, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn fires_settle_back_bit_by_bit() {
        let blown = |air: f32, left: f32| {
            burns(&Places::from_iter([(IVec3::ZERO, vec![Blow::new(IVec3::X, air, left)])]), IVec3::ZERO)
        };
        let speed = |left: f32| blown(1.0, left);
        assert_eq!([SETTLES + STROKE, SETTLES, 0.0].map(speed), [BLOWN, BLOWN, 1.0]);
        assert!((1.1..BLOWN - 0.1).contains(&speed(SETTLES / 2.0)));
        assert_eq!(burns(&Places::default(), IVec3::ZERO), 1.0);
        assert!(blown(0.5, SETTLES) < BLOWN && blown(2.0, SETTLES) > BLOWN);
        assert_eq!(blown(100.0, SETTLES), MOST_BLOWN);
    }
}
