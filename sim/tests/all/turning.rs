//! Water wheels and windmills turn the axles on them.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::made::{RIVER_HALF, river_level, river_x};
use taiga_sim::{Block, Forced, Input, Item, Player, Sim, made, places};

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.warmth = 100.0;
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
    sim.player = Player::at(sim.world.prepare(wheel.x + 12, z));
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
    let feet = sim.player.pos.floor().as_ivec3();
    let around = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (x, z)));
    for (x, z) in around(9) {
        (0..14).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Air));
    }
    // To stand on, with a post to put the axle on.
    let post = feet + IVec3::new(2, 6, 0);
    sim.world.set(feet + IVec3::Y * 4, Block::Planks);
    sim.world.set(post, Block::Planks);
    sim.player = Player::at((feet + IVec3::Y * 5).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    for (item, count) in [("spruce log", 1), ("planks", 6), ("stick", 8), ("linen", 4), ("iron ingot", 1)] {
        sim.inventory.add(Item::named(item).unwrap(), count);
    }
    let put = |sim: &mut Sim, block: Block, against: IVec3| {
        let item = Item::Block(block);
        if sim.inventory.count(item) == 0 {
            assert!(sim.inventory.craft(taiga_sim::RECIPES.iter().find(|r| r.makes.0 == item).unwrap()));
        }
        assert!(sim.inventory.take_in_hand(item));
        let to = (against.as_vec3() + Vec3::new(0.0, 0.5, 0.5) - sim.player.eye(1.0)).normalize();
        (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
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
