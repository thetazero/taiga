//! Chests hold many kinds of things, up to a low weight.

use crate::common::{self, BERRIES};
use glam::{IVec3, Vec3};
use taiga_sim::{
    Action, Block, CHEST_FROM, CHEST_HOLDS, HOTBAR, Input, Item, LIT_TORCH, Move, OFF_HAND, OpenChest, Point, Sim,
    TORCH,
};

const PLANKS: Item = Item::Block(Block::Planks);

/// On flat ground, looking at a chest.
fn by_chest() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    let p = feet + IVec3::new(0, 0, -2);
    sim.world.set(p, Block::Chest);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    sim.player.look_at(p.as_vec3() + 0.5);
    (sim, p)
}

/// The same, with the chest open.
fn opened() -> (Sim, IVec3) {
    let (mut sim, p) = by_chest();
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    assert_eq!(sim.open_chest, Some(OpenChest::At(p)));
    (sim, p)
}

/// Shift click.
fn send(sim: &mut Sim, slot: usize) {
    sim.with_chest(|sim| sim.inventory.send_across(slot));
}

fn in_chest(sim: &Sim, p: IVec3, slot: usize) -> Option<(Item, u32)> {
    sim.chests.get(&p).and_then(|c| c.items.slots()[slot])
}

#[test]
fn nothing_goes_into_a_chest_that_someone_just_broke() {
    let (mut sim, p) = opened();
    sim.inventory.add(Item::Stick, 5);
    sim.world.set(p, Block::Air);
    sim.act(&Action::Move(Move::SendAcross(0)));
    assert!(sim.chests.is_empty() && sim.inventory.count(Item::Stick) == 5);
}

#[test]
fn a_stone_chest_holds_a_fifth_more_than_a_wooden_one() {
    let held = [Block::Chest, Block::StoneChest].map(|block| {
        let (mut sim, p) = opened();
        sim.world.set(p, block);
        sim.inventory.add(PLANKS, 50);
        send(&mut sim, 0);
        assert_eq!(sim.inventory_and_chest().chest_filled(), 1.0);
        in_chest(&sim, p, 0)
    });
    assert_eq!(held, [Some((PLANKS, 10)), Some((PLANKS, 12))]);
}

#[test]
fn a_chest_holds_many_kinds_up_to_a_weight() {
    let (mut sim, p) = opened();
    for (item, count) in [(Item::Stick, 20), (Item::Rock, 5), (Item::Hatchet, 2), (PLANKS, 50)] {
        sim.inventory.add(item, count);
    }
    (0..5).for_each(|slot| send(&mut sim, slot));
    assert_eq!(in_chest(&sim, p, 0), Some((Item::Stick, 20)));
    assert_eq!([2, 3].map(|i| in_chest(&sim, p, i)), [Some((Item::Hatchet, 1)); 2]);
    // Sticks, rocks and hatchets weigh 3.96.
    assert_eq!((in_chest(&sim, p, 4), sim.inventory.count(PLANKS)), (Some((PLANKS, 6)), 44));
    assert!(sim.chests[&p].items.weight() <= CHEST_HOLDS);
    // Nor by swapping, but that's fine for something lighter.
    sim.with_chest(|sim| sim.inventory.swap(4, CHEST_FROM));
    assert_eq!(in_chest(&sim, p, 0), Some((Item::Stick, 20)));
    sim.inventory.add(Item::Salt, 3);
    sim.with_chest(|sim| sim.inventory.swap(0, CHEST_FROM));
    assert_eq!((in_chest(&sim, p, 0), sim.inventory.slots()[0]), (Some((Item::Salt, 3)), Some((Item::Stick, 20))));
    // Back out, and then it's forgotten.
    (0..5).for_each(|i| send(&mut sim, CHEST_FROM + i));
    assert_eq!((sim.chests.len(), sim.inventory.count(PLANKS), sim.inventory.count(Item::Hatchet)), (0, 50, 2));
}

#[test]
fn the_cursor_moves_things_in_and_out() {
    let (mut sim, p) = opened();
    sim.inventory.add(Item::Stick, 9);
    sim.with_chest(|sim| {
        let inventory = &mut sim.inventory;
        inventory.lift(0, false);
        assert!(inventory.can_spread(CHEST_FROM + 1, 2));
        inventory.spread(&[CHEST_FROM, CHEST_FROM + 1, 3], false);
    });
    assert_eq!([0, 1].map(|i| in_chest(&sim, p, i)), [Some((Item::Stick, 3)); 2]);
    sim.with_chest(|sim| {
        sim.inventory.lift(CHEST_FROM, true);
        sim.inventory.put_down(CHEST_FROM + 2, true);
        assert_eq!(sim.inventory.on_cursor(), Some((Item::Stick, 1)));
        sim.inventory.gather();
    });
    assert_eq!((sim.inventory.on_cursor(), sim.chests.len()), (Some((Item::Stick, 9)), 0));
    // The cursor takes only as many out of itself as fit.
    sim.clear_cursor();
    sim.inventory.add(PLANKS, 30);
    sim.with_chest(|sim| {
        sim.inventory.lift(1, false);
        sim.inventory.put_down(CHEST_FROM + 29, false);
        assert!(!sim.inventory.can_spread(CHEST_FROM, 0));
    });
    assert_eq!((in_chest(&sim, p, 29), sim.inventory.on_cursor()), (Some((PLANKS, 10)), Some((PLANKS, 20))));
    // Only clothes are worn.
    sim.with_chest(|sim| sim.inventory.swap(CHEST_FROM + 29, OFF_HAND + 1));
    assert_eq!(in_chest(&sim, p, 29), Some((PLANKS, 10)));
    sim.with_chest(|sim| sim.throw_from(CHEST_FROM + 29, false));
    assert_eq!((in_chest(&sim, p, 29), sim.drops.len()), (Some((PLANKS, 9)), 1));
}

#[test]
fn a_chest_keeps_what_is_in_it_as_it_was() {
    let (mut sim, p) = opened();
    sim.inventory.add(Item::Hatchet, 1);
    sim.inventory.wear(Item::Hatchet, 7);
    sim.inventory.add(BERRIES, 10);
    sim.inventory.spoil(15.0, 500.0);
    sim.inventory.add(LIT_TORCH, 2);
    let (worn, rot) = (sim.inventory.condition_in(0), sim.inventory.rot(BERRIES));
    assert!(rot > 0.1);
    (0..3).for_each(|slot| send(&mut sim, slot));
    // It goes out.
    assert_eq!(in_chest(&sim, p, 2), Some((TORCH, 2)));
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    let items = &sim.chests[&p].items;
    assert_eq!((items.condition_in(0), items.slots()[1]), (worn, Some((BERRIES, 10))));
    assert!((items.rot(BERRIES) - rot).abs() < 0.01);
    sim.open_chest = Some(OpenChest::At(p));
    (0..3).for_each(|i| send(&mut sim, CHEST_FROM + i));
    assert_eq!((sim.inventory.condition_in(0), sim.chests.len()), (worn, 0));
    assert!((sim.inventory.rot(BERRIES) - rot).abs() < 0.01);
}

#[test]
fn a_chest_has_to_be_emptied_to_be_taken() {
    let (mut sim, p) = opened();
    sim.inventory.add(Item::Stick, 5);
    send(&mut sim, 0);
    let dig = |sim: &mut Sim| (0..100).for_each(|_| sim.tick(&Input { dig: true, ..Default::default() }));
    dig(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Chest));
    send(&mut sim, CHEST_FROM);
    dig(&mut sim);
    assert_eq!((sim.world.at(p), sim.open_chest), (Some(Block::Air), None));
}

#[test]
fn a_chest_closes_out_of_reach() {
    let (mut sim, _) = opened();
    sim.player.pos.x += 20.0;
    sim.tick(&Input::default());
    assert_eq!(sim.open_chest, None);
    // And then a shift click is for the hotbar again.
    sim.inventory.add(Item::Stick, 5);
    send(&mut sim, 0);
    assert_eq!(sim.inventory.slots()[HOTBAR], Some((Item::Stick, 5)));
}
