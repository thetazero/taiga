use crate::common::{self, BERRIES};
use taiga_sim::{Block, HOTBAR, Inventory, Item, Need, OFF_HAND, RECIPES, Recipe, SLOTS, TORCH};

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
    inventory.add(BERRIES, 1);
    assert_eq!((inventory.slots()[SLOTS - 1], inventory.slots()[0]), (Some((CLAY, 3)), Some((BERRIES, 1))));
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

#[test]
fn what_the_cursor_holds_is_never_lost() {
    let mut sim = common::new(1);
    sim.inventory.add(Item::Stick, 5);
    sim.inventory.add(BERRIES, 4);
    sim.inventory.lift(0, true);
    assert_eq!((sim.inventory.on_cursor(), sim.inventory.count(Item::Stick)), (Some((Item::Stick, 3)), 5));
    // Split stacks are saved, and what's on the cursor goes back.
    sim.inventory.put_down(20, true);
    let loaded = common::load(&sim.save(), 1).unwrap().inventory;
    assert_eq!((loaded.slots()[0], loaded.slots()[20]), (Some((Item::Stick, 4)), Some((Item::Stick, 1))));
    assert_eq!((loaded.on_cursor(), loaded.count(BERRIES)), (None, 4));
    sim.clear_cursor();
    assert_eq!((sim.inventory.on_cursor(), sim.inventory.slots()[0]), (None, Some((Item::Stick, 4))));

    // With no room, it's dropped, as worn as it was.
    sim.inventory.select(2);
    sim.inventory.add(Item::Hatchet, 1);
    sim.inventory.wear(Item::Hatchet, 45);
    sim.inventory.lift(2, false);
    sim.inventory.add(Item::Hatchet, SLOTS as u32 - 3);
    sim.clear_cursor();
    assert_eq!((sim.inventory.on_cursor(), sim.drops.len()), (None, 1));
    assert!(sim.inventory.take(Item::Hatchet, SLOTS as u32 - 3));
    for _ in 0..60 {
        sim.tick(&taiga_sim::Input::default());
    }
    assert_eq!(sim.inventory.condition(Item::Hatchet), Some(0.5));
}

#[test]
fn only_the_stack_is_thrown() {
    let mut sim = common::new(1);
    sim.inventory.add(Item::Stick, 8);
    sim.inventory.lift(0, true);
    sim.inventory.put_down(20, false);
    sim.throw_from(20, false);
    assert_eq!((sim.inventory.slots()[20], sim.inventory.slots()[0]), (Some((Item::Stick, 3)), Some((Item::Stick, 4))));
    sim.throw_from(20, true);
    assert_eq!((sim.inventory.slots()[20], sim.inventory.count(Item::Stick)), (None, 4));
    assert_eq!(sim.drops.iter().map(|d| d.batch.count).sum::<u32>(), 4);
}

#[test]
fn split_torches_keep_their_wear() {
    let mut inventory = Inventory::default();
    inventory.add(TORCH, 3);
    inventory.wear(TORCH, 200);
    inventory.lift(0, true);
    inventory.put_down(1, false);
    assert_eq!([0, 1].map(|i| inventory.condition_in(i)), [Some(1.0 - 200.0 / 240.0), Some(1.0)]);
    inventory.select(1);
    inventory.wear(TORCH, 100);
    // Together, they've burned for more than a whole one.
    inventory.lift(0, false);
    inventory.put_down(1, false);
    assert_eq!((inventory.slots()[1], inventory.condition_in(1)), (Some((TORCH, 2)), Some(0.75)));
}

#[test]
fn another_tool_takes_the_place_of_one_that_wore_out() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Hatchet, 2);
    inventory.swap(1, 25);
    inventory.wear(Item::Hatchet, 89);
    assert!(inventory.slots()[25].is_some());
    inventory.wear(Item::Hatchet, 1);
    assert_eq!((inventory.held(), inventory.condition_in(0)), (Some(Item::Hatchet), Some(1.0)));
    assert_eq!(inventory.slots()[25], None);
    inventory.wear(Item::Hatchet, 90);
    assert_eq!(inventory.held(), None);
}

#[test]
fn many_are_made_at_once() {
    let planks = RECIPES.iter().find(|r| r.makes.0 == Item::Block(Block::Planks)).unwrap();
    let mut inventory = Inventory::default();
    let (log, needed) = (planks.needs[0].0.items()[0], planks.needs[0].1);
    inventory.add(log, needed * 5);
    inventory.craft_all(planks);
    assert_eq!((inventory.count(log), inventory.count(planks.makes.0)), (0, planks.makes.1 * 5));
    // Tools don't stack, so that's as many as there's room for, and none are dropped.
    let spear = RECIPES.iter().find(|r| r.makes.0 == Item::Spear).unwrap();
    for (need, count) in spear.needs {
        inventory.add(need.items()[0], count * 100);
    }
    inventory.craft_all(spear);
    assert_eq!(inventory.slots()[..SLOTS].iter().filter(|s| s.is_none()).count(), 0);
    assert_eq!(inventory.count_for(&spear.needs[0].0), (100 - inventory.count(Item::Spear)) * spear.needs[0].1);
}

#[test]
fn what_is_looked_at_is_taken_in_hand() {
    let mut sim = common::new(2);
    sim.player.pitch = -1.5;
    let pos = sim.target().unwrap().pos;
    let planks = Item::Block(Block::Planks);
    sim.world.set(pos, Block::Planks);
    let pos = sim.target().unwrap().pos;
    sim.world.set(pos, Block::Planks);
    sim.inventory.add(Item::Stick, 1);
    // There are none.
    sim.pick_block();
    assert_eq!(sim.inventory.held(), Some(Item::Stick));
    sim.inventory.add(planks, 3);
    sim.inventory.swap(1, 25);
    sim.pick_block();
    assert_eq!((sim.inventory.held(), sim.inventory.selected()), (Some(planks), 1));
    assert_eq!(sim.inventory.slots()[0], Some((Item::Stick, 1)));
    // From a full hotbar, it trades places.
    sim.inventory.swap(1, 25);
    sim.inventory.add(Item::Hatchet, HOTBAR as u32 - 1);
    sim.inventory.select(3);
    sim.pick_block();
    assert_eq!((sim.inventory.held(), sim.inventory.selected()), (Some(planks), 3));
}

/// Logs of different trees count together, as do their planks, and thick ones are no thin ones.
#[test]
fn kinds_that_do_for_each_other_are_mixed() {
    let mut mixed = 0;
    for recipe in RECIPES {
        for (need, _) in recipe.needs.iter().filter(|n| matches!(n.0, Need::Any(_))) {
            let needs: &'static [_] = Box::leak(Box::new([(*need, 4)]));
            let recipe = Recipe { needs, ..*recipe };
            let mut inventory = Inventory::default();
            let &[first, second, ..] = need.items() else { panic!("{need:?} is only one kind") };
            inventory.add(first, 2);
            inventory.add(second, 1);
            assert!(!inventory.can_craft(&recipe) && !inventory.craft(&recipe));
            assert_eq!((inventory.count_for(need), inventory.count(recipe.makes.0)), (3, 0));
            inventory.add(second, 2);
            assert!(inventory.craft(&recipe));
            assert_eq!((inventory.count_for(need), inventory.count(recipe.makes.0)), (1, recipe.makes.1));
            mixed += 1;
        }
    }
    assert!(mixed > 0);
}

#[test]
fn any_log_is_every_log_of_its_thickness_and_any_planks_are_all_planks() {
    for recipe in RECIPES {
        for (need, _) in recipe.needs.iter().filter(|n| matches!(n.0, Need::Any(_))) {
            let Item::Block(first) = need.items()[0] else { panic!("{need:?}") };
            let kind = |b: Block| (b.is_log(), b.is_thin_log(), b.is_planks());
            let alike = |b: &Block| b.upright() == *b && kind(*b) == kind(first);
            let all = Block::ALL.iter().filter(|b| alike(b));
            assert!(all.clone().all(|&b| need.items().contains(&Item::Block(b))), "{need:?}");
            assert_eq!(all.count(), need.items().len(), "{need:?}");
        }
    }
}
