//! A steam engine is put up, fed, and turns the axle on it.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::block::EngineSize;
use taiga_sim::engines::Engine;
use taiga_sim::{Block, Input, Item, Player, made, places};

#[test]
fn an_engine_is_made_fed_and_turns_an_axle_until_it_is_taken_down() {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let floor = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
    for (x, z) in (-4..=4).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        (0..5).for_each(|y| sim.world.set(floor + IVec3::new(x, y, z), Block::Air));
        sim.world.set(floor + IVec3::new(x, -1, z), Block::Planks);
    }
    sim.entities.me.player = Player::at(floor.as_vec3() + Vec3::new(0.5, 0.0, -2.0));
    let click = |sim: &mut taiga_sim::Sim, item: Item, at: Vec3| {
        assert!(sim.entities.me.inventory.take_in_hand(item));
        sim.entities.me.player.look_at(floor.as_vec3() + at);
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
    };
    let engine = Item::Block(Block::LargeEngine);
    sim.entities.me.inventory.add(Item::named("steel ingot").unwrap(), 24);
    sim.entities.me.inventory.add(Item::Block(Block::Axle), 1);
    sim.entities.me.inventory.add(Item::Coal, 2);
    assert!(sim.entities.me.inventory.craft(taiga_sim::RECIPES.iter().find(|r| r.makes.0 == engine).unwrap()));

    // There's no room for all of it yet. It faces away from the player, along z, so the rest of it goes along x.
    let on_floor = Vec3::new(0.5, 0.0, 0.5);
    let corner = floor + IVec3::new(1, 1, 0);
    sim.world.set(corner, Block::Planks);
    click(&mut sim, engine, on_floor);
    assert_eq!(sim.world.at(floor), Some(Block::Air));
    sim.world.set(corner, Block::Air);
    click(&mut sim, engine, on_floor);
    assert_eq!(sim.engine_at(corner), Some((floor, EngineSize::Large)));

    (1..4).for_each(|z| sim.world.set(floor + IVec3::Z * z, Block::Axle));
    let speed = |sim: &taiga_sim::Sim| {
        let end = floor + IVec3::Z * 3;
        sim.shafts.iter().find(|s| s.cells().any(|p| places::same(p, end))).map_or(0.0, |s| s.speed)
    };
    let wait = |sim: &mut taiga_sim::Sim| (0..180).for_each(|_| sim.tick(&Input::default()));
    wait(&mut sim);
    assert_eq!(speed(&sim), 0.0);
    // Into any block of it.
    click(&mut sim, Item::Coal, Vec3::new(1.2, 0.5, 0.0));
    assert_eq!(sim.entities.me.inventory.count(Item::Coal), 1);
    wait(&mut sim);
    assert!(speed(&sim) > 1.0, "{}", speed(&sim));

    // It goes on after a save.
    let mut saved = made::load(&sim.save(), 2).unwrap();
    saved.collapses = false;
    wait(&mut saved);
    assert!(speed(&saved) > 1.0, "{}", speed(&saved));

    let hits = |sim: &taiga_sim::Sim| {
        sim.entities.drops.iter().any(|d| d.item() == engine) || sim.entities.me.inventory.count(engine) > 0
    };
    for _ in 0..60 * 5 {
        sim.tick(&Input { dig: true, ..Default::default() });
        if hits(&sim) {
            break;
        }
    }
    assert!(hits(&sim));
    assert_eq!((sim.world.at(floor), sim.world.at(corner)), (Some(Block::Air), Some(Block::Air)));
    assert!(sim.engines.is_empty());
    // It only turns on for a while.
    let before = speed(&sim);
    wait(&mut sim);
    assert!(speed(&sim) < before);
}

#[test]
fn an_engine_heats_a_room_and_fills_it_with_smoke() {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let floor = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
    for (x, z) in (-3..=3).flat_map(|x: i32| (-3..=3).map(move |z: i32| (x, z))) {
        for y in -1..=4 {
            let is_wall = x.abs() == 3 || z.abs() == 3 || y == -1 || y == 4;
            sim.world.set(floor + IVec3::new(x, y, z), if is_wall { Block::Planks } else { Block::Air });
        }
    }
    let wait = |sim: &mut taiga_sim::Sim| (0..60 * 20).for_each(|_| sim.tick(&Input::default()));
    let head = floor + IVec3::new(0, 1, -1);
    sim.entities.me.player = Player::at((head - IVec3::Y).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.put_engine(floor, EngineSize::Medium, Engine::new(IVec3::Z, 0.0));
    wait(&mut sim);
    let room = |sim: &taiga_sim::Sim| {
        let high = sim.world.smoke_at(head + IVec3::Y * 2);
        (sim.world.room_temperature(head).unwrap(), high)
    };
    let (cold, clear) = room(&sim);
    sim.put_engine(floor, EngineSize::Medium, Engine::new(IVec3::Z, 900.0));
    wait(&mut sim);
    let (warm, smoky) = room(&sim);
    assert!(warm > cold + 8.0 && clear == 0.0 && smoky > 0.0, "{cold} {warm} {clear} {smoky}");
}
