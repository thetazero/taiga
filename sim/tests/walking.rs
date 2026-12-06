use glam::Vec2;
use taiga_sim::chunk::SIZE;
use taiga_sim::noise::hash01;
use taiga_sim::{Block, ChunkPos, Input, Sim, generate};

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

/// Wander at random for minutes at a run, jumping, over several worlds, and even
/// outrunning world generation: never end up inside a block or out of the world.
#[test]
fn never_passes_through_blocks() {
    for seed in 0..8 {
        let mut sim = Sim::new(seed, 4);
        // Some of them deep in snow.
        sim.world.snow_cover = [0.0, 6.0][seed as usize % 2];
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
        BirchLog,
        BirchLeaves,
    ];
    let start = ChunkPos::containing(Sim::new(1, 4).player.pos);
    for pos in start.within(10) {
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
        let (mut trees, mut water, mut snow, mut total) = (0, 0, 0, 0);
        for x in (-2000..2000).step_by(40) {
            for z in (-2000..2000).step_by(40) {
                let (y, block) = generate::top(seed, x, z);
                total += 1;
                water += i32::from(y < generate::WATER_LEVEL);
                snow += i32::from(block == Block::Snow);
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
