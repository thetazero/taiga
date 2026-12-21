//! Where there's a fire, whatever it burns in: a campfire, a steam engine or a locomotive. All that minds fires or their smoke
//! goes by this: animals, bees, and what's stored near them. Coals aren't one, nor are torches, which are too small to smoke:
//! animals fear those too, see `Sim::burning`.

use crate::block::EngineSize;
use crate::heat::lets_air_by;
use crate::torus::off;
use crate::{Block, Sim, World};
use glam::IVec3;

/// Something that burns with flames.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Fire {
    pub at: IVec3,
    /// The cell that its smoke rises from: its own, or the top of an engine, below the chimney.
    pub smokes: IVec3,
}

impl Fire {
    /// How far below a place its smoke rises from, if that's right below, and nothing in between is in the way.
    pub fn smokes_below(&self, world: &World, p: IVec3) -> Option<i32> {
        let up = off(p, self.smokes);
        let free = |y| world.at(p - IVec3::Y * y).is_some_and(lets_air_by);
        (up.x == 0 && up.z == 0 && up.y > 0 && (1..up.y).all(free)).then_some(up.y)
    }
}

impl Sim {
    /// All that burn.
    pub(crate) fn lit_fires(&self) -> impl Iterator<Item = Fire> {
        let campfires = self.fires.iter().filter(|(_, fuel)| **fuel > 0.0).map(|(&at, _)| Fire { at, smokes: at });
        let engines = self.engines.iter().filter(|(_, engine)| engine.burns()).map(|(&at, engine)| {
            // Where it isn't loaded, nobody knows how big it is.
            let size = self.world.at(at).and_then(Block::engine).unwrap_or(EngineSize::Small);
            Fire { at, smokes: at + size.chimney(engine.way) - IVec3::Y }
        });
        let locomotives = self.sleds.iter().filter(|sled| sled.motor.is_some_and(|motor| motor.burns()));
        let locomotives =
            locomotives.map(|sled| Fire { at: sled.cell(), smokes: sled.chimney(1.0).floor().as_ivec3() });
        campfires.chain(engines).chain(locomotives)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::Engine;
    use crate::sleds::SledKind;
    use crate::trains::Motor;
    use crate::{COALS, Sled, made};

    /// High up, where there's only air.
    const AT: IVec3 = IVec3::new(4, 300, 4);

    fn with_engine(size: EngineSize, fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.put_engine(AT, size, Engine::new(IVec3::Z, fuel));
        sim
    }

    fn with_locomotive(fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        let mut car = Sled::at(AT.as_vec3() + 0.5, 0.0);
        (car.kind, car.motor) = (SledKind::EngineCar, Some(Motor::new(fuel)));
        sim.sleds.push(car);
        sim
    }

    fn with_campfire(fuel: f32) -> Sim {
        let mut sim = made::sim(1, 1);
        sim.world.set(AT, Block::of_fire(fuel));
        sim.fires.insert(AT, fuel);
        sim
    }

    #[test]
    fn animals_bees_and_racks_agree_on_what_burns() {
        let engines = |fuel| EngineSize::ALL.map(|size| with_engine(size, fuel));
        let of = |fuel| engines(fuel).into_iter().chain([with_locomotive(fuel)]);
        let lit = of(100.0).chain([with_campfire(100.0)]).map(|sim| (sim, true));
        let out = of(0.0).chain([with_campfire(-COALS / 4.0)]).map(|sim| (sim, false));
        for (i, (sim, burns)) in lit.chain(out).enumerate() {
            // Where its smoke is, if there is any.
            let (smokes, fires) = match sim.lit_fires().next() {
                Some(fire) => (fire.smokes, sim.lit_fires().collect::<Vec<_>>()),
                None => (AT + IVec3::Y, Vec::new()),
            };
            let over = smokes + IVec3::Y * 2;
            assert_eq!(fires.len(), usize::from(burns), "{i}");
            assert_eq!(sim.burning().count(), usize::from(burns), "{i}");
            assert_eq!(sim.is_smoked(over), burns, "{i}");
            assert_eq!(sim.heat.smoke_passing(&sim.world, &fires, over) > 0.0, burns, "{i}");
        }
    }

    #[test]
    fn smoke_of_engines_comes_out_of_their_chimney() {
        for size in EngineSize::ALL {
            let mut sim = with_engine(size, 100.0);
            let fire = sim.lit_fires().next().unwrap();
            assert!(sim.engine_at(fire.smokes).is_some(), "{size:?}: it's on the engine");
            let over = fire.smokes + IVec3::Y;
            assert_eq!(sim.world.at(over), Some(Block::Air), "{size:?}: nothing's over that");
            assert_eq!(fire.smokes_below(&sim.world, over + IVec3::Y), Some(2));
            assert_eq!(fire.smokes_below(&sim.world, over + IVec3::X), None, "it's beside it");
            sim.world.set(over, Block::Planks);
            assert_eq!(fire.smokes_below(&sim.world, over + IVec3::Y), None, "something's in the way");
        }
    }
}
