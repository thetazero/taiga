use crate::common;
use glam::IVec3;
use taiga_sim::grass::{STAGE, STAGES};
use taiga_sim::{Block, ChunkPos, DAY, Input, Item, Point, Sim};

const RADIUS: i32 = 4;

fn run(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// With everything around the player loaded, and no animals to eat any.
fn start() -> Sim {
    let mut sim = common::new(RADIUS);
    sim.animals.spawning = false;
    settle(&mut sim);
    sim
}

fn settle(sim: &mut Sim) {
    run(sim, 1);
    while !sim.world.is_settled() {
        run(sim, 1);
    }
    run(sim, 60);
}

fn age(sim: &mut Sim, stages: f64) {
    sim.world.let_grow((stages * STAGE / DAY) as f32);
    run(sim, 60);
}

/// All the grass near the player, from the bottom: where, and its stage.
fn field(sim: &Sim) -> Vec<(IVec3, u8)> {
    let mut all = Vec::new();
    for pos in ChunkPos::containing(sim.player.pos).within(RADIUS - 1) {
        for i in 0..16 * 16 * 256 {
            let p = IVec3::new(pos.x * 16 + i / 256 / 16, i % 256, pos.z * 16 + i / 256 % 16);
            let stage = stage(sim, p);
            if stage > 0 {
                assert_eq!(sim.world.at(p - IVec3::Y), Some(Block::Grass));
                all.push((p, stage));
            }
        }
    }
    all
}

fn stage(sim: &Sim, p: IVec3) -> u8 {
    let above = sim.world.at(p + IVec3::Y).unwrap();
    let (stage, top) = match sim.world.at(p).unwrap() {
        Block::TallGrass1 => (1, None),
        Block::TallGrass2 => (2, None),
        Block::TallGrass3 => (3, None),
        flower if flower.is_flower() => (3, None),
        Block::TallGrass4 => (4, Some(Block::TallGrassTop4)),
        Block::TallGrass5 => (5, Some(Block::TallGrassTop5)),
        _ => return 0,
    };
    assert_eq!(above.is_grass_top().then_some(above), top, "{p}");
    stage
}

/// Whether grass grows as fast as it can there, as far as it's up to daylight.
fn is_sunny(sim: &Sim, p: IVec3) -> bool {
    sim.world.open_sky(p).is_some_and(|open| open >= 0.5)
}

/// One that gets two blocks high.
fn tallest(sim: &Sim) -> IVec3 {
    field(sim).into_iter().find(|g| g.1 == STAGES && is_sunny(sim, g.0)).unwrap().0
}

#[test]
fn grows_through_every_stage() {
    let mut sim = start();
    let before = field(&sim);
    for stage in 1..=STAGES {
        let count = before.iter().filter(|g| g.1 == stage).count();
        assert!(count > 2, "stage {stage}: {count} of {}", before.len());
    }
    age(&mut sim, 1.5);
    assert!(before.iter().all(|&(p, was)| stage(&sim, p) >= was));
    assert!(before.iter().filter(|&&(p, was)| stage(&sim, p) > was).count() > before.len() / 4);
    // Grown, all of it is one to two blocks high.
    age(&mut sim, 10.0);
    let grown = field(&sim);
    assert!(grown.len() > before.len(), "{} {}", grown.len(), before.len());
    assert!(grown.iter().filter(|g| is_sunny(&sim, g.0)).all(|g| g.1 >= 3));
    assert!((3..=STAGES).all(|stage| grown.iter().any(|g| g.1 == stage)));
}

#[test]
fn grows_as_time_passes() {
    let mut sim = start();
    let before = field(&sim);
    // A minute.
    run(&mut sim, 60 * 60);
    assert!(before.iter().any(|&(p, was)| stage(&sim, p) == was + 1));
}

#[test]
fn regrows_after_being_cut() {
    let mut sim = start();
    let p = tallest(&sim);
    sim.world.set(p, Block::Air);
    assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::Air), "all of it goes");
    run(&mut sim, 60);
    let mut seen = vec![stage(&sim, p)];
    for _ in 0..80 {
        age(&mut sim, 0.1);
        seen.push(stage(&sim, p));
    }
    seen.dedup();
    assert_eq!(seen, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn growth_is_saved() {
    let mut sim = start();
    let cut = tallest(&sim);
    sim.world.set(cut, Block::Air);
    // It really grows for this long: what `age` does isn't saved.
    run(&mut sim, (1.8 * STAGE * 60.0) as u32);
    assert!((1..=2).contains(&stage(&sim, cut)), "{}", stage(&sim, cut));
    let mut loaded = common::load(&sim.save(), RADIUS).unwrap();
    settle(&mut loaded);
    settle(&mut sim);
    assert_eq!(stage(&sim, cut), stage(&loaded, cut));
    let (a, b) = (field(&sim), field(&loaded));
    // But for those that are just about to grow.
    let differ = a.iter().filter(|g| !b.contains(g)).count();
    assert!(a.len() > 100 && differ * 50 < a.len(), "{differ} of {}", a.len());
}

#[test]
fn does_not_grow_under_a_roof_unless_its_leaves() {
    for (roof, grows) in [(Block::Planks, false), (Block::SpruceLeaves, true)] {
        let mut sim = start();
        // Nothing holds the roof up.
        sim.collapses = false;
        let p = tallest(&sim);
        sim.world.set(p + IVec3::Y * 4, roof);
        age(&mut sim, 0.1);
        assert_eq!(stage(&sim, p) > 0, grows, "{roof:?}");
    }
}

/// Add layers, or melt them.
fn snow(sim: &mut Sim, layers: f32) {
    sim.world.add_snow(layers);
    run(sim, 300);
}

fn in_snow(sim: &Sim, p: IVec3) -> bool {
    sim.world.at(p).unwrap().lying_snow().is_some()
}

fn is_snowy(sim: &Sim, p: IVec3) -> bool {
    sim.world.at(p).unwrap().snowy_grass().is_some()
}

fn top(sim: &Sim, p: IVec3) -> bool {
    sim.world.at(p + IVec3::Y).unwrap().is_grass_top()
}

/// Grass that gets snow, and its stage: under open sky, and not where the world ends.
fn open_field(sim: &Sim) -> Vec<(IVec3, u8)> {
    let near = ChunkPos::containing(sim.player.pos).within(RADIUS - 2);
    let gets_snow = |p: IVec3| near.contains(&ChunkPos::of_block(p.x, p.z)) && sim.world.sees_sky(p);
    field(sim).into_iter().filter(|g| gets_snow(g.0)).collect()
}

#[test]
fn thin_snow_covers_only_short_grass() {
    let mut sim = start();
    let before = open_field(&sim);
    snow(&mut sim, 3.0);
    // Some slid off trees, and there it's deeper.
    let is_thin = |p: IVec3| sim.world.snow_at(p).is_some_and(|s| s.0 <= 3);
    let thin: Vec<_> = before.iter().filter(|b| is_thin(b.0)).collect();
    assert!(thin.len() * 2 > before.len(), "{} of {}", thin.len(), before.len());
    for &&(p, stage) in &thin {
        assert_eq!(is_snowy(&sim, p), stage >= 3, "{p} {stage} {:?}", sim.world.at(p));
        assert_eq!(top(&sim, p), stage >= 4, "{p} {stage}");
        assert!(stage >= 3 || sim.world.at(p).unwrap().is_snow());
    }
}

#[test]
fn deep_snow_leaves_the_tops_standing() {
    let mut sim = start();
    let before = open_field(&sim);
    snow(&mut sim, 3.0);
    snow(&mut sim, 5.0);
    let mut standing = 0;
    for &(p, stage) in &before {
        let block = sim.world.at(p).unwrap();
        // Right after a full block of snow.
        if block == Block::Snow && stage >= 4 && top(&sim, p) {
            standing += 1;
        }
        assert!(block == Block::Snow || block.lying_snow().is_some_and(|s| s.0 < 8), "{p} {block:?}");
    }
    assert!(standing > 20, "{standing}");
    // What was buried stays so.
    let buried: Vec<_> = before.iter().filter(|g| sim.world.at(g.0) == Some(Block::Snow)).collect();
    snow(&mut sim, -4.0);
    assert!(buried.iter().all(|g| !is_snowy(&sim, g.0) && !top(&sim, g.0)));
    snow(&mut sim, 8.0);
    assert!(before.iter().all(|g| sim.world.at(g.0) == Some(Block::Snow) && !top(&sim, g.0)));
}

#[test]
fn starts_over_as_sprouts_when_snow_melts() {
    let mut sim = start();
    let before = field(&sim);
    for cover in [3.0, 12.0] {
        age(&mut sim, 10.0);
        snow(&mut sim, cover);
        // Not under trees, where no snow got to it.
        let snowy = |g: &&(IVec3, u8)| sim.world.at(g.0).unwrap().lying_snow().is_some();
        let melted: Vec<_> = before.iter().filter(snowy).collect();
        assert!(melted.len() * 2 > before.len());
        snow(&mut sim, -40.0);
        assert!(melted.iter().all(|g| stage(&sim, g.0) == 1));
        age(&mut sim, 10.0);
        assert!(melted.iter().filter(|g| is_sunny(&sim, g.0)).all(|g| stage(&sim, g.0) >= 3));
    }
}

#[test]
fn sprouts_before_all_snow_has_melted() {
    let mut sim = start();
    age(&mut sim, 10.0);
    let before = field(&sim);
    snow(&mut sim, 3.0);
    let snowed: Vec<_> = before.iter().filter(|g| in_snow(&sim, g.0)).collect();
    snow(&mut sim, -2.4);
    let (still, melted): (Vec<&(IVec3, u8)>, Vec<_>) = snowed.into_iter().partition(|g| in_snow(&sim, g.0));
    assert!(still.len() > 20 && melted.len() > 20, "{} {}", still.len(), melted.len());
    assert!(melted.iter().all(|g| stage(&sim, g.0) == 1));
}

#[test]
fn stays_where_no_snow_fell() {
    let mut sim = start();
    let center = ChunkPos::containing(sim.player.pos);
    let near = center.within(RADIUS - 2);
    let before: Vec<_> = field(&sim).into_iter().filter(|g| near.contains(&ChunkPos::of_block(g.0.x, g.0.z))).collect();
    // So little that it's patchy.
    sim.world.add_snow(0.55);
    let dry: Vec<_> = before.into_iter().filter(|g| !in_snow(&sim, g.0)).collect();
    assert!(dry.len() > 20, "{}", dry.len());
    snow(&mut sim, -40.0);
    // But for those that got to their next stage.
    let differ = dry.iter().filter(|&&(p, was)| stage(&sim, p) != was).count();
    assert!(differ * 20 < dry.len(), "{differ} of {}", dry.len());
    let mut loaded = common::load(&sim.save(), RADIUS).unwrap();
    settle(&mut loaded);
    let differ = dry.iter().filter(|&&(p, was)| stage(&loaded, p) != was).count();
    assert!(differ * 20 < dry.len(), "loaded, {differ} of {}", dry.len());
}

#[test]
fn cutting_snowy_grass_leaves_snow() {
    let mut sim = start();
    age(&mut sim, 10.0);
    snow(&mut sim, 4.0);
    sim.animals.spawning = false;
    // From above, at the top of it or at the bottom.
    for (is_tall, aim) in [(true, 1), (false, 0)] {
        let found = ChunkPos::containing(sim.player.pos).within(2).into_iter().find_map(|pos| {
            (0..256 * 256).find_map(|i| {
                let p = IVec3::new(pos.x * 16 + i / 256 / 16, i % 256, pos.z * 16 + i / 256 % 16);
                (is_snowy(&sim, p) && top(&sim, p) == is_tall && sim.world.sees_sky(p)).then_some(p)
            })
        });
        let p = found.unwrap();
        let layers = sim.world.at(p).unwrap().snowy_grass().unwrap();
        for _ in 0..30 {
            sim.player.pos = Point::from(p.as_vec3() + glam::Vec3::new(0.5, 2.5, 0.5));
            sim.player.velocity = glam::Vec3::ZERO;
            sim.player.pitch = -1.55;
            if is_snowy(&sim, p) {
                assert_eq!(sim.target().unwrap().pos, p + IVec3::Y * aim);
                sim.tick(&Input { dig: true, ..Default::default() });
            }
        }
        assert_eq!(sim.world.at(p), Some(Block::of_snow(layers, false)));
        assert!(!top(&sim, p));
    }
}

#[test]
fn building_replaces_it() {
    let mut sim = start();
    let feet = sim.player.pos.floor().as_ivec3();
    // A clearing of it in front of the player.
    for x in -3..=3 {
        for z in -5..=1 {
            for y in 0..4 {
                sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
            }
            sim.world.set(feet + IVec3::new(x, -1, z), Block::Dirt);
        }
    }
    run(&mut sim, 30);
    let p = feet - IVec3::Z * 2;
    sim.world.set(p, Block::TallGrass5);
    sim.world.set(p + IVec3::Y, Block::TallGrassTop5);
    sim.inventory.add(Item::Block(Block::Planks), 1);
    // At the upper part.
    (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
    assert_eq!(sim.target().unwrap().pos, p + IVec3::Y);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!([0, 1].map(|y| sim.world.at(p + IVec3::Y * y).unwrap()), [Block::Planks, Block::Air]);
}

/// The top of natural grass in the open near the player, with grass all around it, this far out.
fn lawn(sim: &Sim, out: i32) -> IVec3 {
    let start = sim.player.pos.floor().as_ivec3();
    let top = |x, z| (0..256).rev().find(|&y| sim.world.block(x, y, z).is_some_and(Block::is_solid)).unwrap();
    let around = || (-out..=out).flat_map(move |x| (-out..=out).map(move |z| (x, z)));
    let is_lawn = |p: &IVec3| {
        around().all(|(x, z)| {
            let y = top(p.x + x, p.z + z);
            (y - p.y).abs() <= 1 && sim.world.block(p.x + x, y, p.z + z) == Some(Block::Grass)
        })
    };
    let mut near: Vec<_> = (-30..=30).flat_map(|x| (-30..=30).map(move |z| (start.x + x, start.z + z))).collect();
    near.sort_by_key(|&(x, z)| (x - start.x).pow(2) + (z - start.z).pow(2));
    near.into_iter().map(|(x, z)| IVec3::new(x, top(x, z), z)).find(is_lawn).expect("a lawn")
}

/// Make a square of bare dirt, and return where.
fn bare(sim: &mut Sim, middle: IVec3, out: i32) -> Vec<IVec3> {
    let mut all = Vec::new();
    for (x, z) in (-out..=out).flat_map(|x| (-out..=out).map(move |z| (x, z))) {
        let (x, z) = (middle.x + x, middle.z + z);
        let y = (0..256).rev().find(|&y| sim.world.block(x, y, z).is_some_and(Block::is_solid)).unwrap();
        let p = IVec3::new(x, y, z);
        sim.world.set(p + IVec3::Y, Block::Air);
        sim.world.set(p, Block::Dirt);
        all.push(p);
    }
    all
}

fn dirt(sim: &Sim, all: &[IVec3]) -> usize {
    all.iter().filter(|p| sim.world.at(**p) == Some(Block::Dirt)).count()
}

#[test]
fn spreads_onto_bare_dirt_from_its_edges() {
    let mut sim = start();
    let middle = lawn(&sim, 5);
    let all = bare(&mut sim, middle, 4);
    run(&mut sim, 60);
    assert_eq!(dirt(&sim, &all), 81);
    age(&mut sim, 0.7);
    assert_eq!(dirt(&sim, &all), 81, "too soon");
    age(&mut sim, 0.6);
    let left = dirt(&sim, &all);
    assert!((40..=49).contains(&left), "{left}");
    assert_eq!(sim.world.at(middle), Some(Block::Dirt));
    let mut stages = 1.3;
    while dirt(&sim, &all) > 0 {
        run(&mut sim, 300);
        age(&mut sim, 0.1);
        stages += 0.1;
        assert!(stages < 6.0, "{} left", dirt(&sim, &all));
    }
    assert!(stages > 3.0, "{stages}");
}

#[test]
fn does_not_spread_under_a_roof_or_onto_far_dirt() {
    let mut sim = start();
    sim.collapses = false;
    let middle = lawn(&sim, 4);
    let all = bare(&mut sim, middle, 1);
    for p in &all {
        sim.world.set(p + IVec3::Y * 4, Block::Planks);
    }
    let alone = middle + IVec3::Y * 8;
    sim.world.set(alone, Block::Dirt);
    age(&mut sim, 20.0);
    run(&mut sim, 300);
    assert_eq!(dirt(&sim, &all), 9);
    assert_eq!(sim.world.at(alone), Some(Block::Dirt));
}

#[test]
fn dirt_put_back_has_to_wait_again() {
    let mut sim = start();
    let middle = lawn(&sim, 3);
    for _ in 0..2 {
        sim.world.set(middle + IVec3::Y, Block::Air);
        sim.world.set(middle, Block::Air);
        sim.world.set(middle, Block::Dirt);
        age(&mut sim, 0.5);
        run(&mut sim, 300);
        assert_eq!(sim.world.at(middle), Some(Block::Dirt));
        age(&mut sim, 1.0);
        run(&mut sim, 300);
        assert_eq!(sim.world.at(middle), Some(Block::Grass));
    }
}

#[test]
fn moss_spreads_where_there_is_no_grass() {
    let mut sim = start();
    let middle = lawn(&sim, 3);
    for p in bare(&mut sim, middle, 2) {
        sim.world.set(p, if p.x == middle.x && p.z == middle.z { Block::Dirt } else { Block::Moss });
    }
    age(&mut sim, 1.5);
    run(&mut sim, 300);
    assert_eq!(sim.world.at(middle), Some(Block::Moss));
}

#[test]
fn each_earth_is_only_covered_by_what_grows_on_it() {
    let mut sim = start();
    let middle = lawn(&sim, 5);
    let all = bare(&mut sim, middle, 4);
    // Beside plain grass all around, and with a bit of what belongs there in the middle.
    for (earth, cover) in [(Block::DarkEarth, Block::LushGrass), (Block::Sand, Block::SandyLichen)] {
        all.iter().for_each(|&p| sim.world.set(p, earth));
        age(&mut sim, 10.0);
        run(&mut sim, 300);
        assert!(all.iter().all(|&p| sim.world.at(p) == Some(earth)), "grass spread onto {earth:?}");
        sim.world.set(middle, cover);
        let mut stages = 0;
        while all.iter().any(|&p| sim.world.at(p) == Some(earth)) {
            age(&mut sim, 1.0);
            run(&mut sim, 300);
            stages += 1;
            assert!(stages < 100, "{cover:?} doesn't spread");
        }
        assert!(all.iter().all(|&p| sim.world.at(p) == Some(cover)));
    }
}
