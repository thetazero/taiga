use glam::{IVec3, Vec3};
use std::sync::{Arc, OnceLock};
use taiga_sim::generate::WATER_LEVEL;
pub use taiga_sim::made::settle;
use taiga_sim::{Berry, Block, DAY, Input, Item, Land, Save, Sim, Weather, climate::YEAR, made};

pub const BERRIES: Item = Item::Berries(Berry::Blueberry);

/// What the tests run with, except for those of how worlds are generated. They're to pass with any: `SEED=7 cargo test`.
pub fn seed() -> u32 {
    std::env::var("SEED").map_or(1, |seed| seed.parse().expect("it's a number"))
}

/// A new world on land that doesn't depend on how worlds are generated: see `made`.
pub fn new(load_radius: i32) -> Sim {
    made::sim(seed(), load_radius)
}

pub fn load(save: &Save, load_radius: i32) -> Result<Sim, String> {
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

/// The top of the water by the shore of a lake, where it's three blocks deep. Of the lakes, it's one whose ice gets thick in
/// the first winter.
pub fn shallows() -> IVec3 {
    static FOUND: OnceLock<IVec3> = OnceLock::new();
    let shore = |i: i32| lake() - IVec3::X * (made::LAKE as i32 - 8) + IVec3::X * made::LAKES * i;
    let ice = |p: IVec3, day: f64| {
        let mut sim = new(1);
        (sim.time, sim.entities.me.player.pos) = (day * DAY, (p.as_vec3() + Vec3::Y).into());
        let mut sim = load(&sim.save(), 1).expect("it was just saved");
        sim.world.prepare(p.x, p.z);
        sim.world.at(p)
    };
    let is_icy = |p: &IVec3| ice(*p, 15.0) == Some(Block::ThickIce) && ice(*p, 11.0).is_some_and(Block::is_ice);
    *FOUND.get_or_init(|| (0..40).map(shore).find(is_icy).expect("one is cold"))
}

/// What to dig out for a canal, from one corner to the other: out of the west side of the river, and back in farther down.
pub fn canal() -> [(IVec3, IVec3); 3] {
    let dig = |x: i32, from: i32, to: i32| (IVec3::new(184, 52, from), IVec3::new(x, 64, to));
    [dig(made::river_x(-43), -44, -42), dig(186, -72, -42), dig(made::river_x(-71), -72, -70)]
}

/// Make level ground around a cell, this far to all sides: from how deep to how high up around it, with only air over it.
pub fn level(sim: &mut Sim, feet: IVec3, reach: i32, ys: std::ops::Range<i32>, ground: Block) {
    for (x, z) in (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| (x, z))) {
        for y in ys.clone() {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { ground } else { Block::Air });
        }
    }
}

/// Press and let go of the right mouse button.
pub fn click(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

/// Have the player take something they carry in their hand.
pub fn hold(sim: &mut Sim, item: Item) {
    assert!(sim.entities.me.inventory.take_in_hand(item), "there's no {item:?}");
}

/// Have them hold what's in the first slot with an item, or nothing.
pub fn hold_slot(sim: &mut Sim, item: Option<Item>) {
    let slot =
        sim.entities.me.inventory.slots().iter().position(|s| s.map(|s| s.0) == item).expect("there's such a slot");
    sim.entities.me.inventory.select(slot);
}

/// When a year starts whose first night is clear, with the evening before it and the morning after.
pub fn clear_year(sim: &Sim) -> f64 {
    let clear = |start: f64| {
        (18..34).all(|h| {
            let weather = Weather::new(sim.world.seed(), start + f64::from(h) / 24.0 * DAY);
            weather.at(sim.entities.me.player.pos).clouds == 0.0
        })
    };
    (0..100).map(|year| f64::from(year) * YEAR).find(|&start| clear(start)).expect("some night is clear")
}

/// Fetch everything that lies around.
pub fn fetch(sim: &mut Sim) {
    for drop in std::mem::take(&mut sim.entities.drops) {
        sim.entities.me.inventory.add(drop.item, drop.batch.count);
    }
}

/// Have the player finish cutting up every carcass, and take what's there then.
pub fn butcher(sim: &mut Sim) {
    let (before, slot) =
        ((sim.entities.me.player.yaw, sim.entities.me.player.pitch), sim.entities.me.inventory.selected());
    let empty = sim.entities.me.inventory.slots().iter().position(Option::is_none).expect("a hand is free");
    while let Some(carcass) = sim.entities.animals.iter_mut().find(|a| a.is_dead()) {
        carcass.pos = sim.entities.me.player.pos + Vec3::NEG_Z * 1.5;
        carcass.cut = 1.0;
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.8);
        sim.entities.me.inventory.select(empty);
        let left = sim.entities.animals.len();
        sim.tick(&Input { dig: true, ..Default::default() });
        assert!(sim.entities.animals.len() < left, "it's out of reach");
    }
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = before;
    sim.entities.me.inventory.select(slot);
    fetch(sim);
}

/// The worst storm of a winter, at its worst.
pub fn worst_storm(sim: &taiga_sim::Sim) -> f64 {
    let at = |time: f64| taiga_sim::Weather::new(sim.world.seed(), time).at(sim.entities.me.player.pos).temperature;
    let times = (0..((taiga_sim::climate::SPRING - taiga_sim::climate::WINTER) / 10.0) as u32)
        .map(|i| taiga_sim::climate::WINTER + f64::from(i) * 10.0);
    times.min_by(|a, b| at(*a).total_cmp(&at(*b))).unwrap()
}
