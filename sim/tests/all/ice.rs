use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::heat::Water;
use taiga_sim::places::same;
use taiga_sim::snow::Past;
use taiga_sim::{Block, DAY, Input, Item, Point, Sim, made};

const WINTER: f64 = 11.0;
const LATE_WINTER: f64 = 19.0;
const SUMMER_AGAIN: f64 = 23.5;

/// By the shore of a lake, where it's one block deep.
fn shallows() -> IVec3 {
    common::lake() - IVec3::X * (made::LAKE as i32 - 1)
}

/// Over some water, on a day.
fn on_day(day: f64, p: IVec3) -> Sim {
    let mut sim = common::new(3);
    sim.time = day * DAY;
    sim.animals.spawning = false;
    go(&mut sim, p);
    reload(&sim, p)
}

fn go(sim: &mut Sim, p: IVec3) {
    sim.entities.me.player.pos = Point::from(p.as_vec3() + Vec3::new(0.5, 1.01, 0.5));
    sim.entities.me.player.velocity = Vec3::ZERO;
}

fn reload(sim: &Sim, p: IVec3) -> Sim {
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(p.x, p.z);
    sim
}

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.entities.me.player.health = 100.0;
        sim.entities.me.vitals.warmth = 100.0;
        sim.entities.me.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

#[test]
fn there_is_no_ice_in_summer() {
    for seed in 1..=4 {
        let start = made::sim(seed, 3).time;
        for time in [start, 1.2 * DAY, 2.5 * DAY] {
            let mut sim = made::sim(seed, 3);
            sim.time = time;
            let p = shallows();
            go(&mut sim, p);
            let sim = reload(&sim, p);
            for (dx, dz) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let block = sim.world.at(p + IVec3::new(dx, 0, dz));
                assert!(!block.is_some_and(|b| b.is_ice() || b == Block::ThinIce), "seed {seed}, {}", time / DAY);
            }
        }
    }
}

#[test]
fn snow_never_floats_on_water() {
    let p = shallows();
    let mut seen = 0;
    for day in [6.5, 7.0, 19.5, 20.0, 20.5, 21.0] {
        let mut sim = on_day(day, p);
        // So that its snow is saved, and it thaws while it's away.
        sim.world.set(p + IVec3::Y * 20, Block::Planks);
        let mut later = reload(&sim, p);
        later.time += DAY;
        for sim in [&sim, &reload(&later, p)] {
            for (x, z) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let q = p + IVec3::new(x, 0, z);
                if sim.world.at(q).is_some_and(Block::is_water) {
                    assert!(!sim.world.at(q + IVec3::Y).is_some_and(Block::is_snow), "day {day} at {q}");
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 100, "{seen}");
}

#[test]
fn ice_carries_the_player_until_there_is_a_hole_which_freezes_over() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    // Or snow falls or slides on it meanwhile.
    sim.forced_weather = taiga_sim::Forced::named("clear");
    sim.world.add_snow(-200.0);
    let hole = p + IVec3::X * 2;
    for p in [p + IVec3::X, hole] {
        (1..4).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
    }
    assert_eq!(at(&sim, p - IVec3::Y), Block::Water, "only the top freezes");
    go(&mut sim, p + IVec3::X);
    run(&mut sim, 1.0);
    assert!(at(&sim, p + IVec3::X).is_ice() && sim.entities.me.player.pos.y >= p.y as f32 + 1.0, "it carries them");
    // Dug by hand.
    sim.entities.me.player.look(90f32.to_radians(), -1.0);
    let mut digging = 0;
    while at(&sim, hole).is_ice() && at(&sim, p + IVec3::X).is_ice() {
        sim.entities.me.vitals.warmth = 100.0;
        sim.tick(&Input { dig: true, ..Default::default() });
        digging += 1;
        assert!(digging < 60 * 60, "it doesn't break");
    }
    let hole = if at(&sim, hole).is_ice() { p + IVec3::X } else { hole };
    assert_eq!(at(&sim, hole), Block::Water);
    // Thin ice doesn't carry them.
    let thin = p - IVec3::X * 2;
    (1..4).for_each(|y| sim.world.set(thin + IVec3::Y * y, Block::Air));
    sim.world.set(thin, Block::ThinIce);
    go(&mut sim, thin);
    run(&mut sim, 0.5);
    assert!(sim.entities.me.player.pos.y < p.y as f32 + 1.0);
    assert_eq!(at(&sim, thin), Block::Water);
    go(&mut sim, p + IVec3::X);
    let mut sim = reload(&sim, p);
    assert!(at(&sim, hole).is_water());
    sim.entities.me.player.pos += Vec3::new(-6.0, 4.0, 0.0);
    sim.time += 2.0 * DAY;
    assert!(at(&reload(&sim, p), hole).is_ice());
}

/// The floor of a heated room thaws.
#[test]
fn a_fire_in_a_hut_thaws_the_ice() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    for (x, y, z) in (-2i32..=2).flat_map(|x| (1..=4).flat_map(move |y| (-2i32..=2).map(move |z| (x, y, z)))) {
        let wall = x.abs() == 2 || z.abs() == 2 || y == 4;
        sim.world.set(p + IVec3::new(x, y, z), if wall { Block::Planks } else { Block::Air });
    }
    let fire = p + IVec3::new(1, 1, 1);
    sim.world.set(fire - IVec3::Y, Block::Stone);
    sim.world.set(fire, Block::LitCampfire);
    sim.world.set(p, Block::Stone);
    sim.fires.insert(fire, 1e6);
    go(&mut sim, p);
    assert!(at(&sim, p - IVec3::X).is_ice());
    for _ in 0..30 {
        run(&mut sim, 48.0);
        // Shoveled, or the roof gives way.
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            (5..8).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
        }
        if at(&sim, p - IVec3::X).is_water() {
            break;
        }
    }
    assert!(at(&sim, p - IVec3::X).is_water(), "{:?} at {}", at(&sim, p - IVec3::X), sim.air());
    assert!(at(&sim, p - IVec3::X * 3).is_ice());
}

/// Water of each of these depths, on a day.
fn waters(seed: u32, day: f64, depths: [i32; 3]) -> [Water; 3] {
    let air = Past::new(seed, day * DAY).over_water(Vec3::new(0.0, WATER_LEVEL as f32, 0.0));
    depths.map(|depth| air.over(Water::default(), depth, 1.0, 0.0, 1.0).0)
}

#[test]
fn deep_water_freezes_last_and_stays_warm_below() {
    for seed in 1..=2 {
        let days: Vec<_> = (60..120).map(|i| waters(seed, f64::from(i) / 10.0, [1, 3, 8])).collect();
        let [one, three, eight] = [0, 1, 2].map(|i| days.iter().position(|w| w[i].ice > 0.02).expect("it freezes"));
        assert!(one <= three && three <= eight, "seed {seed}: {one}, {three}, {eight}");
        let [.., deep] = waters(seed, 13.0, [1, 3, 8]);
        assert!(deep.ice > 0.25 && deep.top == 0.0 && deep.bottom > 2.0 && deep.bottom <= 4.6, "{deep:?}");
    }
}

#[test]
fn water_is_warmest_on_top_in_summer() {
    for seed in 1..=2 {
        // In the afternoon.
        let [.., deep] = waters(seed, 2.6, [1, 3, 8]);
        assert!(deep.top > deep.bottom && deep.bottom > 3.9, "{deep:?}");
        // The ice of the winter is gone.
        assert!(waters(seed, SUMMER_AGAIN, [1, 3, 8]).iter().all(|w| w.ice == 0.0), "seed {seed}");
    }
}

const LAYER: Item = Item::Block(Block::IceLayer1);

/// Look straight down, from over a block.
fn over(sim: &mut Sim, p: IVec3) {
    go(sim, p);
    sim.entities.me.player.look(0.0, -1.55);
}

fn use_once(sim: &mut Sim) {
    sim.tick(&Input::default());
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

/// Without snow, and with nothing else over it.
fn clear_over(sim: &mut Sim, p: IVec3) {
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        (1..6).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
    }
}

#[test]
fn ice_is_mined_in_layers() {
    let p = common::shallows();
    let mut sim = on_day(LATE_WINTER, p);
    assert_eq!(at(&sim, p), Block::ThickIce);
    clear_over(&mut sim, p);
    over(&mut sim, p);
    sim.entities.me.inventory.add(Item::Pick, 1);
    let mut digging = 0;
    while at(&sim, p).is_ice() {
        sim.entities.me.vitals.warmth = 100.0;
        sim.tick(&Input { dig: true, ..Default::default() });
        digging += 1;
        assert!(digging < 60 * 20, "it doesn't break");
    }
    let given: u32 = sim.entities.drops.iter().filter(|d| d.item == LAYER).map(|d| d.batch.count).sum();
    assert!((6..=8).contains(&given), "{given} of thick ice");
    assert!(at(&sim, p).is_water());
}

#[test]
fn ice_put_in_water_floats_up_and_joins_the_ice() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    clear_over(&mut sim, p);
    sim.world.break_ice(p);
    assert!(at(&sim, p).is_water());
    sim.world.float_ice(p - IVec3::Y * 2, 8);
    assert!(at(&sim, p).is_ice(), "it's on top");
    assert_eq!(at(&sim, p - IVec3::Y * 2), Block::Water);
    let sim = reload(&sim, p);
    assert!(at(&sim, p).is_ice());
    // More makes it thicker than a block.
    let mut sim = sim;
    sim.world.float_ice(p - IVec3::Y * 2, 8);
    assert!(at(&sim, p).is_ice() && at(&sim, p - IVec3::Y).is_ice());
    run(&mut sim, 60.0);
    assert!(at(&sim, p - IVec3::Y).is_ice(), "it stays");
    let sim = &mut reload(&sim, p);
    assert!(at(sim, p - IVec3::Y).is_ice());
    // It takes as long to get through that.
    assert_eq!(sim.world.mine_ice(p), 8);
    assert!(at(sim, p).is_ice() && !at(sim, p - IVec3::Y).is_ice(), "the rest floats up");
    sim.world.mine_ice(p);
    assert!(at(sim, p).is_water());
    // Under a ceiling it stops, until that's gone.
    sim.collapses = false;
    go(sim, p + IVec3::X * 3);
    sim.world.set(p, Block::Planks);
    sim.world.float_ice(p - IVec3::Y * 2, 8);
    assert_eq!(at(sim, p - IVec3::Y), Block::IceBlock);
    sim.world.set(p, Block::Water);
    run(sim, 3.0);
    assert!(at(sim, p).is_ice() && at(sim, p - IVec3::Y) == Block::Water, "{:?}", at(sim, p - IVec3::Y));
    // Wherever it's put back, there's no more of it than there was.
    let around = (-3..=3).flat_map(|x| (-3..=3).map(move |z| p + IVec3::new(4 * x, 0, 4 * z)));
    let icy: Vec<_> = around.filter(|&q| at(sim, q).is_ice()).collect();
    assert!(icy.len() > 10, "{}", icy.len());
    for q in icy {
        sim.world.break_ice(q);
        sim.world.float_ice(q, 4);
        assert!(at(sim, q).is_ice());
        assert_eq!(sim.world.mine_ice(q), 4);
    }
}

/// A room with a fire, or without, and the player in it. Returns the floor in its middle.
fn room(sim: &mut Sim, fire: bool) -> IVec3 {
    sim.collapses = false;
    let floor = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::Y * 20;
    for (x, y, z) in (-3i32..=3).flat_map(|x| (0..=4).flat_map(move |y| (-3i32..=3).map(move |z| (x, y, z)))) {
        let wall = x.abs() == 3 || z.abs() == 3 || y == 0 || y == 4;
        sim.world.set(floor + IVec3::new(x, y, z), if wall { Block::Planks } else { Block::Air });
    }
    if fire {
        sim.world.set(floor + IVec3::new(2, 1, 2), Block::LitCampfire);
        sim.fires.insert(floor + IVec3::new(2, 1, 2), 1e6);
    }
    go(sim, floor);
    floor
}

#[test]
fn ice_cools_a_room() {
    let temperature = |ice: bool| {
        let mut sim = common::new(3);
        sim.animals.spawning = false;
        let floor = room(&mut sim, true);
        for z in -2..=2 {
            let block = if ice { Block::IceBlock } else { Block::Planks };
            (1..=3).for_each(|y| sim.world.set(floor + IVec3::new(-2, y, z), block));
        }
        run(&mut sim, 60.0);
        (sim.room().expect("it's a room").temperature, sim, floor)
    };
    let (without, ..) = temperature(false);
    let (with, sim, floor) = temperature(true);
    assert!(with < without - 2.0, "{with} rather than {without}");
    let bottom = floor + IVec3::new(-2, 1, 0);
    assert_eq!(at(&sim, bottom), Block::IceBlock);
}

/// It's put down by the block. What's still carried doesn't melt.
#[test]
fn ice_put_in_a_warm_room_starts_at_zero_and_is_saved_half_melted() {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    let floor = room(&mut sim, true);
    run(&mut sim, 60.0);
    sim.entities.me.inventory.add(LAYER, 11);
    sim.entities.me.inventory.select(0);
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.75);
    use_once(&mut sim);
    let cells = (-2..=2).flat_map(|x| (1..=3).flat_map(move |y| (-2..=2).map(move |z| floor + IVec3::new(x, y, z))));
    let placed: Vec<_> = cells.filter(|&p| at(&sim, p).ice_layers().is_some()).collect();
    let [p] = placed[..] else { panic!("{placed:?}") };
    assert_eq!((at(&sim, p), sim.entities.me.inventory.count(LAYER)), (Block::IceBlock, 3));
    let temperature = sim.temperature(p);
    assert!(temperature.abs() < 0.3, "{temperature}");
    while at(&sim, p) == Block::IceBlock {
        run(&mut sim, 5.0);
    }
    run(&mut sim, 30.0);
    assert_eq!(sim.entities.me.inventory.count(LAYER), 3);
    let mut later = common::load(&sim.save(), 3).unwrap();
    later.animals.spawning = false;
    later.collapses = false;
    assert_eq!(at(&later, p), at(&sim, p));
    let saved = |sim: &Sim| sim.save().state.melting.first().cloned();
    let (was, is) = (saved(&sim).expect("it melts"), saved(&later).expect("it still does"));
    assert!(same(was.at, is.at) && (was.heat, was.until) == (is.heat, is.until));
}

#[test]
fn ice_left_behind_melts_by_the_weather() {
    let mut sim = on_day(LATE_WINTER, common::shallows());
    sim.collapses = false;
    let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(5, 3, 0);
    sim.world.set(p, Block::IceBlock);
    run(&mut sim, 120.0);
    assert_eq!(at(&sim, p), Block::IceBlock, "not in the cold");
    let mut later = reload(&sim, p);
    later.collapses = false;
    later.time += 4.0 * DAY;
    run(&mut later, 3.0);
    assert_eq!(at(&later, p), Block::Air);
}
