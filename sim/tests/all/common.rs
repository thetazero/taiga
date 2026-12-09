use glam::IVec3;
use std::sync::Arc;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Land, Sim, made};

/// What the tests run with, except for those of how worlds are generated. They're to pass with any: `SEED=7 cargo test`.
pub fn seed() -> u32 {
    std::env::var("SEED").map_or(1, |seed| seed.parse().expect("it's a number"))
}

/// A new world on land that doesn't depend on how worlds are generated: see `made`.
pub fn new(load_radius: i32) -> Sim {
    made::sim(seed(), load_radius)
}

pub fn load(save: &str, load_radius: i32) -> Result<Sim, String> {
    made::load(save, load_radius)
}

/// The land of a new world.
pub fn land() -> Arc<Land> {
    made::land(seed())
}

/// The top of the water in the middle of a lake, which is deep.
pub fn lake() -> IVec3 {
    IVec3::new(made::LAKES / 2, WATER_LEVEL, made::LAKES / 2)
}

/// The top of the water by the shore of that lake, where it's a few blocks deep.
pub fn shallows() -> IVec3 {
    lake() - IVec3::X * (made::LAKE as i32 - 8)
}

/// What to dig out for a canal, from one corner to the other: out of the west side of the river, and back in farther down.
pub fn canal() -> [(IVec3, IVec3); 3] {
    let dig = |x: i32, from: i32, to: i32| (IVec3::new(184, 52, from), IVec3::new(x, 64, to));
    [dig(made::river_x(-43), -44, -42), dig(186, -72, -42), dig(made::river_x(-71), -72, -70)]
}

/// Fetch everything that lies around.
pub fn fetch(sim: &mut Sim) {
    for drop in std::mem::take(&mut sim.drops) {
        sim.inventory.add(drop.item, drop.batch.count);
    }
}
