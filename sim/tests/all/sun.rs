//! The heat of the sun, in rooms and out in the open.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::{Block, Crop, DAY, Input, Point, Sim, Sown, Weather};

/// When the sunniest day begins of a few after some day.
fn sunny(sim: &Sim, after: u32) -> f64 {
    let pos = sim.player.pos;
    let shines =
        |day: u32, hour: u32| Weather::new(sim.world.seed(), f64::from(day * 24 + hour) / 24.0 * DAY).at(pos).sunshine;
    let all_day = |day: &u32| (7..18).map(|hour| shines(*day, hour)).sum::<f32>();
    // The same days in a few years.
    let days = (0..5).flat_map(|year| (after..after + 3).map(move |day| year * 24 + day));
    f64::from(days.max_by(|a, b| all_day(a).total_cmp(&all_day(b))).expect("there are some")) * DAY
}

/// Flat land on a sunny day, and a room on it with walls of planks, 7 by 3 by 7 blocks inside. Returns the middle of
/// that, and when the day begins.
fn room(roof: Block) -> (Sim, IVec3, f64) {
    let mut sim = common::new(3);
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    let day = sunny(&sim, 1);
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-30..=30).flat_map(|x| (-30..=30).map(move |z| (x, z))) {
        (0..30).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Air));
        (-3..0).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Dirt));
    }
    for (x, y, z) in (-4i32..=4).flat_map(|x| (0..=3).flat_map(move |y| (-4i32..=4).map(move |z| (x, y, z)))) {
        let is_wall = x.abs() == 4 || z.abs() == 4;
        let block = if y == 3 {
            roof
        } else if is_wall {
            Block::Planks
        } else {
            continue;
        };
        sim.world.set(feet + IVec3::new(x, y, z), block);
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet, day)
}

/// Until some hour of a day.
fn until(sim: &mut Sim, day: f64, hour: f64) {
    while sim.time < day + hour / 24.0 * DAY {
        sim.vitals = Default::default();
        sim.tick(&Input::default());
    }
}

#[test]
fn a_room_under_a_clear_roof_gets_warmer_than_outdoors_by_day() {
    let warm = |roof: Block| {
        let (mut sim, feet, day) = room(roof);
        sim.time = day + 13.0 / 24.0 * DAY;
        until(&mut sim, day, 17.5);
        (sim.heat.room_temperature(feet).expect("it's a room"), sim.heat.here.outdoors)
    };
    let ((window, outdoors), (planks, _)) = (warm(Block::Window), warm(Block::Planks));
    assert!(window > outdoors && window > planks + 4.0, "window {window}, planks {planks}, outdoors {outdoors}");
}

#[test]
fn what_grows_under_glass_is_kept_warm_with_nobody_there() {
    let (mut sim, feet, day) = room(Block::Glass);
    let crop = feet + IVec3::new(2, 0, 2);
    sim.world.set(crop - IVec3::Y, Block::Soil);
    sim.world.set(crop, Sown::Barley.stage(0));
    sim.crops.insert(crop, Crop::default());
    // Out of the room.
    sim.player.pos.x += 12.0;
    sim.time = day + 10.0 / 24.0 * DAY;
    until(&mut sim, day, 10.1);
    let before = sim.heat.room_temperature(crop).expect("it's simulated");
    until(&mut sim, day, 13.0);
    let after = sim.heat.room_temperature(crop).expect("it still is");
    assert!(after > before + 3.0, "{before} to {after}");
    assert!(sim.crops[&crop].sky.is_some() && sim.crops[&crop].growth.grown > 0.0);
}

#[test]
fn it_feels_warmer_in_the_sun_than_in_the_shade_or_at_night() {
    let (mut sim, feet, day) = room(Block::Glass);
    sim.world.set(feet + IVec3::new(2, 3, 0), Block::Planks);
    let mut feels = |hour: f64, at: IVec3| {
        sim.time = day + hour / 24.0 * DAY;
        sim.player.pos = Point::from((feet + at).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        (0..60).for_each(|_| sim.tick(&Input::default()));
        sim.heat.here.radiation
    };
    let (open, night) = (feels(13.0, IVec3::X * 15), feels(1.0, IVec3::X * 15));
    // North of a wall, which doesn't matter, and under glass and planks.
    let (beside, glass, shade) = (feels(13.0, IVec3::Z * -5), feels(13.0, IVec3::ZERO), feels(13.0, IVec3::X * 2));
    assert!(open > 5.0 && shade == 0.0 && night == 0.0, "{open} {shade} {night}");
    assert!([beside, glass].iter().all(|sun| (sun / open - 1.0).abs() < 0.01), "{beside} {glass} of {open}");
}
