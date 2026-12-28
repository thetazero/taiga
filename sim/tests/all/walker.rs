//! The frost walker.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, ChunkPos, DAY, Input, Sim, Weather};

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
        sim.world.stream(&[ChunkPos::containing(sim.player.pos)]);
        if sim.world.is_settled() {
            break;
        }
    }
    let feet = sim.player.pos.floor().as_ivec3();
    // No tree grows on that.
    common::level(&mut sim, feet, 24, -1..24, Block::Stone);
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
    sim.animals.all.push(Animal::at(Kind::FrostWalker, middle(at)));
}

/// How far it is from a cell.
fn away(sim: &Sim, p: IVec3) -> f32 {
    sim.animals.all[0].pos.distance(middle(p))
}

#[test]
fn it_melts_when_it_gets_warmer() {
    let (mut sim, feet) = flat(-20.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 3.0);
    assert!(sim.animals.all[0].formed() < 0.8);
    run(&mut sim, 6.0);
    assert!(sim.animals.all.is_empty());
}

#[test]
fn it_comes_to_the_player_and_freezes_them() {
    let (mut sim, feet) = flat(-50.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 1.0);
    let before = sim.warming();
    run(&mut sim, 9.0);
    // Right beside them, and not inside.
    assert!((0.8..1.6).contains(&away(&sim, feet)), "{}", away(&sim, feet));
    // It's less than 0: they freeze much faster.
    assert!(sim.warming() < before * 1.5, "{} {before}", sim.warming());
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
            let Some(walker) = sim.animals.all.first() else { break };
            let d = (walker.pos - middle(feet).into()).abs();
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
    assert_eq!(sim.animals.all[0].formed(), 1.0);
    assert!((3.0..5.0).contains(&away(&sim, feet)), "{}", away(&sim, feet));
}

#[test]
fn a_fire_draws_it_and_a_bigger_one_keeps_it_farther_away() {
    let mut near = Vec::new();
    for across in [1, 3] {
        let (mut sim, feet) = flat(-50.0);
        for (x, z) in (0..across).flat_map(|x| (0..across).map(move |z| (x, z))) {
            let fire = feet + IVec3::new(-x, 0, z - across / 2);
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 500.0);
        }
        // So that it isn't after them, and doesn't burn them.
        sim.player.pos -= Vec3::X * 6.0;
        add(&mut sim, feet + IVec3::X * 20);
        run(&mut sim, 15.0);
        assert_eq!(sim.animals.all[0].formed(), 1.0);
        near.push(away(&sim, feet));
    }
    assert!((0.9..4.0).contains(&near[0]), "{near:?}");
    assert!((near[0] + 1.0..10.0).contains(&near[1]), "{near:?}");
}

#[test]
fn it_takes_heat_from_rooms_it_is_in_and_through_walls() {
    let after = |walker: Option<IVec3>| {
        let (mut sim, feet) = flat(-50.0);
        // It takes the ground a while to get as cold as that.
        run(&mut sim, 31.0);
        house(&mut sim, feet);
        for _ in 0..60 {
            // So that it stays there.
            sim.animals.all.clear();
            walker.iter().for_each(|&at| add(&mut sim, feet + at));
            run(&mut sim, 1.0);
        }
        let wall = feet + IVec3::new(0, 1, 3);
        (sim.heat.room_temperature(feet).expect("it's a room"), sim.temperature(wall))
    };
    let (room, wall) = after(None);
    let (with_it, _) = after(Some(IVec3::new(1, 0, 1)));
    assert!(with_it < room - 10.0, "{with_it} {room}");
    let (beside_it, wall_beside_it) = after(Some(IVec3::Z * 4));
    assert!(wall_beside_it < wall - 1.0, "{wall_beside_it} {wall}");
    assert!(beside_it < room, "{beside_it} {room}");
}

#[test]
fn its_cold_hurts_animals_like_any_other() {
    let after = |with_walker: bool| {
        let (mut sim, feet) = flat(-50.0);
        house(&mut sim, feet);
        for _ in 0..20 {
            // So that they stay beside each other.
            let health = sim.animals.all.first().map(|deer| deer.health);
            let mut deer = Animal::at(Kind::Deer, middle(feet + IVec3::X));
            deer.health = health.unwrap_or(deer.health);
            sim.animals.all = vec![deer];
            if with_walker {
                add(&mut sim, feet + IVec3::X + IVec3::Z);
            }
            run(&mut sim, 1.5);
        }
        sim.animals.all[0].health
    };
    let (alone, beside_it) = (after(false), after(true));
    let healthy = Kind::Deer.health();
    assert!(healthy - beside_it > 1.5 * (healthy - alone), "{beside_it} {alone} {healthy}");
}

#[test]
fn hits_knock_snow_off_it_that_grows_back_and_do_not_stop_it() {
    let (mut sim, feet) = flat(-50.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 0.5);
    sim.animals.all[0].health /= 2.0;
    sim.animals.all[0].since_hit = 0.0;
    let before = away(&sim, feet);
    run(&mut sim, 1.0);
    let formed = sim.animals.all[0].formed();
    assert!((0.7..0.8).contains(&formed) && away(&sim, feet) < before - 2.0, "{formed}");
    run(&mut sim, 1.5);
    assert_eq!(sim.animals.all[0].formed(), 1.0);
    // Nothing is left of one that's killed.
    sim.animals.all[0].health = 0.0;
    run(&mut sim, 0.1);
    assert!(sim.animals.all.is_empty());
}

#[test]
fn animals_run_from_it_and_do_not_fight_it() {
    let (mut sim, feet) = flat(-50.0);
    // Even those that are hungry.
    for (kind, z) in [(Kind::Deer, -6), (Kind::Wolf, 0), (Kind::Bear, 6)] {
        let (at, walker) = (feet + IVec3::new(-8, 0, z), feet + IVec3::new(-4, 0, z));
        sim.animals.all = vec![Animal::at(kind, middle(at)), Animal::at(Kind::FrostWalker, middle(walker))];
        sim.animals.all[0].food = 0.3;
        let far = |sim: &Sim| sim.animals.all[0].pos.distance(sim.animals.all[1].pos);
        run(&mut sim, 2.0);
        assert!(far(&sim) > 8.0, "{kind:?} {}", far(&sim));
        assert_eq!(sim.animals.all[1].since_hit, f32::MAX, "{kind:?}");
    }
}
