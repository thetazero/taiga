use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::Point;
use taiga_sim::{Block, Input, Sim};

/// A player on flat, open ground of dirt, and the cell they stand in.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        for y in -4..70 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    (sim, feet)
}

/// Fill the cells around here, to a height, from some depth under the ground.
fn fill(sim: &mut Sim, feet: IVec3, ys: std::ops::Range<i32>, block: Block) {
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        for y in ys.clone() {
            sim.world.set(feet + IVec3::new(x, y, z), block);
        }
    }
}

/// How much health it takes to fall from so far above a cell.
fn fall(sim: &mut Sim, feet: IVec3, height: f32) -> f32 {
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, height, 0.5));
    sim.player.velocity = Vec3::ZERO;
    sim.vitals.health = 100.0;
    sim.death = None;
    let mut lowest = 100.0f32;
    for _ in 0..240 {
        sim.tick(&Input::default());
        lowest = lowest.min(sim.vitals.health);
    }
    100.0 - lowest
}

fn fall_on(block: Block, ys: std::ops::Range<i32>, height: f32) -> f32 {
    let (mut sim, feet) = flat();
    fill(&mut sim, feet, ys.clone(), block);
    fall(&mut sim, feet + IVec3::Y * ys.end, height)
}

#[test]
fn small_drops_do_not_hurt() {
    let (mut sim, feet) = flat();
    for height in [0.0, 1.0, 2.0, 3.0] {
        assert_eq!(fall(&mut sim, feet, height), 0.0, "{height}");
    }
    // Jumping down two blocks.
    sim.world.set(feet + IVec3::Y, Block::Dirt);
    fall(&mut sim, feet + IVec3::Y * 2, 0.0);
    sim.tick(&Input { jump: true, ..Default::default() });
    assert!(sim.player.velocity.y > 0.0);
    sim.world.set(feet + IVec3::Y, Block::Air);
    for _ in 0..120 {
        sim.tick(&Input::default());
    }
    assert!(sim.player.on_ground && sim.vitals.health == 100.0);
}

#[test]
fn farther_falls_hurt_more_and_kill() {
    let (mut sim, feet) = flat();
    let hurt: Vec<_> = [5.0, 8.0, 12.0, 16.0].into_iter().map(|h| fall(&mut sim, feet, h)).collect();
    assert!(hurt[0] > 0.0 && hurt.is_sorted_by(|a, b| a < b) && hurt[3] < 100.0, "{hurt:?}");
    assert!(sim.death.is_none());
    fall(&mut sim, feet, 20.0);
    assert_eq!(sim.death, Some("You fell to your death."));
    assert_eq!(common::load(&sim.save(), 3).unwrap().death, sim.death);
}

#[test]
fn deeper_water_breaks_farther_falls() {
    let hurt = |depth: i32, height: f32| fall_on(Block::Water, -depth..0, height);
    // A pond is enough for a jump off a roof, but not off a cliff.
    assert_eq!(hurt(1, 5.0), 0.0);
    assert_eq!(hurt(2, 12.0), 0.0);
    assert_eq!(hurt(5, 60.0), 0.0);
    let cliff: Vec<_> = (1..=4).map(|depth| hurt(depth, 25.0)).collect();
    assert!(cliff.is_sorted_by(|a, b| a > b || *b == 0.0) && cliff[0] > 20.0 && cliff[3] == 0.0, "{cliff:?}");
    assert!(hurt(1, 12.0) < fall_on(Block::Dirt, 0..1, 12.0));
    assert!(hurt(1, 12.0) < hurt(1, 16.0));
}

#[test]
fn deep_loose_snow_softens_a_fall() {
    let bare = fall_on(Block::Dirt, 0..1, 12.0);
    let thin = fall_on(Block::Snow4, 0..1, 11.5);
    let deep = fall_on(Block::Snow, 0..2, 12.0);
    assert!(deep < thin && thin < bare && deep > 0.0, "{deep} {thin} {bare}");
    assert_eq!(fall_on(Block::PackedSnow, 0..2, 12.0), bare);
    // Not from as far as it gets.
    assert_eq!(fall_on(Block::Snow, 0..2, 60.0), 100.0);
}

#[test]
fn loading_does_not_break_a_fall() {
    let (mut sim, feet) = flat();
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 25.0, 0.5));
    sim.player.velocity.y = 0.0;
    while sim.player.pos.y > feet.y as f32 + 2.0 {
        sim.tick(&Input::default());
    }
    let mut sim = common::load(&sim.save(), 4).unwrap();
    for _ in 0..60 {
        sim.tick(&Input::default());
    }
    assert!(sim.death.is_some());
}
