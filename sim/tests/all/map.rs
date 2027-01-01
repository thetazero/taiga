//! What's marked on the map.

use crate::common;
use glam::{IVec2, IVec3};
use taiga_sim::atlas::SheetPlace;
use taiga_sim::news::{Answer, Question};
use taiga_sim::worlds::{self, Saver};
use taiga_sim::{Action, Block, ChunkPos, Input, Sign, Sim, Waypoint};

#[test]
fn deaths_and_waypoints_are_saved() {
    let mut sim = common::new(3);
    sim.entities.me.waypoints = vec![
        Waypoint { at: IVec2::new(-5, 1200), sign: Sign::Fish, name: "Good ice, by the bend".into(), public: true },
        Waypoint { sign: Sign::House, ..Waypoint::new(IVec2::new(9, 9)) },
        Waypoint::new(IVec2::new(7, -8)),
    ];
    let p = sim.entities.me.player.pos.floor().as_ivec3();
    sim.entities.me.player.health = 0.0;
    // It's marked just once.
    for _ in 0..10 {
        sim.tick(&Input::default());
    }
    assert_eq!(sim.entities.me.deaths, [IVec2::new(p.x, p.z)]);
    let mut loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(
        (&loaded.entities.me.waypoints, &loaded.entities.me.deaths),
        (&sim.entities.me.waypoints, &sim.entities.me.deaths)
    );
    loaded.respawn();
    assert_eq!((loaded.entities.me.deaths.len(), loaded.entities.me.times_died), (1, 1));
    // Taking it off the map doesn't undo it.
    loaded.act(&Action::RemoveDeath(loaded.entities.me.deaths[0]));
    assert_eq!((loaded.entities.me.deaths.len(), loaded.entities.me.times_died), (0, 1));
}

#[test]
fn the_bed_is_known_while_it_is_there() {
    let mut sim = common::new(3);
    assert_eq!(sim.bed(), None);
    let foot = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::X * 2;
    sim.world.set(foot, Block::BedSouth);
    sim.world.set(foot + IVec3::Z, Block::BedHeadSouth);
    sim.tick(&Input::default());
    assert_eq!(sim.bed(), None, "nobody has slept in it");
    let mut save = sim.save();
    save.state.bed = Some(foot + IVec3::Z);
    let mut sim = common::load(&save, 3).unwrap();
    assert_eq!(sim.bed(), Some(foot + IVec3::Z));
    sim.world.set(foot + IVec3::Z, Block::Air);
    sim.tick(&Input::default());
    assert_eq!(sim.bed(), None);
    // It was gone before that was noticed.
    save = sim.save();
    save.state.bed = Some(foot + IVec3::Z);
    assert_eq!(common::load(&save, 3).unwrap().bed(), None);
}

#[test]
fn land_stays_on_the_map_as_it_was_last_seen() {
    let folder = std::env::temp_dir().join(format!("taiga-map-{}", std::process::id()));
    let file = folder.join("world.taiga");
    let mut sim = common::new(2);
    // Far from where anyone will be.
    let far = ChunkPos::new(60, 60);
    let ground = sim.world.prepare(far.x * 16, far.z * 16).y as i32 - 1;
    for (x, z) in (0..256).map(|i| (far.x * 16 + i % 16, far.z * 16 + i / 16)) {
        (0..8).for_each(|up| sim.world.set(IVec3::new(x, ground + up, z), Block::Air));
        sim.world.set(IVec3::new(x, ground, z), Block::Planks);
    }
    sim.tick(&Input::default());
    let place = |level: u8| SheetPlace::of(level, (far.x * 4) >> level, (far.z * 4) >> level);
    let look = |sim: &Sim, level: u8| {
        let Answer::Map(news) = sim.answer(&Question::Map(vec![(place(level), 0)])) else { panic!() };
        news[0].sheet.at((far.x * 4) >> level, (far.z * 4) >> level)
    };
    assert_eq!((look(&sim, 0).top, look(&sim, 2).top), (Block::Planks, Block::Planks));
    let before = [0, 2, 4].map(|level| look(&sim, level));
    Saver::new(file.clone(), None).finish(&mut sim).unwrap();
    drop(sim);

    let mut sim = worlds::read(&file, 2).unwrap();
    assert!(!sim.world.land.has(far));
    sim.finish_map();
    assert_eq!([0, 2, 4].map(|level| look(&sim, level)), before);
    drop(sim);
    std::fs::remove_dir_all(folder).unwrap();
}
