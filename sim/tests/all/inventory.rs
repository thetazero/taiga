use crate::common;
use taiga_sim::{Block, HOTBAR, Inventory, Item, OFF_HAND, SLOTS};

const CLAY: Item = Item::Block(Block::Clay);

#[test]
fn slots_stay_put() {
    let mut inventory = Inventory::default();
    for item in [Item::Stick, Item::Rock, CLAY] {
        inventory.add(item, 2);
    }
    inventory.select(1);
    assert!(inventory.take(Item::Stick, 2) && !inventory.take(Item::Rock, 3));
    assert_eq!(inventory.slots()[..3], [None, Some((Item::Rock, 2)), Some((CLAY, 2))]);
    assert_eq!(inventory.held(), Some(Item::Rock));

    // The hand stays where it is, too.
    assert!(inventory.take(Item::Rock, 2));
    assert_eq!((inventory.selected(), inventory.held()), (1, None));

    // More of something goes where it was moved to; something new goes to the first empty slot.
    inventory.swap(2, SLOTS - 1);
    inventory.add(CLAY, 1);
    inventory.add(Item::Berries, 1);
    assert_eq!((inventory.slots()[SLOTS - 1], inventory.slots()[0]), (Some((CLAY, 3)), Some((Item::Berries, 1))));
}

#[test]
fn the_hotbar_is_what_can_be_held() {
    let mut inventory = Inventory::default();
    inventory.scroll(-1);
    assert_eq!(inventory.selected(), HOTBAR - 1);
    inventory.select(HOTBAR);
    assert_eq!(inventory.selected(), HOTBAR - 1);
    inventory.scroll(1);
    assert_eq!(inventory.selected(), 0);
}

#[test]
fn saving_keeps_slots() {
    let mut sim = common::new(1);
    sim.inventory.add(Item::Stick, 3);
    sim.inventory.add(CLAY, 200);
    sim.inventory.swap(0, 25);
    sim.inventory.swap(1, 9);
    sim.inventory.select(9);
    let save = sim.save();
    let loaded = common::load(&save, 1).unwrap().inventory;
    assert_eq!(loaded.slots(), sim.inventory.slots());
    assert_eq!(loaded.held(), Some(CLAY));

    for wrong in ["slot 41 3 stick", "slot 9 3 stick", "slot 1 0 stick", "slot 1 3 clay", "slot 1 2 hatchet"] {
        assert!(common::load(&save.replace("slot 25 3 stick", wrong), 1).is_err(), "{wrong}");
    }
}

#[test]
fn things_are_sent_to_and_from_the_hotbar() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Stick, 2);
    inventory.add(Item::Rock, 3);
    inventory.send_across(0);
    assert_eq!((inventory.slots()[0], inventory.slots()[HOTBAR]), (None, Some((Item::Stick, 2))));
    inventory.send_across(1);
    assert_eq!(inventory.slots()[HOTBAR + 1], Some((Item::Rock, 3)));
    inventory.send_across(HOTBAR + 1);
    assert_eq!((inventory.slots()[0], inventory.slots()[HOTBAR + 1]), (Some((Item::Rock, 3)), None));
    // From the off-hand too.
    inventory.swap(0, OFF_HAND);
    inventory.send_across(OFF_HAND);
    assert_eq!((inventory.slots()[0], inventory.off_hand()), (Some((Item::Rock, 3)), None));

    // In a full hotbar, it takes the place of what's in hand.
    let blocks = [Block::Clay, Block::Dirt, Block::Stone, Block::Grass, Block::Mud, Block::Planks, Block::Moss];
    let more = blocks.map(Item::Block).into_iter().chain(Item::meats());
    for item in more.take(HOTBAR - 1) {
        inventory.add(item, 1);
    }
    inventory.select(3);
    let held = inventory.slots()[3];
    assert!(held.is_some() && inventory.slots()[..HOTBAR].iter().all(Option::is_some));
    inventory.send_across(HOTBAR);
    assert_eq!((inventory.slots()[3], inventory.slots()[HOTBAR]), (Some((Item::Stick, 2)), held));
}

#[test]
fn tools_do_not_stack() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Hatchet, 2);
    inventory.add(Item::Stick, 2);
    assert_eq!(inventory.slots()[..2], [Some((Item::Hatchet, 1)); 2]);
    // The one in hand is used, and its wear goes where it goes.
    inventory.select(1);
    inventory.wear(Item::Hatchet, 45);
    inventory.swap(1, 20);
    assert_eq!([0, 2, 20].map(|i| inventory.condition_in(i)), [Some(1.0), None, Some(0.5)]);
    assert!(inventory.take(Item::Hatchet, 2) && inventory.count(Item::Hatchet) == 0);

    let mut sim = common::new(1);
    sim.inventory.add(Item::Hatchet, 3);
    sim.inventory.select(2);
    sim.inventory.wear(Item::Hatchet, 45);
    let loaded = common::load(&sim.save(), 1).unwrap().inventory;
    assert_eq!([0, 1, 2].map(|i| loaded.condition_in(i)), [Some(1.0), Some(1.0), Some(0.5)]);
    // One thrown is the one in hand, even if all are meant.
    sim.throw(true);
    assert_eq!((sim.inventory.count(Item::Hatchet), sim.inventory.held(), sim.drops.len()), (2, None, 1));
}
