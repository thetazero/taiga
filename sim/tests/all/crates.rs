//! Crates hold anything, as much of it as its weight allows.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::Point;
use taiga_sim::food::CRATE_HOLDS;
use taiga_sim::{Block, Input, Item, LIT_TORCH, Sim, TORCH};

const LOG: Item = Item::Block(Block::SpruceLog);
const CRATE: IVec3 = IVec3::new(0, 0, -2);

/// On flat ground, by a crate.
fn by_crate() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    sim.world.set(feet + CRATE, Block::Crate);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    let to: Vec3 = ((feet + CRATE).as_vec3() + 0.5 - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
    (sim, feet + CRATE)
}

fn hold(sim: &mut Sim, item: Item) {
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == item)).expect("it's carried");
    sim.inventory.select(slot);
}

fn press(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

fn dig(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
}

#[test]
fn a_crate_holds_anything_by_weight() {
    let blocks = [Block::SpruceLog, Block::Stone, Block::Planks, Block::Crate, Block::Bed, Block::Snow1, Block::Torch];
    let others = [Item::Stick, Item::Rock, Item::Salt, Item::Fiber, Item::Leather, Item::Rotten];
    for item in blocks.map(Item::Block).into_iter().chain(others).chain(Item::meats()) {
        let (mut sim, p) = by_crate();
        sim.inventory.add(item, 5000);
        hold(&mut sim, item);
        press(&mut sim, 2);
        let stored = &sim.crates[&p];
        assert_eq!((stored.item, stored.pile.count() + sim.inventory.count(item)), (item, 5000));
        let weight = stored.weight();
        assert!(weight <= CRATE_HOLDS + 0.1 && weight > CRATE_HOLDS - item.weight(), "{item:?}: {weight}");
        assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates[&p].pile.count(), stored.pile.count());
        // However many there are, it's soon emptied.
        sim.inventory.select(9);
        press(&mut sim, 600);
        assert_eq!((sim.crates.len(), sim.inventory.count(item)), (0, 5000), "{item:?}");
    }
}

#[test]
fn a_crate_has_to_be_emptied_to_be_taken() {
    let (mut sim, p) = by_crate();
    sim.inventory.add(LOG, 3);
    press(&mut sim, 2);
    dig(&mut sim, 200);
    assert_eq!((sim.world.at(p), sim.crates[&p].pile.count()), (Some(Block::Crate), 3));
    assert_eq!(sim.hands.needs, None);
    press(&mut sim, 2);
    assert!(sim.crates.is_empty());
    dig(&mut sim, 90);
    assert_eq!(sim.world.at(p), Some(Block::Air));
}

#[test]
fn tools_stay_as_worn_as_they_are() {
    let (mut sim, p) = by_crate();
    sim.inventory.add(Item::Hatchet, 3);
    sim.inventory.wear(Item::Hatchet, 50);
    sim.inventory.select(1);
    sim.inventory.wear(Item::Hatchet, 80);
    // Only the one in hand is put in.
    for slot in 0..3 {
        assert_eq!(sim.inventory.count(Item::Hatchet), 3 - slot as u32);
        sim.inventory.select(slot);
        press(&mut sim, 2);
    }
    assert_eq!((&sim.crates[&p].worn[..], sim.crates[&p].pile.count()), (&[80, 50][..], 3));
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    sim.collapses = false;
    assert_eq!(sim.crates[&p].worn, [80, 50]);

    // They're taken one by one, the most worn first.
    sim.inventory.select(9);
    for n in 1..=3 {
        press(&mut sim, 2);
        assert_eq!(sim.inventory.count(Item::Hatchet), n);
    }
    assert!(sim.crates.is_empty());
    let left = [0, 1, 2].map(|i| sim.inventory.condition_in(i).map(|c| (c * 90.0).round()));
    assert_eq!(left, [Some(10.0), Some(40.0), Some(90.0)]);
}

#[test]
fn torches_go_out_in_crates() {
    let (mut sim, p) = by_crate();
    sim.inventory.add(TORCH, 1);
    press(&mut sim, 2);
    sim.inventory.add(LIT_TORCH, 1);
    hold(&mut sim, LIT_TORCH);
    press(&mut sim, 2);
    assert_eq!((sim.crates[&p].item, sim.crates[&p].pile.count()), (TORCH, 2));
}

#[test]
fn what_is_in_crates_weighs_on_what_holds_them() {
    for (logs, holds) in [(2, true), (33, false)] {
        let (mut sim, p) = by_crate();
        // Out on the end of some planks.
        for y in 0..4 {
            sim.world.set(p + IVec3::new(-3, y, 0), Block::SpruceLog);
        }
        sim.world.set(p, Block::Air);
        for x in -2..=0 {
            sim.world.set(p + IVec3::new(x, 1, 0), Block::Planks);
        }
        let up = p + IVec3::Y * 2;
        sim.world.set(up, Block::Crate);
        sim.inventory.add(LOG, logs);
        let to: Vec3 = (up.as_vec3() + 0.5 - sim.player.eye(1.0)).normalize();
        sim.player.pitch = to.y.asin();
        press(&mut sim, 2);
        assert_eq!(sim.crates[&up].pile.count(), logs);
        sim.collapses = true;
        for _ in 0..600 {
            sim.tick(&Input::default());
        }
        assert_eq!(sim.world.at(up) == Some(Block::Crate), holds);
        let lying: u32 = sim.drops.iter().filter(|d| d.item == LOG).map(|d| d.batch.count).sum();
        assert!(holds || lying + sim.inventory.count(LOG) >= logs);
    }
}
