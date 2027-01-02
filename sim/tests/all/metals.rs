//! Tools of metal.

use crate::common;
use glam::IVec3;
use taiga_sim::{Block, Input, Inventory, Item, Metal, RECIPES, Sim, Tool};

const DIG: Input = Input {
    dig: true,
    walk: glam::Vec2::ZERO,
    jump: false,
    run: false,
    crouch: false,
    hop: false,
    use_held: false,
    flies: 0.0,
};

/// On flat stone, with room around.
fn start() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.tick(&Input::default());
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 6, -3..6, Block::Stone);
    (sim, feet)
}

#[test]
fn there_is_everything_but_steel_ore_and_nuggets() {
    for metal in Metal::ALL {
        let found = metal != Metal::Steel;
        assert_eq!(metal.ore().is_some_and(Block::is_ore), found);
        assert_eq!(Item::metals().any(|i| i == Item::Nugget(metal)), found);
    }
    // Nuggets, ingots, tools, armor and shields.
    assert_eq!(Item::metals().count(), 4 + 5 + Metal::ALL.len() * Tool::ALL.len() + 5 + 5);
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
    let ingots = [3, 3, 1, 2, 1, 1, 2, 1, 2];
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
        let left = u32::from(!matches!(tool, Tool::Shovel | Tool::Spear | Tool::Knife | Tool::ClimbingPick));
        assert_eq!((inventory.count(item), inventory.count(ingot)), (0, left), "{item:?}");
    }
}

#[test]
fn spears_can_be_thrown_and_fetched() {
    let spear = Item::Tool(Tool::Spear, Metal::Iron);
    let (mut sim, _) = start();
    sim.entities.me.inventory.add(spear, 1);
    for _ in 0..30 {
        sim.tick(&DIG);
    }
    sim.tick(&Input::default());
    assert!(
        sim.entities.drops[0].item() == spear
            && sim.entities.drops[0].flying
            && sim.entities.me.inventory.count(spear) == 0
    );
    for _ in 0..180 {
        sim.tick(&Input::default());
    }
    sim.entities.me.player.pos = sim.entities.drops[0].pos;
    sim.tick(&Input::default());
    assert_eq!(sim.entities.me.inventory.count(spear), 1);
}

#[test]
fn are_saved() {
    let (mut sim, feet) = start();
    for item in Item::metals().take(20) {
        sim.entities.me.inventory.add(item, 1);
    }
    sim.world.set(feet + IVec3::X * 2, Block::MysteryOre);
    let mut loaded = common::load(&sim.save(), 2).expect("it was just saved");
    assert_eq!(loaded.entities.me.inventory.slots(), sim.entities.me.inventory.slots());
    loaded.world.prepare(feet.x + 2, feet.z);
    assert_eq!(loaded.world.at(feet + IVec3::X * 2), Some(Block::MysteryOre));
}
