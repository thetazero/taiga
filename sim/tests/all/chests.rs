//! Chests hold many kinds of things, up to a low weight.

use crate::common::{self, BERRIES};
use glam::{IVec3, Vec3};
use taiga_sim::{Action, Block, CHEST_FROM, Input, Item, LIT_TORCH, Move, OFF_HAND, OpenChest, Point, Sim, TORCH};

const PLANKS: Item = Item::Block(Block::Planks);

/// On flat ground, looking at a chest.
fn by_chest() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    let p = feet + IVec3::new(0, 0, -2);
    sim.world.set(p, Block::Chest);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.entities.me.player.look_at(p.as_vec3() + 0.5);
    (sim, p)
}

/// The same, with the chest open.
fn opened() -> (Sim, IVec3) {
    let (mut sim, p) = by_chest();
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    assert_eq!(sim.entities.me.open_chest, Some(OpenChest::At(p)));
    (sim, p)
}

/// Shift click.
fn send(sim: &mut Sim, slot: usize) {
    sim.with_chest(|sim| sim.entities.me.inventory.send_across(slot));
}

fn in_chest(sim: &Sim, p: IVec3, slot: usize) -> Option<(Item, u32)> {
    sim.chests.get(&p).and_then(|c| c.items.slots()[slot])
}

#[test]
fn the_cursor_moves_things_in_and_out() {
    let (mut sim, p) = opened();
    sim.entities.me.inventory.add(Item::Stick, 9);
    sim.with_chest(|sim| {
        let inventory = &mut sim.entities.me.inventory;
        inventory.lift(0, false);
        assert!(inventory.can_spread(CHEST_FROM + 1, 2));
        inventory.spread(&[CHEST_FROM, CHEST_FROM + 1, 3], false);
    });
    assert_eq!([0, 1].map(|i| in_chest(&sim, p, i)), [Some((Item::Stick, 3)); 2]);
    sim.with_chest(|sim| {
        sim.entities.me.inventory.lift(CHEST_FROM, true);
        sim.entities.me.inventory.put_down(CHEST_FROM + 2, true);
        assert_eq!(sim.entities.me.inventory.on_cursor(), Some((Item::Stick, 1)));
        sim.entities.me.inventory.gather();
    });
    assert_eq!((sim.entities.me.inventory.on_cursor(), sim.chests.len()), (Some((Item::Stick, 9)), 0));
    // The cursor takes only as many out of itself as fit.
    sim.clear_cursor();
    sim.entities.me.inventory.add(PLANKS, 30);
    sim.with_chest(|sim| {
        sim.entities.me.inventory.lift(1, false);
        sim.entities.me.inventory.put_down(CHEST_FROM + 29, false);
        assert!(!sim.entities.me.inventory.can_spread(CHEST_FROM, 0));
    });
    assert_eq!(
        (in_chest(&sim, p, 29), sim.entities.me.inventory.on_cursor()),
        (Some((PLANKS, 10)), Some((PLANKS, 20)))
    );
    // Only clothes are worn.
    sim.with_chest(|sim| sim.entities.me.inventory.swap(CHEST_FROM + 29, OFF_HAND + 1));
    assert_eq!(in_chest(&sim, p, 29), Some((PLANKS, 10)));
    sim.with_chest(|sim| sim.throw_from(CHEST_FROM + 29, false));
    assert_eq!((in_chest(&sim, p, 29), sim.entities.drops.len()), (Some((PLANKS, 9)), 1));
    // One of stone holds a fifth more.
    sim.clear_cursor();
    sim.world.set(p, Block::StoneChest);
    let slot =
        sim.entities.me.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == PLANKS)).expect("they're back");
    send(&mut sim, slot);
    assert_eq!(in_chest(&sim, p, 29), Some((PLANKS, 12)));
    let inventory = sim.inventory_and_chest();
    let chest = inventory.chest().expect("it's open");
    assert_eq!(chest.weight(), chest.capacity());
}

#[test]
fn a_chest_keeps_what_is_in_it_as_it_was_until_it_is_emptied() {
    let (mut sim, p) = opened();
    sim.entities.me.inventory.add(Item::Hatchet, 1);
    sim.entities.me.inventory.wear(Item::Hatchet, 7);
    sim.entities.me.inventory.add(BERRIES, 10);
    sim.entities.me.inventory.spoil(15.0, 500.0);
    sim.entities.me.inventory.add(LIT_TORCH, 2);
    let (worn, rot) = (sim.entities.me.inventory.condition_in(0), sim.entities.me.inventory.rot(BERRIES));
    assert!(rot > 0.1);
    (0..3).for_each(|slot| send(&mut sim, slot));
    // It goes out.
    assert_eq!(in_chest(&sim, p, 2), Some((TORCH, 2)));
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    let items = &sim.chests[&p].items;
    assert_eq!((items.condition_in(0), items.slots()[1]), (worn, Some((BERRIES, 10))));
    assert!((items.rot(BERRIES) - rot).abs() < 0.01);
    sim.collapses = false;
    let dig = |sim: &mut Sim| (0..100).for_each(|_| sim.tick(&Input { dig: true, ..Default::default() }));
    sim.entities.me.open_chest = Some(OpenChest::At(p));
    (0..3).for_each(|i| send(&mut sim, CHEST_FROM + i));
    assert_eq!((sim.entities.me.inventory.condition_in(0), sim.chests.len()), (worn, 0));
    assert!((sim.entities.me.inventory.rot(BERRIES) - rot).abs() < 0.01);

    let near = sim.entities.me.player.pos;
    sim.entities.me.player.pos.x += 20.0;
    sim.tick(&Input::default());
    assert_eq!(sim.entities.me.open_chest, None, "it's out of reach");
    (sim.entities.me.player.pos, sim.entities.me.open_chest) = (near, Some(OpenChest::At(p)));
    dig(&mut sim);
    assert_eq!((sim.world.at(p), sim.entities.me.open_chest), (Some(Block::Air), None));
    // Nor does anything go into one that someone just broke.
    sim.entities.me.open_chest = Some(OpenChest::At(p));
    sim.act(&Action::Move(Move::SendAcross(0)));
    assert!(sim.chests.is_empty() && sim.entities.me.inventory.count(Item::Hatchet) == 1);
}
