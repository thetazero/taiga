//! Water that flows.
//!
//! It's all by the river of `made`, which runs north down a gentle slope.

use crate::common;
use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::PI;
use taiga_sim::animals::Kind;
use taiga_sim::boats::{Dragged, Fitting, Hull, Section};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::made::river_x;
use taiga_sim::places::same;
use taiga_sim::rivers::Tier;
use taiga_sim::torus::off;
use taiga_sim::{Animal, Block, Boat, DAY, Input, Item, Sim, UNNAMED, made};

/// By the river, on a day.
fn by_river(day: f64) -> Sim {
    let mut sim = common::new(4);
    sim.time = day * DAY;
    sim.animals.spawning = false;
    sim.entities.animals.clear();
    sim.entities.me.player.pos = sim.world.prepare(river_x(-52) + 6, -52);
    loop {
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            break;
        }
    }
    run(&mut sim, 10.0);
    sim
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.heal();
        sim.tick(&Input::default());
    }
}

/// Run until something is so, but at most for so many seconds.
fn run_until(sim: &mut Sim, most: u32, is: impl Fn(&Sim) -> bool) {
    for _ in 0..most {
        run(sim, 1.0);
        if is(sim) {
            break;
        }
    }
}

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

fn put(sim: &mut Sim, from: IVec3, to: IVec3, block: Block) {
    for x in from.x..=to.x {
        for y in from.y..=to.y {
            for z in from.z..=to.z {
                sim.world.set(IVec3::new(x, y, z), block);
            }
        }
    }
}

/// How high water stands in a column, from the bottom of the world.
fn level(sim: &Sim, x: i32, z: i32) -> f32 {
    let top = sim.world.surfaces().find(|s| same((s.x, s.z), (x, z))).expect("it's wet");
    top.y as f32 + sim.world.fill(IVec3::new(x, top.y, z))
}

/// How much water goes north across a row of columns, in blocks a second.
fn passes(sim: &Sim, z: i32) -> f32 {
    let row = sim.world.surfaces().filter(|s| same((s.x, s.z), (s.x, z)) && (180..220).contains(&s.x));
    row.map(|s| {
        let wet = |y: &i32| at(sim, IVec3::new(s.x, *y, z)).is_water();
        let deep = (0..s.y).rev().take_while(wet).count() as f32;
        -s.velocity.y * (deep + sim.world.fill(IVec3::new(s.x, s.y, z)))
    })
    .sum()
}

/// Where it's dammed.
const DAM: i32 = -60;
const TOP: i32 = 55;
const BELOW: i32 = -64;

/// A column in the middle of the river above it.
fn above() -> (i32, i32) {
    (river_x(-58), -58)
}

#[test]
fn dams_stop_rivers_until_they_overflow_or_break() {
    let mut sim = by_river(1.5);
    // Until it flows as it always does.
    run(&mut sim, 20.0);
    let (before, level_before) = (passes(&sim, BELOW), level(&sim, above().0, above().1));
    assert!(before > 5.0, "{before}");
    put(&mut sim, IVec3::new(175, 50, DAM), IVec3::new(225, TOP, DAM), Block::Stone);
    run(&mut sim, 10.0);
    assert!(passes(&sim, BELOW).abs() < 0.1 * before, "dry: {} of {before}", passes(&sim, BELOW));
    let is_back = |sim: &Sim| (passes(sim, BELOW) - before).abs() < 0.2 * before;
    let filling = level(&sim, above().0, above().1);
    assert!(filling > level_before + 0.2, "from {level_before} to {filling}");
    run_until(&mut sim, 180, is_back);
    let full = level(&sim, above().0, above().1);
    assert!(full > TOP as f32 + 1.0 && full < TOP as f32 + 2.0, "over the top of it: {full}");
    assert!(is_back(&sim), "back: {} of {before}", passes(&sim, BELOW));
    // What's flooded, and how full it is, is saved.
    let loaded = common::load(&sim.save(), 9).unwrap();
    let top = IVec3::new(above().0, full as i32, above().1);
    assert_eq!(at_after_loading(loaded, top), (Block::Water, sim.world.fill(top)));

    let x = river_x(DAM);
    put(&mut sim, IVec3::new(x - 3, 51, DAM), IVec3::new(x + 3, TOP, DAM), Block::Air);
    run(&mut sim, 4.0);
    assert!(passes(&sim, BELOW) > 1.5 * before, "a flood: {} of {before}", passes(&sim, BELOW));
    let is_low = |sim: &Sim| (level(sim, above().0, above().1) - level_before).abs() < 0.5;
    run_until(&mut sim, 240, |sim| is_back(sim) && is_low(sim));
    assert!(is_back(&sim), "over: {} of {before}", passes(&sim, BELOW));
    assert!(is_low(&sim), "from {level_before} to {}", level(&sim, above().0, above().1));
}

fn at_after_loading(mut sim: Sim, p: IVec3) -> (Block, f32) {
    sim.world.prepare(p.x, p.z);
    (at(&sim, p), sim.world.fill(p))
}

/// Out of one side, and back in farther down.
#[test]
fn rivers_take_canals() {
    let mut sim = by_river(1.5);
    let falls = |sim: &Sim| {
        let row = sim.world.surfaces().filter(|s| same((s.x, s.z), (s.x, -60)) && (s.x - river_x(-60)).abs() < 6);
        row.map(|s| sim.world.flowing(IVec3::new(s.x, s.y, s.z)).map_or(0.0, |f| f.amount)).sum::<f32>()
    };
    let before = falls(&sim);
    let canal = IVec3::new(185, 52, -58);
    assert!(!at(&sim, canal).is_water());
    for (from, to) in common::canal() {
        put(&mut sim, from, to, Block::Air);
    }
    run(&mut sim, 60.0);
    assert!(at(&sim, canal).is_water());
    assert!(sim.world.flowing(canal).unwrap().velocity.z < -0.5);
    assert!(falls(&sim) < 0.5 * before, "{} of {before}", falls(&sim));
}

#[test]
fn rivers_carry_things_and_are_heard() {
    let mut sim = by_river(1.5);
    // All along, from the spring at the start of what's near.
    let spring = made::springs().into_iter().find(|s| s.tier == Tier::Small).expect("it's in the river");
    let spring = IVec3::new(spring.x, spring.y, spring.z);
    let heard = sim.world.running_water(spring.as_vec3().into());
    assert!(heard.iter().any(|(p, _)| off(*p, spring).length_squared() < 64), "{heard:?}");
    assert!(heard.iter().all(|(p, loud)| p.y > WATER_LEVEL && (0.0..=1.0).contains(loud)));
    let around = (-24..24).flat_map(|x| (-24..24).map(move |z| (spring.x + x, spring.z + z)));
    let river = around.map(|(x, z)| IVec3::new(x, sim.world.land.level(x, z), z));
    let is_near = |p: &IVec3| p.y > WATER_LEVEL && p.distance_squared(spring) < 24 * 24;
    let near: Vec<_> = river.filter(|p| is_near(p) && sim.world.at(*p) == Some(Block::Water)).collect();
    let hears = |p: &&IVec3| heard.iter().any(|(h, _)| off(*h, **p).length_squared() < 12 * 12);
    let count = near.iter().filter(hears).count();
    assert!(near.len() > 20 && count * 10 > near.len() * 8, "{count} of {}", near.len());
    // Where it's deep, in the middle.
    let from = Vec3::new(river_x(-56) as f32 + 0.5, 52.2, -55.5);
    assert!(at(&sim, from.floor().as_ivec3()).is_water());
    (sim.entities.me.player.pos, sim.entities.me.player.velocity) = (from.into(), Vec3::ZERO);
    sim.entities.me.inventory.add(Item::Stick, 1);
    sim.throw(true);
    sim.entities.drops[0].pos = from.into();
    run(&mut sim, 5.0);
    assert!((sim.entities.me.player.pos - from.into()).z < -0.7, "{}", sim.entities.me.player.pos);
    let drop = sim.entities.drops.first().map_or(sim.entities.me.player.pos, |d| d.pos);
    assert!((drop - from.into()).z < -0.7, "{drop}");
}

#[test]
fn rivers_carry_fishing_floats_on_their_surface() {
    let mut sim = by_river(1.5);
    let from = Vec3::new(river_x(-56) as f32 + 0.5, 52.2, -55.5);
    sim.entities.me.inventory.add(Item::FishingRod, 1);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.entities.me.line.as_mut().expect("it's cast").pos = from.into();
    run(&mut sim, 5.0);
    let float = sim.entities.me.line.as_ref().expect("it's still out").pos;
    assert!((float - from.into()).z < -0.7, "{float}");
    let surface = level(&sim, float.x.floor() as i32, float.z.floor() as i32);
    assert!((float.y - surface).abs() < 0.1, "{float}, {surface}");
}

#[test]
fn floats_stay_at_the_end_of_the_line() {
    let mut sim = by_river(1.5);
    sim.entities.me.inventory.add(Item::FishingRod, 1);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.entities.me.line.as_mut().expect("it's cast").pos = Vec3::new(river_x(-70) as f32 + 0.5, 53.0, -69.5).into();
    run(&mut sim, 40.0);
    let line = sim.entities.me.line.as_ref().expect("it's still out");
    let far = line.pos.distance(sim.entities.me.player.pos);
    assert!(line.floats && (21.0..24.5).contains(&far), "{far}");
}

/// It flows on under the ice.
#[test]
fn rivers_flow_in_winter() {
    let sim = by_river(12.0);
    let ice = sim.world.surfaces().filter(|s| at(&sim, IVec3::new(s.x, s.y, s.z)).is_ice());
    let flowing = ice.filter(|s| s.velocity.length() > 0.2);
    assert!(flowing.count() > 30);
}

/// Put a boat in the middle of the river.
fn launch(sim: &mut Sim, x: i32, z: i32, yaw: f32, is_rowed: bool) {
    let mut boat = Boat::at(Vec3::new(x as f32 + 0.5, level(sim, x, z), z as f32 + 0.5), yaw);
    let section = Section { width: 1, hull: Some(Hull::Wood), ..Section::default() };
    boat.sections = vec![section; 4];
    boat.sections[2].room[0] = Some(Fitting::Seat);
    boat.rowers = is_rowed.then_some((UNNAMED, (2, 0))).into_iter().collect();
    sim.entities.me.player.seated = is_rowed;
    sim.entities.boats = vec![boat].into();
}

/// Around bends and down ledges, whichever way they're turned.
#[test]
fn rivers_carry_boats() {
    let mut sim = by_river(1.5);
    for yaw in [1.0, PI] {
        launch(&mut sim, river_x(-61), -61, yaw, false);
        run(&mut sim, 40.0);
        let boat = &sim.entities.boats[0];
        assert!(boat.pos.z - -72 < 0.0 && boat.pos.y < 53.0, "turned by {yaw}, it's at {}", boat.pos);
    }
}

#[test]
fn boats_are_held_by_whoever_drags_them() {
    let mut sim = by_river(1.5);
    launch(&mut sim, river_x(-61), -61, 0.0, false);
    sim.entities.boats[0].dragged = Some((UNNAMED, Dragged::ByStern));
    for _ in 0..60 * 20 {
        sim.entities.me.vitals.warmth = 100.0;
        (sim.entities.me.player.pos, sim.entities.me.player.velocity) =
            (Vec3::new(river_x(-61) as f32 + 0.5, 55.0, -58.5).into(), Vec3::ZERO);
        sim.tick(&Input::default());
    }
    let boat = &sim.entities.boats[0];
    assert!(boat.dragged.is_some() && boat.pos.z - -63 > 0.0, "it's at {}", boat.pos);
}

#[test]
fn paddling_is_faster_downstream() {
    let mut sim = by_river(1.5);
    // It's level here, and runs this way.
    let (x, z, yaw) = (river_x(-75), -75, 0.0f32);
    let mut rowed = |yaw: f32| {
        launch(&mut sim, x, z, yaw, true);
        let start = sim.entities.boats[0].pos;
        for _ in 0..120 {
            sim.entities.me.vitals.warmth = 100.0;
            sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
        }
        (sim.entities.boats[0].pos - start).dot(Vec3::new(yaw.sin(), 0.0, -yaw.cos()))
    };
    let (down, up) = (rowed(yaw), rowed(yaw + PI));
    assert!(up > 0.5 && down > up + 1.0, "{down} downstream, {up} upstream");
}

/// Perch in the middle of the river.
fn add_perch(sim: &mut Sim) {
    for z in [-52, -54, -56, -58, -60, -62] {
        let pos = Vec3::new(river_x(z) as f32 + 0.5, level(sim, river_x(z), z) - 1.5, z as f32 + 0.5);
        sim.entities.animals.push(Animal::at(Kind::Perch, pos));
    }
}

fn is_covered(sim: &Sim, fish: &Animal) -> bool {
    sim.world.is_in_water(fish.pos + Vec3::Y * 0.2)
}

#[test]
fn fish_hold_out_against_currents() {
    for day in [1.5, 1.96] {
        let mut sim = by_river(day);
        add_perch(&mut sim);
        let start: Vec<_> = sim.entities.animals.iter().map(|a| a.pos).collect();
        for _ in 0..30 {
            run(&mut sim, 1.0);
            assert_eq!(sim.entities.animals.len(), start.len());
            assert!(sim.entities.animals.iter().all(|a| a.health == a.kind.health()));
            // One may just be going over a step.
            let out = sim.entities.animals.iter().filter(|a| !is_covered(&sim, a)).count();
            assert!(out <= 1, "{out} out of the water");
        }
        let asleep = day == 1.96;
        for (fish, start) in sim.entities.animals.iter().zip(start) {
            assert_eq!(fish.asleep, asleep);
            let far = fish.pos.distance(start);
            assert!(far < if asleep { 2.0 } else { 40.0 }, "{far}");
            // Those that sleep face upstream, which is south.
            assert!(!asleep || fish.yaw.cos() < -0.5, "{}", fish.yaw);
            assert!(fish.walked > 5.0);
        }
    }
}

#[test]
fn floods_carry_fish() {
    let mut sim = by_river(1.5);
    // Until it flows as it always does.
    run(&mut sim, 20.0);
    add_perch(&mut sim);
    put(&mut sim, IVec3::new(175, 50, DAM), IVec3::new(225, TOP, DAM), Block::Stone);
    // Some may be stranded, and die.
    let swim = |sim: &Sim| {
        let alive: Vec<_> = sim.entities.animals.iter().filter(|a| !a.is_dead()).collect();
        assert!(alive.len() >= 5 && alive.iter().all(|a| is_covered(sim, a)), "{}", alive.len());
    };
    let usual = level(&sim, above().0, above().1);
    // It rises.
    run_until(&mut sim, 180, |sim| level(sim, above().0, above().1) > TOP as f32 + 1.0);
    swim(&sim);
    let x = river_x(DAM);
    put(&mut sim, IVec3::new(x - 3, 51, DAM), IVec3::new(x + 3, TOP, DAM), Block::Air);
    // And falls.
    run_until(&mut sim, 120, |sim| level(sim, above().0, above().1) < usual + 0.5);
    run(&mut sim, 5.0);
    swim(&sim);
}

#[test]
fn hungry_bears_catch_salmon_in_rivers() {
    for (day, food, catches) in [(7.5, 0.4, true), (7.5, 0.96, false)] {
        let mut sim = by_river(day);
        let (x, z) = (river_x(-52), -52);
        // Out of their way.
        let player = sim.entities.me.player.pos + Vec3::new(0.0, 40.0, 30.0);
        for dz in -4..4 {
            let top = level(&sim, x, z + dz);
            sim.entities
                .animals
                .push(Animal::at(Kind::Salmon, Vec3::new(x as f32 + 0.5, top - 0.7, (z + dz) as f32 + 0.5)));
        }
        let mut bear = Animal::at(Kind::Bear, sim.world.prepare(x + 15, z));
        bear.food = food;
        sim.entities.animals.push(bear);
        let left = |sim: &Sim| sim.entities.animals.iter().filter(|a| a.kind == Kind::Salmon).count();
        // One that's hungry catches one within seconds.
        for _ in 0..60 * if catches { 25 } else { 10 } {
            (sim.entities.me.player.pos, sim.entities.me.player.velocity) = (player, Vec3::ZERO);
            run(&mut sim, 1.0 / 60.0);
            if left(&sim) < 8 {
                break;
            }
        }
        let left = left(&sim);
        assert_eq!(left < 8, catches, "day {day}, food {food}: {left}");
    }
}

#[test]
fn fish_go_over_steps_in_a_river() {
    let mut sim = by_river(1.5);
    for (i, z) in (-52..-36).enumerate() {
        let (x, kind) = (river_x(z), [Kind::Perch, Kind::Pike, Kind::Salmon][i % 3]);
        let y = level(&sim, x, z) - 1.0;
        sim.entities.animals.push(Animal::at(kind, Vec3::new(x as f32 + 0.5, y, z as f32 + 0.5)));
        // So pike leave the others alone.
        sim.entities.animals[i].food = 1.0;
    }
    let mut still = vec![0; sim.entities.animals.len()];
    for _ in 0..60 {
        let was: Vec<_> = sim.entities.animals.iter().map(|a| a.pos).collect();
        run(&mut sim, 1.0);
        assert_eq!(sim.entities.animals.len(), was.len());
        for ((a, was), still) in sim.entities.animals.iter().zip(was).zip(&mut still) {
            *still = if a.pos.distance(was) < 0.1 { *still + 1 } else { 0 };
            assert!(*still < 8, "{:?} is stuck at {:?}", a.kind, a.pos);
        }
    }
    // They may be out of the water for a moment.
    assert!(sim.entities.animals.iter().all(|a| a.health > 0.9 * a.kind.health()));
}
