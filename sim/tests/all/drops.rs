//! Items that lie in the world.

use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::{Block, Cure, DAY, Input, Item, Meat, Piece, Point, SLOTS, Sim};

const RAW_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Raw);

const PLANKS: Item = Item::Block(Block::Planks);

/// On a wide floor, with nothing else around.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = DAY / 2.0;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 8, -3..12, Block::Dirt);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    run(&mut sim, 10, Input::default());
    (sim, feet)
}

fn run(sim: &mut Sim, ticks: u32, input: Input) {
    for _ in 0..ticks {
        (sim.entities.me.vitals.warmth, sim.entities.me.vitals.food) = (100.0, 100.0);
        sim.tick(&input);
    }
}

/// Break planks three blocks ahead, as high as the eyes. Returns where they were.
fn break_planks(sim: &mut Sim, feet: IVec3) -> IVec3 {
    let p = feet + IVec3::new(0, 1, -3);
    sim.world.set(p, Block::Planks);
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, 0.0);
    for _ in 0..90 {
        let dig = sim.world.at(p) == Some(Block::Planks);
        run(sim, 1, Input { dig, ..Default::default() });
    }
    p
}

#[test]
fn what_is_broken_falls_and_is_picked_up() {
    let (mut sim, feet) = flat();
    let p = break_planks(&mut sim, feet);
    assert_eq!((sim.entities.drops.len(), sim.entities.me.inventory.count(PLANKS)), (1, 0));
    let drop = &sim.entities.drops[0];
    assert!((drop.pos.y - feet.y as f32).abs() < 0.01, "on the ground: {}", drop.pos);
    assert!((drop.pos - p.as_vec3().into() - 0.5).with_y(0.0).length() < 1.0);
    run(&mut sim, 30, Input { walk: Vec2::Y, ..Default::default() });
    assert_eq!((sim.entities.drops.len(), sim.entities.me.inventory.count(PLANKS)), (0, 1));
}

#[test]
fn items_lie_in_heaps() {
    let (mut sim, feet) = flat();
    for _ in 0..8 {
        break_planks(&mut sim, feet);
    }
    assert!(sim.entities.drops.len() < 5, "{}", sim.entities.drops.len());
    assert_eq!(sim.entities.drops.iter().map(|d| d.batch.count).sum::<u32>(), 8);
}

#[test]
fn items_stay_on_top() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    let cell = sim.entities.drops[0].pos.floor().as_ivec3();
    let height = |sim: &Sim| sim.entities.drops[0].pos.y - feet.y as f32;
    for (block, expected) in [(Block::Snow4, 0.5), (Block::Dirt, 1.0), (Block::Air, 0.0)] {
        sim.world.set(cell, block);
        run(&mut sim, 60, Input::default());
        assert!((height(&sim) - expected).abs() < 0.01, "{block:?}: {}", height(&sim));
    }
    // Under a low ceiling, they get out sideways.
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        sim.world.set(cell + IVec3::new(x, 1, z), Block::Dirt);
    }
    sim.world.set(cell, Block::Dirt);
    run(&mut sim, 60, Input::default());
    assert!(height(&sim).abs() < 0.01 && sim.entities.drops[0].pos.floor().as_ivec3() != cell);
}

#[test]
fn items_fall_through_leaves_but_not_planks() {
    for (floor, up) in [(Block::SpruceLeaves, 0.0), (Block::Planks, 1.0)] {
        let (mut sim, feet) = flat();
        // Right under what's broken.
        sim.world.set(feet - IVec3::Z * 3, floor);
        break_planks(&mut sim, feet);
        assert!(
            (sim.entities.drops[0].pos.y - feet.y as f32 - up).abs() < 0.01,
            "{floor:?}: {}",
            sim.entities.drops[0].pos
        );
    }
}

#[test]
fn items_float() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    let cell = sim.entities.drops[0].pos.floor().as_ivec3();
    // In a well.
    for (x, y, z) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().flat_map(|(x, z)| [(x, 0, z), (x, 1, z)]) {
        sim.world.set(cell + IVec3::new(x, y, z), Block::Stone);
    }
    sim.world.set(cell, Block::Water);
    sim.world.set(cell + IVec3::Y, Block::Water);
    run(&mut sim, 180, Input::default());
    let height = sim.entities.drops[0].pos.y - cell.y as f32;
    assert!((height - 1.85).abs() < 0.05, "{height}");
}

#[test]
fn items_are_saved() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    let loaded = common::load(&sim.save(), 3).unwrap();
    let all = |sim: &Sim| sim.entities.drops.iter().map(|d| (d.item, d.batch, d.pos)).collect::<Vec<_>>();
    assert_eq!(all(&loaded), all(&sim));
}

#[test]
fn food_goes_bad_where_it_lies() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    sim.entities.drops[0].item = RAW_MEAT;
    sim.entities.drops[0].batch.rot = 0.9999;
    run(&mut sim, 600, Input::default());
    assert_eq!(sim.entities.drops[0].item, Item::Rotten);
}

#[test]
fn what_you_carried_drops_where_you_died() {
    let (mut sim, _) = flat();
    let died = sim.entities.me.player.pos;
    // A bed to respawn by, out of reach.
    let bed = died.floor().as_ivec3() + IVec3::new(6, 0, 6);
    sim.world.set(bed, Block::BedSouth);
    sim.world.set(bed + IVec3::Z, Block::BedHeadSouth);
    sim.entities.me.inventory.add(PLANKS, 70);
    sim.entities.me.inventory.add(RAW_MEAT, 3);
    sim.entities.me.inventory.add(Item::Hatchet, 2);
    sim.entities.me.inventory.wear(Item::Hatchet, 20);
    sim.entities.me.player.health = 0.0;
    sim.tick(&Input::default());
    assert!(sim.entities.me.death.is_some());
    // It works from the death screen of a save, too.
    let mut save = sim.save();
    save.state.bed = Some(bed + IVec3::Z);
    let mut sim = common::load(&save, 3).unwrap();
    sim.animals.spawning = false;
    sim.respawn();
    assert!(sim.entities.me.player.pos.distance(died) > 3.0, "{} to {}", died, sim.entities.me.player.pos);
    assert!(sim.entities.me.inventory.slots().iter().all(Option::is_none));
    run(&mut sim, 120, Input::default());
    assert_eq!(sim.entities.drops.len(), 4);
    for drop in &sim.entities.drops {
        assert!((drop.pos - died).with_y(0.0).length() < 1.5, "{:?} at {}", drop.item, drop.pos);
    }
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    // Each tool keeps its own wear.
    sim.entities.me.inventory.add(Item::Hatchet, 1);
    sim.entities.me.inventory.wear(Item::Hatchet, 25);
    sim.entities.me.player.pos = died;
    run(&mut sim, 60, Input::default());
    assert!(sim.entities.drops.is_empty());
    assert_eq!([PLANKS, RAW_MEAT, Item::Hatchet].map(|i| sim.entities.me.inventory.count(i)), [70, 3, 3]);
    let mut left: Vec<_> =
        (0..SLOTS).filter_map(|i| sim.entities.me.inventory.condition_in(i)).map(|c| (c * 45.0).round()).collect();
    left.sort_by(f32::total_cmp);
    assert_eq!(left, [20.0, 25.0, 45.0]);
}

#[test]
fn items_are_gone_after_five_minutes() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    run(&mut sim, 200 * 60, Input::default());
    // Loading doesn't start it over.
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    run(&mut sim, 90 * 60, Input::default());
    assert_eq!(sim.entities.drops.iter().filter(|d| d.item == PLANKS).count(), 1);
    run(&mut sim, 20 * 60, Input::default());
    assert_eq!(sim.entities.drops.iter().filter(|d| d.item == PLANKS).count(), 0);
}

#[test]
fn items_wait_where_the_player_is_not() {
    let (mut sim, feet) = flat();
    break_planks(&mut sim, feet);
    let far = sim.entities.me.player.pos + Vec3::X * 2000.0;
    sim.entities.drops[0].pos = far;
    run(&mut sim, 310 * 60, Input::default());
    assert!(sim.entities.drops.iter().any(|d| d.item == PLANKS));
}
