//! The frost walker.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, ChunkPos, DAY, Input, Sim, Walker, Weather};

/// When it's the closest to this cold where the player starts, and for a while after.
fn when(sim: &Sim, temperature: f32) -> f64 {
    let at = sim.player.pos;
    let outdoors = |t: f64| Weather::new(sim.world.seed(), t).outdoors(at);
    let off = |t: f64| {
        let during = (0..5).map(|i| (outdoors(t + f64::from(i) * 15.0) - temperature).abs());
        during.fold(0.0, f32::max)
    };
    // In a few winters.
    let minutes = (0..24 * 16 * 8).map(|m| f64::from(m) * DAY / 16.0);
    let found = minutes.min_by(|a, b| off(*a).total_cmp(&off(*b))).expect("there are some");
    assert!(off(found) < 5.0, "it's never {temperature}");
    found
}

/// Open, level ground around the player, when it's this cold, and the cell that their feet are in.
fn flat(temperature: f32) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.time = when(&sim, temperature);
    sim.animals.spawning = false;
    (sim.collapses, sim.flows) = (false, false);
    loop {
        sim.world.stream(ChunkPos::containing(sim.player.pos));
        if sim.world.is_settled() {
            break;
        }
    }
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in 0..24 {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
        }
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Dirt);
    }
    (sim, feet)
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals = Default::default();
        sim.tick(&Input::default());
    }
}

fn middle(p: IVec3) -> Vec3 {
    p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
}

fn add(sim: &mut Sim, at: IVec3) {
    let mut walker = Walker::at(middle(at));
    walker.formed = 1.0;
    sim.walkers.push(walker);
}

/// How far it is from a cell.
fn away(sim: &Sim, p: IVec3) -> f32 {
    sim.walkers[0].pos.distance(middle(p))
}

#[test]
fn it_appears_in_the_worst_storms() {
    for (temperature, appears) in [(-50.0, true), (-25.0, false)] {
        let mut sim = common::new(4);
        sim.time = when(&sim, temperature);
        let mut sim = common::load(&sim.save(), 4).expect("it was just saved");
        let mut seen = false;
        for _ in 0..60 {
            run(&mut sim, 1.0);
            seen |= !sim.walkers.is_empty();
        }
        assert_eq!(seen, appears, "at {temperature}");
    }
}

#[test]
fn it_melts_when_it_gets_warmer() {
    let (mut sim, feet) = flat(-20.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 3.0);
    assert!(sim.walkers[0].formed < 0.8);
    run(&mut sim, 6.0);
    assert!(sim.walkers.is_empty());
}

#[test]
fn it_comes_to_the_player_and_freezes_them() {
    let (mut sim, feet) = flat(-50.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 1.0);
    let before = sim.warming();
    run(&mut sim, 9.0);
    assert!(away(&sim, feet) < 3.0, "{}", away(&sim, feet));
    assert!(sim.warming() < before * 1.5, "{} {before}", sim.warming());
}

#[test]
fn it_freezes_animals() {
    let (mut sim, feet) = flat(-50.0);
    let deer = feet + IVec3::X * 12;
    sim.animals.all.push(Animal::at(Kind::Deer, middle(deer)));
    let health = sim.animals.all[0].health;
    add(&mut sim, deer + IVec3::Z * 2);
    run(&mut sim, 1.0);
    assert!(sim.animals.all[0].health < health);
    assert!(sim.animals.all[0].pos.distance(sim.walkers[0].pos) > 3.0);
}

#[test]
fn a_fire_draws_it_and_keeps_it_away() {
    let mut near = Vec::new();
    for count in [1, 4] {
        let (mut sim, feet) = flat(-50.0);
        for i in 0..count {
            let fire = feet + IVec3::new(i % 2, 0, i / 2);
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 500.0);
        }
        // So that it isn't after them, and doesn't burn them.
        sim.player.pos -= Vec3::X * 4.0;
        add(&mut sim, feet + IVec3::X * 20);
        run(&mut sim, 15.0);
        assert_eq!(sim.walkers[0].formed, 1.0);
        near.push(away(&sim, feet));
    }
    assert!((4.0..9.0).contains(&near[0]), "{near:?}");
    // Bigger ones keep it farther away.
    assert!((near[0] + 2.0..16.0).contains(&near[1]), "{near:?}");
}

#[test]
fn walls_and_closed_doors_stop_it() {
    for (bottom, top, gets_in) in [(Block::Door, Block::DoorTop, false), (Block::OpenDoor, Block::OpenDoorTop, true)] {
        let (mut sim, feet) = flat(-50.0);
        for (x, y, z) in (-3i32..=3).flat_map(|x| (0..=1).flat_map(move |y| (-3i32..=3).map(move |z| (x, y, z)))) {
            // Without a roof, or it'd be too warm for it in there.
            if x.abs() == 3 || z.abs() == 3 {
                sim.world.set(feet + IVec3::new(x, y, z), Block::Planks);
            }
        }
        // Away from where it comes from.
        let door = feet + IVec3::Z * 3;
        sim.world.set(door, bottom);
        sim.world.set(door + IVec3::Y, top);
        add(&mut sim, feet + IVec3::X * 12);
        let mut got_in = false;
        for _ in 0..40 {
            run(&mut sim, 0.5);
            let Some(walker) = sim.walkers.first() else { break };
            let d = (walker.pos - middle(feet)).abs();
            got_in |= d.x < 2.5 && d.z < 2.5;
        }
        assert_eq!(got_in, gets_in, "{bottom:?}");
    }
}

#[test]
fn it_gets_over_low_snow_under_branches() {
    let (mut sim, feet) = flat(-50.0);
    // The only way to the player is between walls.
    for (x, y) in (3..=14).flat_map(|x| (0..4).map(move |y| (x, y))) {
        for z in [-1, 1] {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Planks);
        }
    }
    sim.world.set(feet + IVec3::X * 8, Block::Snow4);
    sim.world.set(feet + IVec3::new(8, 3, 0), Block::SpruceLeaves);
    add(&mut sim, feet + IVec3::X * 13);
    run(&mut sim, 6.0);
    assert!(away(&sim, feet) < 4.0, "{}", away(&sim, feet));
}

#[test]
fn it_goes_around_where_its_head_would_get_stuck() {
    let (mut sim, feet) = flat(-50.0);
    // Down from a bit of snow, right under branches.
    for x in 9..=20 {
        for z in -2..=2 {
            sim.world.set(feet + IVec3::new(x, 0, z), Block::Snow4);
        }
    }
    for z in -2..=2 {
        sim.world.set(feet + IVec3::new(8, 2, z), Block::SpruceLeaves);
    }
    add(&mut sim, feet + IVec3::X * 14);
    run(&mut sim, 10.0);
    assert!(away(&sim, feet) < 4.0, "{}", away(&sim, feet));
}

/// A closed house around a cell, 7 blocks wide, with a door.
fn house(sim: &mut Sim, feet: IVec3) {
    for (x, y, z) in (-3i32..=3).flat_map(|x| (0..=3).flat_map(move |y| (-3i32..=3).map(move |z| (x, y, z)))) {
        if x.abs() == 3 || z.abs() == 3 || y == 3 {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Planks);
        }
    }
    sim.world.set(feet + IVec3::X * 3, Block::Door);
    sim.world.set(feet + IVec3::new(3, 1, 0), Block::DoorTop);
}

#[test]
fn a_fire_indoors_draws_it_up_to_the_wall() {
    let (mut sim, feet) = flat(-50.0);
    house(&mut sim, feet);
    sim.world.set(feet, Block::LitCampfire);
    sim.fires.insert(feet, 500.0);
    sim.player.pos -= Vec3::X * 1.5;
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 15.0);
    assert_eq!(sim.walkers[0].formed, 1.0);
    assert!((3.0..5.0).contains(&away(&sim, feet)), "{}", away(&sim, feet));
    // It feels the fire once the door is open.
    sim.world.set(feet + IVec3::X * 3, Block::OpenDoor);
    sim.world.set(feet + IVec3::new(3, 1, 0), Block::OpenDoorTop);
    run(&mut sim, 4.0);
    assert!(sim.walkers.first().is_none_or(|w| w.pos.distance(middle(feet)) > 5.0), "{}", away(&sim, feet));
}

#[test]
fn walls_keep_its_cold_from_animals() {
    let (mut sim, feet) = flat(-50.0);
    house(&mut sim, feet);
    sim.animals.all.push(Animal::at(Kind::Deer, middle(feet)));
    let health = sim.animals.all[0].health;
    add(&mut sim, feet + IVec3::X * 5);
    run(&mut sim, 2.0);
    assert!(away(&sim, feet) < 6.0, "{}", away(&sim, feet));
    assert!(sim.animals.all[0].health > health - 1.0, "{} {health}", sim.animals.all[0].health);
}
