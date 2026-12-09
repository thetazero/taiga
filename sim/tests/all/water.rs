use crate::common;
use glam::IVec3;
use taiga_sim::chunk::SIZE;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Block, ChunkPos, DAY, Input, Land, Sim};

/// Whether a block is the last of the land, with water along -x from it, and at least 12 blocks of land the other way.
fn is_shore(land: &Land, p: IVec3) -> bool {
    let is_land = |x: i32, z: i32| land.ground(p.x + x, p.z + z) >= WATER_LEVEL;
    let is_lake = (-2..4).all(|x| (-2..=2).all(|z| land.level(p.x + x, p.z + z) == WATER_LEVEL));
    is_lake && is_land(0, 0) && !is_land(-1, 0) && (1..12).all(|x| (-1..=1).all(|z| is_land(x, z)))
}

/// Somewhere on a shore, at the level of the water.
fn find_shore(mut suits: impl FnMut(IVec3) -> bool) -> IVec3 {
    let land = common::land();
    let mut columns = (-400..400).flat_map(|z| (-400..400).map(move |x| IVec3::new(x, WATER_LEVEL, z)));
    columns.find(|&p| is_shore(&land, p) && suits(p)).expect("a shore")
}

/// A player on a shore, and where it is.
fn shore() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    // Where it isn't frozen.
    let mut seen = std::collections::HashSet::new();
    let p = find_shore(|p| {
        seen.insert(ChunkPos::of_block(p.x, p.z)) && {
            sim.world.prepare(p.x, p.z);
            at(&sim, p - IVec3::X).is_water()
        }
    });
    sim.player.pos = sim.world.prepare(p.x, p.z);
    assert_eq!(at(&sim, p - IVec3::X), Block::Water);
    (sim, p)
}

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

fn dig(sim: &mut Sim, p: IVec3) {
    sim.world.set(p, Block::Air);
    flow(sim);
}

/// Give water time to get somewhere.
fn flow(sim: &mut Sim) {
    for _ in 0..60 * 12 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

#[test]
fn water_floods_a_hole_beside_it_and_does_not_go_down() {
    let (mut sim, p) = shore();
    dig(&mut sim, p);
    assert_eq!(at(&sim, p), Block::Water);
    assert_eq!(at(&sim, p - IVec3::X), Block::Water);
    dig(&mut sim, p + IVec3::Y);
    assert_eq!(at(&sim, p + IVec3::Y), Block::Air, "above the water");
    dig(&mut sim, p - IVec3::Y);
    assert_eq!(at(&sim, p - IVec3::Y), Block::Water);
}

#[test]
fn linking_a_dry_hole_to_water_floods_all_of_it() {
    let (mut sim, p) = shore();
    let hole: Vec<_> = (2..6).flat_map(|x| (-2..3).map(move |y| p + IVec3::new(x, -y, 0))).collect();
    for &q in &hole {
        dig(&mut sim, q);
    }
    assert!(hole.iter().all(|&q| at(&sim, q) == Block::Air), "it starts dry");
    // A shaft in the shore, and a tunnel from the bottom of it: water comes up at the other end.
    for y in 0..3 {
        dig(&mut sim, p - IVec3::Y * y);
    }
    assert!(hole.iter().all(|&q| at(&sim, q) == Block::Air), "it isn't linked yet");
    dig(&mut sim, p + IVec3::new(1, -2, 0));
    for q in hole {
        let expected = if q.y > WATER_LEVEL { Block::Air } else { Block::Water };
        assert_eq!(at(&sim, q), expected, "{}", q - p);
    }
}

#[test]
fn flooded_places_are_saved() {
    let (mut sim, p) = shore();
    dig(&mut sim, p + IVec3::X);
    dig(&mut sim, p);
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(at(&loaded, p), Block::Water);
    assert_eq!(at(&loaded, p + IVec3::X), Block::Water);
}

/// Like one dug before water flowed.
#[test]
fn dry_holes_in_a_save_flood() {
    let (mut sim, p) = shore();
    dig(&mut sim, p);
    let hole = |block| format!("block {} {} {} {block}\n", p.x, p.y, p.z);
    let save = sim.save();
    let dry = save.replace(&hole("water"), &hole("air"));
    assert_ne!(save, dry);
    let mut sim = common::load(&dry, 3).unwrap();
    flow(&mut sim);
    assert_eq!(at(&sim, p), Block::Water);
}

/// Where the hole is in one chunk and the water in the next, which isn't loaded at first.
#[test]
fn water_goes_on_into_chunks_as_they_load() {
    let land = common::land();
    let p = find_shore(|p| {
        let dry = |z: i32| land.ground(p.x, p.z + z) >= WATER_LEVEL;
        p.x.rem_euclid(SIZE) == 0 && (1..SIZE - 1).contains(&p.z.rem_euclid(SIZE)) && dry(1) && dry(-1)
    });
    let mut sim = common::new(3);
    // Only as far as the hole's chunk.
    sim.world.prepare(p.x + 2 * SIZE, p.z);
    assert_eq!(sim.world.at(p - IVec3::X), None);
    sim.world.set(p, Block::Air);
    assert_eq!(at(&sim, p), Block::Air);
    sim.player.pos = sim.world.prepare(p.x, p.z);
    flow(&mut sim);
    assert_eq!(at(&sim, p), Block::Water);
}

#[test]
fn doors_hold_water_until_opened() {
    let (mut sim, p) = shore();
    sim.world.set(p, Block::Door);
    dig(&mut sim, p + IVec3::X);
    assert_eq!(at(&sim, p + IVec3::X), Block::Air);
    sim.world.set(p, Block::OpenDoor);
    flow(&mut sim);
    assert_eq!(at(&sim, p), Block::OpenDoor);
    assert_eq!(at(&sim, p + IVec3::X), Block::Water);
}

#[test]
fn water_puts_out_fires() {
    let (mut sim, p) = shore();
    sim.time = DAY / 2.0;
    let fire = p + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.tick(&Input::default());
    assert!(sim.fires.contains_key(&fire));
    dig(&mut sim, p);
    sim.tick(&Input::default());
    assert_eq!(at(&sim, fire), Block::Water);
    assert!(sim.fires.is_empty());
}
