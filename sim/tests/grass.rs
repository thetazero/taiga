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
        assert!(before.iter().filter(|g| g.1 == stage).count() > 20, "stage {stage}");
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

#[test]
fn snow_buries_it_for_a_while() {
    let mut sim = start();
    age(&mut sim, 10.0);
    let before = field(&sim);
    sim.world.snow_cover = 4.0;
    run(&mut sim, 300);
    let buried = before.iter().filter(|g| sim.world.at(g.0).unwrap().is_snow()).count();
    assert!(buried > before.len() / 2, "{buried} of {}", before.len());
    let grass_age = sim.world.grass_age;
    run(&mut sim, 60);
    assert_eq!(sim.world.grass_age, grass_age, "nothing grows in the snow");
    sim.world.snow_cover = 0.0;
    run(&mut sim, 300);
    age(&mut sim, 0.5);
    assert_eq!(field(&sim), before);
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
