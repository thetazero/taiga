//! The sizes of steam engines, and what burns in one.

use crate::block::EngineSize;
use crate::{FIRE_HEAT, Item};
use glam::IVec3;

/// How fast one turns that nothing holds back, in radians per second.
const FREE_SPEED: f32 = 3.0;
/// How much heat becomes a unit of work: a push of 1 at 1 radian per second, for a second. With this, a small engine does
/// about as much as a windmill in a storm.
const HEAT_PER_WORK: f32 = 10.0;
/// How long charcoal burns, in seconds, next to `Item::fuel`: half of what was in the wood has gone up in smoke.
const CHARCOAL: f32 = 40.0;

impl EngineSize {
    /// How many times as fast as a campfire it burns.
    pub fn burns(self) -> f32 {
        match self {
            EngineSize::Small => 1.0,
            EngineSize::Medium => 2.0,
            EngineSize::Large => 4.0,
        }
    }

    /// The most fuel that it holds, in seconds that a campfire would burn: enough for one day, two, and four.
    pub fn holds(self) -> f32 {
        match self {
            EngineSize::Small => 960.0,
            EngineSize::Medium => 3840.0,
            EngineSize::Large => 15360.0,
        }
    }

    /// How much of what it burns becomes work, 0 to 1, when it does the most.
    fn efficiency(self) -> f32 {
        match self {
            EngineSize::Small => 0.05,
            EngineSize::Medium => 0.08,
            EngineSize::Large => 0.12,
        }
    }

    /// How hard it pushes while it burns, and how much that gets less for each radian per second. It does the most work at
    /// half of its free speed.
    pub fn push(self) -> (f32, f32) {
        let most_work = self.efficiency() * self.burns() * FIRE_HEAT / HEAT_PER_WORK;
        let push = 4.0 * most_work / FREE_SPEED;
        (push, push / FREE_SPEED)
    }

    /// The heat that it gives off per second while it burns and turns this fast: all that doesn't become work.
    pub fn heat(self, speed: f32) -> f32 {
        let (push, drag) = self.push();
        let work = ((push - drag * speed.abs()) * speed.abs()).max(0.0);
        self.burns() * FIRE_HEAT - work * HEAT_PER_WORK
    }

    /// Where its other blocks are from the one with the axle, if it faces that way.
    pub fn rest(self, way: IVec3) -> impl Iterator<Item = IVec3> {
        let across = IVec3::Y.cross(way);
        let all = [across, IVec3::Y, across + IVec3::Y];
        let count = match self {
            EngineSize::Small => 0,
            EngineSize::Medium => 1,
            EngineSize::Large => 3,
        };
        all.into_iter().take(count)
    }

    /// Where the cell that its chimney is in is from the one with the axle, if it faces that way: right over the engine.
    pub fn chimney(self, way: IVec3) -> IVec3 {
        let across = IVec3::Y.cross(way);
        match self {
            EngineSize::Small => IVec3::Y,
            EngineSize::Medium => across + IVec3::Y,
            EngineSize::Large => across + IVec3::Y * 2,
        }
    }
}

impl Item {
    /// Whether it's plainly fuel, and not just something of wood that would burn.
    pub fn is_fuel(self) -> bool {
        match self {
            Item::Charcoal | Item::Coal | Item::Stick => true,
            Item::Block(block) => block.is_log() || block.is_planks(),
            _ => false,
        }
    }

    /// How long it burns in an engine, as in `Item::fuel`. Only what's plainly fuel does: axles and other things of wood are
    /// put next to one.
    pub fn engine_fuel(self) -> Option<f32> {
        match self {
            Item::Charcoal => Some(CHARCOAL),
            _ if self.is_fuel() => self.fuel(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;

    #[test]
    fn bigger_engines_hold_burn_heat_and_do_more_and_waste_less() {
        let of = |size: EngineSize| {
            let (push, _) = size.push();
            let work = push * FREE_SPEED / 4.0;
            let burned = size.burns() * FIRE_HEAT;
            let heat = size.heat(FREE_SPEED / 2.0);
            // Nothing is lost.
            assert!((heat + work * HEAT_PER_WORK - burned).abs() < 0.1, "{size:?}");
            assert!(heat < size.heat(0.0) && size.heat(0.0) == burned);
            [size.holds(), size.burns(), heat, work, work / burned, size.holds() / size.burns()]
        };
        let all = EngineSize::ALL.map(of);
        for pair in all.windows(2) {
            assert!(pair[0].iter().zip(&pair[1]).all(|(small, big)| small < big), "{all:?}");
        }
    }

    #[test]
    fn they_burn_fuel_but_not_what_is_put_next_to_them() {
        let burns = [Item::Charcoal, Item::Coal, Item::Stick, Item::Block(Block::Planks), Item::Block(Block::BirchLog)];
        assert!(burns.into_iter().all(|item| item.engine_fuel().is_some_and(|fuel| fuel > 0.0)));
        let stays = [Block::Axle, Block::WaterWheel, Block::SmallEngine, Block::Crate, Block::Stone];
        assert!(stays.into_iter().all(|block| Item::Block(block).engine_fuel().is_none()));
        // Charcoal has less in it than the log that it's made of.
        let log = Item::Block(Block::SpruceLog);
        assert!(CHARCOAL * (log.chars_into().unwrap() as f32) < log.engine_fuel().unwrap());
    }
}
