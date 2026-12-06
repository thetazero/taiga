use glam::IVec3;
use taiga_sim::grass::{STAGE, STAGES};
use taiga_sim::{Block, ChunkPos, Input, Item, Sim};

const RADIUS: i32 = 4;

fn run(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// With everything around the player loaded.
fn start() -> Sim {
    let mut sim = Sim::new(1, RADIUS);
    settle(&mut sim);
    sim
}

fn settle(sim: &mut Sim) {
    run(sim, 1);
    while !sim.world.is_settled() {
        run(sim, 1);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    run(sim, 60);
}

fn age(sim: &mut Sim, stages: f64) {
    sim.world.grass_age += stages * STAGE;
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
        Block::TallGrass4 => (4, Some(Block::TallGrassTop4)),
        Block::TallGrass5 => (5, Some(Block::TallGrassTop5)),
        _ => return 0,
    };
    assert_eq!(above.is_grass_top().then_some(above), top, "{p}");
    stage
}

/// One that gets two blocks high.
fn tallest(sim: &Sim) -> IVec3 {
    field(sim).into_iter().find(|g| g.1 == STAGES).unwrap().0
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
    assert!(grown.len() > before.len() && grown.iter().all(|g| g.1 >= 3));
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
    age(&mut sim, 0.7);
    let cut = tallest(&sim);
    sim.world.set(cut, Block::Air);
    age(&mut sim, 1.5);
    assert!((1..=2).contains(&stage(&sim, cut)));
    let mut loaded = Sim::load(&sim.save(), RADIUS).unwrap();
    assert_eq!(loaded.world.grass_age, sim.world.grass_age);
    settle(&mut loaded);
    // Both up to date.
    loaded.world.grass_age = sim.world.grass_age;
    age(&mut sim, 0.3);
    age(&mut loaded, 0.3);
    assert_eq!(stage(&sim, cut), stage(&loaded, cut));
    let (a, b) = (field(&sim), field(&loaded));
    // But for those that are just about to grow.
    let differ = a.iter().filter(|g| !b.contains(g)).count();
    assert!(a.len() > 100 && differ * 200 < a.len(), "{differ} of {}", a.len());
}

#[test]
fn does_not_grow_under_a_roof() {
    let mut sim = start();
    let p = tallest(&sim);
    sim.world.set(p + IVec3::Y * 4, Block::SpruceLeaves);
    age(&mut sim, 0.1);
    assert_eq!(stage(&sim, p), 0);
}

fn snow(sim: &mut Sim, cover: f32) {
    sim.time = 0.0;
    sim.world.snow_cover = cover;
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
    let grass_age = sim.world.grass_age;
    for &(p, stage) in &before {
        assert_eq!(is_snowy(&sim, p), stage >= 3, "{p} {stage} {:?}", sim.world.at(p));
        assert_eq!(top(&sim, p), stage >= 4, "{p} {stage}");
        assert!(stage >= 3 || sim.world.at(p).unwrap().is_snow());
    }
    run(&mut sim, 60);
    assert_eq!(sim.world.grass_age, grass_age, "nothing grows in the snow");
}

#[test]
fn deep_snow_leaves_the_tops_standing() {
    let mut sim = start();
    let before = open_field(&sim);
    snow(&mut sim, 3.0);
    snow(&mut sim, 8.0);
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
    snow(&mut sim, 4.0);
    assert!(buried.iter().all(|g| !is_snowy(&sim, g.0) && !top(&sim, g.0)));
    snow(&mut sim, 12.0);
    assert!(before.iter().all(|g| sim.world.at(g.0) == Some(Block::Snow) && !top(&sim, g.0)));
}

#[test]
fn starts_over_as_sprouts_when_snow_melts() {
    let mut sim = start();
    let before = field(&sim);
    for cover in [3.0, 12.0] {
        age(&mut sim, 10.0);
        snow(&mut sim, cover);
        let snowed: Vec<_> = before.iter().filter(|g| in_snow(&sim, g.0)).collect();
        snow(&mut sim, 0.0);
        // A bit of snow stays, under trees.
        let melted: Vec<_> = snowed.iter().filter(|g| !sim.world.at(g.0).unwrap().is_snow()).collect();
        assert!(melted.len() > 100 && melted.len() * 100 > snowed.len() * 98);
        assert!(melted.iter().all(|g| stage(&sim, g.0) == 1));
        age(&mut sim, 10.0);
        assert!(melted.iter().all(|g| stage(&sim, g.0) >= 3));
    }
}

#[test]
fn sprouts_before_all_snow_has_melted() {
    let mut sim = start();
    age(&mut sim, 10.0);
    let before = field(&sim);
    snow(&mut sim, 3.0);
    let snowed: Vec<_> = before.iter().filter(|g| in_snow(&sim, g.0)).collect();
    snow(&mut sim, 0.6);
    let (still, melted): (Vec<&(IVec3, u8)>, Vec<_>) = snowed.into_iter().partition(|g| in_snow(&sim, g.0));
    assert!(still.len() > 20 && melted.len() > 20, "{} {}", still.len(), melted.len());
    assert!(melted.iter().all(|g| stage(&sim, g.0) == 1));
}

#[test]
fn stays_where_no_snow_fell() {
    let mut sim = start();
    age(&mut sim, 10.0);
    let center = ChunkPos::containing(sim.player.pos);
    let near = center.within(RADIUS - 2);
    let before: Vec<_> = field(&sim).into_iter().filter(|g| near.contains(&ChunkPos::of_block(g.0.x, g.0.z))).collect();
    // So little that it's patchy.
    snow(&mut sim, 0.55);
    let dry: Vec<_> = before.into_iter().filter(|g| !in_snow(&sim, g.0)).collect();
    assert!(dry.len() > 20, "{}", dry.len());
    snow(&mut sim, 0.0);
    assert!(dry.iter().all(|&(p, was)| stage(&sim, p) == was));
    let mut loaded = Sim::load(&sim.save(), RADIUS).unwrap();
    settle(&mut loaded);
    let differ = dry.iter().filter(|&&(p, was)| stage(&loaded, p) != was).count();
    assert!(differ * 20 < dry.len(), "{differ} of {}", dry.len());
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
            sim.player.pos = p.as_vec3() + glam::Vec3::new(0.5, 2.5, 0.5);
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

/// Every block of grass around the player, snowy or not.
fn all_grass(sim: &Sim) -> Vec<(IVec3, Block)> {
    let mut all = Vec::new();
    for pos in ChunkPos::containing(sim.player.pos).within(2) {
        for i in 0..256 * 256 {
            let p = IVec3::new(pos.x * 16 + i / 256 / 16, i % 256, pos.z * 16 + i / 256 % 16);
            let block = sim.world.at(p).unwrap();
            if block.is_tall_grass() || block.snowy_grass().is_some() {
                all.push((p, block));
            }
        }
    }
    all.sort_by_key(|(p, _)| p.to_array());
    all
}

#[test]
fn snowy_grass_is_saved() {
    // Covers it goes through, changing something before any or after one of them.
    for covers in [&[3.0][..], &[8.0], &[9.0, 4.0], &[6.0, 0.6], &[12.0, 0.3]] {
        for touch_after in 0..=covers.len() + 1 {
            let mut sim = start();
            let dig = sim.player.pos.floor().as_ivec3() - IVec3::Y * 3;
            for (i, &layers) in covers.iter().enumerate() {
                if touch_after == i {
                    sim.world.set(dig, Block::Clay);
                }
                snow(&mut sim, layers);
            }
            if touch_after == covers.len() {
                sim.world.set(dig, Block::Clay);
            }
            let mut loaded = Sim::load(&sim.save(), RADIUS).unwrap();
            settle(&mut loaded);
            let (a, b) = (all_grass(&sim), all_grass(&loaded));
            // But for a few about to grow, and where snow under trees fell differently.
            let differ = a.iter().filter(|c| !b.contains(c)).count() + b.iter().filter(|c| !a.contains(c)).count();
            assert!(differ < 8, "{covers:?} {touch_after}: {differ} of {}", a.len());
        }
    }
}

#[test]
fn thaw_is_saved() {
    let mut sim = start();
    age(&mut sim, 10.0);
    snow(&mut sim, 5.0);
    let mut sim = Sim::load(&sim.save(), RADIUS).unwrap();
    settle(&mut sim);
    snow(&mut sim, 0.0);
    let mut loaded = Sim::load(&sim.save(), RADIUS).unwrap();
    settle(&mut loaded);
    let grass = open_field(&sim);
    assert!(grass.len() > 100 && grass.iter().all(|g| g.1 == 1));
    let differ = grass.iter().filter(|g| stage(&loaded, g.0) != 1).count();
    assert_eq!(differ, 0, "of {}", grass.len());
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
