//! Water that flows.
//!
//! Most of it is by a river that runs north down a gentle slope, near the start.

use glam::{IVec3, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};
use taiga_sim::boats::{Dragged, Fitting, Hull, Section};
use taiga_sim::{Block, Boat, DAY, Input, Item, Sim};

const SEED: u32 = 1;

/// By the river, on a day.
fn by_river(x: i32, z: i32, day: f64) -> Sim {
    let mut sim = Sim::new(SEED, 9);
    sim.time = day * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(x, z);
    loop {
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    run(&mut sim, 120.0);
    sim
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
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
    let top = sim.world.surfaces().find(|s| (s.x, s.z) == (x, z)).expect("it's wet");
    top.y as f32 + sim.world.fill(IVec3::new(x, top.y, z))
}

/// How much water goes north across a row of columns, in blocks a second.
fn passes(sim: &Sim, z: i32) -> f32 {
    let row = sim.world.surfaces().filter(|s| s.z == z && (-310..-260).contains(&s.x));
    row.map(|s| {
        let wet = |y: &i32| at(sim, IVec3::new(s.x, *y, z)).is_water();
        let deep = (0..s.y).rev().take_while(wet).count() as f32;
        -s.velocity.y * (deep + sim.world.fill(IVec3::new(s.x, s.y, z)))
    })
    .sum()
}

/// Where it's dammed.
const DAM: (IVec3, IVec3) = (IVec3::new(-305, 50, -222), IVec3::new(-265, 57, -222));
const ABOVE: (i32, i32) = (-285, -221);
const BELOW: i32 = -226;

#[test]
fn dams_stop_rivers_until_they_overflow_or_break() {
    let mut sim = by_river(-280, -215, 1.5);
    let (before, level_before) = (passes(&sim, BELOW), level(&sim, ABOVE.0, ABOVE.1));
    assert!(before > 5.0, "{before}");
    put(&mut sim, DAM.0, DAM.1, Block::Stone);
    run(&mut sim, 10.0);
    assert!(passes(&sim, BELOW).abs() < 0.1 * before, "dry: {} of {before}", passes(&sim, BELOW));
    let filling = level(&sim, ABOVE.0, ABOVE.1);
    assert!(filling > level_before + 0.2, "from {level_before} to {filling}");
    run(&mut sim, 180.0);
    let full = level(&sim, ABOVE.0, ABOVE.1);
    assert!(full > 58.0 && full < 59.0, "over the top of it: {full}");
    assert!((passes(&sim, BELOW) - before).abs() < 0.2 * before, "back: {} of {before}", passes(&sim, BELOW));
    // What's flooded, and how full it is, is saved.
    let loaded = Sim::load(&sim.save(), 9).unwrap();
    let top = IVec3::new(ABOVE.0, full as i32, ABOVE.1);
    assert_eq!(at_after_loading(loaded, top), (Block::Water, sim.world.fill(top)));

    put(&mut sim, IVec3::new(-288, 53, -222), IVec3::new(-283, 57, -222), Block::Air);
    run(&mut sim, 4.0);
    assert!(passes(&sim, BELOW) > 1.5 * before, "a flood: {} of {before}", passes(&sim, BELOW));
    run(&mut sim, 240.0);
    assert!((passes(&sim, BELOW) - before).abs() < 0.2 * before, "over: {} of {before}", passes(&sim, BELOW));
    let after = level(&sim, ABOVE.0, ABOVE.1);
    assert!((after - level_before).abs() < 0.5, "from {level_before} to {after}");
}

fn at_after_loading(mut sim: Sim, p: IVec3) -> (Block, f32) {
    sim.world.prepare(p.x, p.z);
    (at(&sim, p), sim.world.fill(p))
}

/// Out of one side, and back in farther down.
#[test]
fn rivers_take_canals() {
    let mut sim = by_river(-280, -215, 1.5);
    let falls = |sim: &Sim| {
        let row = sim.world.surfaces().filter(|s| s.z == -219 && (-292..-280).contains(&s.x));
        row.map(|s| sim.world.flowing(IVec3::new(s.x, s.y, s.z)).map_or(0.0, |f| f.amount)).sum::<f32>()
    };
    let before = falls(&sim);
    let canal = IVec3::new(-296, 54, -225);
    assert!(!at(&sim, canal).is_water());
    put(&mut sim, IVec3::new(-297, 54, -214), IVec3::new(-289, 64, -212), Block::Air);
    put(&mut sim, IVec3::new(-297, 54, -240), IVec3::new(-295, 64, -212), Block::Air);
    run(&mut sim, 60.0);
    assert!(at(&sim, canal).is_water());
    assert!(sim.world.flowing(canal).unwrap().velocity.z < -0.5);
    assert!(falls(&sim) < 0.5 * before, "{} of {before}", falls(&sim));
}

#[test]
fn rivers_carry_things() {
    let mut sim = by_river(-280, -215, 1.5);
    // Where it's deep, in the middle.
    let from = Vec3::new(-284.5, 54.2, -220.5);
    assert!(at(&sim, from.floor().as_ivec3()).is_water());
    (sim.player.pos, sim.player.velocity) = (from, Vec3::ZERO);
    sim.inventory.add(Item::Stick, 1);
    sim.throw(true);
    sim.drops[0].pos = from;
    run(&mut sim, 5.0);
    assert!(sim.player.pos.z < from.z - 0.7, "{}", sim.player.pos);
    let drop = sim.drops.first().map_or(sim.player.pos, |d| d.pos);
    assert!(drop.z < from.z - 0.7, "{drop}");
}

#[test]
fn rivers_carry_fishing_floats_on_their_surface() {
    let mut sim = by_river(-280, -215, 1.5);
    let from = Vec3::new(-284.5, 54.2, -220.5);
    sim.inventory.add(Item::FishingRod, 1);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.line.as_mut().expect("it's cast").pos = from;
    run(&mut sim, 5.0);
    let float = sim.line.as_ref().expect("it's still out").pos;
    assert!(float.z < from.z - 0.7, "{float}");
    let surface = level(&sim, float.x.floor() as i32, float.z.floor() as i32);
    assert!((float.y - surface).abs() < 0.1, "{float}, {surface}");
}

/// It flows on under the ice.
#[test]
fn rivers_flow_in_winter() {
    let sim = by_river(-280, -215, 9.0);
    let ice = sim.world.surfaces().filter(|s| at(&sim, IVec3::new(s.x, s.y, s.z)).is_ice());
    let flowing = ice.filter(|s| s.velocity.length() > 0.2);
    assert!(flowing.count() > 30);
}

/// Rivers are generated about as they flow, so nothing floods or dries up until something is changed.
#[test]
fn rivers_stay_as_they_are() {
    stays_as_it_is(by_river(-280, -215, 1.5));
    // A big one, where it's flat.
    stays_as_it_is(by_river(-270, 936, 1.5));
}

fn stays_as_it_is(mut sim: Sim) {
    let before: Vec<_> = sim.world.surfaces().map(|s| (s.x, s.y, s.z)).collect();
    let generated = |&&(x, y, z): &&(i32, i32, i32)| {
        let usual = taiga_sim::generate::level(SEED, x, z);
        (usual - 1..=usual + 1).contains(&y)
    };
    let count = before.iter().filter(generated).count();
    assert!(count * 100 > before.len() * 97, "{count} of {}", before.len());
    run(&mut sim, 60.0);
    let after: std::collections::HashSet<_> = sim.world.surfaces().map(|s| (s.x, s.y, s.z)).collect();
    let same = before.iter().filter(|s| after.contains(s)).count();
    assert!(same * 100 > before.len() * 98, "{same} of {}", before.len());
}

/// Put a boat in the middle of the river.
fn launch(sim: &mut Sim, x: i32, z: i32, yaw: f32, is_rowed: bool) {
    let mut boat = Boat::at(Vec3::new(x as f32 + 0.5, level(sim, x, z), z as f32 + 0.5), yaw);
    let section = Section { width: 1, hull: Some(Hull::Wood), ..Section::default() };
    boat.sections = vec![section; 4];
    boat.sections[2].room[0] = Some(Fitting::Seat);
    boat.rower = is_rowed.then_some((2, 0));
    sim.player.seated = is_rowed;
    sim.boats = vec![boat];
}

/// Around bends and down ledges, whichever way they're turned.
#[test]
fn rivers_carry_boats() {
    let mut sim = by_river(-280, -215, 1.5);
    for yaw in [0.0, 1.0, FRAC_PI_2, PI] {
        launch(&mut sim, -285, -221, yaw, false);
        run(&mut sim, 40.0);
        let boat = &sim.boats[0];
        assert!(boat.pos.z < -240.0 && boat.pos.y < 53.0, "turned by {yaw}, it's at {}", boat.pos);
    }
}

#[test]
fn boats_are_held_by_whoever_drags_them() {
    let mut sim = by_river(-280, -215, 1.5);
    launch(&mut sim, -285, -221, 0.0, false);
    sim.boats[0].dragged = Some(Dragged::ByStern);
    for _ in 0..60 * 20 {
        sim.vitals.warmth = 100.0;
        (sim.player.pos, sim.player.velocity) = (Vec3::new(-284.5, 57.0, -218.5), Vec3::ZERO);
        sim.tick(&Input::default());
    }
    let boat = &sim.boats[0];
    assert!(boat.dragged.is_some() && boat.pos.z > -223.0, "it's at {}", boat.pos);
}

#[test]
fn paddling_is_faster_downstream() {
    let mut sim = by_river(-280, -215, 1.5);
    // It's level here, and runs this way.
    let (x, z, yaw) = (-292, -235, 5.55f32);
    let mut rowed = |yaw: f32| {
        launch(&mut sim, x, z, yaw, true);
        let start = sim.boats[0].pos;
        for _ in 0..120 {
            sim.vitals.warmth = 100.0;
            sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
        }
        (sim.boats[0].pos - start).dot(Vec3::new(yaw.sin(), 0.0, -yaw.cos()))
    };
    let (down, up) = (rowed(yaw), rowed(yaw + PI));
    assert!(up > 0.5 && down > up + 1.0, "{down} downstream, {up} upstream");
}
