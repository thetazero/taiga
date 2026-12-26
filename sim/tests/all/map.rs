//! What's marked on the map.

use crate::common;
use glam::{IVec2, IVec3};
use taiga_sim::{Action, Block, Input, Sign, Waypoint};

#[test]
fn deaths_and_waypoints_are_saved() {
    let mut sim = common::new(3);
    sim.waypoints = vec![
        Waypoint { at: IVec2::new(-5, 1200), sign: Sign::Fish, name: "Good ice, by the bend".into() },
        Waypoint { sign: Sign::House, ..Waypoint::new(IVec2::new(9, 9)) },
        Waypoint::new(IVec2::new(7, -8)),
    ];
    let p = sim.player.pos.floor().as_ivec3();
    sim.vitals.health = 0.0;
    // It's marked just once.
    for _ in 0..10 {
        sim.tick(&Input::default());
    }
    assert_eq!(sim.deaths, [IVec2::new(p.x, p.z)]);
    let mut loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!((&loaded.waypoints, &loaded.deaths), (&sim.waypoints, &sim.deaths));
    loaded.respawn();
    assert_eq!((loaded.deaths.len(), loaded.times_died), (1, 1));
    // Taking it off the map doesn't undo it.
    loaded.act(&Action::RemoveDeath(loaded.deaths[0]));
    assert_eq!((loaded.deaths.len(), loaded.times_died), (0, 1));
}

#[test]
fn the_bed_is_known_while_it_is_there() {
    let mut sim = common::new(3);
    assert_eq!(sim.bed(), None);
    let foot = sim.player.pos.floor().as_ivec3() + IVec3::X * 2;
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
