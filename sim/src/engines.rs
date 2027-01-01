//! Steam engines: they burn wood, charcoal or coal, and turn the axle they're on. What of that doesn't become work comes off
//! as heat. Bigger ones burn more at a time, and more of it becomes work.
//!
//! One is a single block with the axle in it, and bigger ones have more blocks beside and over that, which are all the same.
//! Which way it faces and what's left of its fuel is in `Sim::engines`, by the block with the axle.

use crate::block::EngineSize;
use crate::{Block, Item, Setting, Sim, Sound, TICK};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// How often steam is let out while it turns once.
const BEATS: f32 = 4.0;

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

    /// The heat that it gives off right now, per second.
    pub(crate) fn heat(&self, size: EngineSize) -> f32 {
        size.heat(self.speed)
    }
}

/// Whether steam is let out while it turns from one angle to another.
pub(crate) fn beats(from: f32, to: f32) -> bool {
    let beat = |angle: f32| (angle / TAU * BEATS).floor();
    beat(from) != beat(to)
}

impl Setting {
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
}

impl Sim {
    /// Put one somewhere, whatever's there.
    pub fn put_engine(&mut self, p: IVec3, size: EngineSize, engine: Engine) {
        self.world.set(p, size.block());
        size.rest(engine.way).for_each(|d| self.world.set(p + d, Block::EnginePart));
        self.engines.insert(p, engine);
    }
}

impl Setting {
    /// Take away all of one but the block with the axle.
    pub(crate) fn take_apart(&mut self, p: IVec3, size: EngineSize) {
        let Some(engine) = self.engines.remove(&p) else { return };
        for rest in size.rest(engine.way).map(|d| p + d) {
            if self.world.at(rest) == Some(Block::EnginePart) {
                self.world.set(rest, self.world.left_without(rest));
            }
        }
    }
}

impl Sim {
    /// Put a piece of fuel in, if there's room for it. Returns whether there was.
    pub(crate) fn stoke(&mut self, p: IVec3, item: Item) -> bool {
        let Some(fuel) = item.engine_fuel() else { return false };
        let Some((at, size)) = self.engine_at(p) else { return false };
        let Some(engine) = self.around.engines.get_mut(&at) else { return false };
        if engine.fuel + fuel > size.holds() || !self.entities.me.inventory.take(item, 1) {
            return false;
        }
        engine.fuel += fuel;
        true
    }

    pub(crate) fn tick_engines(&mut self) {
        let world = &self.around.world;
        self.around.engines.retain(|&p, _| world.at(p).is_none_or(|b| b.engine().is_some()));
        self.engines.values_mut().for_each(|engine| engine.speed = 0.0);
        let mut heard = Vec::new();
        for shaft in &self.around.shafts {
            for p in shaft.cells() {
                let Some(engine) = self.around.engines.get_mut(&p) else { continue };
                engine.speed = shaft.speed;
                if engine.burns() && beats(shaft.turned(0.0), shaft.turned(1.0)) {
                    heard.push(p);
                }
            }
        }
        for p in heard {
            self.make_noise(None, Sound::Chuff, p.as_vec3() + Vec3::splat(0.5));
        }
        for (&p, engine) in self.around.engines.iter_mut() {
            // Where it isn't loaded, nothing needs the work, and nobody knows how big it is.
            if let Some(size) = self.around.world.at(p).and_then(Block::engine) {
                engine.fuel = (engine.fuel - TICK * size.burns()).max(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
