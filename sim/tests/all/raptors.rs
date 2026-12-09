use crate::common;
use glam::{IVec3, Vec3, Vec3Swizzles};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, DAY, Input, Sim, Sound};

const DAYTIME: f64 = 12.0 / 24.0 * DAY;
const NIGHT: f64 = 23.0 / 24.0 * DAY;

/// A clearing by a post for a bird, with the player off to a side.
fn clearing(time: f64) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.flows = false;
    sim.time = time;
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    sim.time = time;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-16..=16).flat_map(|x| (-16..=16).map(move |z| (x, z))) {
        for y in -2..30 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air });
        }
    }
    for y in 0..8 {
        sim.world.set(feet + IVec3::new(0, y, 0), Block::SpruceLog);
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(15.5, 0.001, 15.5);
    (sim, feet)
}

fn add(sim: &mut Sim, kind: Kind, feet: IVec3, at: [i32; 3], food: f32) {
    let mut animal = Animal::at(kind, feet.as_vec3() + IVec3::from(at).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    animal.food = food;
    sim.animals.all.push(animal);
}

fn wait(sim: &mut Sim, seconds: u32) -> Vec<Sound> {
    let mut heard = Vec::new();
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
        heard.extend(sim.noises.drain(..).map(|n| n.sound));
    }
    heard
}

/// Whether a hungry bird on the post gets the prey on the ground.
fn catches(hunter: Kind, prey: Kind, time: f64, food: f32) -> bool {
    let (mut sim, feet) = clearing(time);
    add(&mut sim, hunter, feet, [0, 8, 0], food);
    add(&mut sim, prey, feet, [-7, 0, -5], 0.2);
    wait(&mut sim, 12);
    let caught = sim.animals.all.iter().all(|a| a.kind != prey);
    if caught {
        assert!(sim.animals.all[0].food > food, "{hunter:?} is fed by {prey:?}");
        assert!(sim.drops.is_empty(), "nothing is left");
    }
    caught
}

#[test]
fn owls_hunt_at_night() {
    for prey in [Kind::Rat, Kind::Chipmunk, Kind::Hare] {
        assert!(catches(Kind::Owl, prey, NIGHT, 0.5), "{prey:?}");
        assert!(!catches(Kind::Owl, prey, DAYTIME, 0.5), "{prey:?}");
    }
    assert!(!catches(Kind::Owl, Kind::Rat, NIGHT, 0.95), "it's full");
    assert!(!catches(Kind::Owl, Kind::Deer, NIGHT, 0.5));
}

#[test]
fn eagles_hunt_by_day() {
    assert!(catches(Kind::Eagle, Kind::Hare, DAYTIME, 0.5));
    assert!(!catches(Kind::Eagle, Kind::Hare, NIGHT, 0.5));
}

#[test]
fn the_young_are_fed_by_their_mother() {
    let (mut sim, feet) = clearing(NIGHT);
    add(&mut sim, Kind::Owl, feet, [0, 8, 0], 0.5);
    (sim.animals.all[0].life.age, sim.animals.all[0].life.mother) = (1.0, 7);
    add(&mut sim, Kind::Rat, feet, [-7, 0, -5], 0.2);
    wait(&mut sim, 12);
    assert!(sim.animals.all.iter().any(|a| a.kind == Kind::Rat), "it doesn't hunt");
    add(&mut sim, Kind::Owl, feet, [-5, 4, -5], 0.5);
    sim.animals.all.last_mut().unwrap().life.id = 7;
    let before = sim.animals.all[0].food;
    wait(&mut sim, 12);
    assert!(sim.animals.all.iter().all(|a| a.kind != Kind::Rat));
    assert!(sim.animals.all[0].food > before);
}

#[test]
fn a_roof_keeps_prey_safe() {
    let (mut sim, feet) = clearing(NIGHT);
    add(&mut sim, Kind::Owl, feet, [0, 8, 0], 0.5);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        for y in 0..2 {
            if (x, z) != (0, 0) || y == 1 {
                sim.world.set(feet + IVec3::new(x - 7, y, z - 5), Block::Planks);
            }
        }
    }
    add(&mut sim, Kind::Rat, feet, [-7, 0, -5], 0.2);
    wait(&mut sim, 12);
    assert!(sim.animals.all.iter().any(|a| a.kind == Kind::Rat));
}

#[test]
fn eagles_fish_but_not_under_ice() {
    for ice in [false, true] {
        let (mut sim, feet) = clearing(DAYTIME);
        let (from, to) = (feet - IVec3::new(12, 5, 12), feet - IVec3::new(2, 1, 2));
        let fill = |sim: &mut Sim, from: IVec3, block: Block| {
            for (x, z) in (from.x..=to.x).flat_map(|x| (from.z..=to.z).map(move |z| (x, z))) {
                (from.y..=to.y).for_each(|y| sim.world.set(IVec3::new(x, y, z), block));
            }
        };
        fill(&mut sim, from, Block::Water);
        add(&mut sim, Kind::Eagle, feet, [0, 8, 0], 0.4);
        for i in 0..4 {
            add(&mut sim, Kind::Perch, feet, [-5 - i, -3, -6], 0.8);
        }
        for _ in 0..120 {
            // Again and again, as it melts.
            if ice {
                fill(&mut sim, from.with_y(to.y), Block::ThickIce);
            }
            wait(&mut sim, 1);
        }
        let fish = sim.animals.all.iter().filter(|a| a.kind == Kind::Perch).count();
        assert_eq!(fish < 4, !ice, "{fish}");
        let eagle = &sim.animals.all[0];
        assert!(!sim.world.is_in_water(eagle.pos), "it doesn't end up in the water");
    }
}

#[test]
fn owls_sit_in_old_trees() {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.time = NIGHT;
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    let start = sim.player.pos.floor().as_ivec3();
    let up = sim.world.land.ground(start.x + 12, start.z + 12) + 1 - start.y;
    add(&mut sim, Kind::Owl, start, [12, up, 12], 0.95);
    let mut sat = 0;
    for _ in 0..90 {
        wait(&mut sim, 1);
        let owl = &sim.animals.all[0];
        let p = owl.pos.floor().as_ivec3();
        if owl.airborne == 0.0 && p.y > sim.world.land.ground(p.x, p.z) + 3 {
            assert!(p.y - sim.world.land.ground(p.x, p.z) >= 14, "{p}");
            sat += 1;
        }
    }
    assert!(sat > 30, "{sat}");
    assert!(sim.animals.all[0].pos.xz().distance(sim.player.pos.xz()) < 80.0);
}

#[test]
fn they_call() {
    for (kind, time, sound) in [(Kind::Owl, NIGHT, Sound::Hoot), (Kind::Eagle, DAYTIME, Sound::Scream)] {
        let (mut sim, feet) = clearing(time);
        add(&mut sim, kind, feet, [0, 8, 0], 0.95);
        let heard = wait(&mut sim, 60);
        assert!(heard.contains(&sound), "{kind:?}");
        assert_eq!(heard.contains(&Sound::Wings), kind == Kind::Eagle, "owls are silent");
    }
}

#[test]
fn worlds_from_before_get_them() {
    let mut sim = common::new(3);
    (0..120).for_each(|_| sim.tick(&Input::default()));
    let old = |line: &&str| !line.contains("owl ") && !line.contains("eagle ");
    let save: String = sim.save().lines().filter(old).map(|l| format!("{l}\n")).collect();
    let mut sim = common::load(&save, 3).unwrap();
    sim.time += 0.1 * DAY;
    (0..60).for_each(|_| sim.tick(&Input::default()));
    for kind in [Kind::Owl, Kind::Eagle] {
        let far = sim.animals.ecology.roamers.iter().filter(|r| r.kind == kind).count();
        assert!(far + sim.animals.all.iter().filter(|a| a.kind == kind).count() > 2, "{kind:?}");
    }
}
