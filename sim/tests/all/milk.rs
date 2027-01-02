//! Milking tame deer, and what milk is good for.

use crate::common::{self, click, load};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, DAY, Input, Item, Point, Sim, Vessel};

const POT: Item = Item::Block(Block::Pot);
const MILK: Item = Item::Milk(Vessel::Pot);
const BUCKET: Item = Item::Bucket;
const BUCKETFUL: Item = Item::Milk(Vessel::Bucket);

/// On a wide floor of stone, with a tame deer in front of the player, who looks at it, and its fawn farther off.
fn with_deer() -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.time = 1.5 * DAY;
    let mut sim = load(&sim.save(), 3).unwrap();
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 14, -4..12, Block::Stone);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.35);
    let mut mother = Animal::at(Kind::Deer, sim.entities.me.player.pos - Point::from(Vec3::Z * 2.0));
    (mother.food, mother.life) = (0.9, Life { id: 900_000, tame: true, ..Life::default() });
    let mut fawn = Animal::at(Kind::Deer, sim.entities.me.player.pos - Point::from(Vec3::Z * 5.0));
    (fawn.food, fawn.life) = (0.9, Life { age: 1.0, mother: 900_000, tame: true, ..Life::default() });
    sim.entities.animals = vec![mother, fawn].into();
    (sim, feet)
}

#[test]
fn a_tame_deer_is_milked_into_a_pot_or_a_bucket() {
    for (empty, full, left) in [(POT, MILK, 0.5), (BUCKET, BUCKETFUL, 0.0)] {
        let (mut sim, _) = with_deer();
        sim.entities.me.inventory.add(empty, 2);
        // Not enough to fill it.
        sim.entities.animals[0].life.milk = 0.4;
        click(&mut sim);
        assert_eq!((sim.entities.me.inventory.count(empty), sim.entities.me.inventory.count(full)), (2, 0));
        sim.entities.animals[0].life.milk = 1.0;
        click(&mut sim);
        assert_eq!((sim.entities.me.inventory.count(empty), sim.entities.me.inventory.count(full)), (1, 1));
        assert!((sim.entities.animals[0].life.milk - left).abs() < 0.01);
        // A wild one isn't, so a pot is put down behind it, also by a client, which says where.
        sim.entities.animals.truncate(1);
        sim.entities.animals[0].life = Life { milk: 1.0, ..Life::default() };
        assert_eq!(sim.placing().iter().any(|b| b.1 == Block::Pot), empty == POT);
        click(&mut sim);
        assert_eq!((sim.entities.me.inventory.count(POT), sim.entities.me.inventory.count(full)), (0, 1));
    }
}

#[test]
fn they_make_milk_while_they_have_young() {
    let (mut sim, _) = with_deer();
    sim.animals.spawning = true;
    let milk = |sim: &Sim| sim.entities.animals.iter().find(|a| a.life.id == 900_000).map(|a| a.life.milk);
    for _ in 0..(0.1 * DAY * 60.0) as u32 {
        sim.tick(&Input::default());
        if milk(&sim) > Some(0.0) {
            break;
        }
    }
    let made = milk(&sim);
    assert!(made > Some(0.0), "{made:?}");
    let loaded = load(&sim.save().reread().unwrap(), 3).unwrap();
    assert_eq!(milk(&loaded), made);
}

#[test]
fn all_of_it_is_known_by_name() {
    for item in [Item::UnfiredPot, POT, MILK, BUCKET, BUCKETFUL, Item::Cheese] {
        assert_eq!(Item::named(item.name()), Some(item));
    }
}
