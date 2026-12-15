use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::block::Stairs;
use taiga_sim::{Block, Input, Item, Player, Sim};

const WAYS: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
const KINDS: [Block; 3] = [Block::Stairs, Block::ClayStairs, Block::StoneStairs];

/// Level ground, with nothing on it, and the cell that the player's feet are in.
fn open() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.flows = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
        for y in -3..9 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    (sim, feet)
}

fn pass(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        sim.vitals = Default::default();
        sim.tick(input);
    }
}

/// What's filled of a cell: the quarters of its lower half, then of its upper one, by x and then z.
fn filled(sim: &Sim, p: IVec3) -> [bool; 8] {
    let parts = sim.world.shape(p);
    std::array::from_fn(|i| {
        let at = p.as_vec3() + Vec3::new((i / 2 % 2) as f32, (i / 4) as f32, (i % 2) as f32) / 2.0 + 0.25;
        parts.iter().any(|part| at.cmpgt(part.min).all() && at.cmplt(part.max).all())
    })
}

/// How many quarters are as high as a block, after checking that half of it is whole, the right way up. Also whether
/// the quarter that's this way from the middle is.
fn high(sim: &Sim, p: IVec3, upside_down: bool, towards: IVec3) -> (usize, bool) {
    let filled = filled(sim, p);
    let (lower, upper) = filled.split_at(4);
    let (whole, rest) = if upside_down { (upper, lower) } else { (lower, upper) };
    assert_eq!(whole, [true; 4]);
    let quarter = usize::from(towards.x > 0) * 2 + usize::from(towards.z > 0);
    (rest.iter().filter(|&&is| is).count(), rest[quarter])
}

/// They wrap around both kinds of corners, whatever they're made of, as long as they're the same way up, and no longer
/// once what they met is gone.
#[test]
fn stairs_turn_corners() {
    let (mut sim, feet) = open();
    let p = feet + IVec3::new(3, 1, 3);
    for (i, way) in WAYS.into_iter().enumerate() {
        for side in [WAYS[(i + 1) % 4], WAYS[(i + 3) % 4]] {
            for upside_down in [false, true] {
                for (kind, other) in KINDS.into_iter().flat_map(|a| KINDS.map(|b| (a, b))) {
                    let stairs = kind.put_as(Stairs { way, upside_down });
                    let across = other.put_as(Stairs { way: side, upside_down });
                    sim.world.set(p, stairs);
                    let straight = |sim: &Sim| {
                        assert_eq!(high(sim, p, upside_down, way + side), (2, true));
                        assert_eq!(high(sim, p, upside_down, side - way), (2, false));
                    };
                    straight(&sim);
                    // Outer.
                    sim.world.set(p + way, across);
                    assert_eq!(high(&sim, p, upside_down, way + side), (1, true), "{stairs:?} {across:?}");
                    // It goes on past the end of the others.
                    sim.world.set(p - side, stairs);
                    straight(&sim);
                    sim.world.set(p - side, Block::Air);
                    // Not with those that are the other way up.
                    sim.world.set(p + way, other.put_as(Stairs { way: side, upside_down: !upside_down }));
                    straight(&sim);
                    sim.world.set(p + way, Block::Air);
                    straight(&sim);
                    // Inner.
                    sim.world.set(p - way, across);
                    assert_eq!(high(&sim, p, upside_down, side - way), (3, true), "{stairs:?} {across:?}");
                    assert_eq!(high(&sim, p, upside_down, -side - way), (3, false));
                    sim.world.set(p + side, stairs);
                    straight(&sim);
                    sim.world.set(p + side, Block::Air);
                    sim.world.set(p - way, Block::Air);
                    straight(&sim);
                }
            }
        }
    }
}

/// Under a block, and against the upper half of one, they're upside down. Dug, they're the same item again.
#[test]
fn stairs_go_upside_down() {
    for kind in KINDS {
        let (mut sim, feet) = open();
        let item = Item::Block(kind);
        sim.inventory = Default::default();
        sim.inventory.add(item, 4);
        let wall = feet + IVec3::X * 3;
        let p = wall - IVec3::X;
        (0..4).for_each(|y| sim.world.set(wall + IVec3::Y * y, Block::Planks));
        let place = |sim: &mut Sim, at: Vec3, cell: IVec3, upside_down: bool| {
            sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
            let to = feet.as_vec3() + at - sim.player.eye(1.0);
            sim.player.yaw = to.x.atan2(-to.z);
            sim.player.pitch = (to.y / to.with_y(0.0).length()).atan();
            pass(sim, 1, &Input { use_held: true, ..Default::default() });
            pass(sim, 30, &Input::default());
            assert_eq!(sim.world.at(cell), Some(kind.put_as(Stairs { way: IVec3::X, upside_down })), "at {at}");
        };
        place(&mut sim, Vec3::new(2.5, 0.0, 0.5), p, false);
        sim.world.set(p, Block::Air);
        place(&mut sim, Vec3::new(3.0, 1.2, 0.5), p + IVec3::Y, false);
        sim.world.set(p + IVec3::Y, Block::Air);
        place(&mut sim, Vec3::new(3.0, 1.8, 0.5), p + IVec3::Y, true);
        sim.world.set(p + IVec3::Y, Block::Air);
        sim.world.set(p + IVec3::Y * 3, Block::Planks);
        place(&mut sim, Vec3::new(2.5, 3.0, 0.5), p + IVec3::Y * 2, true);
        assert_eq!(sim.inventory.count(item), 0);
        pass(&mut sim, 600, &Input { dig: true, ..Default::default() });
        pass(&mut sim, 60, &Input { walk: Vec2::Y * 0.5, ..Default::default() });
        assert_eq!(sim.world.at(p + IVec3::Y * 2), Some(Block::Air));
        assert_eq!(sim.inventory.count(item), 1, "{kind:?}");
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
                sim.world.set(corner + side * n * in_or_out, Block::Stairs.up_to(way));
                sim.world.set(corner + way * n * in_or_out, Block::StoneStairs.up_to(side));
            }
            for (a, b) in (-6..=6).flat_map(|a| (-6..=6).map(move |b| (a, b))) {
                if if inner { a > 0 || b > 0 } else { a > 0 && b > 0 } {
                    sim.world.set(corner + way * a + side * b, Block::Planks);
                }
            }
            sim.world.set(corner, Block::Stairs.up_to(way));
            let count = high(&sim, corner, false, way + side);
            assert_eq!(count, (if inner { 3 } else { 1 }, true));
            sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
            let to = (way + side).as_vec3();
            sim.player.yaw = to.x.atan2(-to.z);
            let walked = (0..300).any(|_| {
                pass(&mut sim, 1, &Input { walk: Vec2::Y * 0.5, ..Default::default() });
                assert!(!sim.player.is_stuck(&sim.world));
                sim.player.pos.y > feet.y as f32 + 0.99
            });
            assert!(walked, "{way} {inner}: {}", sim.player.pos - feet.as_vec3().into());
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
        sim.player = Player::at(pos);
        assert!(!sim.player.is_stuck(&sim.world));
        sim.world.set(p - IVec3::X, Block::Stairs.put_as(Stairs { way: IVec3::Z, upside_down }));
        assert!(sim.player.is_stuck(&sim.world));
        pass(&mut sim, 60, &Input::default());
        assert!(!sim.player.is_stuck(&sim.world));
        let height = sim.player.pos.y - feet.y as f32;
        assert!((height - if upside_down { 0.0 } else { 1.0 }).abs() < 0.01, "{height}");
    }
}
