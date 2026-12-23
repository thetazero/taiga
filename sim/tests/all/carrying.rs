use crate::common;
use glam::{Vec2, Vec3};
use taiga_sim::{Block, DAY, Input, Item, Player, Point, Sim};

const LOG: Item = Item::Block(Block::SpruceLog);
/// Far more than the walls of a small house.
const LOTS: u32 = 60;

/// On flat, open ground, with this many logs.
fn flat(logs: u32) -> Sim {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.player.pos.floor().as_ivec3();
    common::level(&mut sim, middle, 12, -4..12, Block::Dirt);
    sim.inventory.add(LOG, logs);
    sim.player = Player::at(middle.as_vec3() + Vec3::new(0.5, 1.0, 8.5));
    walk(&mut sim, Vec2::ZERO, 1.0);
    sim
}

/// Returns how far they got.
fn walk(sim: &mut Sim, walk: Vec2, seconds: f32) -> f32 {
    let start = sim.player.pos;
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input { walk, ..Default::default() });
        assert!(!sim.player.is_stuck(&sim.world));
    }
    (sim.player.pos - start).with_y(0.0).length()
}

#[test]
fn everything_weighs_something() {
    for item in taiga_sim::RECIPES.iter().flat_map(taiga_sim::Recipe::items).chain(Item::meats()) {
        assert!(item.weight() > 0.0, "{item:?}");
    }
    let of = |block| Item::Block(block).weight();
    assert!(of(Block::Stone) > of(Block::Planks) && of(Block::SpruceLog) > of(Block::Planks));
    assert!((of(Block::PackedSnow) - 8.0 * of(Block::Snow1)).abs() < 0.001);
}

#[test]
fn falls_through_ice_that_carries_them_without_it() {
    let p = common::shallows();
    let on_day = |day: f64| {
        let mut sim = common::new(3);
        sim.time = day * DAY;
        sim.player.pos = Point::from(p.as_vec3() + Vec3::new(0.5, 1.01, 0.5));
        let mut sim = common::load(&sim.save(), 3).unwrap();
        sim.animals.spawning = false;
        sim.world.prepare(p.x, p.z);
        sim
    };
    let falls_in = |day, logs| {
        let mut sim = on_day(day);
        sim.inventory.add(LOG, logs);
        (0..60).for_each(|_| sim.tick(&Input::default()));
        sim.world.at(p).unwrap().is_water()
    };
    let thin = (0..200).map(|i| 6.0 + f64::from(i) * 0.03);
    let thin = thin.into_iter().find(|&day| on_day(day).world.at(p) == Some(Block::Ice)).expect("ice");
    assert!(!falls_in(thin, 0));
    assert!(!falls_in(thin, 2));
    assert!(falls_in(thin, LOTS));
    assert!(!falls_in(15.0, LOTS), "it's thick");
}

#[test]
fn what_is_thrown_stays_there_and_what_is_carried_is_felt() {
    let mut sim = flat(3);
    sim.throw(false);
    assert_eq!(sim.inventory.count(LOG), 2);
    walk(&mut sim, Vec2::ZERO, 4.0);
    assert_eq!(sim.inventory.count(LOG), 2, "it isn't picked up again from here");
    let far = (sim.drops[0].pos - sim.player.pos).with_y(0.0).length();
    assert!((4.5..6.5).contains(&far), "it lies {far} blocks away");
    sim.throw(true);
    assert_eq!(sim.inventory.count(LOG), 0);
    assert_eq!(sim.drops.iter().map(|d| d.batch.count).sum::<u32>(), 3);
    walk(&mut sim, Vec2::ZERO, 2.5);
    walk(&mut sim, Vec2::Y, 2.5);
    assert_eq!(sim.inventory.count(LOG), 3);

    // It slows them as much as it says, and hauling it makes hungry, but standing there with it doesn't.
    let fast = sim.player.velocity.length();
    sim.inventory.add(LOG, LOTS);
    let mut eaten = |way| {
        let food = sim.vitals.food;
        walk(&mut sim, way, 0.5);
        food - sim.vitals.food
    };
    assert!(eaten(Vec2::ZERO) * 3.0 < eaten(Vec2::Y));
    let left = sim.player.velocity.length() / fast;
    assert!((left - (1.0 - sim.slows())).abs() < 0.05, "{left} left, but it slows by {}", sim.slows());
}
