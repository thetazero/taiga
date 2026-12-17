use crate::common::{self, settle};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::food::{Batch, Stored};
use taiga_sim::sleds::{Loaded, SledKind};
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, ChunkPos, Input, Item, Metal, Point, Sim, Sled};

fn run(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// Flat, open ground, deep enough to dig in. Returns the middle, above ground.
fn flat(ground: Block) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let middle = sim.player.pos.floor().as_ivec3();
    // Whole ones, rather than leave halves at the edge.
    sim.clear_trees(middle.x, middle.z, 30);
    common::level(&mut sim, middle, 24, -12..30, ground);
    settle(&mut sim);
    // Out of the way.
    sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(20.5, 0.1, 20.5));
    run(&mut sim, 2);
    (sim, middle)
}

/// Walls 3 high, with this much air between them along x and z, and a roof.
fn house(sim: &mut Sim, middle: IVec3, (wide, long): (i32, i32), block: Block) {
    for (x, z) in (-1..=wide).flat_map(|x| (-1..=long).map(move |z| (x, z))) {
        let wall = x == -1 || z == -1 || x == wide || z == long;
        for y in 0..=3 {
            if wall || y == 3 {
                sim.world.set(middle + IVec3::new(x - wide / 2, y, z - long / 2), block);
            }
        }
    }
}

/// How many blocks of a kind there are around somewhere.
fn count(sim: &Sim, middle: IVec3, block: Block, ys: std::ops::Range<i32>) -> usize {
    let cells = (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z)));
    let mut cells = cells.flat_map(|(x, z)| ys.clone().map(move |y| IVec3::new(x, y, z)));
    cells.by_ref().filter(|p| sim.world.at(middle + p) == Some(block)).count()
}

fn failing(sim: &Sim, p: IVec3) -> taiga_sim::stress::Failing {
    sim.world.failing(ChunkPos::of_block(p.x, p.z))
}

#[test]
fn small_houses_hold_any_snow() {
    for block in [Block::Planks, Block::SpruceLog, Block::Mud, Block::Clay] {
        let (mut sim, middle) = flat(Block::Dirt);
        house(&mut sim, middle, (5, 9), block);
        sim.world.add_snow(16.0);
        let failing = failing(&sim, middle);
        assert!(failing.next.is_none() && failing.floating.is_empty(), "{block:?} {failing:?}");
    }
}

/// They get as much as any other, and leaves are weak. None gets in.
#[test]
fn roofs_of_leaves_hold_a_bit_of_snow() {
    let (mut sim, middle) = flat(Block::Dirt);
    house(&mut sim, middle, (5, 9), Block::SpruceLeaves);
    sim.world.add_snow(4.0);
    let light = failing(&sim, middle);
    assert!(light.next.is_none() && light.floating.is_empty(), "{light:?}");
    sim.world.add_snow(12.0);
    let heavy = failing(&sim, middle);
    assert!(heavy.next.is_some_and(|p| sim.world.at(p) == Some(Block::SpruceLeaves)), "{heavy:?}");
    for (x, z) in (-2..=2).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
        assert!(sim.world.snow_at(middle + IVec3::new(x, 0, z)).is_none(), "{x} {z}");
    }
}

#[test]
fn snow_opens_a_hole_in_a_wide_roof() {
    let (mut sim, middle) = flat(Block::Dirt);
    house(&mut sim, middle, (11, 11), Block::Planks);
    run(&mut sim, 5);
    let before = count(&sim, middle, Block::Planks, 0..4);
    sim.world.add_snow(14.0);
    run(&mut sim, 2);
    assert!(!sim.creaks.is_empty(), "there's a warning");
    assert_eq!(count(&sim, middle, Block::Planks, 0..4), before);
    run(&mut sim, 60);
    assert!(sim.creaks.is_empty(), "the rest holds");
    let roof = middle + IVec3::Y * 3;
    assert!(!sim.world.at(roof).unwrap().is_solid());
    assert!(sim.world.snow_at(middle).is_some(), "snow falls in");
    let lost = before - count(&sim, middle, Block::Planks, 0..4);
    assert!((1..40).contains(&lost), "{lost}");
    for i in -5..=5 {
        for p in [IVec3::new(i, 0, 5), IVec3::new(5, 0, i), IVec3::new(i, 0, -5), IVec3::new(-5, 0, i)] {
            assert_eq!(sim.world.at(roof + p), Some(Block::Planks), "by the wall");
        }
    }
}

#[test]
fn long_beams_lose_their_tip() {
    let (mut sim, middle) = flat(Block::Dirt);
    for y in 0..4 {
        sim.world.set(middle + IVec3::Y * y, Block::Planks);
    }
    let beam = |x: i32| middle + IVec3::new(x, 3, 0);
    for x in 1..=9 {
        sim.world.set(beam(x), Block::Planks);
    }
    run(&mut sim, 2);
    assert_eq!(sim.world.at(beam(9)), Some(Block::Planks));
    // The first after a warning, and then one a second.
    run(&mut sim, 2);
    assert_eq!(sim.world.at(beam(9)), Some(Block::Air));
    assert_eq!(sim.world.at(beam(8)), Some(Block::Planks));
    run(&mut sim, 12);
    let left = (1..=9).take_while(|&x| sim.world.at(beam(x)) == Some(Block::Planks)).count();
    assert_eq!(left, 6);
    assert!((1..=9).all(|x| (sim.world.at(beam(x)) == Some(Block::Planks)) == (x <= left as i32)));
    assert!(sim.drops.len() + sim.inventory.slots().iter().flatten().count() > 0, "they can be picked up");
    // A prop makes it longer.
    for y in 0..3 {
        sim.world.set(middle + IVec3::new(6, y, 0), Block::Planks);
    }
    for x in 7..=10 {
        sim.world.set(beam(x), Block::Planks);
    }
    run(&mut sim, 8);
    assert_eq!(sim.world.at(beam(10)), Some(Block::Planks));
}

#[test]
fn what_nothing_holds_falls_at_once() {
    let (mut sim, middle) = flat(Block::Dirt);
    for y in 0..4 {
        sim.world.set(middle + IVec3::Y * y, Block::Planks);
    }
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        sim.world.set(middle + IVec3::new(x, 4, z), Block::Stone);
    }
    run(&mut sim, 5);
    assert_eq!(count(&sim, middle, Block::Stone, 4..5), 25);
    sim.world.set(middle + IVec3::Y * 2, Block::Air);
    run(&mut sim, 3);
    assert_eq!(count(&sim, middle, Block::Stone, 3..6), 0);
    assert_eq!(count(&sim, middle, Block::Stone, 0..3), 25, "it lies there");
    assert!(sim.falling_blocks.is_empty());
}

#[test]
fn falling_blocks_hurt() {
    let (mut sim, middle) = flat(Block::Dirt);
    sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    run(&mut sim, 1);
    sim.world.set(middle + IVec3::Y * 8, Block::Stone);
    run(&mut sim, 3);
    assert!(sim.vitals.health < 80.0, "{}", sim.vitals.health);
    assert!(!sim.player.is_stuck(&sim.world));
    for _ in 0..4 {
        sim.world.set(middle + IVec3::Y * 12, Block::Stone);
        run(&mut sim, 3);
    }
    assert_eq!(sim.death, Some("You were crushed."));
}

/// Dig a room under ground, and see how much comes down. Its roof is 6 thick.
fn dig(ground: Block, wide: i32, long: i32, prop: bool) -> usize {
    let (mut sim, middle) = flat(ground);
    let floor = middle - IVec3::Y * 9;
    for (x, z) in (0..wide).flat_map(|x| (0..long).map(move |z| (x - wide / 2, z - long / 2))) {
        for y in 0..3 {
            let prop = prop && x.rem_euclid(3) == 0 && z.rem_euclid(3) == 0;
            sim.world.set(floor + IVec3::new(x, y, z), if prop { Block::SpruceLog } else { Block::Air });
        }
    }
    // Grass may spread over dirt meanwhile.
    let soil = |sim: &Sim| count(sim, floor, ground, -3..12) + count(sim, floor, Block::Grass, -3..12);
    let before = soil(&sim);
    let room = count(&sim, floor, Block::Air, 3..9);
    // Until nothing more is about to fall.
    let around = ChunkPos::of_block(floor.x, floor.z).within(2);
    let is_done = |sim: &Sim| sim.creaks.is_empty() && around.iter().all(|&pos| sim.world.failing(pos).next.is_none());
    run(&mut sim, 10);
    for _ in 0..190 {
        if is_done(&sim) {
            break;
        }
        run(&mut sim, 1);
    }
    run(&mut sim, 5);
    assert_eq!(soil(&sim), before, "it's still there, but lower");
    assert!(sim.creaks.is_empty(), "{ground:?} {wide} {long}");
    count(&sim, floor, Block::Air, 3..9) - room
}

/// Which ones do is tested in `sim/src/stress/frame.rs`.
#[test]
fn a_mine_that_is_too_wide_caves_in() {
    assert!(dig(Block::Dirt, 9, 9, false) > 0);
}

#[test]
fn trees_fall_when_dug_out() {
    let mut sim = common::new(4);
    settle(&mut sim);
    let near = sim.player.pos.floor().as_ivec3();
    let mut trunks = (-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))).filter_map(|(x, z)| {
        let p = (near.y - 8..near.y + 8).map(|y| IVec3::new(near.x + x, y, near.z + z));
        p.into_iter().find(|&p| {
            let log = |p| sim.world.at(p).is_some_and(|b| b.is_log() && b.axis() == IVec3::Y);
            log(p) && (1..6).all(|y| log(p + IVec3::Y * y)) && sim.world.at(p - IVec3::Y) == Some(Block::Moss)
        })
    });
    let foot = trunks.next().expect("there are trees");
    drop(trunks);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        sim.world.set(foot + IVec3::new(x, -1, z), Block::Air);
        if (x, z) != (0, 0) {
            sim.world.set(foot + IVec3::new(x, 0, z), Block::Air);
        }
    }
    for _ in 0..30 {
        sim.tick(&Input::default());
    }
    assert!(sim.falling_blocks.iter().any(|f| f.block.is_log()));
    assert_eq!(sim.world.at(foot), Some(Block::Air));
}

#[test]
fn stress_shows_what_is_about_to_fall() {
    let (mut sim, middle) = flat(Block::Dirt);
    for y in 0..4 {
        sim.world.set(middle + IVec3::Y * y, Block::Planks);
    }
    let beam = |x: i32| middle + IVec3::new(x, 3, 0);
    let stress = |sim: &Sim, p: IVec3| sim.world.stresses(ChunkPos::of_block(p.x, p.z)).get(&p).copied().unwrap_or(0.0);
    for x in 1..=6 {
        // As it's shown before it's placed, so it is.
        let expected = sim.world.stress_with(&[(beam(x), Block::Planks)]);
        sim.world.set(beam(x), Block::Planks);
        let found = stress(&sim, beam(x));
        assert_eq!(found, expected, "{x}");
        assert!(expected < 1.0, "{x}");
    }
    assert!(stress(&sim, beam(6)) >= stress(&sim, beam(1)), "it falls with what holds it");
    assert!(sim.world.stress_with(&[(beam(7), Block::Planks)]) > 1.0);
    assert!(sim.world.stress_with(&[(middle + IVec3::new(5, 8, 5), Block::Planks)]) > 1.0, "nothing holds it");
    assert_eq!(sim.world.stress_with(&[(middle + IVec3::new(5, 0, 5), Block::Planks)]), 0.0, "it's on the ground");
    assert_eq!(stress(&sim, middle + IVec3::new(5, -1, 5)), 0.0);
    sim.world.set(beam(7), Block::Planks);
    assert!(stress(&sim, beam(7)) > 1.0);
}

#[test]
fn stress_shows_where_to_shovel_a_roof() {
    let (mut sim, middle) = flat(Block::Dirt);
    house(&mut sim, middle, (7, 7), Block::Planks);
    let roof = middle + IVec3::Y * 3;
    let stress = |sim: &Sim, p: IVec3| sim.world.stresses(ChunkPos::of_block(p.x, p.z)).get(&p).copied().unwrap_or(0.0);
    let before = stress(&sim, roof);
    sim.world.add_snow(4.0);
    assert!(stress(&sim, roof) > before, "it weighs on it");
    let snow = roof + IVec3::Y;
    assert!(sim.world.snow_at(snow).is_some());
    assert!(stress(&sim, snow) > stress(&sim, snow + IVec3::new(3, 0, 3)), "more in the middle than in a corner");
    assert_eq!(stress(&sim, middle + IVec3::new(15, 0, 15)), 0.0, "on the ground, it doesn't matter");
}

#[test]
fn what_is_about_to_be_placed_is_what_is_placed() {
    for block in [Block::Planks, Block::SpruceLog, Block::Stairs, Block::Slab, Block::Door, Block::Bed, Block::Crate] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        sim.player.pitch = -0.7;
        sim.inventory = Default::default();
        sim.inventory.add(Item::Block(block), 1);
        let placing = sim.placing();
        assert!(!placing.is_empty(), "{block:?}");
        sim.tick(&Input { use_held: true, ..Default::default() });
        assert!(placing.iter().all(|&(p, b)| sim.world.at(p) == Some(b)), "{block:?} {placing:?}");
        assert!(sim.placing().is_empty(), "it was the only one");
    }
}

#[test]
fn even_roofs_are_stressed_evenly() {
    for (wide, door) in [(7, false), (8, false), (7, true)] {
        let (mut sim, middle) = flat(Block::Dirt);
        house(&mut sim, middle, (wide, wide), Block::Planks);
        for y in 0..if door { 2 } else { 0 } {
            sim.world.set(middle + IVec3::new(0, y, -1 - wide / 2), Block::Air);
        }
        sim.world.add_snow(12.0);
        let stress = |x: i32, z: i32| {
            let p = middle + IVec3::new(x - wide / 2, 3, z - wide / 2);
            sim.world.stresses(ChunkPos::of_block(p.x, p.z)).get(&p).copied().unwrap_or(0.0)
        };
        let last = wide - 1;
        let most = stress(wide / 2, wide / 2);
        for (x, z) in (0..wide).flat_map(|x| (0..wide).map(move |z| (x, z))) {
            let here = stress(x, z);
            // A doorway hardly matters.
            let same = if door { 0.03 } else { 0.001 };
            for other in [stress(last - x, z), stress(x, last - z), stress(z, x)] {
                assert!((here - other).abs() < same, "{wide} {door} {x} {z}: {here} {other}");
            }
            if x < last / 2 {
                let step = stress(x + 1, z) - here;
                assert!(step > -same && step < most * 0.4, "{wide} {door} {x} {z}: {step}");
            }
        }
    }
}

#[test]
fn whatever_is_solid_stops_what_falls() {
    for floor in [Block::Slab, Block::Mill, Block::IceLayer1, Block::SpruceLeaves, Block::PackedSnow] {
        let (mut sim, middle) = flat(Block::Dirt);
        for (x, y) in [-1, 1].into_iter().flat_map(|x| (0..3).map(move |y| (x, y))) {
            sim.world.set(middle + IVec3::new(x, y, 0), Block::Planks);
        }
        sim.world.set(middle + IVec3::Y * 2, floor);
        sim.world.set(middle + IVec3::Y * 9, Block::Stone);
        run(&mut sim, 4);
        assert_eq!(sim.world.at(middle + IVec3::Y * 3), Some(Block::Stone), "{floor:?}");
    }
}

#[test]
fn what_a_cave_in_lands_on_breaks_into_items() {
    let (mut sim, middle) = flat(Block::Dirt);
    sim.world.set(middle, Block::CopperNugget);
    sim.world.set(middle + IVec3::Y * 4, Block::Stone);
    run(&mut sim, 2);
    assert_eq!(sim.world.at(middle), Some(Block::Stone));
    let nuggets = sim.drops.iter().filter(|d| d.item == Item::Nugget(Metal::Copper)).count();
    assert_eq!(nuggets, 1);
}

/// A beam of this, with something on it, that's far too heavy.
fn overload(beam: Block, long: i32, load: impl Fn(&mut Sim, IVec3)) {
    let (mut sim, middle) = flat(Block::Dirt);
    for y in 0..4 {
        sim.world.set(middle + IVec3::Y * y, Block::Planks);
    }
    for x in 1..=long {
        sim.world.set(middle + IVec3::new(x, 3, 0), beam);
    }
    load(&mut sim, middle + IVec3::new(long, 4, 0));
    run(&mut sim, 40);
    assert!(sim.creaks.is_empty(), "the rest holds");
    assert_ne!(sim.world.at(middle + IVec3::new(long, 3, 0)), Some(beam));
}

#[test]
fn bushes_in_snow_come_down_with_the_ground() {
    overload(Block::Dirt, 5, |sim, tip| {
        for x in 0..5 {
            sim.world.set(tip - IVec3::X * x, Block::Shrub);
        }
        sim.world.add_snow(14.0);
    });
}

#[test]
fn heaps_break_through() {
    overload(Block::Planks, 6, |sim, tip| {
        for y in 0..4 {
            sim.world.set(tip + IVec3::Y * y, Block::Dirt);
        }
    });
}

#[test]
fn what_falls_goes_through_snow() {
    for snow in [Block::Snow2, Block::Packed6, Block::Snow] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.world.set(middle, snow);
        sim.world.set(middle + IVec3::Y * 9, Block::Stone);
        run(&mut sim, 4);
        assert_eq!(sim.world.at(middle), Some(Block::Stone), "{snow:?}");
        assert_eq!(sim.world.at(middle + IVec3::Y), Some(Block::Air), "{snow:?}");
    }
}

#[test]
fn falling_blocks_hurt_animals() {
    let lost = |block: Block, height: i32| {
        let (mut sim, middle) = flat(Block::Dirt);
        // It can't walk off.
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            for y in 0..2 {
                sim.world.set(middle + IVec3::new(x, y, z), Block::Dirt);
            }
        }
        sim.animals.all.push(Animal::at(Kind::Bear, middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5)));
        sim.world.set(middle + IVec3::Y * height, block);
        for _ in 0..180 {
            sim.tick(&Input::default());
        }
        Kind::Bear.health() - sim.animals.all[0].health
    };
    let planks = lost(Block::Planks, 5);
    assert!(planks > 1.0 && planks < 25.0, "once: {planks}");
    assert!(lost(Block::Stone, 5) > planks);
    assert!(lost(Block::Planks, 12) > planks);
}

#[test]
fn animals_do_not_blame_the_player_for_what_falls_on_them() {
    for kind in [Kind::Bear, Kind::Wolf] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.1, 18.5));
        sim.animals.all.push(Animal::at(kind, middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5)));
        sim.animals.all[0].food = 1.0;
        let walls = [(-1, 0), (1, 0), (0, -1), (0, 1)].map(|(x, z)| middle + IVec3::new(x, 0, z));
        let walls: Vec<_> = walls.into_iter().flat_map(|p| [p, p + IVec3::Y]).collect();
        walls.iter().for_each(|&p| sim.world.set(p, Block::Dirt));
        sim.world.set(middle + IVec3::Y * 5, Block::Planks);
        for _ in 0..180 {
            sim.tick(&Input::default());
            if sim.animals.all[0].health < kind.health() {
                break;
            }
        }
        assert!(sim.animals.all[0].health < kind.health());
        // Now it could get at them.
        walls.iter().for_each(|&p| sim.world.set(p, Block::Air));
        run(&mut sim, 15);
        assert_eq!(sim.vitals.health, 100.0, "{kind:?}");
    }
}

/// A bridge of planks holds whoever crosses it, but not a full cart, nor them with as much. They go down with it.
#[test]
fn bridges_bear_what_is_on_them() {
    let log = Item::Block(Block::SpruceLog);
    let holds = |logs: u32, cart: bool| {
        let (mut sim, middle) = flat(Block::Dirt);
        for x in -2i32..=2 {
            for y in 0..if x.abs() == 2 { 4 } else { 0 } {
                sim.world.set(middle + IVec3::new(x, y, 0), Block::Stone);
            }
            sim.world.set(middle + IVec3::new(x, 4, 0), Block::Planks);
            sim.world.set(middle + IVec3::new(x, 5, 0), Block::SteelRailsX);
        }
        let on = middle.as_vec3() + Vec3::new(0.5, 5.2, 0.5);
        if cart {
            let mut cart = Sled::cart_at(on, 0.0);
            let mut stored = Stored::new(log);
            stored.pile.add(Batch { rot: 0.0, count: logs });
            cart.crates[0] = Some(Loaded { stored: Some(stored), chest: None, ..Default::default() });
            sim.sleds.push(cart);
        } else {
            sim.inventory.add(log, logs);
            sim.player.pos = Point::from(on);
        }
        run(&mut sim, 5);
        let y = if cart { sim.sleds[0].pos.y } else { sim.player.pos.y };
        let there = sim.world.at(middle + IVec3::Y * 4) == Some(Block::Planks);
        assert_eq!(there, y > middle.y as f32 + 4.0, "{y}");
        there
    };
    for cart in [false, true] {
        assert!(holds(1, cart) && !holds(40, cart), "cart: {cart}");
    }
}

/// The same bridge holds a deer and an empty car of a train, but not a grown dragon, nor a car with a full crate.
#[test]
fn bridges_bear_animals_and_trains() {
    let holds = |put: &dyn Fn(&mut Sim, Vec3)| {
        let (mut sim, middle) = flat(Block::Dirt);
        for x in -6i32..=6 {
            let is_gap = x.abs() < 2;
            for y in 0..if is_gap { 0 } else { 4 } {
                sim.world.set(middle + IVec3::new(x, y, 0), Block::Stone);
            }
            sim.world.set(middle + IVec3::new(x, 4, 0), Block::Planks);
            sim.world.set(middle + IVec3::new(x, 5, 0), Block::SteelRailsX);
        }
        put(&mut sim, middle.as_vec3() + Vec3::new(0.5, 5.2, 0.5));
        run(&mut sim, 5);
        (-1..=1).all(|x| sim.world.at(middle + IVec3::new(x, 4, 0)) == Some(Block::Planks))
    };
    // Dead ones don't walk off.
    let animal = |kind: Kind, years: f32| {
        move |sim: &mut Sim, at: Vec3| {
            let mut animal = Animal::at(kind, at);
            (animal.life, animal.health) = (Life::aged(years), 0.0);
            sim.animals.all.push(animal);
        }
    };
    let car = |logs: u32| {
        move |sim: &mut Sim, at: Vec3| {
            let mut car = Sled::at(at, 90f32.to_radians());
            car.kind = SledKind::TrainCar;
            let mut stored = Stored::new(Item::Block(Block::SpruceLog));
            stored.pile.add(Batch { rot: 0.0, count: logs });
            car.crates[0] = Some(Loaded { stored: Some(stored), ..Default::default() }).filter(|_| logs > 0);
            sim.sleds.push(car);
        }
    };
    assert!(holds(&animal(Kind::Deer, 3.0)) && !holds(&animal(Kind::IceDragon, 200.0)));
    assert!(holds(&car(0)) && !holds(&car(40)));
}

/// It hangs from the ceiling, and comes down as rocks once that's gone.
#[test]
fn stalactites_fall_without_their_ceiling() {
    let (mut sim, middle) = flat(Block::Stone);
    house(&mut sim, middle, (3, 3), Block::Stone);
    // There's one more block of room over a stalactite of two blocks, or it'd be on the ground.
    let roof = middle + IVec3::Y * 3;
    (1..=2).for_each(|y| sim.world.set(middle + IVec3::Y * y, Block::Stalactite));
    run(&mut sim, 2);
    assert_eq!(sim.world.at(middle + IVec3::Y), Some(Block::Stalactite));
    sim.world.set(roof, Block::Air);
    run(&mut sim, 4);
    assert_eq!(count(&sim, middle, Block::Stalactite, 0..6), 0);
    assert!(sim.drops.iter().any(|d| d.item == Item::Rock), "it broke into rocks");
}
