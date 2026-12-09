use glam::{IVec3, Vec2, Vec3};
use taiga_sim::chunk::SIZE;
use taiga_sim::noise::hash01;
use taiga_sim::snow::Past;
use taiga_sim::{Block, ChunkPos, DAY, Input, Item, Player, Sim, generate};

fn settled(seed: u32) -> Sim {
    let mut sim = Sim::new(seed, 4);
    for _ in 0..120 {
        sim.tick(&Input::default());
    }
    sim
}

#[test]
fn stands_still_on_the_ground() {
    for seed in 0..20 {
        let sim = settled(seed);
        assert!(sim.player.on_ground, "seed {seed}");
        assert!(!sim.player.is_stuck(&sim.world), "seed {seed}");
        assert_eq!(sim.player.pos, sim.player.previous_pos, "seed {seed}");
    }
}

#[test]
fn a_jump_clears_one_block_but_not_two() {
    let mut sim = settled(1);
    let start = sim.player.pos.y;
    let mut highest = start;
    for i in 0..60 {
        sim.tick(&Input { jump: i == 0, ..Default::default() });
        highest = highest.max(sim.player.pos.y);
    }
    assert!((1.1..1.6).contains(&(highest - start)), "jumped {}", highest - start);
    assert!(sim.player.on_ground);
}

#[test]
fn walks_the_way_they_look() {
    for yaw in [0.0f32, 1.0, 2.5, 4.0] {
        let mut sim = settled(1);
        sim.player.yaw = yaw;
        let mut look = sim.player.look_direction();
        look.y = 0.0;
        let start = sim.player.pos;
        for _ in 0..10 {
            sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
        }
        let moved = sim.player.pos - start;
        assert!(moved.dot(look) > 0.2, "yaw {yaw} moved {moved}");
    }
}

/// Build stairs block by block, all four ways, and walk up and down them without jumping, also in snow.
#[test]
fn walks_up_and_down_stairs() {
    for turns in 0..4 {
        let mut sim = settled(1);
        sim.animals.spawning = false;
        // It may be dug into a river.
        sim.flows = false;
        let feet = sim.player.pos.floor().as_ivec3();
        for (x, z) in (-10..=10).flat_map(|x| (-10..=10).map(move |z| (x, z))) {
            for y in -3..12 {
                sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
            }
        }
        let way = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X][turns];
        let stairs = Item::Block(Block::Stairs);
        sim.inventory = Default::default();
        sim.inventory.add(stairs, 5);
        for i in 1..=5 {
            let p = feet + way * i + IVec3::Y * (i - 1);
            (1..i).for_each(|down| sim.world.set(p - IVec3::Y * down, Block::Planks));
            // From two blocks in front of it, looking down at what it's put on.
            let below = p.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
            sim.player = Player::at(below - way.as_vec3() * 2.0 + Vec3::Y * 1.0);
            let to = below - sim.player.eye(1.0);
            sim.player.yaw = to.x.atan2(-to.z);
            sim.player.pitch = (to.y / to.with_y(0.0).length()).atan();
            sim.tick(&Input { use_held: true, ..Default::default() });
            sim.tick(&Input::default());
            assert_eq!(sim.world.at(p), Some(Block::of_stairs(way)), "{turns} {i}");
        }
        assert_eq!(sim.inventory.count(stairs), 0);
        for snow in [0.0, 1.0, 3.0] {
            sim.world.add_snow(snow);
            sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 1.0, 0.5));
            sim.player.yaw = turns as f32 * std::f32::consts::FRAC_PI_2;
            (0..60).for_each(|_| sim.tick(&Input::default()));
            let mut walk = |forward: f32, until: &dyn Fn(f32) -> bool| {
                (0..600).any(|_| {
                    sim.vitals = Default::default();
                    sim.tick(&Input { walk: Vec2::Y * forward, ..Default::default() });
                    assert!(!sim.player.is_stuck(&sim.world));
                    until(sim.player.pos.y - feet.y as f32)
                })
            };
            assert!(walk(0.5, &|y| y > 4.95), "up, {turns}, {snow} snow");
            assert!(walk(-0.5, &|y| y < 1.0), "down, {turns}, {snow} snow");
            assert_eq!(sim.vitals.health, 100.0);
        }
    }
}

/// Wander at random for minutes at a run, jumping, over several worlds, and even
/// outrunning world generation: never end up inside a block or out of the world.
#[test]
fn never_passes_through_blocks() {
    for seed in 0..8 {
        let mut sim = Sim::new(seed, 4);
        // Some of them deep in snow.
        for _ in 0..300 {
            sim.tick(&Input::default());
        }
        sim.world.add_snow([0.0, 6.0][seed as usize % 2]);
        let start = sim.player.pos;
        let mut farthest = 0.0f32;
        for i in 0..60 * 120 {
            if i % 90 == 0 {
                sim.player.yaw += (hash01(seed, i, 0) - 0.5) * 2.5;
            }
            let jump = hash01(seed, i / 20, 1) < 0.5;
            sim.tick(&Input {
                walk: Vec2::new(hash01(seed, i / 50, 2) - 0.5, 1.0),
                jump,
                run: true,
                ..Default::default()
            });
            assert!(!sim.player.is_stuck(&sim.world), "seed {seed} tick {i} at {}", sim.player.pos);
            assert!(sim.player.pos.y > 1.0);
            farthest = farthest.max(sim.player.pos.distance(start));
            if i % 10 == 0 {
                // Let the generator threads keep up, roughly.
                std::thread::sleep(std::time::Duration::from_micros(500));
            }
        }
        assert!(farthest > 30.0, "seed {seed} only got {farthest} away");
    }
}

#[test]
fn falling_fast_still_lands() {
    let mut sim = settled(3);
    let ground = sim.player.pos.y;
    sim.player.pos.y += 60.0;
    sim.player.velocity.y = -1e4;
    for _ in 0..240 {
        sim.tick(&Input::default());
    }
    assert!(sim.player.on_ground && (sim.player.pos.y - ground).abs() < 0.01);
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
        BirchLeaves,
        BogMoss,
        Peat,
    ];
    let start = ChunkPos::containing(Sim::new(1, 4).player.pos);
    for pos in start.within(28) {
        if missing.is_empty() {
            break;
        }
        let chunk = generate::generate(1, pos);
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            for y in 0..taiga_sim::chunk::HEIGHT {
                let block = chunk.get(x, y, z);
                missing.retain(|&m| m != block);
            }
        }
    }
    assert!(missing.is_empty(), "missing {missing:?}");
}

/// Forest, water and snowy mountains are all within a few minutes' walk, in any world.
#[test]
fn the_taiga_has_everything() {
    for seed in 0..10 {
        let summer = Past::new(seed, DAY);
        let (mut trees, mut water, mut snow, mut total) = (0, 0, 0, 0);
        for x in (-2000..2000).step_by(40) {
            for z in (-2000..2000).step_by(40) {
                let y = generate::ground(seed, x, z);
                total += 1;
                water += i32::from(y < generate::WATER_LEVEL);
                snow += i32::from(summer.cover(Vec3::new(x as f32, y as f32, z as f32)) >= 1.0);
                let cell = |v: i32| v.div_euclid(generate::TREE_CELL);
                trees += i32::from(generate::tree(seed, cell(x), cell(z)).is_some());
            }
        }
        let percent = |n: i32| n as f32 * 100.0 / total as f32;
        assert!(percent(trees) > 10.0, "seed {seed}: {}% trees", percent(trees));
        assert!((3.0..35.0).contains(&percent(water)), "seed {seed}: {}% water", percent(water));
        assert!((1.0..30.0).contains(&percent(snow)), "seed {seed}: {}% snow", percent(snow));
    }
}

/// Hold forward and jump by the banks of the rivers and lakes of real worlds, floating or standing on the bottom.
#[test]
fn gets_out_of_water() {
    // The second with a block more on each bank.
    let cases = [(1, 0.0, false), (1, 0.0, true), (1, 6.0, false), (2, 0.0, false), (3, 0.0, false)];
    // At once, because they take long.
    let tests = cases.map(|case| std::thread::spawn(move || get_out_of_water(case)));
    assert!(tests.map(|test| test.join()).iter().all(Result::is_ok));
}

fn get_out_of_water((seed, snow, raised): (u32, f32, bool)) {
    // Nothing far from the banks matters.
    let mut sim = Sim::new(seed, 2);
    let is_water = |x, z| generate::is_wet(seed, x, z);
    // By a lake, and the rivers that come into it.
    let start = taiga_sim::rivers::places(seed, 0, 0).mouths[0].0;
    let (mut tried, mut failed) = (0, Vec::new());
    for (cx, cz) in (-6..6).flat_map(|x| (-6..6).map(move |z| (start.0 + x * 48, start.1 + z * 48))) {
        // Which of the area is water, with a block around it.
        let water: Vec<bool> =
            (-1..49).flat_map(|x| (-1..49).map(move |z| (x, z))).map(|(x, z)| is_water(cx + x, cz + z)).collect();
        let water_in_area = |x: i32, z: i32| water[((x + 1) * 50 + z + 1) as usize];
        // The first bank in the area, in each direction.
        for (turns, (dx, dz)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
            let mut cells = (0..48).flat_map(|x| (0..48).map(move |z| (x, z)));
            let is_bank = |&(x, z): &(i32, i32)| {
                // Where a stream goes steeply down, some banks are too high.
                let low = || {
                    let (x, z) = (cx + x, cz + z);
                    let above = |dx, dz| generate::ground(seed, x + dx, z + dz) - generate::level(seed, x, z);
                    // Nor where snow drifts against higher ground, or the bank is raised besides.
                    let no_drifts = || (-3..=3).all(|x| (-3..=3).all(|z| above(dx + x, dz + z) <= 1));
                    // Nor behind a tree.
                    let cell = |v: i32| v.div_euclid(generate::TREE_CELL);
                    let tree = generate::tree(seed, cell(x + dx), cell(z + dz));
                    let in_the_way = tree.is_some_and(|t| (t.x, t.z) == (x + dx, z + dz));
                    !in_the_way && above(dx, dz) <= i32::from(!raised) && (snow == 0.0 || no_drifts())
                };
                water_in_area(x, z) && !water_in_area(x + dx, z + dz) && low()
            };
            let Some((x, z)) = cells.find(is_bank).map(|(x, z)| (cx + x, cz + z)) else { continue };
            let surface = generate::level(seed, x, z) + 1;
            sim.world.prepare(x, z);
            if sim.world.block(x, surface - 1, z).is_some_and(Block::is_ice) {
                continue;
            }
            tried += 1;
            if snow > 0.0 {
                // It only falls on chunks that are surrounded by others, once grass has grown there.
                sim.world.prepare(x + dx, z + dz);
                let (here, bank) = (ChunkPos::of_block(x, z), ChunkPos::of_block(x + dx, z + dz));
                while !sim.world.is_grown(here) || !sim.world.is_grown(bank) {
                    sim.world.stream(here);
                }
                sim.world.add_snow(-12.0);
                sim.world.add_snow(snow);
            }
            if raised {
                for (x, z) in (-1..=1).map(|side| (x + dx + side * dz, z + dz + side * dx)) {
                    // Not over the water, where it could be in the way of the next one.
                    if !is_water(x, z) {
                        sim.world.set(IVec3::new(x, surface, z), Block::Dirt);
                    }
                }
            }
            let bottom = generate::ground(seed, x, z) + 1;
            for y in [surface as f32 - 0.6, bottom as f32] {
                sim.player = Player::at(Vec3::new(x as f32 + 0.5, y, z as f32 + 0.5));
                sim.player.yaw = turns as f32 * std::f32::consts::FRAC_PI_2;
                let mut tick = |input| {
                    sim.vitals.warmth = 100.0;
                    sim.vitals.food = 100.0;
                    sim.tick(&input);
                    sim.player.on_ground && !sim.heat.in_water
                };
                if snow > 0.0 {
                    // Let it settle.
                    (0..30).for_each(|_| _ = tick(Input::default()));
                }
                if !(0..300).any(|_| tick(Input { walk: Vec2::Y, jump: true, ..Default::default() })) {
                    failed.push((x, y, z, turns));
                }
            }
        }
    }
    assert!(tried > 20, "seed {seed}: only {tried} banks");
    assert!(failed.is_empty(), "seed {seed}, snow {snow}, raised {raised}: stuck at {failed:?} of {tried}");
}

/// Dark pools are only in bogs: none is next to a river or lake, or on a slope.
#[test]
fn bogs_keep_to_themselves() {
    let (mut pools, mut bog, mut total) = (0, 0, 0);
    for seed in 0..6 {
        for (x, z) in (-600..600).step_by(3).flat_map(|x| (-600..600).step_by(3).map(move |z| (x, z))) {
            let (y, block) = generate::top(seed, x, z);
            total += 1;
            bog += i32::from(block == Block::BogMoss);
            if block != Block::Peat {
                continue;
            }
            pools += 1;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (beside, block) = generate::top(seed, x + dx, z + dz);
                assert!(block == Block::Peat || beside >= generate::WATER_LEVEL, "seed {seed} {x} {z}");
            }
            assert!(y < generate::WATER_LEVEL);
        }
    }
    assert!(pools > 100 && bog * 100 > total, "{pools} {bog} of {total}");
}

#[test]
fn new_worlds_still_have_to_load() {
    let mut sim = Sim::new(1, 4);
    assert!(!sim.world.is_settled());
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let here = taiga_sim::ChunkPos::containing(sim.player.pos);
    assert!(here.within(4).iter().all(|&pos| sim.world.chunk(pos).is_some()));
}
