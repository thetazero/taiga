use crate::common::fetch;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::generate::{WATER_LEVEL, ground, level};
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Sim};

/// On a day when the last of the ice doesn't carry anything.
const NOON: f64 = 2.5 * DAY;

/// A shore in summer, with a beaver on land by it, and the player far off.
fn shore() -> (Sim, Vec3) {
    let deep = |x: i32, z: i32| ground(1, x, z) <= WATER_LEVEL - 3 && level(1, x, z) == WATER_LEVEL;
    let dry = |x: i32, z: i32| (WATER_LEVEL..WATER_LEVEL + 2).contains(&ground(1, x, z));
    let mut places = (-60..60).flat_map(|x| (-60..60).map(move |z| (x * 8, z * 8)));
    let (x, z) = places
        .find(|&(x, z)| (0..4).all(|i| dry(x - i, z)) && (8..20).all(|i| deep(x + i, z)))
        .expect("there's a shore");
    let mut sim = Sim::new(1, 3);
    sim.animals.spawning = false;
    sim.time = NOON;
    sim.player.pos = sim.world.prepare(x - 25, z);
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    let feet = sim.world.prepare(x, z);
    sim.animals.all.clear();
    sim.animals.all.push(Animal::at(Kind::Beaver, feet));
    (sim, feet)
}

fn tick(sim: &mut Sim) {
    (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
    sim.tick(&Input::default());
}

fn swims(sim: &Sim) -> bool {
    sim.world.at((sim.animals.all[0].pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn beavers_go_in_and_out_of_the_water() {
    let (mut sim, start) = shore();
    let (mut swam, mut changes, mut was) = (0, 0, false);
    let seconds = 400;
    for _ in 0..seconds * 60 {
        sim.time = NOON;
        sim.animals.all[0].food = 0.9;
        tick(&mut sim);
        let now = swims(&sim);
        swam += usize::from(now);
        changes += usize::from(now != was);
        was = now;
        let beaver = &sim.animals.all[0];
        assert!(!now || beaver.velocity.y.abs() < 9.0);
        assert!(beaver.pos.distance(start) < 80.0, "{} {start}", beaver.pos);
    }
    assert!(swam > seconds * 6 && swam < seconds * 54, "{swam}");
    assert!((4..200).contains(&changes), "{changes}");
}

#[test]
fn beavers_flee_into_the_water() {
    let (mut sim, feet) = shore();
    sim.player.pos = feet - Vec3::X * 2.5;
    sim.player.pos.y += 0.5;
    for _ in 0..8 * 60 {
        tick(&mut sim);
    }
    assert!(swims(&sim), "{} {feet}", sim.animals.all[0].pos);
}

#[test]
fn beavers_float_and_get_on_top_of_ice() {
    let (mut sim, feet) = shore();
    let at = sim.world.place_to_float(Vec2::new(feet.x + 14.0, feet.z)).unwrap();
    sim.animals.all[0] = Animal::at(Kind::Beaver, at - Vec3::Y * 1.5);
    for _ in 0..3 * 60 {
        tick(&mut sim);
    }
    let pos = sim.animals.all[0].pos;
    assert!(swims(&sim) && (pos.y - at.y).abs() < 0.05, "{pos} {at}");
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        sim.world.set(pos.floor().as_ivec3() + IVec3::new(x, 0, z), Block::ThickIce);
    }
    tick(&mut sim);
    assert!(sim.animals.all[0].pos.y >= WATER_LEVEL as f32 + 1.0);
}

#[test]
fn beavers_can_be_hunted() {
    let (mut sim, feet) = shore();
    sim.player.pos = feet - Vec3::X * 2.0;
    sim.player.pos.y = feet.y;
    sim.inventory.add(Item::Spear, 1);
    let to = feet + Vec3::Y * 0.25 - sim.player.eye(1.0);
    sim.player.look(90f32.to_radians(), (to.y / to.length()).asin());
    sim.tick(&Input { dig: true, ..Default::default() });
    for _ in 0..4 * 60 {
        tick(&mut sim);
    }
    assert!(sim.animals.all.is_empty());
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(Item::Meat(Meat::Game, Cure::Raw)), 2);
    assert_eq!(sim.inventory.count(Item::Hide), 1);
}

#[test]
fn old_worlds_get_beavers() {
    let mut sim = Sim::new(1, 3);
    sim.tick(&Input::default());
    let count = |sim: &Sim| {
        let near = sim.animals.all.iter().filter(|a| a.kind == Kind::Beaver).count();
        near + sim.animals.ecology.roamers.iter().filter(|r| r.kind == Kind::Beaver).count()
    };
    let before = count(&sim);
    assert!(before > 5, "{before}");
    let old: String = sim
        .save()
        .lines()
        .filter(|l| !l.contains(" beaver "))
        .map(|l| if l.starts_with("area ") { l.rsplit_once(' ').unwrap().0 } else { l })
        .map(|l| format!("{l}\n"))
        .collect();
    // It's due at the next step.
    for save in [sim.save(), old] {
        let mut loaded = Sim::load(&save, 3).unwrap();
        loaded.time += DAY / 32.0;
        loaded.tick(&Input::default());
        let after = count(&loaded);
        assert!(after * 10 > before * 6 && after * 10 < before * 15, "{before} {after}");
    }
}
