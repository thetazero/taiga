//! Shearing tame sheep, and wearing their wool.

use crate::common::{self, click, load};
use glam::Vec3;
use taiga_sim::animals::Kind;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, CLOTHES, DAY, FUR_CLOTHES, Inventory, Item, Point, RECIPES, WOOL_CLOTHES};

#[test]
fn a_sheep_is_fed_shorn_again_and_again_and_its_wool_is_worn() {
    let mut sim = common::new(3);
    sim.time = 1.5 * DAY;
    let mut sim = load(&sim.save(), 3).unwrap();
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 6, -4..12, Block::Stone);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.45);
    let mut sheep = Animal::at(Kind::Sheep, sim.entities.me.player.pos - Point::from(Vec3::Z * 1.8));
    sheep.food = 0.6;
    sim.entities.animals = vec![sheep].into();

    // A wild one isn't shorn.
    sim.entities.me.inventory.add(Item::Shears, 1);
    click(&mut sim);
    assert_eq!(sim.entities.me.inventory.count(Item::Wool), 0);
    sim.entities.me.inventory.add(Item::Fiber, 15);
    sim.entities.me.inventory.select(1);
    (0..15).for_each(|_| click(&mut sim));
    assert!(sim.entities.animals[0].life.tame);
    sim.entities.me.inventory.select(2);
    assert!(sim.to_name().is_some());

    sim.entities.me.inventory.select(0);
    let mut wool = Vec::new();
    for _ in 0..3 {
        click(&mut sim);
        // There's nothing left to shear.
        click(&mut sim);
        assert_eq!(sim.to_name(), None, "shears don't name it, whether it has wool or not");
        wool.push(sim.entities.me.inventory.count(Item::Wool));
        assert_eq!(sim.entities.animals[0].life.shorn, 1.0);
        let loaded = load(&sim.save().reread().unwrap(), 3).unwrap();
        assert_eq!(loaded.entities.animals[0].life.shorn, 1.0, "it's saved");
        // It has grown back.
        sim.entities.animals[0].life = Life { shorn: 0.0, ..sim.entities.animals[0].life };
    }
    assert_eq!(wool, [3, 6, 9]);
    for item in WOOL_CLOTHES {
        assert!(sim.entities.me.inventory.craft(RECIPES.iter().find(|r| r.makes.0 == item).unwrap()));
    }
    assert_eq!(sim.entities.me.inventory.count(Item::Wool), 2);
}

#[test]
fn wool_is_warmer_than_leather_and_less_warm_than_fur() {
    for ((leather, wool), fur) in CLOTHES.into_iter().zip(WOOL_CLOTHES).zip(FUR_CLOTHES) {
        let [leather, wool, fur] = [leather, wool, fur].map(|item| {
            let mut inventory = Inventory::default();
            inventory.add(item, 1);
            inventory.send_across(0);
            inventory.heat_lost()
        });
        assert!(fur < wool && wool < leather, "{fur} {wool} {leather}");
    }
}
