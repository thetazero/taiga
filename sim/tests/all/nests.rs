use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use taiga_sim::animals::Kind;
use taiga_sim::climate::{SPRING, YEAR};
use taiga_sim::nests::{CLUTCH, Nest};
use taiga_sim::{Animal, Block, DAY, Input, Item, Sim};

/// Noon, once the snow is gone.
const THAWED: f64 = 14.5 * DAY;

fn wait(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

/// Where there are trees, with some birds.
fn with_birds(time: f64, kind: Kind) -> Sim {
    let mut sim = Sim::new(1, 4);
    sim.animals.spawning = false;
    sim.time = time;
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    for i in 0..6 {
        let at = sim.player.pos.xz() + Vec2::from_angle(i as f32) * 18.0;
        let pos = sim.world.prepare(at.x as i32, at.y as i32);
        sim.animals.all.push(Animal::at(kind, pos));
    }
    sim
}

/// The player looks at a nest with eggs.
fn at_nest(time: f64) -> (Sim, IVec3) {
    let mut sim = Sim::new(1, 3);
    sim.animals.spawning = false;
    sim.time = time;
    let feet = sim.player.pos.floor().as_ivec3();
    for x in -2..=2 {
        for (y, z) in (0..4).flat_map(|y| (-4..=2).map(move |z| (y, z))) {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
        }
    }
    let p = feet - IVec3::Z * 2;
    sim.world.set(p - IVec3::Y, Block::Dirt);
    sim.world.set(p, Block::Nest3);
    sim.nests.insert(p, Nest { kind: Kind::Grouse, built: time, laid: 3, last_laid: time });
    let to = (p.as_vec3() + Vec3::new(0.5, 0.1, 0.5) - sim.player.eye(1.0)).normalize();
    (sim.player.pitch, sim.player.yaw) = (to.y.asin(), to.x.atan2(-to.z));
    (sim, p)
}

#[test]
fn birds_nest_in_spring() {
    for kind in [Kind::Grouse, Kind::Jay] {
        let mut sim = with_birds(THAWED, kind);
        wait(&mut sim, 200);
        assert!(sim.nests.len() >= 2, "{kind:?} {:?}", sim.nests);
        for (&p, nest) in &sim.nests {
            assert_eq!(nest.kind, kind);
            assert!(sim.world.at(p).unwrap().is_nest());
            let on = sim.world.at(p - IVec3::Y).unwrap();
            assert_eq!(on.is_leaves(), kind == Kind::Jay, "{on:?}");
        }
        wait(&mut sim, 300);
        assert!(sim.nests.keys().any(|&p| sim.world.at(p).and_then(Block::eggs) > Some(0)), "{kind:?}");
        let loaded = Sim::load(&sim.save(), 4).unwrap();
        assert_eq!(loaded.nests, sim.nests);
    }
}

#[test]
fn birds_do_not_nest_in_summer() {
    let mut sim = with_birds(YEAR + 1.5 * DAY, Kind::Jay);
    wait(&mut sim, 120);
    assert!(sim.nests.is_empty());
}

#[test]
fn eggs_are_taken_and_eaten() {
    let (mut sim, p) = at_nest(THAWED);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.inventory.count(Item::Egg), 3);
    assert_eq!(sim.world.at(p), Some(Block::Nest));
    sim.tick(&Input::default());
    sim.vitals.food = 50.0;
    sim.player.look(0.0, 2.0);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.inventory.count(Item::Egg), 2);
    assert!(sim.vitals.food > 54.0);
}

#[test]
fn eggs_hatch() {
    let (mut sim, p) = at_nest(THAWED);
    wait(&mut sim, 1);
    assert_eq!(sim.world.at(p), Some(Block::Nest3));
    sim.time += 1.1 * DAY;
    wait(&mut sim, 1);
    assert_eq!(sim.world.at(p), Some(Block::Nest));
}

#[test]
fn nests_do_not_float_or_last_through_winter() {
    let (mut sim, p) = at_nest(THAWED);
    sim.world.set(p - IVec3::Y, Block::Air);
    wait(&mut sim, 1);
    assert!(!sim.world.at(p).unwrap().is_nest() && sim.nests.is_empty());
    let (mut sim, p) = at_nest(SPRING - 2.0 * DAY);
    wait(&mut sim, 1);
    assert!(!sim.world.at(p).unwrap().is_nest() && sim.nests.is_empty());
}

#[test]
fn nests_hold_as_many_eggs_as_they_look() {
    let eggs: Vec<_> = Block::ALL.iter().filter_map(|b| b.eggs()).collect();
    assert_eq!(eggs, (0..=CLUTCH).collect::<Vec<_>>());
}
