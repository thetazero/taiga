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

/// What's dug makes waves, but they don't come and go as blocks.
#[test]
fn water_does_not_flicker_where_a_shore_is_dug_away() {
    let (mut sim, p) = shore();
    sim.animals.spawning = false;
    sim.animals.all.clear();
    let around: Vec<_> =
        (-4..8).flat_map(|x| (-6..=6).flat_map(move |z| (-1..=1).map(move |y| p + IVec3::new(x, y, z)))).collect();
    let wet = |sim: &Sim| around.iter().map(|&q| at(sim, q).is_water()).collect::<Vec<_>>();
    let (mut before, mut changes) = (wet(&sim), vec![0; around.len()]);
    for (x, z) in (0..5).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        for y in (0..=2).rev() {
            sim.world.set(p + IVec3::new(x, y, z), Block::Air);
        }
        for _ in 0..90 {
            (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input::default());
            let now = wet(&sim);
            for (i, n) in changes.iter_mut().enumerate() {
                *n += u32::from(now[i] != before[i]);
            }
            before = now;
        }
    }
    let most = changes.iter().max().unwrap();
    assert!(*most <= 2, "one changed {most} times");
}

#[test]
fn linking_a_dry_hole_to_water_floods_all_of_it() {
    let (mut sim, p) = shore();
    let hole: Vec<_> = (2..6).flat_map(|x| (-2..3).map(move |y| p + IVec3::new(x, -y, 0))).collect();
    hole.iter().for_each(|&q| sim.world.set(q, Block::Air));
    flow(&mut sim);
    assert!(hole.iter().all(|&q| at(&sim, q) == Block::Air), "it starts dry");
    // A shaft in the shore, and a tunnel from the bottom of it: water comes up at the other end.
    (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Air));
    flow(&mut sim);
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

#[test]
fn dry_holes_in_a_save_flood() {
    let (mut sim, p) = shore();
    dig(&mut sim, p);
    let mut save = sim.save();
    let pos = ChunkPos::of_block(p.x, p.z);
    let (_, chunk) = save.chunks.iter_mut().find(|((x, z), _)| ChunkPos::new(*x, *z) == pos).unwrap();
    assert_eq!(chunk.block(p), Some("water"));
    chunk.set_block(p, "air");
    let mut sim = common::load(&save, 3).unwrap();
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

/// Water gets past what doesn't fill its cell, and stands around it, also in a world that's loaded again.
#[test]
fn water_flows_through_slabs_stairs_and_fences() {
    let (mut sim, p) = shore();
    let row = [Block::Fence, Block::Slab, Block::Stairs, Block::ThinSpruceLog, Block::Ladder];
    let cells: Vec<_> = (0..row.len() as i32).map(|x| p + IVec3::X * x).collect();
    let end = p + IVec3::X * row.len() as i32;
    cells.iter().zip(row).for_each(|(&q, block)| sim.world.set(q, block));
    dig(&mut sim, end);
    let is_there = |sim: &Sim| cells.iter().zip(row).all(|(&q, block)| at(sim, q) == block && sim.world.has_water(q));
    assert!(is_there(&sim));
    assert_eq!(at(&sim, end), Block::Water);
    assert!(sim.world.fill(cells[1]) > 0.7, "it's level with the rest");
    assert!(is_there(&common::load(&sim.save(), 3).unwrap()));
    // It runs off again.
    sim.world.set(cells[0], Block::Stone);
    (1..=7).for_each(|y| sim.world.set(end - IVec3::Y * y, Block::Air));
    flow(&mut sim);
    // But for a film, which takes longer to soak in.
    assert!(cells[1..].iter().all(|&q| !sim.world.has_water(q) || sim.world.fill(q) < 0.1));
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
