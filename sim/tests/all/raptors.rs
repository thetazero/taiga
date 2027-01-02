use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, DAY, Input, Point, Sim, Sound};

const DAYTIME: f64 = 12.0 / 24.0 * DAY;
const NIGHT: f64 = 23.0 / 24.0 * DAY;

/// A clearing by a post for a bird, with the player off to a side.
fn clearing(time: f64) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.flows = false;
    sim.time = time;
    common::settle(&mut sim);
    sim.time = time;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 16, -2..30, Block::Stone);
    for y in 0..8 {
        sim.world.set(feet + IVec3::new(0, y, 0), Block::SpruceLog);
    }
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(15.5, 0.001, 15.5));
    (sim, feet)
}

fn add(sim: &mut Sim, kind: Kind, feet: IVec3, at: [i32; 3], food: f32) {
    let mut animal = Animal::at(kind, feet.as_vec3() + IVec3::from(at).as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    animal.food = food;
    sim.entities.animals.push(animal);
}

fn wait(sim: &mut Sim, seconds: u32) -> Vec<Sound> {
    let mut heard = Vec::new();
    for _ in 0..seconds * 60 {
        (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
        heard.extend(sim.noises.drain(..).map(|n| n.sound));
    }
    heard
}

#[test]
fn the_young_are_fed_by_their_mother() {
    let (mut sim, feet) = clearing(NIGHT);
    add(&mut sim, Kind::Owl, feet, [0, 8, 0], 0.4);
    (sim.entities.animals[0].life.age, sim.entities.animals[0].life.mother) = (1.0, 7);
    add(&mut sim, Kind::Rat, feet, [-7, 0, -5], 0.2);
    wait(&mut sim, 12);
    assert!(sim.entities.animals.iter().any(|a| a.kind == Kind::Rat), "it doesn't hunt");
    add(&mut sim, Kind::Owl, feet, [-5, 4, -5], 0.4);
    sim.entities.animals.last_mut().unwrap().life.id = 7;
    let before = sim.entities.animals[0].food;
    wait(&mut sim, 12);
    assert!(sim.entities.animals.iter().all(|a| a.kind != Kind::Rat));
    assert!(sim.entities.animals[0].food > before);
}

#[test]
fn a_roof_keeps_prey_safe() {
    let (mut sim, feet) = clearing(NIGHT);
    add(&mut sim, Kind::Owl, feet, [0, 8, 0], 0.4);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        for y in 0..2 {
            if (x, z) != (0, 0) || y == 1 {
                sim.world.set(feet + IVec3::new(x - 7, y, z - 5), Block::Planks);
            }
        }
    }
    add(&mut sim, Kind::Rat, feet, [-7, 0, -5], 0.2);
    wait(&mut sim, 12);
    assert!(sim.entities.animals.iter().any(|a| a.kind == Kind::Rat));
}

#[test]
fn owls_take_what_they_get_at_rather_than_wait_for_what_is_under_a_roof() {
    let (mut sim, feet) = clearing(NIGHT);
    add(&mut sim, Kind::Owl, feet, [0, 8, 0], 0.2);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        for y in 0..2 {
            if (x, z) != (0, 0) || y == 1 {
                sim.world.set(feet + IVec3::new(x - 7, y, z - 5), Block::Planks);
            }
        }
    }
    add(&mut sim, Kind::Rat, feet, [-7, 0, -5], 0.2);
    add(&mut sim, Kind::Hare, feet, [9, 0, 7], 0.2);
    wait(&mut sim, 25);
    assert!(sim.entities.animals.iter().all(|a| a.kind != Kind::Hare));
    assert!(sim.entities.animals[0].food > 0.5 && sim.entities.drops.is_empty(), "it eats all of it");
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
        let fish = |sim: &Sim| sim.entities.animals.iter().filter(|a| a.kind == Kind::Perch).count();
        for _ in 0..if ice { 40 } else { 120 } {
            // Again and again, as it melts.
            if ice {
                fill(&mut sim, from.with_y(to.y), Block::ThickIce);
            }
            wait(&mut sim, 1);
            if fish(&sim) < 4 {
                break;
            }
        }
        assert_eq!(fish(&sim) < 4, !ice, "{}", fish(&sim));
        let eagle = &sim.entities.animals[0];
        assert!(!sim.world.is_in_water(eagle.pos), "it doesn't end up in the water");
    }
}

#[test]
fn owls_sit_in_old_trees() {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.time = NIGHT;
    common::settle(&mut sim);
    let start = sim.entities.me.player.pos.floor().as_ivec3();
    let up = sim.world.land.ground(start.x + 12, start.z + 12) + 1 - start.y;
    add(&mut sim, Kind::Owl, start, [12, up, 12], 0.95);
    let mut sat = 0;
    for _ in 0..90 {
        wait(&mut sim, 1);
        let owl = &sim.entities.animals[0];
        let p = owl.pos.floor().as_ivec3();
        if owl.airborne == 0.0 && p.y > sim.world.land.ground(p.x, p.z) + 3 {
            assert!(p.y - sim.world.land.ground(p.x, p.z) >= 14, "{p}");
            sat += 1;
        }
    }
    assert!(sat > 30, "{sat}");
    assert!(sim.entities.animals[0].pos.xz().distance(sim.entities.me.player.pos.xz()) < 80.0);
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
fn eagles_hunt_geese_and_songbirds() {
    for prey in [Kind::Goose, Kind::Robin] {
        let (mut sim, feet) = clearing(DAYTIME);
        add(&mut sim, Kind::Eagle, feet, [0, 8, 0], 0.4);
        add(&mut sim, prey, feet, [-7, 0, -5], 0.9);
        let caught = (0..40).any(|_| {
            wait(&mut sim, 1);
            sim.entities.animals.iter().all(|a| a.kind != prey)
        });
        assert!(caught && sim.entities.animals[0].food > 0.4, "{prey:?}");
    }
}
