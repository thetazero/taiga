//! Trees that grow back.

use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::climate::{WINTER, YEAR};
use taiga_sim::generate;
use taiga_sim::{Block, DAY, Input, Item, Point, Sim, Stage, made};

const SAPLINGS: [Block; 4] = [Block::SpruceSapling, Block::BirchSapling, Block::PineSapling, Block::LarchSapling];

/// No more than these tests need, as loading it is most of the time they take.
const RADIUS: i32 = 3;

fn start() -> Sim {
    let mut sim = common::new(RADIUS);
    sim.animals.spawning = false;
    settle(&mut sim);
    sim
}

fn settle(sim: &mut Sim) {
    tick(sim, 1, &Input::default());
    while !sim.world.is_settled() {
        tick(sim, 1, &Input::default());
    }
}

fn tick(sim: &mut Sim, ticks: u32, input: &Input) {
    for _ in 0..ticks {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(input);
    }
}

/// Be away for some years.
fn later(sim: &Sim, years: f64) -> Sim {
    let mut save = sim.save();
    save.state.time += years * YEAR;
    let mut sim = common::load(&save, RADIUS).unwrap();
    sim.animals.spawning = false;
    settle(&mut sim);
    sim
}

fn ground(sim: &Sim, dx: i32, dz: i32) -> IVec3 {
    let p = sim.player.pos.floor().as_ivec3();
    IVec3::new(p.x + dx, sim.world.land.ground(p.x + dx, p.z + dz), p.z + dz)
}

/// Saplings that were planted in the open.
fn planted() -> (Sim, Vec<(Block, IVec3)>) {
    let mut sim = start();
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 16);
    let places = [(-8, -8), (8, -8), (8, 0), (8, 8)].map(|(x, z)| ground(&sim, x, z));
    let all: Vec<_> = SAPLINGS.into_iter().zip(places).collect();
    for &(sapling, ground) in &all {
        assert!(sim.grow_at(ground, sapling, Stage::Sapling));
    }
    (sim, all)
}

fn stages(sim: &Sim, all: &[(Block, IVec3)]) -> Vec<Option<Stage>> {
    all.iter().map(|(_, g)| sim.stage_at(g.x, g.z)).collect()
}

#[test]
fn trees_take_a_year_to_be_young_and_two_to_be_full() {
    use Stage::*;
    let (sim, all) = planted();
    for (years, expected) in [
        (0.1, [Sapling; 4]),
        (0.95, [Young; 4]),
        (1.45, [Young; 4]),
        (1.9, [Young, Full, Young, Young]),
        (2.9, [Full; 4]),
    ] {
        let sim = later(&sim, years);
        let (mut stages, expected) = (stages(&sim, &all), expected.map(Some).to_vec());
        // Some are quicker than others, and some worlds are warmer.
        for (years, i) in [(1.45, 1), (1.9, 2)].into_iter().filter(|at| at.0 == years) {
            assert!(stages[i] >= Some(Young), "after {years} years");
            stages[i] = Some(Young);
        }
        // Where the year is at the end of summer, the last of it is growing too.
        assert_eq!(stages, expected, "after {years} years");
    }
}

#[test]
fn trees_only_grow_while_the_soil_is_warm() {
    let (sim, all) = planted();
    let mut sim = later(&sim, 1.0);
    let ages = |sim: &Sim| {
        let chunks = sim.save().chunks;
        let growing = chunks.iter().flat_map(|(pos, chunk)| chunk.growing.iter().map(move |g| (*pos, g.clone())));
        growing.collect::<Vec<_>>()
    };
    sim.time = YEAR + WINTER + 1.1 * DAY;
    let autumn = later(&sim, 0.0);
    let winter = later(&autumn, 0.35);
    assert_eq!(ages(&autumn), ages(&winter));
    assert!(stages(&winter, &all).iter().all(Option::is_some));
    assert_ne!(ages(&winter), ages(&later(&winter, 0.3)));
}

/// Where the wood was felled, it grows back, even if nobody is there, and what grew is like any tree.
#[test]
fn a_clearing_grows_back() {
    let mut sim = start();
    // In the woods.
    let (x, z) = (0..4000)
        .map(|i| (i % 64 * 8 - 256, i / 64 * 8 - 256))
        .find(|&(x, z)| {
            let cell = |v: i32| v.div_euclid(generate::TREE_CELL);
            let trees = (-4..=4).flat_map(|dx| (-4..=4).map(move |dz| (dx, dz)));
            let trees = trees.filter(|(dx, dz)| sim.world.land.tree(cell(x) + dx, cell(z) + dz).is_some());
            let y = sim.world.land.ground(x, z);
            let flat = (-10..=10).all(|d| {
                [(d, 0), (0, d)].iter().all(|&(dx, dz)| {
                    (sim.world.land.ground(x + dx, z + dz) - y).abs() < 4 && !sim.world.land.is_wet(x + dx, z + dz)
                })
            });
            flat && trees.count() > 45
        })
        .unwrap();
    sim.player = taiga_sim::Player::at(sim.world.prepare(x, z));
    settle(&mut sim);
    let logs = |sim: &Sim| {
        let columns = (-8..=8).flat_map(|dx| (-8..=8).map(move |dz| (x + dx, z + dz)));
        let is_trunk = |&(x, z): &(i32, i32)| {
            let y = sim.world.land.ground(x, z);
            (2..=3).all(|dy| sim.world.block(x, y + dy, z).is_some_and(Block::is_log))
        };
        columns.filter(is_trunk).count()
    };
    let before = logs(&sim);
    sim.clear_trees(x, z, 12);
    assert!(before >= 8 && logs(&sim) == 0, "{before}");
    let after = [2.0, 4.0, 8.0].map(|years| logs(&later(&sim, years)));
    println!("{before} trees, then {after:?}");
    assert!(after[0] > 0 && after[1] >= before / 2 && after[2] <= before * 2, "{before} {after:?}");
    // Nothing that grew falls apart, and all of it is saved.
    let mut grown = later(&sim, 4.0);
    let saved = common::load(&grown.save(), RADIUS).unwrap();
    let trees = logs(&grown);
    tick(&mut grown, 600, &Input::default());
    assert!(grown.falling_blocks.is_empty() && logs(&grown) == trees);
    for (x, z) in (-8..=8).flat_map(|dx| (-8..=8).map(move |dz| (x + dx, z + dz))) {
        for y in sim.world.land.ground(x, z)..120 {
            let [a, b] = [&grown, &saved].map(|s| s.world.block(x, y, z).unwrap());
            let tree = |b: Block| b.is_log() || b.is_leaves() || b.is_sapling();
            assert!(a == b || !(tree(a) || tree(b)), "{x} {y} {z}: {a:?} {b:?}");
        }
    }
}

/// Without anyone felling trees, woods hardly change.
#[test]
fn woods_hold_themselves_in_check() {
    let count = |sim: &Sim| sim.save().chunks.values().map(|chunk| chunk.growing.len()).sum::<usize>();
    let sim = start();
    // As if they had been seen when the world was new.
    let chunks = taiga_sim::ChunkPos::containing(sim.player.pos).within(5);
    let mut sim = common::load(&sim.save(), RADIUS).unwrap();
    sim.time += 3.0 * YEAR;
    let mut save = sim.save();
    for pos in chunks {
        save.chunks.entry((pos.x, pos.z)).or_default().tended = Some(0);
    }
    let mut sim = common::load(&save, 5).unwrap();
    sim.animals.spawning = false;
    settle(&mut sim);
    println!("{} trees grew in 80 chunks", count(&sim));
    assert!(count(&sim) < 80 * 12);
}

/// The leaves around the player.
fn crowns(sim: &Sim) -> Vec<(IVec3, Block)> {
    let p = sim.player.pos.floor().as_ivec3();
    let columns = (-16..=16).flat_map(|x| (-16..=16).map(move |z| (p.x + x, p.z + z)));
    let cells = columns.flat_map(|(x, z)| (0..160).map(move |y| IVec3::new(x, y, z)));
    cells.filter_map(|p| Some((p, sim.world.at(p).filter(|b| b.is_leaves())?))).collect()
}

/// Those of trees that grew and that were generated, even if nobody is there, but not those of trees that were felled.
#[test]
fn lost_leaves_grow_back_while_the_soil_is_warm() {
    let mut sim = made::sim(made::SEED, RADIUS);
    sim.animals.spawning = false;
    settle(&mut sim);
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 12);
    let places = [(-6, -6), (6, -6), (6, 6), (-6, 6)].map(|(x, z)| ground(&sim, x, z));
    for (sapling, ground) in SAPLINGS.into_iter().zip(places) {
        assert!(sim.grow_at(ground, sapling, Stage::Full), "{sapling:?}");
    }
    sim.time = WINTER + 1.1 * DAY;
    let mut sim = later(&sim, 0.0);
    // Not of young trees around them, which get higher and have their leaves elsewhere then.
    let near = |p: &IVec3, tree: &IVec3| (p.x - tree.x).abs().max((p.z - tree.z).abs()) <= 3;
    let mut all = crowns(&sim);
    all.retain(|(p, _)| places.iter().any(|tree| near(p, tree)));
    let felled = places[0];
    let of_felled = |p: &IVec3| near(p, &felled);
    for p in (2..40).map(|y| felled + IVec3::Y * y) {
        if sim.world.at(p).is_some_and(Block::is_log) {
            sim.world.set(p, Block::Air);
        }
    }
    // Whole crowns on one side, and half of the leaves on the other.
    let lost: Vec<_> = all.iter().filter(|(q, _)| of_felled(q) || q.x > p.x || (q.x + q.y + q.z) % 2 == 0).collect();
    lost.iter().for_each(|(p, _)| sim.world.set(*p, Block::Air));
    let gone = |sim: &Sim, felled: bool| {
        let still = lost.iter().filter(|(p, _)| of_felled(p) == felled);
        let bare = |p: IVec3| !sim.world.at(p).is_some_and(|b| b.is_leaves() || b.is_log());
        (still.clone().filter(|(p, _)| bare(*p)).count(), still.count())
    };
    let winter = later(&sim, 0.35);
    let (bare, of) = gone(&winter, false);
    assert!(of > 50 && bare == of, "{bare} of {of} in winter");
    let autumn = later(&winter, 0.65);
    let (bare, of) = gone(&autumn, false);
    // Some get a little higher, and have theirs elsewhere now.
    assert!(of > 50 && bare * 10 <= of, "{bare} of {of} in autumn");
    let (bare, of) = gone(&autumn, true);
    assert!(of > 20 && bare == of, "{bare} of {of} where a tree was felled");
    // It's the same for someone who stays.
    let mut spring = winter;
    spring.time += 0.3 * YEAR;
    tick(&mut spring, 600, &Input::default());
    let (bare, of) = gone(&spring, false);
    assert!(bare < of, "{bare} of {of} in spring");
}

#[test]
fn shade_keeps_saplings_small() {
    let (mut sim, all) = planted();
    let (_, shaded) = all[1];
    // Under a canopy.
    for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
        sim.world.set(shaded + IVec3::new(x, 9, z), Block::SpruceLeaves);
    }
    let posts = (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x * 2, z * 2)));
    for (x, z) in posts.filter(|p| *p != (0, 0)) {
        (-3..=9).for_each(|y| sim.world.set(shaded + IVec3::new(x, y, z), Block::SpruceLog));
    }
    let sim = later(&sim, 3.0);
    assert_eq!(sim.world.at(shaded + IVec3::Y * 9), Some(Block::SpruceLeaves));
    assert_eq!(sim.stage_at(shaded.x, shaded.z), Some(Stage::Sapling));
}

#[test]
fn saplings_are_pulled_up_and_planted() {
    let mut sim = start();
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 10);
    common::level(&mut sim, p, 3, -3..5, Block::Dirt);
    sim.world.set(p + IVec3::new(0, -1, 2), Block::Planks);
    sim.inventory = Default::default();
    sim.inventory.add(Item::Block(Block::PineSapling), 1);
    tick(&mut sim, 30, &Input::default());
    let look = |sim: &mut Sim, at: Vec3, input: Input| {
        sim.player.look_at(at);
        tick(sim, 10, &input);
        tick(sim, 2, &Input::default());
    };
    let press = Input { use_held: true, ..Default::default() };
    // Not on planks.
    look(&mut sim, p.as_vec3() + Vec3::new(0.5, 0.0, 2.5), press);
    assert_eq!(sim.inventory.count(Item::Block(Block::PineSapling)), 1);
    let foot = p - IVec3::Z * 2;
    look(&mut sim, foot.as_vec3() + Vec3::new(0.5, 0.0, 0.5), press);
    assert_eq!(sim.world.at(foot), Some(Block::PineSapling));
    assert_eq!(sim.stage_at(foot.x, foot.z), Some(Stage::Sapling));
    look(&mut sim, foot.as_vec3() + Vec3::new(0.5, 0.4, 0.5), press);
    assert_eq!(sim.inventory.count(Item::Block(Block::PineSapling)), 1);
    assert_eq!(sim.world.at(foot), Some(Block::Air));
    // And that's the end of it.
    let sim = later(&sim, 2.0);
    assert!(!sim.world.at(foot).is_some_and(Block::is_log));
}

#[test]
fn trees_that_grew_can_be_felled_and_grow_again() {
    let mut sim = start();
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 16);
    let g = ground(&sim, 6, 0);
    for (sapling, stage) in SAPLINGS.into_iter().flat_map(|s| [(s, Stage::Young), (s, Stage::Full)]) {
        sim.player.pos = (g + IVec3::new(-8, 1, 0)).as_vec3().into();
        sim.drops.clear();
        tick(&mut sim, 1, &Input::default());
        assert!(sim.grow_at(g, sapling, stage), "{sapling:?} {stage:?}");
        let log = sim.world.at(g + IVec3::Y).unwrap();
        assert!(log.is_log() && (stage == Stage::Full || log.is_thin_log()), "{log:?}");
        sim.inventory = Default::default();
        sim.inventory.add(Item::Hatchet, 1);
        sim.player.pos = Point::from(g.as_vec3() + Vec3::new(-1.5, 1.0, 0.5));
        let y = sim.world.land.ground(g.x - 2, g.z) as f32 + 1.0;
        sim.player.pos.y = y;
        let to = (g.as_vec3() + Vec3::new(0.5, 2.5, 0.5) - sim.player.eye(1.0)).normalize();
        // Through any branches.
        for i in 0..1500 {
            sim.player.pos = Vec3::new(g.x as f32 - 1.5, y, g.z as f32 + 0.5).into();
            (sim.player.pitch, sim.player.yaw) = (to.y.asin(), to.x.atan2(-to.z));
            tick(&mut sim, 1, &Input { dig: true, walk: Vec2::ZERO, ..Default::default() });
            if sim.falling_blocks.iter().any(|f| f.block.is_log()) {
                break;
            }
            assert!(i < 1499, "{sapling:?} {stage:?}");
        }
        tick(&mut sim, 400, &Input::default());
        assert!(sim.world.at(g + IVec3::Y).unwrap().is_log(), "the stump stays");
        assert!((3..20).all(|y| !sim.world.at(g + IVec3::Y * y).unwrap().is_log()));
        sim.world.set(g + IVec3::Y, Block::Air);
        sim.world.set(g + IVec3::Y * 2, Block::Air);
        let count = sim.drops.iter().filter(|d| d.item == Item::Block(log)).map(|d| d.batch.count).sum::<u32>();
        assert!(count + sim.inventory.count(Item::Block(log)) >= 2, "{sapling:?} {stage:?}");
    }
}

#[test]
fn grown_trees_are_seen_from_afar() {
    let mut sim = start();
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 16);
    let g = ground(&sim, 8, 8);
    let cell = |v: i32| v.div_euclid(generate::TREE_CELL);
    let tree = |sim: &Sim| sim.world.land.tree(cell(g.x), cell(g.z)).map(|t| (t.x, t.z, t.species));
    assert!(sim.grow_at(g, Block::BirchSapling, Stage::Full));
    settle(&mut sim);
    let birch = Some((g.x, g.z, generate::Species::Birch));
    assert_eq!(tree(&sim), birch);
    let mut sim = later(&sim, 0.0);
    assert_eq!(tree(&sim), birch);
    sim.clear_trees(p.x, p.z, 16);
    settle(&mut sim);
    assert_eq!(tree(&sim), None);
}

/// How high a tree gets on some ground, so deep.
fn height_on(sapling: Block, log: Block, earth: Block, depth: i32) -> usize {
    let mut sim = start();
    let p = sim.player.pos.floor().as_ivec3();
    sim.clear_trees(p.x, p.z, 20);
    let middle = ground(&sim, 10, 0);
    for (x, z) in (-5..=5).flat_map(|x| (-5..=5).map(move |z| (x, z))) {
        for y in -8..20 {
            let block = match y {
                1.. => Block::Air,
                _ if y > -depth => earth,
                _ => Block::Stone,
            };
            sim.world.set(middle + IVec3::new(x, y, z), block);
        }
    }
    assert!(sim.grow_at(middle, sapling, Stage::Sapling));
    let sim = later(&sim, 4.0);
    (1..40).take_while(|&y| sim.world.at(middle + IVec3::Y * y) == Some(log)).count()
}

fn spruce_on(earth: Block, depth: i32) -> usize {
    height_on(Block::SpruceSapling, Block::SpruceLog, earth, depth)
}

/// The same kind of tree, on different ground.
#[test]
fn trees_grow_as_high_as_the_soil_lets_them() {
    let (rich, sandy, thin) = (spruce_on(Block::DarkEarth, 6), spruce_on(Block::Sand, 6), spruce_on(Block::Dirt, 2));
    assert!(rich > 2 * sandy && rich > thin && sandy > 0, "{rich} {sandy} {thin}");
}

#[test]
fn pines_grow_on_sand_but_not_on_peat() {
    let pine = |earth| height_on(Block::PineSapling, Block::PineLog, earth, 6);
    assert!(pine(Block::Sand) > spruce_on(Block::Sand, 6));
    assert_eq!(pine(Block::Peat), 0);
}
