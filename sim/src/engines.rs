//! Steam engines: they burn wood, charcoal or coal, and turn the axle they're on. What of that doesn't become work comes off
//! as heat. Bigger ones burn more at a time, and more of it becomes work.
//!
//! One is a single block with the axle in it, and bigger ones have more blocks beside and over that, which are all the same.
//! Which way it faces and what's left of its fuel is in `Sim::engines`, by the block with the axle.

use crate::block::EngineSize;
use crate::heat::FIRE_HEAT;
use crate::{Block, Item, Sim, Sound, TICK};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// How fast one turns that nothing holds back, in radians per second.
const FREE_SPEED: f32 = 3.0;
/// How much heat becomes a unit of work: a push of 1 at 1 radian per second, for a second. With this, a small engine does
/// about as much as a windmill in a storm.
const HEAT_PER_WORK: f32 = 10.0;
/// How often steam is let out while it turns once.
const BEATS: f32 = 4.0;
/// How long charcoal burns, in seconds, next to `Item::fuel`: half of what was in the wood has gone up in smoke.
const CHARCOAL: f32 = 40.0;

impl EngineSize {
    /// How many times as fast as a campfire it burns.
    pub(crate) fn burns(self) -> f32 {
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
    pub(crate) fn push(self) -> (f32, f32) {
        let most_work = self.efficiency() * self.burns() * FIRE_HEAT / HEAT_PER_WORK;
        let push = 4.0 * most_work / FREE_SPEED;
        (push, push / FREE_SPEED)
    }

    /// The heat that it gives off per second while it burns and turns this fast: all that doesn't become work.
    pub(crate) fn heat(self, speed: f32) -> f32 {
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

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Engine {
    /// From its firebox to the end that the axle comes out of.
    pub way: IVec3,
    /// What's left to burn, in seconds that a campfire would. It burns for as long as there's any.
    pub fuel: f32,
    /// How fast it turned in the last tick.
    #[serde(skip)]
    speed: f32,
}

impl Engine {
    pub fn new(way: IVec3, fuel: f32) -> Self {
        Self { way, fuel, speed: 0.0 }
    }

    pub fn burns(&self) -> bool {
        self.fuel > 0.0
    }
}

impl Item {
    /// How long it burns in an engine, as in `Item::fuel`. Only what's plainly fuel does: axles and other things of wood are
    /// put next to one.
    pub fn engine_fuel(self) -> Option<f32> {
        match self {
            Item::Charcoal => Some(CHARCOAL),
            Item::Coal | Item::Stick => self.fuel(),
            Item::Block(block) if block.is_log() || block.is_planks() => self.fuel(),
            _ => None,
        }
    }
}

/// Whether steam is let out while it turns from one angle to another.
pub(crate) fn beats(from: f32, to: f32) -> bool {
    let beat = |angle: f32| (angle / TAU * BEATS).floor();
    beat(from) != beat(to)
}

impl Sim {
    /// The engine that a cell is part of: where its axle is, and how big it is.
    pub fn engine_at(&self, p: IVec3) -> Option<(IVec3, EngineSize)> {
        let block = self.world.at(p)?;
        if let Some(size) = block.engine() {
            return Some((p, size));
        }
        if block != Block::EnginePart {
            return None;
        }
        let ways = crate::block::WAYS.into_iter();
        let from = ways.flat_map(|way| EngineSize::Large.rest(way).map(move |d| (way, d)));
        from.into_iter().find_map(|(way, d)| {
            self.engines.get(&(p - d)).filter(|engine| engine.way == way)?;
            let size = self.world.at(p - d)?.engine()?;
            size.rest(way).any(|rest| rest == d).then_some((p - d, size))
        })
    }

    /// Put one somewhere, whatever's there.
    pub fn put_engine(&mut self, p: IVec3, size: EngineSize, engine: Engine) {
        self.world.set(p, size.block());
        size.rest(engine.way).for_each(|d| self.world.set(p + d, Block::EnginePart));
        self.engines.insert(p, engine);
    }

    /// Take away all of one but the block with the axle.
    pub(crate) fn take_apart(&mut self, p: IVec3, size: EngineSize) {
        let Some(engine) = self.engines.remove(&p) else { return };
        for rest in size.rest(engine.way).map(|d| p + d) {
            if self.world.at(rest) == Some(Block::EnginePart) {
                self.world.set(rest, self.world.left_without(rest));
            }
        }
    }

    /// Put a piece of fuel in, if there's room for it. Returns whether there was.
    pub(crate) fn stoke(&mut self, p: IVec3, item: Item) -> bool {
        let Some(fuel) = item.engine_fuel() else { return false };
        let Some((at, size)) = self.engine_at(p) else { return false };
        let Some(engine) = self.engines.get_mut(&at) else { return false };
        if engine.fuel + fuel > size.holds() || !self.inventory.take(item, 1) {
            return false;
        }
        engine.fuel += fuel;
        true
    }

    pub(crate) fn tick_engines(&mut self) {
        let world = &self.world;
        self.engines.retain(|&p, _| world.at(p).is_none_or(|b| b.engine().is_some()));
        self.engines.values_mut().for_each(|engine| engine.speed = 0.0);
        let mut heard = Vec::new();
        for shaft in &self.shafts {
            for p in shaft.cells() {
                let Some(engine) = self.engines.get_mut(&p) else { continue };
                engine.speed = shaft.speed;
                if engine.burns() && beats(shaft.turned(0.0), shaft.turned(1.0)) {
                    heard.push(p);
                }
            }
        }
        for p in heard {
            self.make_noise(Sound::Chuff, p.as_vec3() + Vec3::splat(0.5));
        }
        for (&p, engine) in self.engines.iter_mut() {
            // Where it isn't loaded, nothing needs the work, and nobody knows how big it is.
            if let Some(size) = self.world.at(p).and_then(Block::engine) {
                engine.fuel = (engine.fuel - TICK * size.burns()).max(0.0);
            }
        }
    }

    /// Those that burn, with those in trains, the heat that each gives off, per second, and how many times as fast as a
    /// campfire it burns.
    pub(crate) fn engine_heat(&self) -> impl Iterator<Item = (IVec3, f32, f32)> {
        let standing = self.engines.iter().filter(|(_, engine)| engine.burns()).filter_map(|(&p, engine)| {
            let size = self.world.at(p)?.engine()?;
            Some((p, size.heat(engine.speed), size.burns()))
        });
        standing.chain(self.motor_heat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn steam_is_let_out_as_often_either_way() {
        for way in [1.0, -1.0] {
            let angle = |i: i32| way * (0.01 + i as f32 / 1000.0 * TAU);
            assert_eq!((0..1000).filter(|&i| beats(angle(i), angle(i + 1))).count(), BEATS as usize);
        }
    }

    #[test]
    fn every_block_of_one_knows_which_it_is_part_of() {
        let mut sim = crate::made::sim(1, 1);
        let at = IVec3::new(4, 300, 4);
        for way in crate::block::WAYS {
            // Two right next to each other.
            let other = at + EngineSize::Large.rest(way).next().unwrap() * 2;
            for p in [at, other] {
                sim.put_engine(p, EngineSize::Large, Engine::new(way, 0.0));
            }
            for p in [at, other] {
                for cell in EngineSize::Large.rest(way).map(|d| p + d).chain([p]) {
                    assert_eq!(sim.engine_at(cell), Some((p, EngineSize::Large)));
                }
            }
            for p in [at, other] {
                sim.take_apart(p, EngineSize::Large);
                assert!(EngineSize::Large.rest(way).all(|d| sim.world.at(p + d) == Some(Block::Air)));
            }
        }
    }
}
