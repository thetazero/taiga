use glam::{IVec3, Vec3};
use taiga_sim::generate::{WATER_LEVEL, ground, level};
use taiga_sim::{Block, DAY, Input, Sim};

const SEED: u32 = 1;
const LATE_SUMMER: f64 = 1.5;
const WINTER: f64 = 8.0;
const LATE_WINTER: f64 = 12.0;
const SUMMER_AGAIN: f64 = 15.5;

/// The middle of some water this deep.
fn find_water(depth: i32) -> IVec3 {
    let wet = |x: i32, z: i32| ground(SEED, x, z) <= WATER_LEVEL - depth && level(SEED, x, z) == WATER_LEVEL;
    let lake = taiga_sim::rivers::places(SEED, 595, 322).lakes[0];
    let mut columns = (lake.1 - 150..lake.1 + 150)
        .step_by(3)
        .flat_map(|z| (lake.0 - 150..lake.0 + 150).step_by(3).map(move |x| (x, z)));
    let all = |x: i32, z: i32| (-2..=2).all(|dx| (-2..=2).all(|dz| wet(x + dx, z + dz)));
    let (x, z) = columns.find(|&(x, z)| all(x, z)).expect("water");
    IVec3::new(x, WATER_LEVEL, z)
}

/// Over some water, on a day.
fn on_day(day: f64, p: IVec3) -> Sim {
    let mut sim = Sim::new(SEED, 3);
    sim.time = day * DAY;
    sim.animals.spawning = false;
    go(&mut sim, p);
    reload(&sim, p)
}

fn go(sim: &mut Sim, p: IVec3) {
    sim.player.pos = p.as_vec3() + Vec3::new(0.5, 1.01, 0.5);
    sim.player.velocity = Vec3::ZERO;
}

fn reload(sim: &Sim, p: IVec3) -> Sim {
    let mut sim = Sim::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(p.x, p.z);
    sim
}

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.health = 100.0;
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

#[test]
fn water_is_as_frozen_as_the_season() {
    let p = find_water(3);
    assert_eq!(at(&on_day(LATE_SUMMER, p), p), Block::Water);
    assert!(at(&on_day(WINTER, p), p).is_ice());
    assert_eq!(at(&on_day(LATE_WINTER, p), p), Block::ThickIce);
    assert_eq!(at(&on_day(WINTER, p), p - IVec3::Y), Block::Water, "only the top freezes");
    assert_eq!(at(&on_day(SUMMER_AGAIN, p), p), Block::Water);
}

#[test]
fn there_is_no_ice_in_summer() {
    for seed in 1..=4 {
        let wet = |x: i32, z: i32| ground(seed, x, z) < WATER_LEVEL;
        let mut columns = (-400..400).step_by(3).flat_map(|z| (-400..400).step_by(3).map(move |x| (x, z)));
        let (x, z) = columns.find(|&(x, z)| wet(x, z)).expect("water");
        let start = Sim::new(seed, 3).time;
        for time in [start, 1.2 * DAY, 2.5 * DAY] {
            let mut sim = Sim::new(seed, 3);
            sim.time = time;
            let p = IVec3::new(x, WATER_LEVEL, z);
            go(&mut sim, p);
            let sim = reload(&sim, p);
            for (dx, dz) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let block = sim.world.at(p + IVec3::new(dx, 0, dz));
                assert!(!block.is_some_and(|b| b.is_ice() || b == Block::ThinIce), "seed {seed}, {}", time / DAY);
            }
        }
    }
}

/// Staying there as it freezes goes through the same stages, in order, as coming back later does.
#[test]
fn it_freezes_in_stages_whether_or_not_anyone_is_there() {
    let p = find_water(3);
    let mut sim = on_day(4.0, p);
    let beside = p + IVec3::X * 2;
    // On something that doesn't freeze.
    sim.world.set(p + IVec3::Y, Block::Planks);
    sim.player.pos.y += 1.0;
    let mut stages = vec![at(&sim, beside)];
    while sim.time < 7.5 * DAY {
        run(&mut sim, 30.0);
        if stages.last() != Some(&at(&sim, beside)) {
            stages.push(at(&sim, beside));
        }
    }
    assert_eq!(stages, [Block::Water, Block::ThinIce, Block::Ice]);
    assert_eq!(at(&on_day(7.5, p), beside), Block::Ice);
}

#[test]
fn snow_never_floats_on_water() {
    let p = find_water(1);
    for day in [3.5, 4.0, 12.5, 13.0, 13.5, 14.0] {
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
                }
            }
        }
    }
}

#[test]
fn ice_carries_the_player_unless_it_is_thin() {
    let p = find_water(3);
    let mut sim = on_day(WINTER, p);
    while sim.world.at(p + IVec3::Y).is_some_and(Block::is_snow) {
        sim.world.set(p + IVec3::Y, Block::Air);
    }
    run(&mut sim, 1.0);
    assert!(sim.player.pos.y >= p.y as f32 + 1.0);

    sim.world.set(p, Block::ThinIce);
    sim.world.set(p + IVec3::X, Block::ThinIce);
    go(&mut sim, p);
    run(&mut sim, 0.5);
    assert!(sim.player.pos.y < p.y as f32 + 1.0);
    assert_eq!(at(&sim, p), Block::Water);
}

#[test]
fn a_hole_is_still_there_after_loading_and_freezes_over() {
    let p = find_water(3);
    let mut sim = on_day(WINTER, p);
    let hole = p + IVec3::X * 2;
    // Dug by hand.
    go(&mut sim, p + IVec3::X);
    sim.player.look(90f32.to_radians(), -1.0);
    let mut digging = 0;
    while at(&sim, hole).is_ice() && at(&sim, p + IVec3::X).is_ice() {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input { dig: true, ..Default::default() });
        digging += 1;
        assert!(digging < 60 * 60, "it doesn't break");
    }
    let hole = if at(&sim, hole).is_ice() { p + IVec3::X } else { hole };
    assert_eq!(at(&sim, hole), Block::Water);
    let mut sim = reload(&sim, p);
    assert!(at(&sim, hole).is_water());
    sim.player.pos += Vec3::new(-6.0, 4.0, 0.0);
    sim.time += 2.0 * DAY;
    assert!(at(&reload(&sim, p), hole).is_ice());
}

/// The floor of a heated room thaws.
#[test]
fn a_fire_in_a_hut_thaws_the_ice() {
    let p = find_water(3);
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
    for _ in 0..30 {
        run(&mut sim, 48.0);
        // Shoveled, or the roof gives way.
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            (5..8).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
        }
    }
    assert!(at(&sim, p - IVec3::X).is_water(), "{:?} at {}", at(&sim, p - IVec3::X), sim.heat.air());
    assert!(at(&sim, p - IVec3::X * 3).is_ice());
}
