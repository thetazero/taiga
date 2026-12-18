use crate::common::{self, settle};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, FallingBlock, Input, Item, Point, Sim};

fn run(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// Flat, open ground, deep enough to dig in. Returns the middle, above ground.
fn flat(ground: Block) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let middle = sim.player.pos.floor().as_ivec3();
    // Whole ones, rather than leave halves at the edge.
    sim.clear_trees(middle.x, middle.z, 30);
    common::level(&mut sim, middle, 24, -12..30, ground);
    settle(&mut sim);
    // Out of the way.
    sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(20.5, 0.1, 20.5));
    run(&mut sim, 2);
    (sim, middle)
}

/// Walls 3 high, with this much air between them along x and z, and a roof.
fn house(sim: &mut Sim, middle: IVec3, (wide, long): (i32, i32), block: Block) {
    for (x, z) in (-1..=wide).flat_map(|x| (-1..=long).map(move |z| (x, z))) {
        let wall = x == -1 || z == -1 || x == wide || z == long;
        for y in 0..=3 {
            if wall || y == 3 {
                sim.world.set(middle + IVec3::new(x - wide / 2, y, z - long / 2), block);
            }
        }
    }
}

/// How many blocks of a kind there are around somewhere.
fn count(sim: &Sim, middle: IVec3, block: Block, ys: std::ops::Range<i32>) -> usize {
    let cells = (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z)));
    let mut cells = cells.flat_map(|(x, z)| ys.clone().map(move |y| IVec3::new(x, y, z)));
    cells.by_ref().filter(|p| sim.world.at(middle + p) == Some(block)).count()
}

/// How many of a block lie around as items.
fn dropped(sim: &Sim, block: Block) -> u32 {
    sim.drops.iter().filter(|d| d.item == Item::Block(block)).map(|d| d.batch.count).sum()
}

/// A roof as wide as it reaches from both sides stays, with any snow.
#[test]
fn roofs_as_wide_as_they_reach_stay() {
    roofs_lose(&[(12, 0)]);
}

/// One that's wider loses only the middle, all at once.
#[test]
fn roofs_that_are_too_wide_lose_their_middle() {
    roofs_lose(&[(13, 1), (15, 9)]);
}

/// How wide each roof is, and how much of it falls.
fn roofs_lose(roofs: &[(i32, usize)]) {
    for &(wide, lost) in roofs {
        let (mut sim, middle) = flat(Block::Dirt);
        house(&mut sim, middle, (wide, wide), Block::Planks);
        sim.world.add_snow(16.0);
        let before = count(&sim, middle, Block::Planks, 3..4);
        run(&mut sim, 1);
        assert_eq!(count(&sim, middle, Block::Planks, 3..4), before, "there's a warning");
        assert_eq!(sim.creaks.is_empty(), lost == 0);
        run(&mut sim, 5);
        assert_eq!(before - count(&sim, middle, Block::Planks, 3..4), lost, "{wide}");
        assert!(sim.creaks.is_empty() && sim.falling_blocks.is_empty(), "the rest holds");
        assert_eq!(dropped(&sim, Block::Planks), lost as u32, "it can be picked up");
    }
}

/// Dig a room under ground, and see how much comes down. There's much over it.
fn dig(ground: Block, wide: i32) -> usize {
    let (mut sim, middle) = flat(ground);
    let floor = middle - IVec3::Y * 11;
    for (x, z) in (0..wide).flat_map(|x| (0..wide).map(move |z| (x - wide / 2, z - wide / 2))) {
        (0..3).for_each(|y| sim.world.set(floor + IVec3::new(x, y, z), Block::Air));
    }
    let room = count(&sim, floor, Block::Air, 3..9);
    run(&mut sim, 12);
    assert!(sim.creaks.is_empty() && sim.falling_blocks.is_empty(), "{ground:?} {wide}");
    assert_eq!(count(&sim, middle, Block::Air, -2..0), 0, "it doesn't get to the surface");
    count(&sim, floor, Block::Air, 3..9) - room
}

/// It ends as a dome, as each layer over a gap reaches further into it.
#[test]
fn a_mine_that_is_too_wide_caves_in() {
    assert!(dig(Block::Dirt, 9) > 0);
    assert_eq!(dig(Block::Dirt, 6), 0);
    assert_eq!(dig(Block::Stone, 9), 0);
}

#[test]
fn what_nothing_holds_falls_at_once() {
    let (mut sim, middle) = flat(Block::Dirt);
    for y in 0..4 {
        sim.world.set(middle + IVec3::Y * y, Block::Planks);
    }
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        sim.world.set(middle + IVec3::new(x, 4, z), Block::Stone);
    }
    run(&mut sim, 5);
    assert_eq!(count(&sim, middle, Block::Stone, 4..5), 25);
    sim.world.set(middle + IVec3::Y * 2, Block::Air);
    run(&mut sim, 3);
    assert_eq!(count(&sim, middle, Block::Stone, 0..6), 0);
    assert_eq!(dropped(&sim, Block::Stone), 25);
    assert!(sim.falling_blocks.is_empty());
}

#[test]
fn falling_blocks_hurt() {
    let (mut sim, middle) = flat(Block::Dirt);
    sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    run(&mut sim, 1);
    sim.world.set(middle + IVec3::Y * 8, Block::Stone);
    run(&mut sim, 3);
    assert!(sim.vitals.health < 80.0, "{}", sim.vitals.health);
    assert!(!sim.player.is_stuck(&sim.world));
    for _ in 0..4 {
        sim.world.set(middle + IVec3::Y * 12, Block::Stone);
        run(&mut sim, 3);
    }
    assert_eq!(sim.death, Some("You were crushed."));
}

#[test]
fn trees_fall_when_dug_out() {
    let mut sim = common::new(4);
    settle(&mut sim);
    let near = sim.player.pos.floor().as_ivec3();
    let mut trunks = (-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))).filter_map(|(x, z)| {
        let p = (near.y - 8..near.y + 8).map(|y| IVec3::new(near.x + x, y, near.z + z));
        p.into_iter().find(|&p| {
            let log = |p| sim.world.at(p).is_some_and(|b| b.is_log() && b.axis() == IVec3::Y);
            log(p) && (1..6).all(|y| log(p + IVec3::Y * y)) && sim.world.at(p - IVec3::Y) == Some(Block::Moss)
        })
    });
    let foot = trunks.next().expect("there are trees");
    drop(trunks);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        sim.world.set(foot + IVec3::new(x, -1, z), Block::Air);
        if (x, z) != (0, 0) {
            sim.world.set(foot + IVec3::new(x, 0, z), Block::Air);
        }
    }
    for _ in 0..30 {
        sim.tick(&Input::default());
    }
    assert!(sim.falling_blocks.iter().any(|f| f.block.is_log()));
    assert_eq!(sim.world.at(foot), Some(Block::Air));
}

#[test]
fn what_is_about_to_be_placed_is_what_is_placed() {
    for block in [Block::Planks, Block::SpruceLog, Block::Stairs, Block::Slab, Block::Door, Block::Bed, Block::Crate] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        sim.player.pitch = -0.7;
        sim.inventory = Default::default();
        sim.inventory.add(Item::Block(block), 1);
        let placing = sim.placing();
        assert!(!placing.is_empty(), "{block:?}");
        sim.tick(&Input { use_held: true, ..Default::default() });
        assert!(placing.iter().all(|&(p, b)| sim.world.at(p) == Some(b)), "{block:?} {placing:?}");
        assert!(sim.placing().is_empty(), "it was the only one");
    }
}

#[test]
fn whatever_is_solid_stops_what_falls() {
    for floor in [Block::Slab, Block::Mill, Block::IceLayer1, Block::SpruceLeaves, Block::PackedSnow] {
        let (mut sim, middle) = flat(Block::Dirt);
        for (x, y) in [-1, 1].into_iter().flat_map(|x| (0..3).map(move |y| (x, y))) {
            sim.world.set(middle + IVec3::new(x, y, 0), Block::Planks);
        }
        sim.world.set(middle + IVec3::Y * 2, floor);
        sim.world.set(middle + IVec3::Y * 9, Block::Stone);
        while dropped(&sim, Block::Stone) == 0 {
            sim.tick(&Input::default());
            let is_over = |f: &FallingBlock| f.block != Block::Stone || f.pos.y > middle.y as f32 + 2.0;
            assert!(sim.falling_blocks.iter().all(is_over), "{floor:?}");
        }
        assert_eq!(sim.world.at(middle + IVec3::Y * 2), Some(floor));
    }
}

#[test]
fn what_falls_goes_through_snow() {
    for snow in [Block::Snow2, Block::Packed6, Block::Snow] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.world.set(middle, snow);
        sim.world.set(middle + IVec3::Y * 9, Block::Stone);
        run(&mut sim, 4);
        assert!(sim.falling_blocks.is_empty(), "{snow:?}");
        assert_eq!((sim.world.at(middle), dropped(&sim, Block::Stone)), (Some(snow), 1), "{snow:?}");
    }
}

#[test]
fn falling_blocks_hurt_animals() {
    let lost = |block: Block, height: i32| {
        let (mut sim, middle) = flat(Block::Dirt);
        // It can't walk off.
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            for y in 0..2 {
                sim.world.set(middle + IVec3::new(x, y, z), Block::Dirt);
            }
        }
        sim.animals.all.push(Animal::at(Kind::Bear, middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5)));
        sim.world.set(middle + IVec3::Y * height, block);
        for _ in 0..180 {
            sim.tick(&Input::default());
        }
        Kind::Bear.health() - sim.animals.all[0].health
    };
    let planks = lost(Block::Planks, 5);
    assert!(planks > 1.0 && planks < 25.0, "once: {planks}");
    assert!(lost(Block::Stone, 5) > planks);
    assert!(lost(Block::Planks, 12) > planks);
}

#[test]
fn animals_do_not_blame_the_player_for_what_falls_on_them() {
    for kind in [Kind::Bear, Kind::Wolf] {
        let (mut sim, middle) = flat(Block::Dirt);
        sim.player.pos = Point::from(middle.as_vec3() + Vec3::new(0.5, 0.1, 18.5));
        sim.animals.all.push(Animal::at(kind, middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5)));
        sim.animals.all[0].food = 1.0;
        let walls = [(-1, 0), (1, 0), (0, -1), (0, 1)].map(|(x, z)| middle + IVec3::new(x, 0, z));
        let walls: Vec<_> = walls.into_iter().flat_map(|p| [p, p + IVec3::Y]).collect();
        walls.iter().for_each(|&p| sim.world.set(p, Block::Dirt));
        sim.world.set(middle + IVec3::Y * 5, Block::Planks);
        for _ in 0..180 {
            sim.tick(&Input::default());
            if sim.animals.all[0].health < kind.health() {
                break;
            }
        }
        assert!(sim.animals.all[0].health < kind.health());
        // Now it could get at them.
        walls.iter().for_each(|&p| sim.world.set(p, Block::Air));
        run(&mut sim, 15);
        assert_eq!(sim.vitals.health, 100.0, "{kind:?}");
    }
}
