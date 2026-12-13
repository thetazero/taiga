//! Milking tame deer, and what milk is good for.

use crate::common::{self, load};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, DAY, Input, Item, Sim, Vessel};

const POT: Item = Item::Empty(Vessel::Pot);
const MILK: Item = Item::Milk(Vessel::Pot);
const BUCKET: Item = Item::Empty(Vessel::Bucket);
const BUCKETFUL: Item = Item::Milk(Vessel::Bucket);

/// On a wide floor of stone, with a tame deer in front of the player, who looks at it, and its fawn farther off.
fn with_deer() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.time = 1.5 * DAY;
    let mut sim = load(&sim.save(), 3).unwrap();
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        for y in -4..12 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air });
        }
    }
    sim.player.pos = feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5);
    (sim.player.yaw, sim.player.pitch) = (0.0, -0.35);
    let mut mother = Animal::at(Kind::Deer, sim.player.pos - Vec3::Z * 2.0);
    (mother.food, mother.life) = (0.9, Life { id: 900_000, tame: true, ..Life::default() });
    let mut fawn = Animal::at(Kind::Deer, sim.player.pos - Vec3::Z * 5.0);
    (fawn.food, fawn.life) = (0.9, Life { age: 1.0, mother: 900_000, tame: true, ..Life::default() });
    sim.animals.all = vec![mother, fawn];
    (sim, feet)
}

fn click(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Input::default() });
    sim.tick(&Input::default());
}

fn hold(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick(&Input { use_held: true, ..Input::default() });
    }
    sim.tick(&Input::default());
}

#[test]
fn a_tame_deer_is_milked_into_a_pot_or_a_bucket() {
    for (empty, full, left) in [(POT, MILK, 0.5), (BUCKET, BUCKETFUL, 0.0)] {
        let (mut sim, _) = with_deer();
        sim.inventory.add(empty, 2);
        // Not enough to fill it.
        sim.animals.all[0].life.milk = 0.4;
        click(&mut sim);
        assert_eq!((sim.inventory.count(empty), sim.inventory.count(full)), (2, 0));
        sim.animals.all[0].life.milk = 1.0;
        click(&mut sim);
        assert_eq!((sim.inventory.count(empty), sim.inventory.count(full)), (1, 1));
        assert!((sim.animals.all[0].life.milk - left).abs() < 0.01);
    }
}

#[test]
fn wild_and_young_ones_are_not_milked() {
    for life in [Life { milk: 1.0, ..Life::default() }, Life { age: 1.0, tame: true, milk: 1.0, ..Life::default() }] {
        let (mut sim, _) = with_deer();
        sim.animals.all.truncate(1);
        sim.animals.all[0].life = life;
        sim.inventory.add(POT, 1);
        click(&mut sim);
        assert_eq!(sim.inventory.count(MILK), 0, "{life:?}");
    }
}

/// How much milk the deer has after most of a day, and how much food is left in it.
fn after_a_while(change: impl Fn(&mut Sim)) -> (f32, f32) {
    let (mut sim, _) = with_deer();
    sim.animals.spawning = true;
    sim.animals.all.iter_mut().for_each(|a| a.food = 0.65);
    change(&mut sim);
    for _ in 0..(0.4 * DAY * 60.0) as u32 {
        (sim.vitals.health, sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
    let mother = sim.animals.all.iter().find(|a| a.life.id == 900_000).expect("it's alive");
    let loaded = load(&sim.save().reread().unwrap(), 3).unwrap();
    let saved = loaded.animals.all.iter().find(|a| a.life.id == 900_000).expect("it's saved");
    assert_eq!(saved.life.milk, mother.life.milk);
    (mother.life.milk, mother.food)
}

#[test]
fn those_that_are_fed_make_milk_while_they_have_young() {
    let (milk, food) = after_a_while(|_| {});
    assert!((0.3..0.5).contains(&milk), "{milk}");
    let (none, more_food) = after_a_while(|sim| sim.animals.all.truncate(1));
    assert_eq!(none, 0.0);
    assert!(more_food > food + 0.02, "it takes food: {more_food}, {food}");
    assert_eq!(after_a_while(|sim| sim.animals.all[0].food = 0.45).0, 0.0);
    assert_eq!(after_a_while(|sim| sim.animals.all[0].life.tame = false).0, 0.0);
}

#[test]
fn milk_is_drunk_and_the_pot_stays() {
    let (mut sim, _) = with_deer();
    sim.animals.all.clear();
    sim.inventory.add(MILK, 1);
    sim.vitals.food = 50.0;
    hold(&mut sim, 1.5);
    assert!(sim.vitals.food > 64.0, "{}", sim.vitals.food);
    assert_eq!((sim.inventory.count(MILK), sim.inventory.count(POT)), (0, 1));
}

#[test]
fn a_fire_makes_pots_and_cheese() {
    let (mut sim, feet) = with_deer();
    sim.animals.all.clear();
    let fire = feet - IVec3::Z * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 300.0);
    let to = (fire.as_vec3() + Vec3::new(0.5, 0.2, 0.5) - sim.player.eye(1.0)).normalize();
    sim.player.pitch = to.y.asin();
    for (from, makes) in [
        (Item::UnfiredPot, &[(POT, 1)][..]),
        (MILK, &[(Item::Cheese, 1), (POT, 1)]),
        (BUCKETFUL, &[(Item::Cheese, 2), (BUCKET, 1)]),
    ] {
        sim.inventory = Default::default();
        sim.inventory.add(from, 1);
        hold(&mut sim, 0.5);
        assert_eq!(sim.inventory.count(from), 0, "{from:?}");
        assert!(makes.iter().all(|&(item, count)| sim.inventory.count(item) == count), "{from:?}");
    }
    assert!(Item::Cheese.keeps() > Some(10.0 * DAY as f32), "longer than a winter");
}

#[test]
fn bad_milk_is_poured_out() {
    let (mut sim, _) = with_deer();
    sim.inventory.add(BUCKETFUL, 2);
    sim.inventory.spoil(15.0, 1.1 * DAY as f32);
    let counts = [BUCKETFUL, Item::Rotten, BUCKET].map(|item| sim.inventory.count(item));
    assert_eq!(counts, [0, 0, 2]);
}

#[test]
fn all_of_it_is_known_by_name() {
    for item in [Item::UnfiredPot, POT, MILK, BUCKET, BUCKETFUL, Item::Cheese] {
        assert_eq!(Item::named(item.name()), Some(item));
    }
}
