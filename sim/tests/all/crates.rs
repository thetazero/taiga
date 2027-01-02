//! Crates hold anything, as much of it as its weight allows.

use crate::common::{self, hold};
use glam::{IVec3, Vec3};
use taiga_sim::food::CRATE_HOLDS;
use taiga_sim::{Block, Input, Item, Point, Sim};

const CRATE: IVec3 = IVec3::new(0, 0, -2);

/// On flat ground, by a crate.
fn by_crate() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    sim.world.set(feet + CRATE, Block::Crate);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.entities.me.player.look_at((feet + CRATE).as_vec3() + 0.5);
    (sim, feet + CRATE)
}

fn press(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

#[test]
fn a_crate_holds_anything_by_weight() {
    let blocks = [Block::Stone, Block::Snow1];
    let others = [Item::Stick];
    for item in blocks.map(Item::Block).into_iter().chain(others).chain(Item::meats().into_iter().take(1)) {
        let (mut sim, p) = by_crate();
        // More than fits.
        let many = (1.5 * CRATE_HOLDS / item.weight()).max(5000.0) as u32;
        sim.entities.me.inventory.add(item, many);
        hold(&mut sim, item);
        press(&mut sim, 2);
        let stored = &sim.crates[&p];
        assert_eq!((stored.item, stored.pile.count() + sim.entities.me.inventory.count(item)), (item, many));
        let weight = stored.weight();
        assert!(weight <= CRATE_HOLDS + 0.1 && weight > CRATE_HOLDS - item.weight(), "{item:?}: {weight}");
        assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates[&p].pile.count(), stored.pile.count());
        // However many there are, it's soon emptied.
        sim.entities.me.inventory.select(9);
        press(&mut sim, 700);
        assert_eq!((sim.crates.len(), sim.entities.me.inventory.count(item)), (0, many), "{item:?}");
    }
}

#[test]
fn tools_stay_as_worn_as_they_are() {
    let (mut sim, p) = by_crate();
    sim.entities.me.inventory.add(Item::Hatchet, 3);
    sim.entities.me.inventory.wear(Item::Hatchet, 25);
    sim.entities.me.inventory.select(1);
    sim.entities.me.inventory.wear(Item::Hatchet, 40);
    // Only the one in hand is put in.
    for slot in 0..3 {
        assert_eq!(sim.entities.me.inventory.count(Item::Hatchet), 3 - slot as u32);
        sim.entities.me.inventory.select(slot);
        press(&mut sim, 2);
    }
    let worn = |sim: &Sim| sim.crates[&p].pile.batches().iter().map(|b| (b.worn, b.count)).collect::<Vec<_>>();
    assert_eq!(worn(&sim), [(40, 1), (25, 1), (0, 1)]);
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    sim.collapses = false;
    assert_eq!(worn(&sim), [(40, 1), (25, 1), (0, 1)]);

    // They're taken one by one, the most worn first.
    sim.entities.me.inventory.select(9);
    for n in 1..=3 {
        press(&mut sim, 2);
        assert_eq!(sim.entities.me.inventory.count(Item::Hatchet), n);
    }
    assert!(sim.crates.is_empty());
    let left = [0, 1, 2].map(|i| sim.entities.me.inventory.condition_in(i).map(|c| (c * 45.0).round()));
    assert_eq!(left, [Some(5.0), Some(20.0), Some(45.0)]);
}
