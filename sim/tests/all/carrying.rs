use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::{Block, DAY, Input, Item, Player, Point, Sim};

const LOG: Item = Item::Block(Block::SpruceLog);
/// A third of the walls of a small house, and a lot more than that.
const WALLS: u32 = 14;
const LOTS: u32 = 60;

/// On flat, open ground, with this many logs.
fn flat(logs: u32, snow: Option<Block>) -> Sim {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
        for y in -4..12 {
            let block = match y {
                0 => snow.unwrap_or(Block::Air),
                y if y < 0 => Block::Dirt,
                _ => Block::Air,
            };
            sim.world.set(middle + IVec3::new(x, y, z), block);
        }
    }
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
fn the_more_the_slower_but_never_stuck() {
    let [none, few, walls, lots, crazy] =
        [0, 2, WALLS, LOTS, 600].map(|logs| walk(&mut flat(logs, None), Vec2::Y, 3.0));
    assert!((none - few).abs() < 0.01, "a few make no difference");
    assert!(walls > 0.5 * none && walls < 0.8 * none, "{walls} of {none}");
    assert!(lots < 0.3 * none, "{lots} of {none}");
    assert!(crazy > 0.1, "{crazy}");
}

#[test]
fn hauling_makes_hungry_but_standing_does_not() {
    let eaten = |logs, way| {
        let mut sim = flat(logs, None);
        sim.vitals.food = 100.0;
        walk(&mut sim, way, 3.0);
        100.0 - sim.vitals.food
    };
    assert!(eaten(LOTS, Vec2::Y) > 3.0 * eaten(0, Vec2::Y));
    assert!((eaten(LOTS, Vec2::ZERO) - eaten(0, Vec2::ZERO)).abs() < 0.001);
}

#[test]
fn sinks_deeper_into_loose_snow() {
    for (snow, sinks) in
        [(Block::Snow6, true), (Block::Snow, true), (Block::Packed6, false), (Block::PackedSnow, false)]
    {
        let [light, heavy] = [0, LOTS].map(|logs| flat(logs, Some(snow)).player.pos.y);
        assert_eq!(heavy < light - 0.1, sinks, "{snow:?}: {heavy}, {light}");
    }
    let mut sim = flat(LOTS, Some(Block::Snow6));
    // Walking, and out of it when it's all put down.
    let sunk = sim.player.pos.y;
    assert!(walk(&mut sim, Vec2::Y, 4.0) > 0.5);
    sim.inventory = Default::default();
    walk(&mut sim, Vec2::ZERO, 1.0);
    assert!(sim.player.pos.y > sunk);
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
fn what_is_thrown_stays_there() {
    let mut sim = flat(3, None);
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
}

#[test]
fn how_weighed_down_matches_how_slow() {
    let walked = |sim: &mut Sim| walk(sim, Vec2::Y, 3.0);
    let none = walked(&mut flat(0, None));
    for logs in [4, WALLS, LOTS] {
        let mut sim = flat(logs, None);
        let (unnoticed, slows) = (sim.inventory.unnoticed(), sim.inventory.slows());
        assert!(unnoticed == 1.0 || slows == 0.0);
        let left = walked(&mut sim) / none;
        assert!((left - (1.0 - slows)).abs() < 0.05, "{left} left, but it slows by {slows}");
    }
}
