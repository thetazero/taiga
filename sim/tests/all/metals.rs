//! Tools of metal.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, Input, Inventory, Item, Metal, OFF_HAND, RECIPES, Sim, Tool};

const DIG: Input =
    Input { dig: true, walk: glam::Vec2::ZERO, jump: false, run: false, crouch: false, use_held: false, flies: 0.0 };

/// On flat stone, with room around.
fn start() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.tick(&Input::default());
    let feet = sim.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 6, -3..6, Block::Stone);
    (sim, feet)
}

/// Seconds to dig what's in front with something in hand.
fn time_to_dig(block: Block, with: Option<Item>) -> f32 {
    let (mut sim, feet) = start();
    let p = feet + IVec3::new(0, 1, -2);
    sim.world.set(p, block);
    if let Some(item) = with {
        sim.inventory.add(item, 1);
    }
    for tick in 0..60 * 40 {
        if sim.world.at(p) != Some(block) {
            return tick as f32 / 60.0;
        }
        sim.tick(&DIG);
    }
    panic!("{block:?} can't be dug with {with:?}");
}

/// How much health a hit takes, with something in hand, from this far.
fn hit(with: Item, distance: f32) -> f32 {
    let (mut sim, feet) = start();
    sim.inventory.add(with, 1);
    let mut bear = Animal::at(Kind::Bear, feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5 - distance));
    let health = bear.health;
    bear.asleep = true;
    sim.animals.all.push(bear);
    sim.player.pitch = -0.3;
    sim.tick(&DIG);
    sim.tick(&Input::default());
    health - sim.animals.all[0].health
}

#[test]
fn there_is_everything_but_steel_ore_and_nuggets() {
    for metal in Metal::ALL {
        let found = metal != Metal::Steel;
        assert_eq!(metal.ore().is_some_and(Block::is_ore), found);
        assert_eq!(Item::metals().any(|i| i == Item::Nugget(metal)), found);
    }
    assert_eq!(Item::metals().count(), 4 + 5 + 35 + 5);
    for item in Item::metals() {
        assert_eq!(Item::named(item.name()), Some(item));
        assert!(item.weight() > 0.0 && item.fuel().is_none());
    }
    for name in ["??? ore", "??? nugget", "??? ingot", "??? sword", "copper axe"] {
        assert!(Item::named(name).is_some(), "{name}");
    }
}

#[test]
fn tools_take_sticks_and_ingots() {
    let ingots = [3, 3, 1, 2, 1, 1, 2];
    for metal in Metal::ALL {
        for (tool, ingots) in Tool::ALL.into_iter().zip(ingots) {
            let made = Item::Tool(tool, metal);
            let recipe = RECIPES.iter().find(|r| r.makes == (made, 1)).expect("it can be made");
            let mut inventory = Inventory::default();
            inventory.add(Item::Stick, 3);
            inventory.add(Item::Ingot(metal), ingots - 1);
            assert!(!inventory.can_craft(recipe));
            inventory.add(Item::Ingot(metal), 1);
            assert!(inventory.craft(recipe) && inventory.count(made) == 1 && inventory.count(Item::Ingot(metal)) == 0);
        }
    }
}

#[test]
fn tools_that_wear_out_may_leave_an_ingot() {
    let ingot = Item::Ingot(Metal::Copper);
    for tool in Tool::ALL {
        let item = Item::Tool(tool, Metal::Copper);
        let mut inventory = Inventory::default();
        inventory.add(item, 1);
        inventory.wear(item, item.durability().unwrap() - 1);
        assert_eq!((inventory.count(item), inventory.count(ingot)), (1, 0));
        inventory.wear(item, 1);
        let left = u32::from(!matches!(tool, Tool::Shovel | Tool::Spear | Tool::Knife));
        assert_eq!((inventory.count(item), inventory.count(ingot)), (0, left), "{item:?}");
    }
}

#[test]
fn metal_digs_faster_than_stone_but_only_what_it_is_for() {
    let stone = time_to_dig(Block::Stone, Some(Item::Pick));
    assert!(time_to_dig(Block::Stone, Some(Item::Tool(Tool::Pick, Metal::Copper))) < stone);
    // But those of stone do for everything.
    for ore in Metal::ALL.into_iter().filter_map(Metal::ore) {
        assert_eq!(time_to_dig(ore, Some(Item::Pick)), stone, "{ore:?}");
    }
    let axe = Item::Tool(Tool::Axe, Metal::Copper);
    assert!(time_to_dig(Block::SpruceLog, Some(axe)) < time_to_dig(Block::SpruceLog, Some(Item::Hatchet)));
    let sword = Item::Tool(Tool::Sword, Metal::Mystery);
    assert_eq!(time_to_dig(Block::Dirt, Some(sword)), time_to_dig(Block::Dirt, None));
}

#[test]
fn metal_hurts_more_than_stone_and_spears_reach_farther() {
    assert!(hit(Item::Tool(Tool::Spear, Metal::Copper), 2.0) > hit(Item::Spear, 2.0));
    let reach = |item| (20..60).map(|i| i as f32 / 10.0).take_while(|&d| hit(item, d) > 5.0).last().unwrap_or(0.0);
    let (spear, sword) = (Item::Tool(Tool::Spear, Metal::Copper), Item::Tool(Tool::Sword, Metal::Copper));
    assert!(reach(spear) > reach(sword) + 0.5 && reach(spear) == reach(Item::Spear));
}

#[test]
fn a_knife_in_each_hand_hits_with_both_and_wears_both() {
    let (mut sim, feet) = start();
    for uses in [1, 2] {
        sim.inventory.add(Item::Knife, 1);
        sim.inventory.set_worn_in(0, uses);
        sim.inventory.swap_hands();
    }
    let (held, other) = (sim.inventory.selected(), OFF_HAND);
    let before = [held, other].map(|slot| sim.inventory.condition_in(slot).unwrap());
    let mut bear = Animal::at(Kind::Bear, feet.as_vec3() + Vec3::new(0.5, 0.0, -1.5));
    let health = bear.health;
    bear.asleep = true;
    sim.animals.all.push(bear);
    sim.player.pitch = -0.3;
    sim.tick(&DIG);
    sim.tick(&Input::default());
    assert!(sim.hands.off_hand_swing(1.0) > 0.0);
    assert!(health - sim.animals.all[0].health > hit(Item::Knife, 2.0));
    for (slot, before) in [held, other].into_iter().zip(before) {
        let worn = before - sim.inventory.condition_in(slot).unwrap();
        assert!((worn - 1.0 / 200.0).abs() < 1e-4, "{slot}: {worn}");
    }
}

#[test]
fn spears_can_be_thrown_and_fetched() {
    let spear = Item::Tool(Tool::Spear, Metal::Iron);
    let (mut sim, _) = start();
    sim.inventory.add(spear, 1);
    for _ in 0..30 {
        sim.tick(&DIG);
    }
    sim.tick(&Input::default());
    assert!(sim.drops[0].item == spear && sim.drops[0].flying && sim.inventory.count(spear) == 0);
    for _ in 0..180 {
        sim.tick(&Input::default());
    }
    sim.player.pos = sim.drops[0].pos;
    sim.tick(&Input::default());
    assert_eq!(sim.inventory.count(spear), 1);
}

#[test]
fn are_saved() {
    let (mut sim, feet) = start();
    for item in Item::metals().take(20) {
        sim.inventory.add(item, 1);
    }
    sim.world.set(feet + IVec3::X * 2, Block::MysteryOre);
    let mut loaded = common::load(&sim.save(), 2).expect("it was just saved");
    assert_eq!(loaded.inventory.slots(), sim.inventory.slots());
    loaded.world.prepare(feet.x + 2, feet.z);
    assert_eq!(loaded.world.at(feet + IVec3::X * 2), Some(Block::MysteryOre));
}
