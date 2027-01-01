//! What axles drive: the bellows and mills that they end at. The cogs that join them are there by themselves.

use crate::bellows::{Blow, SETTLES};
use crate::turning::Shaft;
use crate::{Block, Sim, Sound, TICK, World};
use glam::IVec3;
use std::f32::consts::TAU;
pub use taiga_matter::driving::*;

/// How many cogs are on the wheel at the end of an axle. Each makes for a stroke of the bellows.
pub const COGS: u32 = 8;
/// How fast an axle has to turn to blow as hard as by hand, in radians per second. The faster, the more air there is, up to
/// `MOST_BLOWN`. It's what a wheel in a river that flows well does with a long axle, as that's slow, but strong.
const BLOWS_AS_BY_HAND: f32 = 0.1;
/// How many radians an axle turns to grind one piece of grain.
const PER_GRAIN: f32 = 0.25;

/// How much air bellows give, next to what they do by hand, if what drives them turns this fast.
fn blows(speed: f32) -> f32 {
    speed.abs() / BLOWS_AS_BY_HAND
}

/// Whether another cog comes past while an axle turns from one angle to another.
fn cog_passes(from: f32, to: f32) -> bool {
    let cogs = |angle: f32| (angle / TAU * COGS as f32).floor();
    cogs(from) != cogs(to)
}

/// Bellows or a mill that a shaft drives.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Driven {
    pub at: IVec3,
    pub block: Block,
    /// Where the end of the shaft is from there.
    pub side: IVec3,
}

impl Shaft {
    /// What's driven at either end of it.
    pub fn drives(&self, world: &World) -> impl Iterator<Item = Driven> {
        let (first, last, axis) = (self.from, self.from + self.axis() * (self.long - 1), self.axis());
        [(first - axis, axis), (last + axis, -axis)].into_iter().filter_map(move |(at, side)| {
            let block = world.at(at)?;
            (world.driven_from(at) == Some(side)).then_some(Driven { at, block, side })
        })
    }
}

impl World {
    /// Whether the upper stone of a mill is out of the snow, so that it can turn.
    pub(crate) fn mill_is_clear(&self, p: IVec3) -> bool {
        self.buried(p) < 4
    }

    pub(crate) fn driven_from(&self, p: IVec3) -> Option<IVec3> {
        driven_from(self.at(p)?, |side| self.at(p + side).unwrap_or(Block::Air))
    }
}

impl Sim {
    /// Blow and grind with what turns.
    pub(crate) fn tick_driven(&mut self) {
        let turning = self.shafts.iter().filter(|shaft| shaft.speed != 0.0);
        let of = |shaft: &Shaft| {
            let (speed, passes) = (shaft.speed, cog_passes(shaft.turned(0.0), shaft.turned(1.0)));
            shaft.drives(&self.world).map(move |driven| (driven, speed, passes)).collect::<Vec<_>>()
        };
        let all: Vec<_> = turning.flat_map(of).collect();
        for (Driven { at, block, .. }, speed, passes) in all {
            if block == Block::Bellows {
                self.blow(Blow::new(at, blows(speed), SETTLES + TICK));
                if passes {
                    self.make_noise_as_loud(None, Sound::Pump, at.as_vec3() + 0.5, blows(speed).min(1.0));
                }
            } else if self.world.mill_is_clear(at)
                && let Some(stored) = self.crates.get_mut(&at)
                && stored.grind(speed.abs() * TICK / PER_GRAIN)
                && passes
            {
                self.block_noise(None, Sound::Dig, block, at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_axles_blow_harder_also_than_by_hand() {
        assert_eq!([0.0, -BLOWS_AS_BY_HAND].map(blows), [0.0, 1.0]);
        assert!((blows(BLOWS_AS_BY_HAND / 2.0) - 0.5).abs() < 1e-6 && blows(1.0) > 5.0);
    }

    #[test]
    fn each_cog_passes_once_a_turn_either_way() {
        let steps = 1000;
        for way in [1.0, -1.0] {
            let angle = |i: i32| way * (0.01 + i as f32 / steps as f32 * TAU);
            let passed = (0..steps).filter(|&i| cog_passes(angle(i), angle(i + 1))).count();
            assert_eq!(passed as u32, COGS);
        }
    }
}
