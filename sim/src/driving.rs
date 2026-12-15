//! What axles drive: the bellows and mills that they end at. The cogs that join them are there by themselves.

use crate::bellows::SETTLES;
use crate::heat::SIDES;
use crate::turning::Shaft;
use crate::{Block, Sim, Sound, TICK, World};
use glam::IVec3;
use std::f32::consts::TAU;

/// How many cogs are on the wheel at the end of an axle. Each makes for a stroke of the bellows.
pub const COGS: u32 = 8;
/// How fast an axle has to turn to blow as hard as by hand, in radians per second. Slower, and there's less air. It's what
/// a wheel in a river that flows well does with a long axle, as that's slow, but strong.
const BLOWS_FULLY: f32 = 0.1;
/// How many radians an axle turns to grind one piece of grain.
const PER_GRAIN: f32 = 0.25;

impl Block {
    /// How much it holds back an axle that drives it, if one can.
    pub(crate) fn drags(self) -> Option<f32> {
        match self {
            Block::Bellows => Some(0.1),
            Block::Mill => Some(0.15),
            _ => None,
        }
    }
}

/// On which side of bellows or a mill the axle is that drives it, if one does. `next` is what's beside it. If there are
/// more, it's only the first.
pub fn driven_from(block: Block, next: impl Fn(IVec3) -> Block) -> Option<IVec3> {
    block.drags()?;
    let is_driver = |side: &IVec3| {
        let beside = next(*side);
        beside.turner().is_some() && beside.axis() == side.abs()
    };
    SIDES.into_iter().find(is_driver)
}

/// How hard bellows blow, 0 to 1, if what drives them turns this fast.
fn blows(speed: f32) -> f32 {
    (speed.abs() / BLOWS_FULLY).min(1.0)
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
                self.blow(at, SETTLES * blows(speed) + TICK);
                if passes {
                    self.make_noise_as_loud(Sound::Pump, at.as_vec3() + 0.5, blows(speed));
                }
            } else if self.world.mill_is_clear(at)
                && let Some(stored) = self.crates.get_mut(&at)
                && stored.grind(speed.abs() * TICK / PER_GRAIN)
                && passes
            {
                self.block_noise(Sound::Dig, block, at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_axle_that_ends_at_it_drives_it() {
        let by = |block: Block, side: IVec3, beside: Block| {
            driven_from(block, |to| if to == side { beside } else { Block::Air })
        };
        for block in [Block::Bellows, Block::Mill] {
            assert_eq!(by(block, IVec3::NEG_X, Block::AxleX), Some(IVec3::NEG_X));
            assert_eq!(by(block, IVec3::Z, Block::WaterWheel), Some(IVec3::Z));
            // One that goes past.
            assert_eq!(by(block, IVec3::X, Block::Axle), None);
            assert_eq!(by(block, IVec3::Y, Block::Axle), None);
        }
        assert_eq!(by(Block::Crate, IVec3::X, Block::AxleX), None);
    }

    #[test]
    fn faster_axles_blow_harder_up_to_as_hard_as_by_hand() {
        assert_eq!([0.0, -BLOWS_FULLY, 10.0].map(blows), [0.0, 1.0, 1.0]);
        assert!((blows(BLOWS_FULLY / 2.0) - 0.5).abs() < 1e-6);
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
