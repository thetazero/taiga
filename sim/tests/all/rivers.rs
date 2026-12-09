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

/// The areas of all lakes and ponds around the middle of a world, and how much water the big ones hold, in blocks.
fn waters(seed: u32) -> (Vec<usize>, Vec<usize>) {
    const STEP: i32 = 6;
    const FAR: i32 = 400;
    let columns = (-FAR..FAR).flat_map(|x| (-FAR..FAR).map(move |z| (x, z)));
    let wet: std::collections::HashMap<_, _> = columns
        .filter(|&(x, z)| is_wet(seed, x * STEP, z * STEP))
        .map(|(x, z)| ((x, z), level(seed, x * STEP, z * STEP)))
        .collect();
    let (mut seen, mut areas, mut big) = (HashSet::new(), Vec::new(), Vec::new());
    for (&at, &y) in &wet {
        let (mut next, mut area, mut holds, mut whole) = (vec![at], 0, 0, true);
        while let Some((x, z)) = next.pop() {
            whole &= x.abs() < FAR - 1 && z.abs() < FAR - 1;
            if wet.get(&(x, z)) == Some(&y) && seen.insert((x, z)) {
                area += (STEP * STEP) as usize;
                holds += (STEP * STEP * (y - ground(seed, x * STEP, z * STEP))) as usize;
                next.extend(AROUND.map(|(dx, dz)| (x + dx, z + dz)));
            }
        }
        if whole && area > 0 {
            areas.push(area);
            if y == WATER_LEVEL && area > 8000 {
                big.push(holds);
            }
        }
    }
    (areas, big)
}

/// From ponds to big lakes, there are some of every size, and fewer the bigger they are.
#[test]
fn lakes_are_of_all_sizes() {
    let (mut counts, mut big) = ([0; 5], Vec::new());
    for seed in 1..4 {
        let (areas, holds) = waters(seed);
        for area in areas.into_iter().filter(|&a| a >= 800) {
            // Each is 4 times bigger than the one before.
            counts[((area / 800).ilog(4) as usize).min(4)] += 1;
        }
        big.extend(holds);
    }
    assert!(counts.is_sorted_by(|a, b| a > b) && counts[3] > 5, "{counts:?}");
    big.sort();
    let ratio = big[big.len() * 49 / 50] as f32 / big[big.len() / 50] as f32;
    assert!((7.0..30.0).contains(&ratio), "{ratio} {big:?}");
}

/// Big lakes are in clumps: how far apart neighbors are differs a lot more than on a grid.
#[test]
fn lakes_are_not_on_a_grid() {
    let mut apart = Vec::new();
    for seed in 1..7 {
        let lakes = places(seed, 0, 0).lakes;
        let distance = |a: &(i32, i32), b: &(i32, i32)| ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32);
        for lake in lakes.iter().take(lakes.len() / 2) {
            apart.push(lakes.iter().filter(|l| *l != lake).map(|l| distance(l, lake)).fold(f32::INFINITY, f32::min));
        }
    }
    let mean = apart.iter().sum::<f32>() / apart.len() as f32;
    let spread = (apart.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / apart.len() as f32).sqrt();
    assert!(spread > 0.2 * mean, "{spread} {mean}");
}

#[test]
fn some_lakes_have_islands() {
    let (mut islands, mut total) = (0, 0);
    for seed in 1..4 {
        for (x, z) in places(seed, 0, 0).lakes {
            assert!(is_wet(seed, x, z) || ground(seed, x, z) < WATER_LEVEL + 14, "seed {seed}: {x} {z}");
            // Land with water all around it.
            let dry = |x: i32, z: i32| !is_wet(seed, x, z);
            let is_island = |&(x, z): &(i32, i32)| {
                dry(x, z)
                    && (0..16).all(|i| {
                        let to = glam::Vec2::from_angle(i as f32 / 16.0 * std::f32::consts::TAU);
                        (1..8).any(|far| {
                            let p = to * far as f32 * 10.0;
                            !dry(x + p.x as i32, z + p.y as i32)
                        })
                    })
            };
            let near = (-14..14).flat_map(|dx| (-14..14).map(move |dz| (x + dx * 10, z + dz * 10)));
            islands += usize::from(near.filter(is_island).count() > 2);
            total += 1;
        }
    }
    assert!(islands * 8 > total && islands < total, "{islands} of {total}");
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
        // On a slope, not on all sides.
        let open = AROUND.iter().any(|&(x, z)| sim.world.at(p + IVec3::new(x, 0, z)) == Some(Block::Water));
        assert!(open, "{tier:?}");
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

#[test]
fn springs_and_rivers_are_heard_but_not_ponds() {
    let (sim, spring) = by_spring(Tier::Large, 0.5);
    let heard = sim.world.running_water(spring.as_vec3());
    assert!(heard.iter().any(|(p, _)| p.distance_squared(spring) < 64), "{heard:?}");
    assert!(heard.iter().all(|(p, loud)| p.y > WATER_LEVEL && (0.0..=1.0).contains(loud)));
    // All along the river that comes from it.
    let is_river = |p: &IVec3| p.y > WATER_LEVEL && sim.world.at(*p) == Some(Block::Water);
    let from = *places(1, 0, 0).springs.iter().find(|s| s.tier == Tier::Large).unwrap();
    let (_, wet) = follow(1, &from);
    let river: Vec<_> = wet.iter().map(|&(x, z)| IVec3::new(x, level(1, x, z), z)).filter(is_river).collect();
    let near: Vec<_> = river.into_iter().filter(|p| p.distance_squared(spring) < 24 * 24).collect();
    let hears = |p: &&IVec3| heard.iter().any(|(h, _)| h.distance_squared(**p) < 12 * 12);
    let count = near.iter().filter(hears).count();
    assert!(near.len() > 20 && count * 10 > near.len() * 8, "{count} of {}", near.len());

    let mut sim = Sim::new(1, 3);
    let ponds = places(1, 0, 0).ponds;
    let is_big = |&&(x, z): &&(i32, i32)| {
        let mut around = (-9..=9).flat_map(|dx| (-9..=9).map(move |dz| (x + dx, z + dz)));
        around.all(|(x, z)| is_wet(1, x, z))
    };
    let &(x, z) = ponds.iter().find(is_big).expect("there's a big pond");
    sim.world.prepare(x, z);
    let middle = IVec3::new(x, level(1, x, z), z);
    let heard = sim.world.running_water(middle.as_vec3());
    assert!(heard.iter().all(|(p, _)| p.distance_squared(middle) > 6 * 6), "{middle} {heard:?}");
}
