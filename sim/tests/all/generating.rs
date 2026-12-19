//! How worlds are generated. These are the only tests here that depend on it: the others are on land that was made up.

use crate::common;
use glam::{IVec3, Vec3};
use std::collections::{HashMap, HashSet, VecDeque};
use taiga_sim::caves;
use taiga_sim::chunk::{SIZE, all_columns};
use taiga_sim::depths;
use taiga_sim::generate::{self, WATER_LEVEL, ground, is_wet, level};
use taiga_sim::rivers::{Spring, Tier, places};
use taiga_sim::snow::Past;
use taiga_sim::torus;
use taiga_sim::{Block, ChunkPos, DAY, Input, Sim};

#[test]
fn stands_still_on_the_ground() {
    let check = |seed: u32| {
        let mut sim = Sim::new(seed, 2);
        sim.world.waits = true;
        (0..120).for_each(|_| sim.tick(&Input::default()));
        assert!(sim.player.on_ground, "seed {seed}");
        assert!(!sim.player.is_stuck(&sim.world), "seed {seed}");
        assert_eq!(sim.player.pos, sim.player.previous_pos, "seed {seed}");
    };
    std::thread::scope(|scope| (0..3).for_each(|seed| drop(scope.spawn(move || check(seed)))));
}

#[test]
fn every_block_is_near_the_start() {
    use Block::*;
    let mut missing = vec![
        Water,
        Stone,
        Gravel,
        Dirt,
        Grass,
        Needles,
        Moss,
        Mud,
        Clay,
        SpruceLog,
        SpruceLeaves,
        ThinBirchLog,
        PineLog,
        PineLeaves,
        LarchLog,
        LarchLeaves,
        Lichen,
        ThinSpruceLog,
        DeadLog,
        DeadLogX,
        DeadLogZ,
        Shrub,
        Sedge,
        Reeds,
        ReedsTop,
        BirchLeaves,
        BogMoss,
        Peat,
        CoalSeam,
    ];
    let start = ChunkPos::containing(Sim::new(1, 4).player.pos);
    for pos in start.within(28) {
        if missing.is_empty() {
            break;
        }
        let chunk = generate::generate(1, pos);
        for (x, z) in all_columns() {
            for y in 0..taiga_sim::chunk::HEIGHT {
                let block = chunk.get(x, y, z);
                missing.retain(|&m| m != block);
            }
        }
    }
    assert!(missing.is_empty(), "missing {missing:?}");
}

/// Mountains are as high as they grow, and there's room to build on them.
#[test]
fn mountains_are_not_cut_off() {
    for seed in 0..4 {
        let all = (-83..83).flat_map(|x| (-83..83).map(move |z| (x * 192, z * 192)));
        let heights = all.map(|(x, z)| generate::glimpse(seed, x, z).height);
        let highest = heights.fold(0.0, f32::max);
        assert!((235.0..taiga_sim::chunk::HEIGHT as f32 - 200.0).contains(&highest), "seed {seed}: {highest}");
    }
}

/// The highest places in the middle of a world, each on a mountain of its own.
fn tops(seed: u32) -> Vec<(i32, i32)> {
    let all = (-100..100).flat_map(|x| (-100..100).map(move |z| (x * 30, z * 30)));
    let mut high: Vec<_> =
        all.map(|(x, z)| (generate::glimpse(seed, x, z).height as i32, x, z)).filter(|&(y, ..)| y > 200).collect();
    high.sort_by_key(|&(y, ..)| -y);
    let mut tops: Vec<(i32, i32)> = vec![];
    for (_, x, z) in high {
        if tops.len() < 6 && tops.iter().all(|t| (t.0 - x).abs().max((t.1 - z).abs()) > 250) {
            tops.push((x, z));
        }
    }
    tops
}

/// There's room to stand and build on top of mountains, and cliffs on the way there.
#[test]
fn mountains_have_tops_and_cliffs() {
    for seed in 0..2 {
        let tops = tops(seed);
        assert!(tops.len() >= 5, "seed {seed}: {tops:?}");
        for (x, z) in tops {
            let around = |far: i32| (-far..=far).flat_map(move |a| (-far..=far).map(move |b| (x + a, z + b)));
            let y = ground(seed, x, z);
            let room = around(6).filter(|&(a, b)| (ground(seed, a, b) - y).abs() <= 3).count();
            let cliffs = around(60).filter(|&(a, b)| (ground(seed, a, b) - ground(seed, a + 1, b)).abs() >= 8).count();
            assert!(room >= 25, "seed {seed}: only {room} of 169 blocks around {x} {y} {z} are about as high");
            assert!(cliffs >= 20, "seed {seed}: there are hardly any cliffs around {x} {y} {z}: {cliffs}");
        }
    }
}

/// Some mountains have bridges of rock, which hold, also with as much snow as there ever is.
#[test]
fn bridges_hold() {
    all_bridges_hold(0);
}

#[test]
fn bridges_hold_in_another() {
    all_bridges_hold(1);
}

fn all_bridges_hold(seed: u32) {
    let all = (-200..200).flat_map(|x| (-200..200).map(move |z| (x * 5, z * 5)));
    let mut bridges: Vec<(i32, i32)> = vec![];
    for (x, z) in all.filter(|&(x, z)| generate::under_bridge(seed, x, z).is_some()) {
        if bridges.iter().all(|b| (b.0 - x).abs().max((b.1 - z).abs()) > 40) {
            bridges.push((x, z));
        }
    }
    assert!(bridges.len() > 2, "seed {seed}: {bridges:?}");
    let mut sim = Sim::new(seed, 3);
    for (x, z) in bridges.into_iter().step_by(5) {
        for snow in [0.0, 16.0] {
            sim.world.prepare(x, z);
            sim.world.add_snow(snow);
            let failing = sim.world.failing(ChunkPos::of_block(x, z));
            let stands = failing.too_far.is_empty() && failing.floating.is_empty();
            assert!(stands, "seed {seed}, {x} {z}, snow {snow}: {failing:?}");
        }
    }
}

#[test]
fn rivers_have_clay_on_their_banks() {
    for seed in 0..3 {
        let (mut banks, mut clay) = (0, 0);
        for (x, z) in (-500..500).step_by(5).flat_map(|x| (-500..500).step_by(5).map(move |z| (x, z))) {
            let level = level(seed, x, z);
            let (y, block) = generate::top(seed, x, z);
            if level > WATER_LEVEL && (level..=level + 1).contains(&y) {
                banks += 1;
                clay += i32::from(block == Block::Clay);
            }
        }
        assert!(clay * 20 > banks && clay * 3 < banks, "seed {seed}: {clay} of {banks}");
    }
}

/// Forest and water are within a few minutes' walk in any world, and in most, so are mountains with snow left in summer.
#[test]
fn the_taiga_has_everything() {
    let mut snowy = 0;
    for seed in 0..5 {
        let summer = Past::new(seed, DAY);
        let (mut wooded, mut water, mut snow, mut total) = (0.0, 0, 0, 0);
        for x in (-2000..2000).step_by(80) {
            for z in (-2000..2000).step_by(80) {
                let here = generate::glimpse(seed, x, z);
                total += 1;
                water += i32::from(here.is_wet());
                snow += i32::from(summer.cover(Vec3::new(x as f32, here.height, z as f32)) >= 1.0);
                wooded += here.wooded;
            }
        }
        let percent = |n: i32| n as f32 * 100.0 / total as f32;
        assert!(wooded * 10.0 > total as f32, "seed {seed}: {wooded} of {total} has trees");
        assert!((3.0..35.0).contains(&percent(water)), "seed {seed}: {}% water", percent(water));
        assert!(percent(snow) < 30.0, "seed {seed}: {}% snow", percent(snow));
        snowy += u32::from(percent(snow) > 1.0);
    }
    assert!(snowy >= 4, "{snowy}");
}

/// Dark pools are only in bogs: none is next to a river or lake, or on a slope.
#[test]
fn bogs_keep_to_themselves() {
    let (mut pools, mut bog, mut total) = (0, 0, 0);
    for seed in 0..3 {
        for (x, z) in (-600..600).step_by(5).flat_map(|x| (-600..600).step_by(5).map(move |z| (x, z))) {
            let (y, block) = generate::top(seed, x, z);
            total += 1;
            bog += i32::from(block == Block::BogMoss);
            if block != Block::Peat {
                continue;
            }
            pools += 1;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (beside, block) = generate::top(seed, x + dx, z + dz);
                assert!(block.darkens_water() || beside >= generate::WATER_LEVEL, "seed {seed} {x} {z}");
            }
            assert!(y < generate::WATER_LEVEL);
        }
    }
    assert!(pools > 100 && bog * 100 > total, "{pools} {bog} of {total}");
}

/// All of it, with as much snow as there ever is.
#[test]
fn new_worlds_stand() {
    new_world_stands(1);
}

#[test]
fn new_worlds_stand_in_another() {
    new_world_stands(2);
}

fn new_world_stands(seed: u32) {
    let mut places: Vec<_> = caves::near(seed, -700, -700, 1400).iter().map(|c| (c.mouth.x, c.mouth.z)).collect();
    places.sort_unstable();
    places.truncate(4);
    places.extend([(0, 0), (300, 200), (-400, 500)]);
    let mut sim = Sim::new(seed, 3);
    for (x, z) in places {
        for snow in [0.0, 16.0] {
            sim.world.prepare(x, z);
            sim.world.add_snow(snow);
            let center = ChunkPos::of_block(x, z);
            for (dx, dz) in [(0, 0), (-1, 1), (1, -1), (1, 1), (-1, -1)] {
                let failing = sim.world.failing(ChunkPos::new(center.x + dx, center.z + dz));
                let stands = failing.too_far.is_empty() && failing.floating.is_empty();
                assert!(stands, "seed {seed}, {x} {z}, snow {snow}: {failing:?}");
            }
        }
    }
}

/// Enough to eat and to make tools of is within a short walk, in any world.
#[test]
fn there_is_something_to_forage() {
    for seed in 0..3 {
        let sim = Sim::new(seed, 1);
        let (mut food, mut rocks, mut sticks) = (0.0, 0, 0);
        for pos in ChunkPos::containing(sim.player.pos).within(8) {
            let chunk = generate::generate(seed, pos);
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
                for y in 48..160 {
                    match chunk.get(x, y, z) {
                        block if block.is_ripe_bush() => food += 18.0,
                        Block::Mushroom => food += 9.0,
                        Block::Pebbles => rocks += 2,
                        Block::Sticks => sticks += 2,
                        _ => {}
                    }
                }
            }
        }
        assert!(food > 300.0 && rocks > 60 && sticks > 200, "seed {seed}: {food} food, {rocks} rocks, {sticks} sticks");
    }
}

#[test]
fn salt_sticks_out_of_the_ground_not_far_away() {
    for seed in 0..4 {
        let is_salt = |x: i32, z: i32| generate::top(seed, x, z).1 == Block::RockSalt;
        let near = (-200..200).any(|x| (-200..200).any(|z| is_salt(x, z)));
        assert!(near, "seed {seed}");
    }
}

/// What's known of one from afar is what's there, and it holds with snow on it.
#[test]
fn a_big_boulder_lies_not_far_away() {
    let seed = 1;
    let rise = |(x, z): (i32, i32)| ground(seed, x, z) - ground(seed, x + 9, z);
    let (x, z) = (-300..300)
        .flat_map(|x| (-300..300).map(move |z| (x, z)))
        .filter(|&p| generate::boulder_at(seed, p.0, p.1).is_some())
        .find(|&p| rise(p) >= 5)
        .unwrap();
    let mut sim = Sim::new(seed, 3);
    sim.world.prepare(x, z);
    let y = ground(seed, x, z);
    assert_eq!((sim.world.block(x, y, z), generate::top(seed, x, z)), (Some(Block::Granite), (y, Block::Stone)));
    sim.world.add_snow(16.0);
    let failing = sim.world.failing(ChunkPos::of_block(x, z));
    assert!(failing.too_far.is_empty() && failing.floating.is_empty(), "{x} {z}: {failing:?}");
}

/// There are some within a few minutes' walk, in any world, but not everywhere.
#[test]
fn some_hillsides_have_caves() {
    for seed in 0..2 {
        let count = caves::near(seed, -1000, -1000, 2000).len();
        assert!((2..70).contains(&count), "seed {seed}: {count}");
    }
}

/// All of a cave can be walked to from its mouth, and it's under a roof.
#[test]
fn caves_can_be_walked_into() {
    let caves = caves::near(1, -600, -600, 1200);
    assert!(!caves.is_empty());
    for cave in caves {
        let mouth = (cave.mouth.x, cave.mouth.z);
        let mut seen = HashSet::from([mouth]);
        let mut queue = VecDeque::from([mouth]);
        while let Some((x, z)) = queue.pop_front() {
            let floor = cave.hollows[&(x, z)].floor;
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                let near = |h: &caves::Hollow| (h.floor - floor).abs() <= 1 && h.ceiling > h.floor;
                if cave.hollows.get(&next).is_some_and(near) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        let left = cave.hollows.len() - seen.len();
        assert!(left * 20 < cave.hollows.len(), "{}: can't get to {left}", cave.mouth);
        let roofed = cave.hollows.values().filter(|h| !h.open).count();
        assert!(roofed > 60, "{}: {roofed}", cave.mouth);
    }
}

/// Few caves go on far down. In one, there's a lot of rock to see, most of it can be walked to from outside, and it stands.
#[test]
fn rare_caves_go_deep() {
    let systems = depths::near(1, -1000, -3600, 2000);
    assert!((1..8).contains(&systems.len()), "{}", systems.len());
    let system = &systems[0];
    let mouth = system.mouth;
    // It's the same from the other way around the world.
    let there = depths::near(1, mouth.x + torus::AROUND, mouth.z, 1);
    assert!(there.iter().any(|s| s.mouth.x == mouth.x + torus::AROUND && s.hollows.len() == system.hollows.len()));

    let mut chunks = HashMap::new();
    let mut at = |p: IVec3| {
        let pos = ChunkPos::of_block(p.x, p.z);
        let chunk = chunks.entry(pos).or_insert_with(|| generate::generate(1, pos));
        chunk.at(p)
    };
    let cells = || {
        let spans = system.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s)));
        spans.flat_map(|((x, z), [floor, ceiling])| (floor..=ceiling).map(move |y| IVec3::new(x, y, z)))
    };
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    let mut faces = 0;
    for p in cells() {
        if !at(p).is_solid() {
            faces += sides.iter().filter(|&&side| at(p + side).is_solid()).count();
        }
    }
    assert!(faces > 25_000, "{faces}");

    // Only through the cave, so that it's not by some other way.
    let caves = caves::near(1, mouth.x, mouth.z, 1);
    let cave = caves.iter().find(|c| c.mouth == mouth).expect("it starts in one");
    let mut stands = |p: IVec3| {
        let [under, here, over] = [-1, 0, 1].map(|y| at(p + IVec3::Y * y));
        // In the lower part of a block of ice that's less than a whole one.
        let on_floor = under.is_solid() && !under.is_low_ice() && !here.is_solid();
        (on_floor || here.is_low_ice()) && !over.is_solid()
    };
    let mut seen = HashSet::from([mouth]);
    let mut next = vec![mouth];
    while let Some(from) = next.pop() {
        for p in AROUND.into_iter().flat_map(|(dx, dz)| [-1, 0, 1].map(|dy| from + IVec3::new(dx, dy, dz))) {
            let inside = system.hollows.contains_key(&(p.x, p.z)) || cave.hollows.contains_key(&(p.x, p.z));
            if inside && !seen.contains(&p) && stands(p) {
                seen.insert(p);
                next.push(p);
            }
        }
    }
    // On top of rocks and ice, where there are any.
    let spans = system.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s)));
    let floors =
        spans.filter_map(|((x, z), [floor, _])| (floor..floor + 2).map(|y| IVec3::new(x, y, z)).find(|&p| stands(p)));
    let floors: Vec<_> = floors.collect();
    let walked = floors.iter().filter(|p| seen.contains(p)).count();
    assert!(walked * 5 > floors.len() * 4, "{walked} of {}", floors.len());
    assert!(seen.iter().any(|p| p.y < 25), "it goes deep");

    // Where it's the widest.
    let mut sim = Sim::new(1, 3);
    for hall in &system.hall_middles {
        sim.world.prepare(hall.x, hall.z);
        let failing = sim.world.failing(ChunkPos::of_block(hall.x, hall.z));
        assert!(failing.too_far.is_empty() && failing.floating.is_empty(), "{hall}: {failing:?}");
    }
}

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The lowest that water gets from a spring, and every column that it goes through.
fn follow(spring: &Spring, water: &mut impl FnMut(i32, i32) -> (bool, i32)) -> (i32, HashSet<(i32, i32)>) {
    let mut seen = HashSet::from([(spring.x, spring.z)]);
    let (mut next, mut lowest) = (vec![(spring.x, spring.z, spring.y)], spring.y);
    while let Some((x, z, y)) = next.pop() {
        lowest = lowest.min(y);
        if y == WATER_LEVEL {
            // That's far enough.
            continue;
        }
        for (x, z) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
            let (is_wet, there) = water(x, z);
            if is_wet && there <= y && seen.insert((x, z)) {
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
        // Hot ones are too rare for there to be any around here.
        for tier in Tier::ALL.into_iter().filter(|&t| t != Tier::Hot) {
            let count = places.springs.iter().filter(|s| s.tier == tier).count();
            assert!(count >= 9, "seed {seed}: {count} {tier:?} springs");
        }
        assert!(places.ponds.len() > 9, "seed {seed}: {} ponds", places.ponds.len());
        // Whether columns are in water, and its level. Rivers meet, so it's asked over and over, and takes long to find.
        let mut known = HashMap::new();
        let mut water =
            |x: i32, z: i32| *known.entry((x, z)).or_insert_with(|| (is_wet(seed, x, z), level(seed, x, z)));
        for spring in places.springs.iter().take(24) {
            assert_eq!(generate::top(seed, spring.x, spring.z), (spring.y, spring.tier.block()));
            assert!(spring.y > WATER_LEVEL + 8, "in the hills");
            let (lowest, wet) = follow(spring, &mut water);
            assert_eq!(lowest, WATER_LEVEL, "seed {seed}: {spring:?} gets stuck");
            for &(x, z) in &wet {
                let (_, here) = water(x, z);
                for (bx, bz) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
                    let held = water(bx, bz).0 || ground(seed, bx, bz) >= here;
                    assert!(held, "seed {seed}: {spring:?} leaks at {x} {z}");
                }
            }
        }
    }
}

/// A seed, and a place in its world where a river could easily end up higher than the land beside it.
const HOLLOW: (u32, i32, i32) = (4059267625, -375, -10);

/// No river stands above dry land beside it, so that digging through its bank wouldn't flood that.
#[test]
fn rivers_are_lower_than_the_land_beside_them() {
    const FAR: i32 = 250;
    const BESIDE: i32 = 8;
    for (seed, x, z) in [(1, 0, 0), (2, 0, 0), HOLLOW] {
        let width = (FAR * 2) as usize;
        let columns: Vec<_> = (x - FAR..x + FAR)
            .flat_map(|x| (z - FAR..z + FAR).map(move |z| (x, z)))
            .map(|(x, z)| (is_wet(seed, x, z).then(|| level(seed, x, z)), ground(seed, x, z)))
            .collect();
        let (mut beside, mut lower) = (0, 0);
        let inside = || BESIDE..FAR * 2 - BESIDE;
        for (a, b) in inside().flat_map(|a| inside().map(move |b| (a, b))) {
            let at = |a: i32, b: i32| columns[a as usize * width + b as usize];
            let (None, y) = at(a, b) else { continue };
            let around = (-BESIDE..=BESIDE).flat_map(|i| (-BESIDE..=BESIDE).map(move |j| (i, j)));
            let close = around.filter(|(i, j)| i * i + j * j <= BESIDE * BESIDE);
            // Where a river falls, what's level with it farther down is lower than it's farther up.
            let Some(lowest) = close.filter_map(|(i, j)| at(a + i, b + j).0).min() else { continue };
            if lowest > WATER_LEVEL {
                beside += 1;
                lower += i32::from(y < lowest);
            }
        }
        assert!(beside > 3000, "seed {seed}: {beside}");
        assert!(lower * 500 < beside, "seed {seed}: {lower} of {beside} are lower than the water");
    }
}

/// The closest column there is of some kind. It only looks as far as it has to, as how land is takes long to work out.
fn closest((x, z): (i32, i32), reach: i32, is_it: impl Fn(&(i32, i32)) -> bool) -> (i32, i32) {
    let mut around: Vec<_> = (-reach..reach).flat_map(|dx| (-reach..reach).map(move |dz| (dx, dz))).collect();
    around.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
    around.into_iter().map(|(dx, dz)| (x + dx, z + dz)).find(is_it).expect("there's one")
}

/// Dig from a river into the land beside it, as far down as the top of the water and so many blocks more, and find how
/// many columns of that are wet a while later, and how many others got wet.
fn dig_through_bank(deeper: i32) -> (usize, usize) {
    const LONG: i32 = 8;
    let (seed, x, z) = HOLLOW;
    let is_bank = |&(x, z): &(i32, i32)| {
        let y = level(seed, x, z);
        is_wet(seed, x, z) && y > WATER_LEVEL + 1 && (1..=LONG + 4).all(|i| !is_wet(seed, x + i, z))
    };
    let (x, z) = closest((x, z), 200, is_bank);
    let y = level(seed, x, z) - deeper;
    let mut sim = Sim::new(seed, 4);
    sim.world.waits = true;
    sim.time = 1.5 * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(x, z);
    common::settle(&mut sim);
    let columns = || (-30..30).flat_map(|dx| (-30..30).map(move |dz| (x + dx, z + dz)));
    let wet = |sim: &Sim| -> HashSet<(i32, i32)> {
        let is_wet = |&(x, z): &(i32, i32)| (y - 10..y + 10).any(|y| sim.world.block(x, y, z) == Some(Block::Water));
        columns().filter(is_wet).collect()
    };
    let before = wet(&sim);
    let trench: Vec<_> = (1..=LONG).map(|i| (x + i, z)).collect();
    for &(x, z) in &trench {
        (y..=ground(seed, x, z) + 1).for_each(|y| sim.world.set(glam::IVec3::new(x, y, z), Block::Air));
    }
    for _ in 0..60 * 60 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
    let after = wet(&sim);
    let filled = trench.iter().filter(|c| after.contains(c)).count();
    (filled, after.iter().filter(|c| !before.contains(c) && !trench.contains(c)).count())
}

#[test]
fn digging_through_a_bank_above_the_water_floods_nothing() {
    // Not even the trench, above the water.
    let (filled, others) = dig_through_bank(-1);
    assert!(filled == 0 && others < 10, "{filled} {others}");
}

#[test]
fn digging_through_a_bank_below_the_water_floods_only_that() {
    // It's let in, and gets no farther.
    let (filled, others) = dig_through_bank(1);
    assert!(filled == 8 && others < 10, "{filled} {others}");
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
    const STEP: i32 = 10;
    const FAR: i32 = 200;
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
    // Side by side, as finding all the rivers takes long.
    let all =
        std::thread::scope(|scope| [1, 2, 3].map(|seed| scope.spawn(move || waters(seed))).map(|w| w.join().unwrap()));
    for (areas, holds) in all {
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
    for seed in 1..4 {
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

/// Rivers are generated about as they flow, so nothing floods or dries up until something is changed.
#[test]
fn rivers_stay_as_they_are() {
    stays_as_it_is(places(1, 0, 0).mouths[0].0);
}

#[test]
fn big_rivers_stay_as_they_are() {
    stays_as_it_is(places(1, 0, 0).mouths.iter().max_by_key(|m| m.1).unwrap().0);
}

fn stays_as_it_is(from: (i32, i32)) {
    // Where the river is still higher than the lake, as that's where its water moves.
    let (x, z) = closest(from, 300, |&(x, z)| is_wet(1, x, z) && level(1, x, z) > WATER_LEVEL + 1);
    let mut sim = Sim::new(1, 6);
    sim.world.waits = true;
    sim.time = 1.5 * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(x, z);
    common::settle(&mut sim);
    let run = |sim: &mut Sim, seconds: u32| {
        for _ in 0..seconds * 60 {
            (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
            sim.tick(&Input::default());
        }
    };
    run(&mut sim, 30);
    let before: Vec<_> = sim.world.surfaces().map(|s| (s.x, s.y, s.z)).collect();
    let generated = |&&(x, y, z): &&(i32, i32, i32)| {
        let usual = level(1, x, z);
        (usual - 1..=usual + 1).contains(&y)
    };
    let count = before.iter().filter(generated).count();
    assert!(count * 100 > before.len() * 97, "{count} of {}", before.len());
    run(&mut sim, 30);
    let after: std::collections::HashSet<_> = sim.world.surfaces().map(|s| (s.x, s.y, s.z)).collect();
    let same = before.iter().filter(|s| after.contains(s)).count();
    assert!(same * 100 > before.len() * 98, "{same} of {}", before.len());
}

#[test]
fn berries_grow_in_rich_patches() {
    let mut bushes = Vec::new();
    for (seed, x, z) in (1..=2).flat_map(|seed| (-6..6).flat_map(move |x| (-6..6).map(move |z| (seed, x, z)))) {
        let chunk = generate::generate(seed, ChunkPos::new(x * 6, z * 6));
        let columns = all_columns();
        let is_bush = |(x, z): &(i32, i32)| (0..taiga_sim::chunk::HEIGHT).any(|y| chunk.get(*x, y, *z).is_ripe_bush());
        bushes.push(columns.filter(is_bush).count());
    }
    bushes.sort_unstable_by(|a, b| b.cmp(a));
    let all: usize = bushes.iter().sum();
    let richest: usize = bushes[..bushes.len() / 20].iter().sum();
    let share = all as f32 / (bushes.len() as i32 * SIZE * SIZE) as f32;
    assert!((0.0008..0.003).contains(&share), "{share}");
    assert!(richest * 10 > all * 6 && richest < all, "{richest} of {all}");
}

#[test]
fn a_glimpse_is_about_right() {
    let places = (0..8).flat_map(|x| (0..8).map(move |z| (x * 60, z * 60)));
    let close = |&(x, z): &(i32, i32)| (generate::glimpse(1, x, z).height - ground(1, x, z) as f32).abs() < 4.0;
    assert!(places.filter(close).count() > 64 * 3 / 4);
    let around = taiga_sim::torus::AROUND;
    assert_eq!(generate::glimpse(1, 100, -200), generate::glimpse(1, 100 + around, -200 - around));
}

/// How much of the rock is copper ore, and how many nuggets there are, in a square of chunks.
fn copper(seed: u32, from: ChunkPos, width: i32) -> (f32, u32) {
    let (mut rock, mut ore, mut nuggets) = (0, 0, 0);
    for (x, z) in (0..width).flat_map(|x| (0..width).map(move |z| (x, z))) {
        let chunk = generate::generate(seed, ChunkPos::new(from.x + x, from.z + z));
        for (x, z) in all_columns() {
            for block in chunk.column(x, z) {
                rock += u32::from(block.is_stone() || *block == Block::CopperOre);
                ore += u32::from(*block == Block::CopperOre);
                nuggets += u32::from(*block == Block::CopperNugget);
            }
        }
    }
    (ore as f32 / rock as f32, nuggets)
}

#[test]
fn copper_is_almost_everywhere_but_more_in_some_regions() {
    let seed = 1;
    let mut squares: Vec<_> = (-8..8)
        .flat_map(|x| (-8..4).map(move |z| (x * 800, z * 800)))
        .map(|(x, z)| (taiga_sim::copper::richness(seed, x, z), ChunkPos::of_block(x, z)))
        .collect();
    squares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let around = |squares: &[(f32, ChunkPos)]| {
        let all: Vec<_> = squares.iter().map(|s| copper(seed, s.1, 6)).collect();
        (all.iter().map(|c| c.0).sum::<f32>() / all.len() as f32, all.iter().map(|c| c.1).sum::<u32>())
    };
    let (poor, rich) = (around(&squares[..4]), around(&squares[squares.len() - 4..]));
    assert!(poor.0 > 0.0 && rich.0 > 5.0 * poor.0 && rich.0 < 0.01, "ore: {poor:?}, {rich:?}");
    // Over 35,000 columns each. More of a square is much quicker than more squares.
    assert!((1..30).contains(&poor.1) && (1..40).contains(&rich.1), "nuggets: {poor:?}, {rich:?}");
}

#[test]
fn iron_ore_is_in_the_rock_of_the_north_but_not_of_the_taiga() {
    let iron = |x: i32, z: i32| {
        let chunk = generate::generate(1, ChunkPos::of_block(x, z));
        all_columns().flat_map(|(x, z)| chunk.column(x, z).to_vec()).filter(|b| *b == Block::IronOre).count()
    };
    // Where there's a lot, on the other side of where dragons live: finding all of their lairs takes long.
    let mut north: Vec<_> = (-40..40).map(|x| (x * 400, -11_000)).collect();
    north.sort_by(|a, b| taiga_sim::iron::richness(1, b.0, b.1).total_cmp(&taiga_sim::iron::richness(1, a.0, a.1)));
    let found: Vec<_> = north[..4].iter().map(|&(x, z)| iron(x, z)).collect();
    assert!(found.iter().sum::<usize>() > 100, "{found:?}");
    for z in [-1500, 0, 4000] {
        assert_eq!(iron(0, z) + iron(400, z), 0, "{z}");
    }
}
