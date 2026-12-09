use crate::common::fetch;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::generate::{WATER_LEVEL, ground, level};
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Sim};

pub const DAYTIME: f64 = 12.0 / 24.0 * DAY;
pub const NIGHT: f64 = 23.0 / 24.0 * DAY;
pub const RAW_FISH: Item = Item::Meat(Meat::Fish, Cure::Raw);

/// The middle of a lake, with the player on a post in it, and where they stand.
pub fn lake(time: f64) -> (Sim, IVec3) {
    let deep = |x: i32, z: i32| ground(1, x, z) <= WATER_LEVEL - 4 && level(1, x, z) == WATER_LEVEL;
    let mut middles = (-40..40).flat_map(|x| (-40..40).map(move |z| (x * 12, z * 12)));
    let (x, z) = middles
        .find(|&(x, z)| (-2..=2).all(|dx| (-2..=2).all(|dz| deep(x + dx * 6, z + dz * 6))))
        .expect("there's a lake");
    let mut sim = Sim::new(1, 3);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = time;
    sim.world.prepare(x, z);
    let feet = IVec3::new(x, WATER_LEVEL + 1, z);
    sim.world.set(feet - IVec3::Y, Block::Stone);
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5);
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    (sim, feet)
}

pub fn add(sim: &mut Sim, feet: IVec3, at: [f32; 3]) {
    sim.animals.all.push(Animal::at(Kind::Perch, feet.as_vec3() + Vec3::from(at) + Vec3::new(0.5, 0.0, 0.5)));
}

pub fn wait(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
}

fn is_wet(sim: &Sim, fish: &Animal) -> bool {
    sim.world.at((fish.pos + Vec3::Y * 0.2).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn fish_stay_in_the_water() {
    for (time, asleep) in [(DAYTIME, false), (NIGHT, true)] {
        let (mut sim, feet) = lake(time);
        for i in 0..6 {
            add(&mut sim, feet, [i as f32 - 3.0, -2.0, 5.0]);
        }
        let start: Vec<_> = sim.animals.all.iter().map(|a| a.pos).collect();
        for _ in 0..30 {
            wait(&mut sim, 1);
            assert_eq!(sim.animals.all.len(), 6);
            assert!(sim.animals.all.iter().all(|a| is_wet(&sim, a) && a.health == a.kind.health()));
        }
        assert!(sim.animals.all.iter().all(|a| a.asleep == asleep));
        let swam = sim.animals.all.iter().zip(&start).filter(|(a, p)| a.walked > 10.0 && a.pos != **p).count();
        assert!(if asleep { swam == 0 } else { swam == 6 }, "{swam}");
    }
}

#[test]
fn fish_can_be_speared() {
    let (mut sim, feet) = lake(DAYTIME);
    sim.inventory.add(Item::Spear, 1);
    add(&mut sim, feet, [0.0, -0.8, -2.0]);
    let fish = sim.animals.all[0].pos + Vec3::Y * 0.2;
    let to = fish - sim.player.eye(1.0);
    sim.player.look(0.0, (to.y / to.length()).asin());
    sim.tick(&Input { dig: true, ..Default::default() });
    wait(&mut sim, 4);
    assert!(sim.animals.all.is_empty());
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(RAW_FISH), 1);
}

#[test]
fn fish_flee_from_swimmers() {
    let (mut sim, feet) = lake(DAYTIME);
    add(&mut sim, feet, [0.0, -2.0, -1.0]);
    sim.player.pos.x += 1.5;
    wait(&mut sim, 5);
    assert!(sim.animals.all[0].pos.distance(sim.player.pos) > 2.0);
}

#[test]
fn fish_die_out_of_water() {
    let (mut sim, feet) = lake(DAYTIME);
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
    }
    add(&mut sim, feet, [1.0, 0.0, 0.0]);
    wait(&mut sim, 5);
    assert!(!sim.animals.all[0].is_dead());
    wait(&mut sim, 15);
    assert!(sim.animals.all.is_empty());
}

#[test]
fn ice_does_not_catch_fish() {
    let (mut sim, feet) = lake(DAYTIME);
    add(&mut sim, feet, [0.0, -0.9, -4.0]);
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
    }
    wait(&mut sim, 5);
    let fish = &sim.animals.all[0];
    assert!(is_wet(&sim, fish) && fish.health == fish.kind.health());
}

#[test]
fn old_worlds_get_fish() {
    let mut sim = Sim::new(1, 3);
    sim.tick(&Input::default());
    let count = |sim: &Sim| {
        let near = sim.animals.all.iter().filter(|a| a.kind == Kind::Perch).count();
        near + sim.animals.ecology.roamers.iter().filter(|r| r.kind == Kind::Perch).count()
    };
    let before = count(&sim);
    assert!(before > 10, "{before}");
    let old: String = sim
        .save()
        .lines()
        .filter(|l| !l.contains(" perch "))
        .map(|l| if l.starts_with("area ") { l.split(' ').take(6).collect::<Vec<_>>().join(" ") } else { l.into() })
        .map(|l| format!("{l}\n"))
        .collect();
    // It's due at the next step.
    for save in [sim.save(), old] {
        let mut loaded = Sim::load(&save, 3).unwrap();
        loaded.time += DAY / 32.0;
        loaded.tick(&Input::default());
        let after = count(&loaded);
        assert!(after * 10 > before * 7 && after * 10 < before * 14, "{before} {after}");
    }
}
