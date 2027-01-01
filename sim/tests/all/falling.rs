use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::{Block, Input, Point, Sim};

/// A player on flat, open ground of dirt, and the cell they stand in.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 3, -4..70, Block::Dirt);
    (sim, feet)
}

/// How much health it takes to fall from so far above a cell.
fn fall(sim: &mut Sim, feet: IVec3, height: f32) -> f32 {
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, height, 0.5));
    sim.entities.me.player.velocity = Vec3::ZERO;
    sim.entities.me.player.health = 100.0;
    sim.entities.me.death = None;
    let mut lowest = 100.0f32;
    for _ in 0..240 {
        sim.tick(&Input::default());
        lowest = lowest.min(sim.entities.me.player.health);
    }
    100.0 - lowest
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
    assert!(sim.entities.me.player.velocity.y > 0.0);
    sim.world.set(feet + IVec3::Y, Block::Air);
    for _ in 0..120 {
        sim.tick(&Input::default());
    }
    assert!(sim.entities.me.player.on_ground && sim.entities.me.player.health == 100.0);
}

#[test]
fn loading_does_not_break_a_fall() {
    let (mut sim, feet) = flat();
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 25.0, 0.5));
    sim.entities.me.player.velocity.y = 0.0;
    while sim.entities.me.player.pos.y > feet.y as f32 + 2.0 {
        sim.tick(&Input::default());
    }
    let mut sim = common::load(&sim.save(), 4).unwrap();
    for _ in 0..60 {
        sim.tick(&Input::default());
    }
    assert_eq!(sim.died_of().as_deref(), Some("You fell to your death."));
}
