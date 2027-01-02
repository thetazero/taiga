//! Springs, and the rivers and ponds they feed.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::rivers::Tier;
use taiga_sim::{Block, DAY, Input, Sim, made};

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// By the hot spring, on a day.
fn by_hot_spring(day: f64) -> (Sim, IVec3) {
    let spring = made::HOT_SPRING;
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = day * DAY;
    sim.entities.me.player.pos = Vec3::new(spring.x as f32 + 0.5, spring.y as f32 + 1.01, spring.z as f32 + 0.5).into();
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(spring.x, spring.z);
    // Land that's loaded catches up with the season.
    loop {
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            break;
        }
    }
    for _ in 0..60 {
        (sim.entities.me.vitals.warmth, sim.entities.me.vitals.food) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
    (sim, spring)
}

/// The water of a hot spring is warm enough to get warm in. Its stream is frozen until that has flowed down it, and then open
/// all the way to a lake that's frozen. Rivers freeze over, but not right by a spring.
#[test]
fn springs_stay_open_in_winter_and_hot_ones_are_warm() {
    let (mut sim, p) = by_hot_spring(14.0);
    let far_down = p - IVec3::Z * 8;
    let far_down = far_down.with_y(sim.world.land.level(far_down.x, far_down.z));
    assert!(sim.world.at(far_down).is_some_and(Block::is_ice), "nothing warm has flowed there yet");
    // The water is warm in a minute, but the ground takes longer.
    for _ in 0..60 * 60 * 4 {
        sim.heal();
        sim.tick(&Input::default());
    }
    let stream: Vec<_> = sim.world.surfaces().filter(|s| s.x == p.x && (p.z - 8..p.z).contains(&s.z)).collect();
    assert_eq!(stream.len(), 8);
    for s in &stream {
        assert_eq!(sim.world.at(IVec3::new(s.x, s.y, s.z)), Some(Block::Water));
        assert!(s.temperature > 30.0, "{s:?}");
    }
    // Some way along the shore from where it comes in.
    let shore = IVec3::new(p.x + 20, WATER_LEVEL, p.z - 20);
    assert!(sim.world.at(shore).is_some_and(Block::is_ice), "{:?}", sim.world.at(shore));
    // The ground beside it is a lot warmer than away from it, under the snow, and the block that it's as cold as.
    let is_dry = |x: i32| !sim.world.land.is_wet(p.x + x, p.z);
    let bank = (1..).find(|&x| is_dry(x)).unwrap();
    let ground = |x: i32| sim.temperature(IVec3::new(p.x + x, sim.world.land.ground(p.x + x, p.z) - 2, p.z));
    let (beside, off) = (ground(bank), ground(bank + 8));
    assert!(is_dry(bank + 8) && beside > 4.0 && off < 0.0, "{beside} {off}");
    sim.entities.me.player.pos = (p.as_vec3() + Vec3::new(1.5, -0.9, 0.5)).into();
    sim.entities.me.vitals.warmth = 30.0;
    for _ in 0..60 * 10 {
        (sim.entities.me.vitals.food, sim.entities.me.player.health) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
    assert!(sim.entities.me.vitals.warmth > 32.0, "{}", sim.entities.me.vitals.warmth);
    for spring in made::springs() {
        let (p, tier) = (IVec3::new(spring.x, spring.y, spring.z), spring.tier);
        sim.world.prepare(p.x, p.z);
        // On a slope, not on all sides.
        let open = AROUND.iter().any(|&(x, z)| sim.world.at(p + IVec3::new(x, 0, z)) == Some(Block::Water));
        assert!(open, "{tier:?}");
        assert_eq!(sim.world.snow_at(p + IVec3::Y), None);
        let around = (-14..14).flat_map(|x| (-14..14).map(move |z| (p.x + x, p.z + z)));
        let frozen = around.filter(|&(x, z)| {
            let top = sim.world.block(x, sim.world.land.level(x, z), z);
            sim.world.land.is_wet(x, z) && top.is_some_and(|b| b.is_ice() || b == Block::ThinIce)
        });
        assert!(tier == Tier::Hot || frozen.count() > 3, "{tier:?}");
    }
}

/// A hole dug beside a pond fills, up to its level. Open air on the way down doesn't.
#[test]
fn ponds_fill_holes_and_come_to_rest() {
    let (x, z) = made::POND.into();
    let mut sim = common::new(3);
    // A lodge would raise the water.
    sim.animals.spawning = false;
    let y = sim.world.land.level(x, z);
    sim.world.prepare(x, z);
    let shore = (x..).find(|&x| !sim.world.land.is_wet(x, z)).unwrap();
    let p = IVec3::new(shore, y, z);
    sim.world.prepare(p.x, p.z);
    // As it's never dry beside it, the land is only dug into one block.
    for side in [IVec3::X, IVec3::Z, IVec3::NEG_Z] {
        sim.world.set(p + side, Block::Dirt);
    }
    sim.entities.me.player.pos = sim.world.prepare(p.x, p.z);
    let flow = |sim: &mut Sim| {
        for _ in 0..60 * 12 {
            (sim.entities.me.vitals.warmth, sim.entities.me.vitals.food) = (100.0, 100.0);
            sim.tick(&Input::default());
        }
    };
    flow(&mut sim);
    sim.world.set(p, Block::Air);
    sim.world.set(p + IVec3::Y, Block::Air);
    flow(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Water));
    // But for waves.
    let over = p + IVec3::Y;
    assert!(sim.world.at(over) == Some(Block::Air) || sim.world.fill(over) < 0.6);

    let columns = (-10..=10).flat_map(|dx| (-10..=10).map(move |dz| IVec3::new(x + dx, y, z + dz)));
    let columns: Vec<_> = columns.collect();
    // A wave.
    for p in columns.iter().filter(|p| p.x > x + 2) {
        sim.world.set(p + IVec3::Y, Block::Water);
    }
    let heights = |sim: &Sim| -> Vec<f32> {
        let is_wet = |p: &IVec3| sim.world.at(*p).is_some_and(Block::is_water);
        let top = |p: &IVec3| (0..100).rev().map(|y| p.with_y(y)).find(is_wet).expect("it's wet");
        columns.iter().map(top).map(|p| p.y as f32 + sim.world.fill(p)).collect()
    };
    (0..5).for_each(|_| flow(&mut sim));
    let before = heights(&sim);
    let (low, high) = before.iter().fold((f32::MAX, f32::MIN), |(l, h), &y| (l.min(y), h.max(y)));
    assert!(high - low < 0.15, "flat: from {low} to {high}");
    flow(&mut sim);
    let moved = heights(&sim).iter().zip(&before).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(moved < 0.1, "still: {moved}");
    // Unlike rivers, it isn't heard.
    let middle = IVec3::new(x, y, z);
    let heard = sim.world.running_water(middle.as_vec3().into());
    assert!(heard.iter().all(|(p, _)| p.distance_squared(middle) > 6 * 6), "{middle} {heard:?}");
}
