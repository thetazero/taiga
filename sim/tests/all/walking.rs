use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::made;
use taiga_sim::noise::hash01;
use taiga_sim::{Action, Block, Input, Item, Player, Sim};

fn settled() -> Sim {
    let mut sim = common::new(4);
    for _ in 0..120 {
        sim.tick(&Input::default());
    }
    sim
}

#[test]
fn a_jump_clears_one_block_but_not_two() {
    let mut sim = settled();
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
        let mut sim = settled();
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
        let mut sim = settled();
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
            assert_eq!(sim.world.at(p), Some(Block::Stairs.up_to(way)), "{turns} {i}");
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

/// Slabs go in either half of a cell, two make a whole block, and they're walked onto, and under, without jumping.
#[test]
fn builds_with_slabs() {
    for (low, top, whole) in [
        (Block::Slab, Block::TopSlab, Block::Planks),
        (Block::ClaySlab, Block::ClayTopSlab, Block::ClayBricks),
        (Block::StoneSlab, Block::StoneTopSlab, Block::StoneBricks),
    ] {
        builds_with(low, top, whole);
    }
}

fn builds_with(low: Block, top: Block, whole: Block) {
    let mut sim = settled();
    sim.animals.spawning = false;
    sim.flows = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        for y in -3..8 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    let slab = Item::Block(low);
    sim.inventory = Default::default();
    sim.inventory.add(slab, 6);
    // To the east.
    let wall = feet + IVec3::X * 3;
    let place = |sim: &mut Sim, at: Vec3| {
        sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        let to = feet.as_vec3() + at - sim.player.eye(1.0);
        sim.player.yaw = to.x.atan2(-to.z);
        sim.player.pitch = (to.y / to.with_y(0.0).length()).atan();
        sim.tick(&Input { use_held: true, ..Default::default() });
        (0..30).for_each(|_| sim.tick(&Input::default()));
    };
    // On the ground, and on that one.
    let p = feet + IVec3::X * 2;
    place(&mut sim, Vec3::new(2.5, 0.0, 0.5));
    assert_eq!(sim.world.at(p), Some(low));
    place(&mut sim, Vec3::new(2.5, 0.5, 0.5));
    assert_eq!(sim.world.at(p), Some(whole));
    assert_eq!(sim.inventory.count(slab), 4);
    // But not with one of something else.
    let other = if low == Block::Slab { Block::ClaySlab } else { Block::Slab };
    sim.world.set(p, other);
    place(&mut sim, Vec3::new(2.5, 0.5, 0.5));
    assert_eq!(sim.world.at(p), Some(other));
    sim.world.set(p + IVec3::Y, Block::Air);
    sim.inventory.add(slab, 4 - sim.inventory.count(slab));
    // Against the lower and the upper half of a wall, and under the one that's there.
    sim.world.set(p, Block::Air);
    (0..3).for_each(|y| sim.world.set(wall + IVec3::Y * y, Block::Planks));
    place(&mut sim, Vec3::new(3.0, 1.2, 0.5));
    assert_eq!(sim.world.at(p + IVec3::Y), Some(low));
    sim.world.set(p + IVec3::Y, Block::Air);
    place(&mut sim, Vec3::new(3.0, 2.8, 0.5));
    assert_eq!(sim.world.at(p + IVec3::Y * 2), Some(top));
    place(&mut sim, Vec3::new(2.5, 2.5, 0.5));
    assert_eq!(sim.world.at(p + IVec3::Y * 2), Some(whole));
    assert_eq!(sim.inventory.count(slab), 1);

    // Over a slab and under one, there's two blocks of room.
    (0..3).for_each(|y| sim.world.set(wall + IVec3::Y * y, Block::Air));
    for x in 1..=3 {
        sim.world.set(feet + IVec3::new(x, 0, 0), low);
        sim.world.set(feet + IVec3::new(x, 2, 0), top);
    }
    sim.player = Player::at(feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    let mut highest = 0.0f32;
    for _ in 0..240 {
        sim.tick(&Input { walk: Vec2::Y * 0.5, ..Default::default() });
        assert!(!sim.player.is_stuck(&sim.world));
        highest = highest.max(sim.player.pos.y - feet.y as f32);
    }
    assert!((highest - 0.5).abs() < 0.02, "{highest}");
    assert!(sim.player.pos.x - feet.x > 3.5, "{}", sim.player.pos);
}

/// Wander at random for minutes at a run, jumping, several times, and even
/// outrunning what makes the land: never end up inside a block or out of the world.
#[test]
fn never_passes_through_blocks() {
    for seed in 0..4 {
        let mut sim = made::sim(seed, 4);
        sim.world.waits = false;
        // Some of them deep in snow.
        for _ in 0..300 {
            sim.tick(&Input::default());
        }
        sim.world.add_snow([0.0, 6.0][seed as usize % 2]);
        let start = sim.player.pos;
        let mut farthest = 0.0f32;
        for i in 0..60 * 60 {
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
    let mut sim = settled();
    let ground = sim.player.pos.y;
    sim.player.pos.y += 60.0;
    sim.player.velocity.y = -1e4;
    for _ in 0..240 {
        sim.tick(&Input::default());
    }
    assert!(sim.player.on_ground && (sim.player.pos.y - ground).abs() < 0.01);
}

#[test]
fn new_worlds_still_have_to_load() {
    let mut sim = common::new(4);
    assert!(!sim.world.is_settled());
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    let here = taiga_sim::ChunkPos::containing(sim.player.pos);
    assert!(here.within(4).iter().all(|&pos| sim.world.chunk(pos).is_some()));
}

/// On top of a pillar, three blocks over flat ground: what it ends in, and how many layers of snow then fall.
fn on_pillar(top: Block, snow: f32) -> (Sim, IVec3) {
    let mut sim = settled();
    sim.animals.spawning = false;
    sim.flows = false;
    let foot = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        for y in -3..8 {
            sim.world.set(foot + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    (0..3).for_each(|y| sim.world.set(foot + IVec3::Y * y, Block::Planks));
    let end = foot + IVec3::Y * 3;
    sim.world.set(end, top);
    if snow > 0.0 {
        sim.world.add_snow(snow);
        let lies = sim.world.buried(end) > 0 || sim.world.at(end + IVec3::Y).is_some_and(Block::is_snow);
        assert!(lies, "there's no snow on {top:?}");
    }
    sim.player = Player::at(end.as_vec3() + Vec3::new(0.5, 1.5, 0.5));
    (0..60).for_each(|_| sim.tick(&Input::default()));
    assert!(sim.player.pos.y > end.y as f32, "they're on {top:?}");
    (sim, end)
}

const SURFACES: [(Block, f32); 8] = [
    (Block::Planks, 0.0),
    (Block::Slab, 0.0),
    (Block::TopSlab, 0.0),
    (Block::Stairs, 0.0),
    (Block::Planks, 1.0),
    (Block::Planks, 5.0),
    (Block::Slab, 3.0),
    (Block::Stairs, 3.0),
];

/// Only the player moves, or it'd take long.
#[test]
fn nobody_who_crouches_falls_off_an_edge() {
    for (top, snow) in SURFACES {
        let (sim, end) = on_pillar(top, snow);
        for turn in 0..12 {
            let walk = |crouch: bool| {
                let mut player = sim.player.clone();
                player.yaw = turn as f32 * std::f32::consts::TAU / 12.0;
                // Running doesn't help.
                let input = Input { walk: Vec2::Y, run: turn % 2 == 0, crouch, ..Default::default() };
                (0..180).for_each(|_| player.tick(&sim.world, &input));
                let leans = (player.pos - sim.player.pos).with_y(0.0).abs().max_element();
                (player.pos.y > end.y as f32, leans)
            };
            let (stays, leans) = walk(true);
            assert!(stays && leans > 0.5, "{top:?}, {snow} snow, turn {turn}, {leans}");
            assert!(!walk(false).0, "{top:?}, {snow} snow, turn {turn}: there's no edge");
        }
    }
}

/// But jumping gets them over an edge.
#[test]
fn crouching_is_slow_and_low() {
    let mut sim = settled();
    let eye = sim.player.eye(1.0).y - sim.player.pos.y;
    let mut walk = |crouch: bool| {
        let start = sim.player.pos;
        let input = Input { walk: Vec2::Y, crouch, ..Default::default() };
        (0..60).for_each(|_| sim.tick(&input));
        ((sim.player.pos - start).with_y(0.0).length(), sim.player.eye(1.0).y - sim.player.pos.y)
    };
    let (slow, low) = walk(true);
    let (fast, high) = walk(false);
    assert!(slow > 0.5 && slow < fast / 2.0, "{slow} {fast}");
    assert!(low < eye - 0.3 && (high - eye).abs() < 0.01, "{low} {high} {eye}");

    let (mut sim, end) = on_pillar(Block::Planks, 0.0);
    let input = Input { walk: Vec2::Y, crouch: true, ..Default::default() };
    (0..120).for_each(|_| sim.tick(&input));
    (0..120).for_each(|_| sim.tick(&Input { jump: true, ..input }));
    assert!(sim.player.pos.y < end.y as f32);
}

/// Stairs are no edge, up or down.
#[test]
fn crouches_up_and_down_stairs() {
    let (mut sim, end) = on_pillar(Block::Planks, 0.0);
    // Down to the south.
    for i in 1..=3 {
        sim.world.set(end + IVec3::new(0, 1 - i, i), Block::Stairs.up_to(IVec3::NEG_Z));
    }
    for walk in [-1.0, 1.0] {
        let input = Input { walk: Vec2::Y * walk, crouch: true, ..Default::default() };
        (0..300).for_each(|_| sim.tick(&input));
        let up = sim.player.pos.y - end.y as f32;
        assert!(if walk < 0.0 { up < -1.0 } else { up > 0.9 }, "{up}");
    }
}

/// Lean out over an edge, look back, and build against the side of what's underfoot.
#[test]
fn builds_out_over_an_edge() {
    for (top, snow) in SURFACES {
        let (mut sim, end) = on_pillar(top, snow);
        sim.inventory = Default::default();
        let item = Item::Block(if top == Block::TopSlab { Block::Slab } else { top });
        sim.inventory.add(item, 1);
        sim.player.yaw = 0.0;
        (0..180).for_each(|_| sim.tick(&Input { walk: Vec2::Y, crouch: true, ..Default::default() }));
        // At the middle of what's there of its north side.
        let up = match top {
            Block::Slab => 0.25,
            Block::TopSlab => 0.75,
            _ => 0.45,
        };
        let to = end.as_vec3() + Vec3::new(0.5, up, 0.0) - sim.player.eye(1.0);
        sim.player.yaw = to.x.atan2(-to.z);
        sim.player.pitch = (to.y / to.with_y(0.0).length()).atan();
        sim.tick(&Input { use_held: true, crouch: true, ..Default::default() });
        let placed = sim.world.at(end + IVec3::NEG_Z).unwrap();
        assert!(placed.whole() == top.whole() && placed.is_solid(), "{placed:?} by {top:?}, {snow} snow");
        assert!(!sim.player.is_stuck(&sim.world));
    }
}

/// In front of a tunnel to the north that's 1.5 blocks tall, from 2 to 5 blocks away: with a slab on its floor or under its
/// roof.
fn by_low_tunnel(slab: Block) -> (Sim, glam::IVec3) {
    let mut sim = settled();
    sim.animals.spawning = false;
    sim.collapses = false;
    let start = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-3..=3).flat_map(|x| (-9..=3).map(move |z| (x, z))) {
        for y in -1..5 {
            let block = match (y, slab) {
                (-1, _) => Block::Planks,
                (0, Block::Slab) | (1, Block::TopSlab) if (-4..=-2).contains(&z) => slab,
                (2, _) if (-4..=-2).contains(&z) => Block::Planks,
                _ => Block::Air,
            };
            sim.world.set(start + IVec3::new(x, y, z), block);
        }
    }
    sim.player = Player::at(start.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, start)
}

#[test]
fn only_who_crouches_fits_into_a_low_gap() {
    for slab in [Block::Slab, Block::TopSlab] {
        let (mut sim, start) = by_low_tunnel(slab);
        let walk = |sim: &mut Sim, ticks: u32, input: Input| {
            let before = sim.player.pos.z;
            (0..ticks).for_each(|_| sim.tick(&Input { walk: Vec2::Y, ..input }));
            before - sim.player.pos.z
        };
        let (crouch, run) = (Input { crouch: true, ..Default::default() }, Input { run: true, ..Default::default() });
        walk(&mut sim, 120, Input::default());
        assert!(sim.player.pos.z - start.z > -1.0, "they walked in under {slab:?}");
        walk(&mut sim, 90, crouch);
        assert!(sim.player.pos.z - start.z < -1.5, "they don't fit in with {slab:?}");
        // Nobody can stand up in there, or run.
        let far = walk(&mut sim, 30, run);
        assert!(far > 0.3 && far < 1.0 && sim.player.crouched == 1.0, "{far} with {slab:?}");
        assert!(!sim.player.is_stuck(&sim.world));
        // How far down they are isn't saved.
        let mut sim = Sim::load(&sim.save(), 4).unwrap();
        sim.collapses = false;
        let far = walk(&mut sim, 30, run);
        assert!(far > 0.3 && sim.player.crouched == 1.0, "{far} with {slab:?}, loaded");
        walk(&mut sim, 180, Input::default());
        assert!(sim.player.pos.z - start.z < -4.0 && sim.player.crouched == 0.0, "{} {slab:?}", sim.player.pos);
    }
}

#[test]
fn spectators_fly_through_anything_and_come_back_to_their_body() {
    let mut sim = common::new(2);
    sim.tick(&Input::default());
    let (body, vitals) = (sim.player.pos, sim.vitals.health);
    sim.act(&Action::Spectate);
    let down = Input { crouch: true, flies: 20.0, ..Default::default() };
    (0..60).for_each(|_| sim.tick(&down));
    assert!((sim.player.pos.y - (body.y - 20.0)).abs() < 0.5, "{} from {body}", sim.player.pos);
    let ahead = Input { walk: glam::Vec2::Y, flies: 400.0, ..Default::default() };
    (0..60).for_each(|_| sim.tick(&ahead));
    assert!(sim.player.pos.distance(body) > 300.0);
    assert_eq!(sim.vitals.health, vitals);
    // Whoever saves and leaves is where their body is.
    let loaded = common::load(&sim.save(), 2).unwrap();
    assert!(loaded.player.pos.distance(body) < 0.1 && !loaded.player.is_spectating());
    sim.act(&Action::Spectate);
    (0..30).for_each(|_| sim.tick(&Input::default()));
    assert!(sim.player.pos.distance(body) < 1.0 && sim.death.is_none());
}

#[test]
fn looking_around_does_not_break_a_fall() {
    let mut sim = common::new(2);
    sim.tick(&Input::default());
    sim.player.pos.y += 12.0;
    for _ in 0..600 {
        sim.tick(&Input::default());
        // As often as they like.
        sim.act(&Action::Spectate);
        sim.tick(&Input::default());
        sim.act(&Action::Spectate);
        if sim.player.on_ground {
            break;
        }
    }
    assert!(sim.player.on_ground && sim.vitals.health < 60.0, "{}", sim.vitals.health);
}
