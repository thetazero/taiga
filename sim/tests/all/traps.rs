//! Traps for small animals.

use crate::common::{self, hold};
use glam::{IVec3, Vec3};
use taiga_sim::animals::{Animal, Kind};
use taiga_sim::{Block, Input, Item, Point, Sim};

fn press(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Default::default() });
    (0..30).for_each(|_| sim.tick(&Input::default()));
}

#[test]
fn a_hare_goes_into_a_trap_that_a_player_set_and_walked_away_from() {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-6..=6).flat_map(|x| (-1..=6).flat_map(move |y| (-6..=6).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Planks } else { Block::Air });
    }
    let p = feet + IVec3::new(0, 0, -2);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    for item in [Item::Block(Block::Trap), Item::Rock, Item::Turnip] {
        sim.inventory.add(item, 2);
    }
    hold(&mut sim, Item::Block(Block::Trap));
    press(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Trap));
    hold(&mut sim, Item::Rock);
    press(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Trap), "nobody eats rocks");
    hold(&mut sim, Item::Turnip);
    press(&mut sim);
    assert_eq!((sim.world.at(p), sim.inventory.count(Item::Turnip)), (Some(Block::SetTrap), 1));
    // It comes out again, and goes back in.
    sim.inventory.select(9);
    press(&mut sim);
    assert_eq!((sim.world.at(p), sim.inventory.count(Item::Turnip)), (Some(Block::Trap), 2));
    hold(&mut sim, Item::Turnip);
    press(&mut sim);
    sim = common::load(&sim.save(), 2).expect("it loads");
    sim.animals.spawning = false;
    assert_eq!(sim.world.at(p), Some(Block::SetTrap));

    sim.player.pos += Vec3::Z * 25.0;
    let mut hare = Animal::at(Kind::Hare, Point::from(p.as_vec3() + Vec3::new(-3.5, 0.0, 0.5)));
    hare.food = 0.2;
    sim.animals.all = vec![hare];
    let is_caught = (0..60 * 20).any(|_| {
        sim.tick(&Input::default());
        sim.animals.all[0].is_dead()
    });
    assert!(is_caught, "it's at {}", sim.animals.all[0].pos);
    assert_eq!((sim.world.at(p), sim.crates.len()), (Some(Block::Trap), 0));
}
