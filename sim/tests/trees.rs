//! Trunks that don't fill their cell, and dead wood.

mod common;

use common::fetch;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::generate::{self, Species, TREE_CELL, Tree};
use taiga_sim::{Block, Input, Inventory, Item, RECIPES, Sim};

const DIG: Input = Input { walk: Vec2::ZERO, jump: false, run: false, dig: true, use_held: false };

fn start() -> Sim {
    let mut sim = Sim::new(1, 4);
    sim.animals.spawning = false;
    sim
}

fn run(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(input);
    }
}

/// Flat ground around the player, out in the open.
fn flat(sim: &mut Sim) -> IVec3 {
    let middle = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        for y in -3..24 {
            sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    run(sim, 60, &Input::default());
    middle
}

fn look_at(sim: &mut Sim, p: Vec3) {
    let to = (p - sim.player.eye(1.0)).normalize();
    (sim.player.pitch, sim.player.yaw) = (to.y.asin(), to.x.atan2(-to.z));
}

/// A tree that grew near the player.
fn near(sim: &Sim, species: Species) -> Tree {
    let cell = |v: f32| (v as i32).div_euclid(TREE_CELL);
    let (x, z) = (cell(sim.player.pos.x), cell(sim.player.pos.z));
    let mut cells: Vec<_> = (-60..60).flat_map(|dx| (-60..60).map(move |dz| (dx, dz))).collect();
    cells.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
    cells
        .into_iter()
        .filter_map(|(dx, dz)| generate::tree(sim.world.seed(), x + dx, z + dz))
        .find(|t| t.species == species)
        .unwrap()
}

#[test]
fn thin_logs_stop_the_player_only_where_they_are() {
    for (offset, stops) in [(0.0, true), (0.55, false)] {
        let mut sim = start();
        let middle = flat(&mut sim);
        for y in 0..3 {
            sim.world.set(middle + IVec3::new(0, y, -3), Block::ThinBirchLog);
        }
        sim.player.pos = middle.as_vec3() + Vec3::new(0.5 + offset, 0.0, 0.5);
        sim.player.yaw = 0.0;
        run(&mut sim, 120, &Input { walk: Vec2::Y, ..Default::default() });
        let z = sim.player.pos.z - middle.z as f32;
        // Up to its side, or past it.
        if stops {
            assert!((-2.02..-1.9).contains(&z), "{z}");
        } else {
            assert!(z < -4.0, "{z}");
        }
    }
}

#[test]
fn points_past_thin_logs() {
    let mut sim = start();
    let middle = flat(&mut sim);
    let log = middle + IVec3::new(0, 1, -2);
    sim.world.set(log, Block::ThinBirchLog);
    sim.world.set(log - IVec3::Z, Block::Planks);
    sim.player.pos = middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    look_at(&mut sim, log.as_vec3() + 0.5);
    let target = sim.target().unwrap();
    assert_eq!((target.pos, target.front), (log, log + IVec3::Z));
    look_at(&mut sim, log.as_vec3() + Vec3::new(0.1, 0.5, 0.0));
    assert_eq!(sim.target().unwrap().pos, log - IVec3::Z);
}

#[test]
fn thin_logs_are_no_wall_but_burn_and_make_planks() {
    let (thin, full) = (Item::Block(Block::ThinSpruceLog), Item::Block(Block::PineLog));
    assert!(thin.fuel().unwrap() < full.fuel().unwrap());
    for (log, makes) in [(thin, 2), (full, 4), (Item::Block(Block::DeadLog), 4)] {
        let mut inventory = Inventory::default();
        inventory.add(log, 1);
        let planks = Item::Block(Block::Planks);
        let made = RECIPES.iter().filter(|r| r.makes.0 == planks && inventory.clone().craft(r)).collect::<Vec<_>>();
        assert_eq!(made.iter().map(|r| r.makes.1).collect::<Vec<_>>(), [makes], "{log:?}");
        assert!(inventory.craft(made[0]) && inventory.count(log) == 0);
    }
}

/// Snow around a trunk is dug away without it counting as built, and felling leaves the snow.
#[test]
fn a_birch_in_snow_is_still_a_tree() {
    let mut sim = start();
    let birch = near(&sim, Species::Birch);
    sim.player.pos = sim.world.prepare(birch.x + 2, birch.z);
    run(&mut sim, 400, &Input::default());
    sim.world.add_snow(6.0);
    let base = IVec3::new(birch.x, birch.y + 1, birch.z);
    assert_eq!(sim.world.at(base), Some(Block::ThinBirchLog));
    for x in 1..=2 {
        for y in 0..4 {
            sim.world.set(base + IVec3::new(x, y, 0), Block::Air);
        }
        sim.world.set(base + IVec3::new(x, -1, 0), Block::Dirt);
    }
    sim.player.pos = base.as_vec3() + Vec3::new(2.5, 0.0, 0.5);
    run(&mut sim, 2, &Input::default());
    let buried = sim.world.buried(base);
    assert!(buried > 0, "there's snow around it");
    sim.inventory.add(Item::Shovel, 1);
    look_at(&mut sim, base.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
    run(&mut sim, 7, &DIG);
    assert!(sim.world.buried(base) < buried && sim.world.at(base) == Some(Block::ThinBirchLog), "only the snow");
    let buried = sim.world.buried(base);

    sim.inventory.add(Item::Hatchet, 1);
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == Item::Hatchet));
    sim.inventory.select(slot.unwrap());
    look_at(&mut sim, (base + IVec3::Y).as_vec3() + 0.5);
    run(&mut sim, 60 * 6, &DIG);
    fetch(&mut sim);
    assert!(sim.inventory.count(Item::Block(Block::ThinBirchLog)) > 5, "the whole tree");
    assert_eq!(sim.world.at(base), Some(Block::of_snow(buried, false)));
}

/// Above all no towers of it: on dead trees, on bare larches, or in the air.
#[test]
fn hardly_any_snow_lies_on_trunks() {
    for species in [Species::Dead, Species::Larch, Species::BogSpruce] {
        let mut sim = start();
        let tree = near(&sim, species);
        sim.player.pos = sim.world.prepare(tree.x + 2, tree.z);
        run(&mut sim, 1, &Input::default());
        while !sim.world.is_settled() {
            run(&mut sim, 1, &Input::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        run(&mut sim, 60, &Input::default());
        sim.world.add_snow(12.0);
        let mut logs = 0;
        for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (tree.x + x, tree.z + z))) {
            let at = |y: i32| sim.world.block(x, y, z).unwrap();
            for y in 1..250 {
                let layers = |y: i32| at(y).snow().map_or(0, |s| s.0);
                if at(y).is_log() && !at(y + 1).is_log() {
                    logs += 1;
                    assert!(layers(y + 1) <= 2, "{species:?} {x} {y} {z}");
                }
                let floats = layers(y) > 0 && !at(y - 1).is_solid() && sim.world.buried(IVec3::new(x, y - 1, z)) < 8;
                assert!(!floats, "{species:?} {x} {y} {z}: on {:?}", at(y - 1));
            }
        }
        assert!(logs > 10);
    }
}
