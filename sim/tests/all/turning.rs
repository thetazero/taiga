//! Water wheels and windmills turn the axles on them.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::made::{RIVER_HALF, river_level, river_x};
use taiga_sim::{Block, Forced, Input, Item, Player, Sim, made, places};

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.entities.me.vitals.warmth = 100.0;
        sim.tick(&Input::default());
    }
}

/// How fast what's at a place turns.
fn speed(sim: &Sim, p: IVec3) -> f32 {
    sim.shafts.iter().find(|s| s.cells().any(|q| places::same(q, p))).map_or(0.0, |s| s.speed)
}

#[test]
fn a_river_turns_a_wheel_and_the_axle_from_it_until_it_freezes() {
    let mut sim = made::sim(1, 4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let z = 40;
    let wheel = IVec3::new(river_x(z), river_level(z) + 1, z);
    sim.entities.me.player = Player::at(sim.world.prepare(wheel.x + 12, z));
    sim.world.set(wheel, Block::WaterWheelX);
    let end = wheel + IVec3::X * (RIVER_HALF + 3);
    (1..=RIVER_HALF + 3).for_each(|i| sim.world.set(wheel + IVec3::X * i, Block::AxleX));
    wait(&mut sim, 20.0);
    // It flows along -z, under the axis.
    let turns = speed(&sim, end);
    assert!(turns > 0.1, "{turns}");
    assert_eq!(turns, speed(&sim, wheel));

    // It's still there after a save, and starts again.
    let mut saved = made::load(&sim.save(), 4).unwrap();
    saved.collapses = false;
    wait(&mut saved, 20.0);
    assert!(speed(&saved, end) > 0.1, "{}", speed(&saved, end));

    let axle = wheel + IVec3::X * 2;
    sim.world.set(axle, Block::Air);
    wait(&mut sim, 10.0);
    assert_eq!(speed(&sim, end), 0.0);
    assert!(speed(&sim, wheel) > 0.1);
    sim.world.set(wheel - IVec3::Y, Block::Ice);
    wait(&mut sim, 0.5);
    assert_eq!(speed(&sim, wheel), 0.0);
}

#[test]
fn a_windmill_is_made_and_put_up_and_turns_in_a_storm() {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    let around = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (x, z)));
    for (x, z) in around(9) {
        (0..14).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Air));
    }
    // To stand on, with a block to put the windmill on.
    let post = feet + IVec3::new(2, 6, 0);
    sim.world.set(feet + IVec3::Y * 4, Block::Planks);
    sim.world.set(post, Block::Planks);
    sim.entities.me.player = Player::at((feet + IVec3::Y * 5).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    for (item, count) in [("spruce log", 1), ("spruce planks", 6), ("stick", 8), ("linen", 4), ("iron ingot", 1)] {
        sim.entities.me.inventory.add(Item::named(item).unwrap(), count);
    }
    let put = |sim: &mut Sim, block: Block, against: IVec3| {
        let item = Item::Block(block);
        if sim.entities.me.inventory.count(item) == 0 {
            assert!(sim.entities.me.inventory.craft(taiga_sim::RECIPES.iter().find(|r| r.makes.0 == item).unwrap()));
        }
        assert!(sim.entities.me.inventory.take_in_hand(item));
        sim.entities.me.player.look_at(against.as_vec3() + Vec3::new(0.0, 0.5, 0.5));
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
    };
    let hub = post - IVec3::X;
    // There's no room for it yet.
    sim.world.set(hub + IVec3::Y * 2, Block::Planks);
    put(&mut sim, Block::Windmill, post);
    assert_eq!(sim.world.at(hub), Some(Block::Air));
    sim.world.set(hub + IVec3::Y * 2, Block::Air);
    put(&mut sim, Block::Windmill, post);
    assert_eq!(sim.world.at(hub), Some(Block::WindmillX));

    let weather = |name: &str| Some(Forced::named(name).unwrap());
    sim.forced_weather = weather("clear");
    wait(&mut sim, 5.0);
    assert_eq!(speed(&sim, hub), 0.0);
    sim.forced_weather = weather("storm");
    wait(&mut sim, 15.0);
    assert!(speed(&sim, hub) > 0.5, "{}", speed(&sim, hub));
}

#[test]
fn a_water_wheel_grinds_grain_and_blows_on_a_fire_until_it_stops() {
    let mut sim = made::sim(1, 4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let z = 40;
    let wheel = IVec3::new(river_x(z), river_level(z) + 1, z);
    sim.world.prepare(wheel.x, z);
    let reach = RIVER_HALF + 3;
    let (mill, bellows) = (wheel + IVec3::X * (reach + 1), wheel - IVec3::X * (reach + 1));
    let fire = bellows - IVec3::X;
    for x in -reach - 4..=reach + 4 {
        for (y, z) in (0..4).flat_map(|y| (-2..=2).map(move |z| (y, z))) {
            sim.world.set(wheel + IVec3::new(x, y, z), Block::Air);
        }
    }
    for i in -reach..=reach {
        sim.world.set(wheel + IVec3::X * i, if i == 0 { Block::WaterWheelX } else { Block::AxleX });
    }
    for (p, block) in [(mill, Block::Mill), (bellows, Block::Bellows), (fire, Block::LitCampfire)] {
        sim.world.set(p - IVec3::Y, Block::Planks);
        sim.world.set(p, block);
    }
    sim.fires.insert(fire, 900.0);
    let stand = mill + IVec3::X * 2;
    sim.world.set(stand - IVec3::Y, Block::Planks);
    sim.entities.me.player = Player::at(stand.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.entities.me.player.look_at(mill.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
    let click = |sim: &mut Sim| {
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
    };

    // It isn't ground by hand, but left there.
    sim.entities.me.inventory.add(Item::Grain, 6);
    assert!(sim.entities.me.inventory.take_in_hand(Item::Grain));
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Grain), sim.entities.me.inventory.count(Item::Flour)), (0, 0));
    assert_eq!(sim.crates[&mill].pile.count(), 6);
    // The river takes a while to get as high as it stays.
    wait(&mut sim, 60.0);
    let turns = speed(&sim, mill - IVec3::X);
    assert_eq!((sim.crates[&mill].item, sim.blown(fire)), (Item::Flour, 1.0), "at {turns}");
    click(&mut sim);
    wait(&mut sim, 1.0);
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Flour), sim.crates.contains_key(&mill)), (6, false));

    // Then ice stops it.
    sim.world.set(wheel - IVec3::Y, Block::Ice);
    sim.entities.me.inventory.add(Item::Grain, 3);
    assert!(sim.entities.me.inventory.take_in_hand(Item::Grain));
    wait(&mut sim, 5.0);
    click(&mut sim);
    assert_eq!((sim.blown(fire), speed(&sim, wheel)), (0.0, 0.0));
    wait(&mut sim, 2.0);
    assert_eq!((sim.crates[&mill].item, sim.crates[&mill].ground), (Item::Grain, 0.0));

    // Without an axle, it's ground by hand, also when it's dried.
    sim.world.set(mill - IVec3::X, Block::Air);
    sim.crates.clear();
    sim.entities.me.inventory.add(Item::DriedGrain, 3);
    assert!(sim.entities.me.inventory.take_in_hand(Item::DriedGrain));
    click(&mut sim);
    assert_eq!(
        (sim.entities.me.inventory.count(Item::DriedGrain), sim.entities.me.inventory.count(Item::Flour)),
        (2, 7)
    );
}
