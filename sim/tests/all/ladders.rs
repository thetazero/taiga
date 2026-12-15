use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::{Block, Input, Item, Player, Point, Sim};

const UP: Input = Input { walk: Vec2::Y, ..IDLE };
const IDLE: Input =
    Input { walk: Vec2::ZERO, jump: false, run: false, crouch: false, dig: false, use_held: false, flies: 0.0 };

/// On flat ground, looking north at a wall of planks that's right ahead, 5 blocks high and 10 thick.
fn by_wall() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.flows = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-5..=5).flat_map(|x| (-10..=5).map(move |z| (x, z))) {
        for y in -2..12 {
            let is_wall = (-10..0).contains(&z) && (0..5).contains(&y);
            let block = if y < 0 { Block::Dirt } else { Block::Air };
            sim.world.set(feet + IVec3::new(x, y, z), if is_wall { Block::Planks } else { block });
        }
    }
    sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet)
}

fn ticks(sim: &mut Sim, count: u32, input: Input) {
    (0..count).for_each(|_| sim.tick(&input));
}

/// Put up a ladder from the ground, climb it onto the wall, and take away what it's on.
#[test]
fn built_climbed_and_brought_down() {
    let (mut sim, feet) = by_wall();
    let ladder = Item::Block(Block::Ladder);
    sim.inventory.add(ladder, 5);
    let ladders = |sim: &Sim| (0..8).filter(|&y| sim.world.at(feet + IVec3::Y * y) == Some(Block::Ladder)).count();
    // All from the same place, at the wall and then at the ladder itself.
    sim.player.pitch = -0.8;
    for _ in 0..5 {
        ticks(&mut sim, 1, Input { use_held: true, ..IDLE });
        ticks(&mut sim, 1, IDLE);
    }
    assert_eq!((ladders(&sim), sim.inventory.count(ladder)), (5, 0));

    ticks(&mut sim, 60, UP);
    let up = |sim: &Sim| sim.player.pos.y - feet.y as f32;
    assert!((1.5..3.0).contains(&up(&sim)), "{}", up(&sim));
    assert!(sim.player.hold.is_some_and(|hold| hold.firm == 1.0 && hold.on == IVec3::NEG_Z));
    // Holding on.
    ticks(&mut sim, 30, Input { crouch: true, ..IDLE });
    let held = up(&sim);
    ticks(&mut sim, 60, Input { crouch: true, ..IDLE });
    assert!((up(&sim) - held).abs() < 0.01, "{held} {}", up(&sim));
    ticks(&mut sim, 30, IDLE);
    assert!(up(&sim) < held - 0.5);
    ticks(&mut sim, 150, UP);
    assert!(sim.player.on_ground && (up(&sim) - 5.0).abs() < 0.1, "{}", up(&sim));
    assert_eq!(sim.player.hold, None);

    // Only what hung on that block.
    sim.world.set(feet + IVec3::new(0, 2, -1), Block::Air);
    ticks(&mut sim, 2, IDLE);
    assert_eq!(ladders(&sim), 4);
    assert_eq!(sim.drops.iter().filter(|d| d.item == ladder).count(), 1);
}

/// Only the player moves.
#[test]
fn climbs_onto_what_is_covered_in_snow() {
    for snow in [Block::Snow1, Block::Snow3, Block::Snow6, Block::Packed4] {
        let (mut sim, feet) = by_wall();
        for y in 0..5 {
            sim.world.set(feet + IVec3::Y * y, Block::Ladder);
        }
        (-10..0).for_each(|z| sim.world.set(feet + IVec3::new(0, 5, z), snow));
        (0..180).for_each(|_| sim.player.tick(&sim.world, &UP));
        let went = sim.player.pos - Point::from(feet.as_vec3());
        assert!(went.y > 5.0 && went.z < -0.5, "{snow:?}: {went}");
    }
}

/// Only the player moves.
#[test]
fn ladders_catch_those_who_fall() {
    let (mut sim, feet) = by_wall();
    // How fast they are as they land.
    let lands = |sim: &Sim| {
        let mut player = Player::at(feet.as_vec3() + Vec3::new(0.5, 11.0, 0.5));
        let mut speed = 0.0;
        while !player.on_ground {
            speed = -player.velocity.y;
            player.tick(&sim.world, &IDLE);
        }
        speed
    };
    assert!(lands(&sim) > 20.0);
    (0..5).for_each(|y| sim.world.set(feet + IVec3::Y * y, Block::Ladder));
    assert!(lands(&sim) < 4.0, "{}", lands(&sim));
}
