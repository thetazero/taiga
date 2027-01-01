//! The frost walker.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, ChunkPos, DAY, Input, Sim, Weather};

/// When it's about this cold where the player starts, and for a while after.
fn when(sim: &Sim, temperature: f32) -> f64 {
    let at = sim.entities.me.player.pos;
    let outdoors = |t: f64| Weather::new(sim.world.seed(), t).outdoors(at);
    let off = |t: f64| {
        let during = (0..5).map(|i| (outdoors(t + f64::from(i) * 15.0) - temperature).abs());
        during.fold(0.0, f32::max)
    };
    // In a few winters.
    let mut minutes = (0..24 * 16 * 8).map(|m| f64::from(m) * DAY / 16.0);
    minutes.find(|t| off(*t) < 3.0).unwrap_or_else(|| panic!("it's never {temperature}"))
}

/// Open, level ground around the player, when it's this cold, and the cell that their feet are in.
fn flat(temperature: f32) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.time = when(&sim, temperature);
    sim.animals.spawning = false;
    (sim.collapses, sim.flows) = (false, false);
    loop {
        sim.around.world.stream(&[ChunkPos::containing(sim.entities.me.player.pos)]);
        if sim.world.is_settled() {
            break;
        }
    }
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    // No tree grows on that.
    common::level(&mut sim, feet, 22, -1..12, Block::Stone);
    (sim, feet)
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.heal();
        sim.tick(&Input::default());
    }
}

fn middle(p: IVec3) -> Vec3 {
    p.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
}

fn add(sim: &mut Sim, at: IVec3) {
    sim.entities.animals.push(Animal::at(Kind::FrostWalker, middle(at)));
}

/// How far it is from a cell.
fn away(sim: &Sim, p: IVec3) -> f32 {
    sim.entities.animals[0].pos.distance(middle(p))
}

#[test]
fn it_melts_when_it_gets_warmer() {
    let (mut sim, feet) = flat(-20.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 3.0);
    assert!(sim.entities.animals[0].formed() < 0.8);
    run(&mut sim, 6.0);
    assert!(sim.entities.animals.is_empty());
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
        let got_in = (0..24).any(|_| {
            run(&mut sim, 0.5);
            let d = (sim.entities.animals[0].pos - middle(feet).into()).abs();
            d.x < 2.5 && d.z < 2.5
        });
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
    sim.entities.me.player.pos -= Vec3::X * 1.5;
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 8.0);
    assert_eq!(sim.entities.animals[0].formed(), 1.0);
    assert!((3.0..5.0).contains(&away(&sim, feet)), "{}", away(&sim, feet));
}

#[test]
fn hits_knock_snow_off_it_that_grows_back_and_do_not_stop_it() {
    let (mut sim, feet) = flat(-50.0);
    add(&mut sim, feet + IVec3::X * 15);
    run(&mut sim, 0.5);
    sim.entities.animals[0].health /= 2.0;
    sim.entities.animals[0].since_hit = 0.0;
    let before = away(&sim, feet);
    run(&mut sim, 1.0);
    let formed = sim.entities.animals[0].formed();
    assert!((0.7..0.8).contains(&formed) && away(&sim, feet) < before - 2.0, "{formed}");
    run(&mut sim, 1.5);
    assert_eq!(sim.entities.animals[0].formed(), 1.0);
    // Nothing is left of one that's killed.
    sim.entities.animals[0].health = 0.0;
    run(&mut sim, 0.1);
    assert!(sim.entities.animals.is_empty());
}

#[test]
fn animals_run_from_it_and_do_not_fight_it() {
    let (mut sim, feet) = flat(-50.0);
    // Even those that are hungry.
    for (kind, z) in [(Kind::Deer, -6), (Kind::Wolf, 0), (Kind::Bear, 6)] {
        let (at, walker) = (feet + IVec3::new(-8, 0, z), feet + IVec3::new(-4, 0, z));
        sim.entities.animals = vec![Animal::at(kind, middle(at)), Animal::at(Kind::FrostWalker, middle(walker))].into();
        sim.entities.animals[0].food = 0.3;
        let far = |sim: &Sim| sim.entities.animals[0].pos.distance(sim.entities.animals[1].pos);
        run(&mut sim, 2.0);
        assert!(far(&sim) > 8.0, "{kind:?} {}", far(&sim));
        assert_eq!(sim.entities.animals[1].since_hit, f32::MAX, "{kind:?}");
    }
}
