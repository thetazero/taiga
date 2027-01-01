use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::block::Stairs;
use taiga_sim::{Block, Input, Player, Sim};

const WAYS: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// Level ground, with nothing on it, and the cell that the player's feet are in.
fn open() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.flows = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 8, -3..9, Block::Dirt);
    (sim, feet)
}

fn pass(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        sim.heal();
        sim.tick(input);
    }
}

/// A mound of stairs, with outer corners, is walked up from any side, and out of a pit of them, with inner ones.
#[test]
fn walks_over_corners() {
    for inner in [false, true] {
        for (i, way) in WAYS.into_iter().enumerate() {
            let side = WAYS[(i + 1) % 4];
            let (mut sim, feet) = open();
            let corner = feet + way * 2 + side * 2;
            // Two sides of something that's a block high, which meet there.
            let in_or_out = if inner { -1 } else { 1 };
            for n in 0..4 {
                sim.world.set(corner + side * n * in_or_out, Block::Stairs.put_to(way));
                sim.world.set(corner + way * n * in_or_out, Block::StoneStairs.put_to(side));
            }
            for (a, b) in (-6..=6).flat_map(|a| (-6..=6).map(move |b| (a, b))) {
                if if inner { a > 0 || b > 0 } else { a > 0 && b > 0 } {
                    sim.world.set(corner + way * a + side * b, Block::Planks);
                }
            }
            sim.world.set(corner, Block::Stairs.put_to(way));
            sim.entities.me.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
            let to = (way + side).as_vec3();
            sim.entities.me.player.yaw = to.x.atan2(-to.z);
            let walked = (0..300).any(|_| {
                pass(&mut sim, 1, &Input { walk: Vec2::Y * 0.5, ..Default::default() });
                assert!(!sim.entities.me.player.is_stuck(&sim.world));
                sim.entities.me.player.pos.y > feet.y as f32 + 0.99
            });
            assert!(walked, "{way} {inner}: {}", sim.entities.me.player.pos - feet.as_vec3().into());
        }
    }
}

/// Someone who stands where stairs become a corner isn't caught in it, on them or under them.
#[test]
fn corners_do_not_catch_the_player() {
    for upside_down in [false, true] {
        let (mut sim, feet) = open();
        let p = feet + IVec3::new(0, if upside_down { 2 } else { 0 }, 0);
        sim.world.set(p, Block::Stairs.put_as(Stairs { way: IVec3::X, upside_down }));
        let pos = feet.as_vec3() + Vec3::new(0.1, if upside_down { 0.4 } else { 0.51 }, 0.8);
        sim.entities.me.player = Player::at(pos);
        assert!(!sim.entities.me.player.is_stuck(&sim.world));
        sim.world.set(p - IVec3::X, Block::Stairs.put_as(Stairs { way: IVec3::Z, upside_down }));
        assert!(sim.entities.me.player.is_stuck(&sim.world));
        pass(&mut sim, 60, &Input::default());
        assert!(!sim.entities.me.player.is_stuck(&sim.world));
        let height = sim.entities.me.player.pos.y - feet.y as f32;
        assert!((height - if upside_down { 0.0 } else { 1.0 }).abs() < 0.01, "{height}");
    }
}
