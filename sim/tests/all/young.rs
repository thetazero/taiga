use crate::common::{self, fetch};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Sim};

const GAME: Item = Item::Meat(Meat::Game, Cure::Raw);
const YOUNG: Life = Life { age: 1.0, id: 0, mother: 7 };
const MOTHER: Life = Life { age: 40.0, id: 7, mother: 0 };

/// A wide floor at this hour, with the player up on a pillar if they're `away`.
fn flat(hour: f64, away: bool) -> (Sim, Vec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = hour / 24.0 * DAY;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-20..=20).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
        for y in -4..30 {
            let block = if y < 0 { Block::Stone } else { Block::Air };
            sim.world.set(feet + IVec3::new(x, y, z), block);
        }
    }
    if away {
        (0..24).for_each(|y| sim.world.set(feet + IVec3::Y * y, Block::Stone));
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, if away { 24.001 } else { 0.001 }, 0.5);
    (sim, feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
}

fn add(sim: &mut Sim, kind: Kind, pos: Vec3, life: Life) {
    let mut animal = Animal::at(kind, pos);
    (animal.life, animal.health, animal.food) = (life, life.health(kind), 0.6);
    sim.animals.all.push(animal);
}

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&Input::default());
    }
}

#[test]
fn the_young_follow_their_mother() {
    for kind in Kind::ALL.into_iter().filter(|k| !k.swims() && !k.flies() && *k != Kind::Beaver) {
        let (mut sim, middle) = flat(if matches!(kind, Kind::Rat | Kind::Wolf) { 19.0 } else { 12.0 }, true);
        add(&mut sim, kind, middle + Vec3::X * 12.0, MOTHER);
        add(&mut sim, kind, middle - Vec3::new(8.0, 0.0, 8.0), YOUNG);
        // A wolf's mother would leave.
        for _ in 0..40 {
            sim.animals.all[0].pos = middle + Vec3::X * 12.0;
            wait(&mut sim, 0.5);
        }
        let far = sim.animals.all[1].pos.distance(middle + Vec3::X * 12.0);
        assert!(far < 8.0, "{kind:?} {far}");
    }
}

#[test]
fn the_young_give_little_meat() {
    let meat = |kind: Kind, life: Life| {
        let (mut sim, middle) = flat(12.0, false);
        add(&mut sim, kind, middle + Vec3::X, life);
        sim.animals.all[0].health = 0.0;
        wait(&mut sim, 3.0);
        fetch(&mut sim);
        sim.inventory.count(GAME)
    };
    for kind in [Kind::Deer, Kind::Wolf, Kind::Bear, Kind::Beaver] {
        let (young, grown) = (meat(kind, YOUNG), meat(kind, MOTHER));
        assert!(young >= 1 && young * 2 <= grown, "{kind:?} {young} {grown}");
    }
}

#[test]
fn the_young_of_wolves_and_bears_do_not_attack() {
    for kind in [Kind::Wolf, Kind::Bear] {
        let (mut sim, middle) = flat(23.0, false);
        add(&mut sim, kind, middle + Vec3::X * 3.0, YOUNG);
        sim.animals.all[0].food = 0.3;
        wait(&mut sim, 20.0);
        assert_eq!(sim.vitals.health, 100.0, "{kind:?}");
    }
}

#[test]
fn the_young_are_saved() {
    let (mut sim, middle) = flat(12.0, true);
    add(&mut sim, Kind::Deer, middle + Vec3::X * 5.0, MOTHER);
    add(&mut sim, Kind::Deer, middle + Vec3::X * 7.0, YOUNG);
    let save = sim.save();
    let loaded = common::load(&save, 3).unwrap();
    let lives: Vec<_> = loaded.animals.all.iter().map(|a| a.life).collect();
    assert_eq!(lives, [MOTHER, YOUNG]);
}

#[test]
fn those_of_old_worlds_are_grown() {
    let mut sim = common::new(3);
    sim.tick(&Input::default());
    let old = |l: &str| {
        let fields = match l.split(' ').next() {
            Some("animal") => 10,
            Some("roamer") => 7,
            Some("area") => 9,
            _ => return format!("{l}\n"),
        };
        l.split(' ').take(fields).collect::<Vec<_>>().join(" ") + "\n"
    };
    let save: String = sim.save().lines().map(old).collect();
    let mut loaded = common::load(&save, 3).unwrap();
    let lives: Vec<_> = loaded.animals.ecology.roamers.iter().map(|r| r.life).collect();
    assert!(lives.len() > 100 && lives.iter().all(|l| !l.is_young()));
    // In season, they have young.
    loaded.time += DAY;
    loaded.animals.ecology.advance(Vec2::ZERO, loaded.time, false);
    assert!(loaded.animals.ecology.roamers.iter().any(|r| r.life.is_young()));
}
