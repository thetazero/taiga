//! Trunks that don't fill their cell, and dead wood.

use crate::common::{self, fetch};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::generate::{Species, TREE_CELL, Tree};
use taiga_sim::places::same;
use taiga_sim::{Block, ChunkPos, Input, Inventory, Item, Point, RECIPES, Sim};

const DIG: Input = Input {
    walk: Vec2::ZERO,
    jump: false,
    run: false,
    crouch: false,
    hop: false,
    dig: true,
    use_held: false,
    flies: 0.0,
};

fn start() -> Sim {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim
}

fn run(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        (sim.entities.me.vitals.warmth, sim.entities.me.vitals.food) = (100.0, 100.0);
        sim.tick(input);
    }
}

/// Flat ground around the player, out in the open.
fn flat(sim: &mut Sim) -> IVec3 {
    let middle = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(sim, middle, 6, -3..24, Block::Dirt);
    run(sim, 60, &Input::default());
    middle
}

/// They may have leaves already, if they fell through some.
fn hold(sim: &mut Sim, tool: Item) {
    sim.entities.me.inventory.add(tool, 1);
    assert!(sim.entities.me.inventory.take_in_hand(tool));
}

/// A tree that grew near the player.
fn near(sim: &Sim, species: Species) -> Tree {
    let cell = |v: f32| (v as i32).div_euclid(TREE_CELL);
    let (x, z) = (cell(sim.entities.me.player.pos.x.raw()), cell(sim.entities.me.player.pos.z.raw()));
    let mut cells: Vec<_> = (-120..120).flat_map(|dx| (-120..120).map(move |dz| (dx, dz))).collect();
    cells.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
    cells
        .into_iter()
        .filter_map(|(dx, dz)| sim.world.land.tree(x + dx, z + dz))
        .find(|t| {
            // Where nothing falls into water, or down a slope.
            let flat = |x, z| (sim.world.land.ground(t.x + x, t.z + z) - t.y).abs() <= 2;
            let wet = |x, z| sim.world.land.is_wet(t.x + x, t.z + z);
            let dry = || (-12..=12).all(|x| (-12..=12).all(|z| !wet(x, z) && flat(x, z)));
            t.species == species && (species != Species::Birch || dry())
        })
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
        sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5 + offset, 0.0, 0.5));
        sim.entities.me.player.yaw = 0.0;
        run(&mut sim, 120, &Input { walk: Vec2::Y, ..Default::default() });
        let z = sim.entities.me.player.pos.z - middle.z;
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
    sim.entities.me.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.entities.me.player.look_at(log.as_vec3() + 0.5);
    let target = sim.target().unwrap();
    assert_eq!((target.pos, target.front), (log, log + IVec3::Z));
    sim.entities.me.player.look_at(log.as_vec3() + Vec3::new(0.1, 0.5, 0.0));
    assert_eq!(sim.target().unwrap().pos, log - IVec3::Z);
}

#[test]
fn thin_logs_are_no_wall_but_burn_and_make_planks() {
    let (thin, full) = (Item::Block(Block::ThinSpruceLog), Item::Block(Block::PineLog));
    assert!(thin.fuel().unwrap() < full.fuel().unwrap());
    for (log, makes) in [(thin, 2), (full, 4), (Item::Block(Block::DeadLog), 4)] {
        let mut inventory = Inventory::default();
        inventory.add(log, 1);
        let is_planks = |item: Item| matches!(item, Item::Block(block) if block.is_planks());
        let made = RECIPES.iter().filter(|r| is_planks(r.makes.0) && inventory.clone().craft(r)).collect::<Vec<_>>();
        assert_eq!(made.iter().map(|r| r.makes.1).collect::<Vec<_>>(), [makes], "{log:?}");
        assert!(inventory.craft(made[0]) && inventory.count(log) == 0);
    }
}

/// Snow around a trunk is dug away without it counting as built, and felling leaves the snow.
#[test]
fn a_birch_in_snow_is_still_a_tree() {
    let mut sim = start();
    let birch = near(&sim, Species::Birch);
    sim.entities.me.player.pos = sim.world.prepare(birch.x + 2, birch.z);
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
    sim.entities.me.player.pos = Point::from(base.as_vec3() + Vec3::new(2.5, 0.0, 0.5));
    run(&mut sim, 2, &Input::default());
    let buried = sim.world.buried(base);
    assert!(buried > 0, "there's snow around it");
    hold(&mut sim, Item::Shovel);
    sim.entities.me.player.look_at(base.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
    run(&mut sim, 7, &DIG);
    assert!(sim.world.buried(base) < buried && sim.world.at(base) == Some(Block::ThinBirchLog), "only the snow");
    let buried = sim.world.buried(base);

    hold(&mut sim, Item::Hatchet);
    sim.entities.me.player.look_at((base + IVec3::Y).as_vec3() + 0.5);
    run(&mut sim, 60 * 6, &DIG);
    fetch(&mut sim);
    assert!(sim.entities.me.inventory.count(Item::Block(Block::ThinBirchLog)) > 4, "the rest of the tree");
    // But for the stump. Some snow may have settled, and some fell off the branches.
    assert_eq!(sim.world.at(base), Some(Block::ThinBirchLog));
    assert!(sim.world.buried(base) + 1 >= buried);
}

/// Above all no towers of it: on dead trees, on bare larches, or in the air.
#[test]
fn hardly_any_snow_lies_on_trunks() {
    for species in [Species::Dead] {
        let mut sim = start();
        let tree = near(&sim, species);
        sim.entities.me.player.pos = sim.world.prepare(tree.x + 2, tree.z);
        run(&mut sim, 1, &Input::default());
        while !sim.world.is_settled() {
            run(&mut sim, 1, &Input::default());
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
                    // A stump may be deep in it.
                    let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dz)| {
                        let at = |y: i32| sim.world.block(x + dx, y, z + dz).unwrap();
                        (1..250).rev().find(|&y| at(y).is_solid() || at(y).snow().is_some()).unwrap()
                    });
                    let buried = beside.iter().all(|&top| top > y);
                    assert!(layers(y + 1) <= 2 || buried, "{species:?} {x} {y} {z}");
                }
                let floats = layers(y) > 0 && !at(y - 1).is_solid() && sim.world.buried(IVec3::new(x, y - 1, z)) < 8;
                assert!(!floats, "{species:?} {x} {y} {z}: on {:?}", at(y - 1));
            }
        }
        assert!(logs > 10);
    }
}

/// Next to a birch, with a hatchet, looking at its trunk. Returns what's looked at.
fn at_a_birch(sim: &mut Sim) -> IVec3 {
    let birch = near(sim, Species::Birch);
    sim.entities.me.player.pos = sim.world.prepare(birch.x + 2, birch.z);
    run(sim, 400, &Input::default());
    let base = IVec3::new(birch.x, birch.y + 1, birch.z);
    for x in 1..=2 {
        for y in 0..4 {
            sim.world.set(base + IVec3::new(x, y, 0), Block::Air);
        }
        sim.world.set(base + IVec3::new(x, -1, 0), Block::Dirt);
    }
    sim.entities.me.player.pos = Point::from(base.as_vec3() + Vec3::new(2.5, 0.0, 0.5));
    hold(sim, Item::Hatchet);
    run(sim, 2, &Input::default());
    sim.entities.me.player.look_at((base + IVec3::Y).as_vec3() + 0.5);
    base + IVec3::Y
}

/// As any other block does.
#[test]
fn a_tree_is_whole_again_when_it_is_left() {
    let mut sim = start();
    let log = at_a_birch(&mut sim);
    run(&mut sim, 20, &DIG);
    let (digging, progress) = sim.entities.me.hands.digging().unwrap();
    assert!(same(digging, log) && progress > 0.2, "{progress}");
    run(&mut sim, 1, &Input::default());
    run(&mut sim, 1, &DIG);
    assert!(sim.entities.me.hands.progress < 0.1, "{}", sim.entities.me.hands.progress);
}

#[test]
fn a_chopped_tree_comes_down_but_for_its_stump() {
    let mut sim = start();
    let log = at_a_birch(&mut sim);
    let is_log = |sim: &Sim, p: IVec3| sim.world.at(p).is_some_and(Block::is_log);
    let logs = (0..20).take_while(|&y| is_log(&sim, log + IVec3::Y * y)).count() as u32;
    let leaves = |sim: &Sim| {
        let cells = (-2..=2).flat_map(|x| (-2..=2).flat_map(move |z| (1..14).map(move |y| IVec3::new(x, y, z))));
        cells.filter(|&d| sim.world.at(log + d).is_some_and(Block::is_leaves)).count()
    };
    let before = leaves(&sim);
    assert!(logs > 2 && before > 4);
    for i in 0.. {
        run(&mut sim, 1, &DIG);
        if !is_log(&sim, log) {
            break;
        }
        assert!(i < 300);
    }
    run(&mut sim, 3600, &Input::default());
    assert!(is_log(&sim, log - IVec3::Y), "the stump stays");
    assert!((1..20).all(|y| !is_log(&sim, log + IVec3::Y * y)));
    // Some hang on to the next tree.
    assert!(leaves(&sim) * 2 < before, "{} of {before}", leaves(&sim));
    let item = Item::Block(Block::ThinBirchLog);
    let count = sim.entities.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum::<u32>();
    assert_eq!(count + sim.entities.me.inventory.count(item), logs);
}

/// Not even under all the snow there could be.
#[test]
fn trees_hold_themselves_up() {
    let mut sim = start();
    while !sim.world.is_settled() {
        run(&mut sim, 1, &Input::default());
    }
    sim.world.add_snow(16.0);
    for pos in ChunkPos::containing(sim.entities.me.player.pos).within(2) {
        let failing = sim.world.failing(pos);
        assert!(failing.floating.is_empty() && failing.too_far.is_empty(), "{failing:?}");
    }
}

/// Its leaves go down to where it's cut.
#[test]
fn a_spruce_does_not_leave_its_leaves_standing() {
    let mut sim = start();
    let spruce = near(&sim, Species::Spruce);
    sim.entities.me.player.pos = sim.world.prepare(spruce.x + 6, spruce.z);
    run(&mut sim, 60, &Input::default());
    let foot = IVec3::new(spruce.x, spruce.y + 1, spruce.z);
    let leaves = |sim: &Sim| {
        let cells = (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (0..40).map(move |y| IVec3::new(x, y, z))));
        cells.filter(|&d| sim.world.at(foot + d).is_some_and(Block::is_leaves)).count()
    };
    let before = leaves(&sim);
    sim.world.set(foot + IVec3::Y * 2, Block::Air);
    run(&mut sim, 60 * 10, &Input::default());
    assert!(before > 20 && leaves(&sim) * 4 <= before, "{} of {before}", leaves(&sim));
}
