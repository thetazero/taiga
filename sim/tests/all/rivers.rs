//! Springs, and the rivers and ponds from them down to big lakes.

use glam::{IVec3, Vec3};
use std::collections::HashSet;
use taiga_sim::generate::{self, WATER_LEVEL, ground, is_wet, level};
use taiga_sim::rivers::{Spring, Tier, places};
use taiga_sim::{Block, DAY, Input, Item, Sim};

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The lowest that water gets from a spring, how far from it that is, and every column that it goes through.
fn follow(seed: u32, spring: &Spring) -> (i32, HashSet<(i32, i32)>) {
    let mut seen = HashSet::from([(spring.x, spring.z)]);
    let (mut next, mut lowest) = (vec![(spring.x, spring.z, spring.y)], spring.y);
    while let Some((x, z, y)) = next.pop() {
        lowest = lowest.min(y);
        if y == WATER_LEVEL {
            // That's far enough.
            continue;
        }
        for (x, z) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
            let there = level(seed, x, z);
            if is_wet(seed, x, z) && there <= y && seen.insert((x, z)) {
                next.push((x, z, there));
            }
        }
    }
    (lowest, seen)
}

#[test]
fn springs_run_down_to_a_lake_and_stay_in_their_banks() {
    for seed in 1..4 {
        let places = places(seed, 0, 0);
        for tier in Tier::ALL {
            let count = places.springs.iter().filter(|s| s.tier == tier).count();
            assert!(count >= 9, "seed {seed}: {count} {tier:?} springs");
        }
        assert!(places.ponds.len() > 9, "seed {seed}: {} ponds", places.ponds.len());
        for spring in places.springs.iter().take(24) {
            assert_eq!(generate::top(seed, spring.x, spring.z), (spring.y, spring.tier.block()));
            assert!(spring.y > WATER_LEVEL + 8, "in the hills");
            let (lowest, wet) = follow(seed, spring);
            assert_eq!(lowest, WATER_LEVEL, "seed {seed}: {spring:?} gets stuck");
            for &(x, z) in &wet {
                for (bx, bz) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
                    let held = is_wet(seed, bx, bz) || ground(seed, bx, bz) >= level(seed, x, z);
                    assert!(held, "seed {seed}: {spring:?} leaks at {x} {z}");
                }
            }
        }
    }
}

/// Ponds are each at their own level, and all of one is.
#[test]
fn ponds_are_level() {
    let places = places(1, 0, 0);
    let levels: HashSet<i32> = places.ponds.iter().map(|&(x, z)| level(1, x, z)).collect();
    assert!(levels.len() > 5, "{levels:?}");
    let is_level = |&&(x, z): &&(i32, i32)| {
        assert!(is_wet(1, x, z));
        let mut around = (-3..=3).flat_map(|dx| (-3..=3).map(move |dz| (x + dx, z + dz)));
        around.all(|(bx, bz)| !is_wet(1, bx, bz) || level(1, bx, bz) == level(1, x, z))
    };
    // But for a few that are deepest right by where the water leaves.
    let count = places.ponds.iter().filter(is_level).count();
    assert!(count * 10 >= places.ponds.len() * 9, "{count} of {}", places.ponds.len());
}

#[test]
fn lakes_are_big_and_some_have_islands() {
    let (mut islands, lakes) =
        (0, (1..4).flat_map(|seed| places(seed, 0, 0).lakes.into_iter().map(move |l| (seed, l))));
    let lakes: Vec<_> = lakes.collect();
    for &(seed, (x, z)) in &lakes {
        let around = (-30..30).flat_map(|dx| (-30..30).map(move |dz| (x + dx * 12, z + dz * 12)));
        let lake: HashSet<_> =
            around.filter(|&(x, z)| is_wet(seed, x, z) && level(seed, x, z) == WATER_LEVEL).collect();
        assert!(lake.len() * 144 > 25_000, "seed {seed}: one of {} at {x} {z}", lake.len() * 144);
        // Land with water all around it.
        let dry = |x: i32, z: i32| !is_wet(seed, x, z);
        let is_island = |&(x, z): &(i32, i32)| {
            dry(x, z)
                && (0..16).all(|i| {
                    let to = glam::Vec2::from_angle(i as f32 / 16.0 * std::f32::consts::TAU);
                    (1..12).any(|far| {
                        let p = to * far as f32 * 12.0;
                        !dry(x + p.x as i32, z + p.y as i32)
                    })
                })
        };
        let near = (-14..14).flat_map(|dx| (-14..14).map(move |dz| (x + dx * 12, z + dz * 12)));
        islands += usize::from(near.filter(is_island).count() > 2);
    }
    assert!(islands * 4 > lakes.len() && islands < lakes.len(), "{islands} of {}", lakes.len());
}

/// By a spring, on a day.
fn by_spring(tier: Tier, day: f64) -> (Sim, IVec3) {
    let spring = *places(1, 0, 0).springs.iter().find(|s| s.tier == tier).unwrap();
    let mut sim = Sim::new(1, 3);
    sim.animals.spawning = false;
    sim.time = day * DAY;
    sim.player.pos = Vec3::new(spring.x as f32 + 0.5, spring.y as f32 + 1.01, spring.z as f32 + 0.5);
    let mut sim = Sim::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(spring.x, spring.z);
    // Land that's loaded catches up with the season.
    loop {
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    for _ in 0..60 {
        (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
    (sim, IVec3::new(spring.x, spring.y, spring.z))
}

#[test]
fn springs_cant_be_broken() {
    for tier in Tier::ALL {
        let (mut sim, p) = by_spring(tier, 1.5);
        sim.inventory.add(Item::Pick, 1);
        sim.player.look(0.0, -89f32.to_radians());
        for _ in 0..60 * 60 {
            (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(p), Some(tier.block()));
    }
}

/// Rivers freeze over in winter, but not right by a spring.
#[test]
fn springs_stay_open_in_winter() {
    for tier in Tier::ALL {
        let (sim, p) = by_spring(tier, 9.0);
        assert!(sim.world.at(p + IVec3::X) == Some(Block::Water), "{:?}", sim.world.at(p + IVec3::X));
        assert_eq!(sim.world.snow_at(p + IVec3::Y), None);
        let around = (-14..14).flat_map(|x| (-14..14).map(move |z| (p.x + x, p.z + z)));
        let wet: Vec<_> = around.filter(|&(x, z)| is_wet(1, x, z)).collect();
        let frozen = wet.iter().filter(|&&(x, z)| {
            sim.world.block(x, level(1, x, z), z).is_some_and(|b| b.is_ice() || b == Block::ThinIce)
        });
        assert!(frozen.count() > 3, "{tier:?}");
    }
}

/// A hole dug beside a pond fills, up to its level. Open air on the way down doesn't.
#[test]
fn ponds_fill_holes() {
    let &(x, z) = places(1, 0, 0).ponds.iter().find(|&&(x, z)| is_wet(1, x, z)).unwrap();
    let y = level(1, x, z);
    let mut sim = Sim::new(1, 3);
    sim.world.prepare(x, z);
    let shore = (x..).find(|&x| !is_wet(1, x, z)).unwrap();
    let p = IVec3::new(shore, y, z);
    sim.world.prepare(p.x, p.z);
    // As it's never dry beside it, the land is only dug into one block.
    for side in [IVec3::X, IVec3::Z, IVec3::NEG_Z] {
        sim.world.set(p + side, Block::Dirt);
    }
    sim.player.pos = sim.world.prepare(p.x, p.z);
    let flow = |sim: &mut Sim| {
        for _ in 0..60 * 12 {
            (sim.vitals.warmth, sim.vitals.food) = (100.0, 100.0);
            sim.tick(&Input::default());
        }
    };
    flow(&mut sim);
    sim.world.set(p, Block::Air);
    sim.world.set(p + IVec3::Y, Block::Air);
    flow(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Water));
    assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::Air));
}
