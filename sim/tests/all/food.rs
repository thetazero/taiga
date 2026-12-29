//! Food going bad, and keeping it from that.

use crate::common::{self, BERRIES, fetch};
use glam::{IVec3, Vec3};
use taiga_sim::climate::{SPRING, WINTER};
use taiga_sim::food::{CRATE_HOLDS, HANDFUL, RACK_HOLDS};
use taiga_sim::{Block, Cure, DAY, Input, Inventory, Item, Meat, Piece, Sim};

const RAW_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Raw);
const ROAST_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Roast);
const SMOKED_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Smoked);
const DRIED_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Dried);
const SALTED_MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Salted);

const FOOD: [Item; 6] = [BERRIES, Item::Mushroom, RAW_MEAT, ROAST_MEAT, Item::Dough, Item::Flour];
const CRATE: IVec3 = IVec3::new(2, 0, 1);

/// In a closed room with a crate in it.
fn room(time: f64) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = time;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-1..=3).flat_map(|x| (-1..=2).flat_map(move |y| (-1..=3).map(move |z| (x, y, z)))) {
        let inside = (0..3).contains(&x) && (0..2).contains(&y) && (0..3).contains(&z);
        sim.world.set(feet + IVec3::new(x, y, z), if inside { Block::Air } else { Block::SpruceLog });
    }
    sim.world.set(feet + CRATE, Block::Crate);
    (sim, feet)
}

fn wait(sim: &mut Sim, days: f64, fire: Option<IVec3>) {
    for _ in 0..(days * DAY * 60.0) as u32 {
        sim.vitals = Default::default();
        if let Some(fire) = fire {
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 900.0);
        }
        sim.tick(&Input::default());
    }
}

/// Click on the crate with a slot in hand.
fn click(sim: &mut Sim, feet: IVec3, slot: usize) {
    press(sim, feet, slot, 6);
}

/// The same, holding the button for a number of ticks.
fn press(sim: &mut Sim, feet: IVec3, slot: usize, ticks: u32) {
    sim.inventory.select(slot);
    sim.player.look_at((feet + CRATE).as_vec3() + 0.5);
    for _ in 0..ticks {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

/// Let what's carried go bad where it's warm.
fn spoil(inventory: &mut Inventory, days: f64) {
    inventory.spoil(15.0, (days * DAY) as f32);
}

#[test]
fn all_food_goes_bad_where_it_is_warm() {
    let mut inventory = Inventory::default();
    for item in FOOD {
        inventory.add(item, 5);
    }
    inventory.spoil(-1.0, 100.0 * DAY as f32);
    assert!(FOOD.iter().all(|&i| inventory.rot(i) == 0.0), "it keeps while it's frozen: {inventory:?}");
    spoil(&mut inventory, 0.4);
    assert!(FOOD.iter().all(|&i| inventory.count(i) == 5 && inventory.rot(i) > 0.02), "{inventory:?}");
    spoil(&mut inventory, 8.0);
    assert!(FOOD.iter().all(|&i| inventory.count(i) == 0), "{inventory:?}");
    assert_eq!(inventory.count(Item::Rotten), 30);
}

#[test]
fn flatbread_keeps_all_winter() {
    let mut inventory = Inventory::default();
    for item in [Item::Flatbread, ROAST_MEAT, BERRIES] {
        inventory.add(item, 5);
    }
    // In a house that's warmer than it has to be.
    inventory.spoil(20.0, (SPRING - WINTER) as f32);
    assert_eq!([Item::Flatbread, ROAST_MEAT, BERRIES].map(|i| inventory.count(i)), [5, 0, 0]);
}

#[test]
fn smoked_meat_keeps_much_longer() {
    let mut inventory = Inventory::default();
    inventory.add(RAW_MEAT, 5);
    inventory.add(SMOKED_MEAT, 5);
    spoil(&mut inventory, 2.0);
    assert_eq!([RAW_MEAT, SMOKED_MEAT].map(|i| inventory.count(i)), [0, 5]);
}

#[test]
fn an_unheated_shed_keeps_food_in_winter_and_a_warm_house_does_not() {
    for (warm, rotten) in [(false, 0), (true, 8)] {
        let (mut sim, feet) = room(WINTER + DAY);
        sim.inventory.add(RAW_MEAT, 8);
        click(&mut sim, feet, 0);
        assert_eq!((sim.inventory.count(RAW_MEAT), sim.crates[&(feet + CRATE)].pile.count()), (0, 8));
        // In the warm one, it's all rotten after a third of this.
        let end = sim.time + DAY;
        while sim.time < end && sim.crates[&(feet + CRATE)].pile.rotten() < 8 {
            wait(&mut sim, 0.05, warm.then_some(feet + IVec3::new(0, 0, 2)));
        }
        assert_eq!(sim.crates[&(feet + CRATE)].pile.rotten(), rotten);
        // What's taken ends up in the empty hand, and doesn't go back in while the button is held.
        press(&mut sim, feet, 0, 60);
        assert_eq!(sim.inventory.held(), Some(if warm { Item::Rotten } else { RAW_MEAT }));
        assert_eq!((sim.inventory.count(RAW_MEAT), sim.inventory.count(Item::Rotten)), (8 - rotten, rotten));
        assert!(sim.crates.is_empty());
    }
}

#[test]
fn a_crate_holds_one_kind_and_only_so_much() {
    let (mut sim, feet) = room(DAY / 2.0);
    let full = (CRATE_HOLDS / BERRIES.weight()).round() as u32;
    sim.inventory.add(BERRIES, full + 5);
    sim.inventory.add(Item::Grain, 3);
    sim.player.look_at((feet + CRATE).as_vec3() + 0.5);
    assert_eq!(sim.stored_in_reach(), None);
    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.count(BERRIES), 5);
    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.count(BERRIES), 5);
    // It's seen by looking at it.
    let (block, stored) = sim.stored_in_reach().unwrap();
    assert_eq!((block, stored.item, stored.pile.count()), (Block::Crate, BERRIES, full));
    sim.player.yaw += std::f32::consts::PI;
    assert_eq!(sim.stored_in_reach(), None);
    // A click takes a handful.
    click(&mut sim, feet, 1);
    assert_eq!((sim.inventory.count(BERRIES), sim.crates[&(feet + CRATE)].pile.count()), (5 + HANDFUL, full - HANDFUL));
    // It has to be emptied to be taken.
    let dig = |sim: &mut Sim| (0..90).for_each(|_| sim.tick(&Input { dig: true, ..Default::default() }));
    dig(&mut sim);
    assert_eq!((sim.world.at(feet + CRATE), sim.hands.needs), (Some(Block::Crate), None));
    press(&mut sim, feet, 1, 600);
    assert_eq!((sim.inventory.count(BERRIES), sim.inventory.count(Item::Grain)), (full + 5, 3));
    assert!(sim.crates.is_empty());
    dig(&mut sim);
    assert_eq!(sim.world.at(feet + CRATE), Some(Block::Air));
    fetch(&mut sim);
    assert_eq!((sim.inventory.count(Item::Grain), sim.inventory.count(Item::Block(Block::Crate))), (3, 1));
    assert!(sim.crates.is_empty());
}

#[test]
fn the_oldest_is_eaten_first_and_goes_bad_first() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Mushroom, 2);
    spoil(&mut inventory, 0.2);
    let old = inventory.rot(Item::Mushroom);
    assert!(old > 0.05, "{old}");
    inventory.add(Item::Mushroom, 3);
    assert_eq!(inventory.rot(Item::Mushroom), old);
    inventory.take(Item::Mushroom, 2);
    assert_eq!(inventory.rot(Item::Mushroom), 0.0);
}

#[test]
fn saving_keeps_how_old_food_is() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(Item::Mushroom, 2);
    sim.inventory.add(BERRIES, 9);
    click(&mut sim, feet, 1);
    wait(&mut sim, 0.2, None);
    assert!(sim.inventory.rot(Item::Mushroom) > 0.05, "it goes bad while it's carried");
    sim.inventory.add(Item::Mushroom, 3);
    let mut loaded = common::load(&sim.save(), 2).unwrap();
    assert_eq!(loaded.crates, sim.crates);
    assert_eq!(loaded.inventory.rot(Item::Mushroom), sim.inventory.rot(Item::Mushroom));
    loaded.inventory.take(Item::Mushroom, 2);
    assert_eq!((loaded.inventory.rot(Item::Mushroom), loaded.inventory.count(Item::Mushroom)), (0.0, 3));
}

#[test]
fn rock_salt_is_dug_for_salt_which_is_used_with_the_button_held() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(Item::Pick, 1);
    sim.world.set(feet + CRATE, Block::RockSalt);
    sim.player.look_at((feet + CRATE).as_vec3() + 0.5);
    for _ in 0..120 {
        if sim.world.at(feet + CRATE) == Some(Block::RockSalt) {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
    }
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(Item::Salt), 2);
    sim.inventory.add(RAW_MEAT, 3);
    press(&mut sim, feet, 1, 60);
    assert_eq!([Item::Salt, RAW_MEAT, SALTED_MEAT].map(|i| sim.inventory.count(i)), [0, 1, 2]);
}

#[test]
fn meat_is_smoked_in_a_smoky_room_dries_far_away_and_is_roasted_with_the_button_held() {
    let (mut sim, feet) = room(DAY);
    sim.world.set(feet + CRATE, Block::Rack);
    let fire = Some(feet + IVec3::new(0, 0, 2));
    sim.inventory.add(RAW_MEAT, 5);
    click(&mut sim, feet, 0);
    wait(&mut sim, 0.1, fire);
    let smoked = |sim: &Sim| sim.crates[&(feet + CRATE)].smoked;
    assert!((0.2..0.9).contains(&smoked(&sim)), "{}", smoked(&sim));
    let loaded = common::load(&sim.save(), 2).expect("it loads");
    assert_eq!(loaded.crates, sim.crates);

    // Far away, what's nearly dry gets there.
    let away = feet + IVec3::X * 500;
    let mut nearly = sim.crates[&(feet + CRATE)].clone();
    nearly.dried = 0.95;
    sim.crates.insert(away, nearly);

    // More of it sets it back, but only so much fits.
    let before = smoked(&sim);
    sim.inventory.add(RAW_MEAT, RACK_HOLDS - 5 + 3);
    click(&mut sim, feet, 0);
    assert!(sim.inventory.count(RAW_MEAT) == 3 && sim.inventory.take(RAW_MEAT, 3));
    assert!(smoked(&sim) < before * 0.6);

    wait(&mut sim, 0.25, fire);
    assert_eq!(sim.crates[&(feet + CRATE)].item, SMOKED_MEAT);
    assert_eq!((sim.world.at(away), sim.crates[&away].item), (None, DRIED_MEAT));

    // The rack gives it back, of which some has gone bad by the fire.
    sim.inventory.select(5);
    for _ in 0..90 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    fetch(&mut sim);
    let count = |sim: &Sim, item| sim.inventory.count(item);
    assert_eq!(count(&sim, SMOKED_MEAT) + count(&sim, Item::Rotten), RACK_HOLDS);
    assert_eq!(count(&sim, Item::Block(Block::Rack)), 1);
    assert!(!sim.crates.contains_key(&(feet + CRATE)));

    sim.inventory.add(RAW_MEAT, 3);
    common::hold(&mut sim, RAW_MEAT);
    look_at(&mut sim, feet + IVec3::new(0, 0, 2));
    for _ in 0..60 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!(count(&sim, ROAST_MEAT), 3);
}

#[test]
fn meat_is_told_apart_by_its_name() {
    for meat in Item::meats() {
        assert_eq!(Item::named(meat.name()), Some(meat));
    }
}

#[test]
fn smoke_rises_past_racks_outdoors_unless_something_is_in_the_way() {
    for (between, item) in
        [(Block::Air, Item::SmokedMushroom), (Block::Rack, Item::SmokedMushroom), (Block::Planks, Item::Mushroom)]
    {
        let (mut sim, feet) = room(WINTER + DAY);
        sim.inventory.add(Item::Mushroom, 5);
        click(&mut sim, feet, 0);
        let p = feet + CRATE;
        let stored = sim.crates.remove(&p).expect("there's something in it");
        let up = p + IVec3::Y * 6;
        for (y, block) in [(-3, Block::Planks), (-2, Block::LitCampfire), (-1, between), (0, Block::Rack)] {
            sim.world.set(up + IVec3::Y * y, block);
        }
        sim.crates.insert(up, stored);
        let end = sim.time + 0.4 * DAY;
        while sim.time < end && sim.crates[&up].item == Item::Mushroom {
            wait(&mut sim, 0.02, Some(up - IVec3::Y * 2));
        }
        assert_eq!(sim.crates[&up].item, item, "with {between:?} in between");
    }
}

#[test]
fn rawhide_makes_windows() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Rawhide, 1);
    inventory.add(Item::Block(Block::Planks), 2);
    let window = Item::Block(Block::Window);
    let recipe = taiga_sim::RECIPES.iter().find(|r| r.makes.0 == window).expect("there's one");
    assert!(inventory.craft(recipe));
    assert_eq!(inventory.count(window), 1);
}

fn look_at(sim: &mut Sim, p: IVec3) {
    sim.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
}

#[test]
fn berries_and_barley_are_picked_with_the_button_held_and_nothing_is_built_over_them() {
    let (mut sim, feet) = room(DAY / 2.0);
    let [p, barley @ ..] = [0, 1, 2].map(|x| feet + IVec3::new(x, 0, 2));
    sim.world.set(feet + CRATE, Block::Air);
    sim.world.set(p, Block::RipeBlueberryBush);
    for p in barley {
        sim.world.set(p, Block::RipeBarley);
    }
    sim.inventory.add(Item::Block(Block::Dirt), 5);
    look_at(&mut sim, p);
    for _ in 0..30 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!((sim.world.at(p), sim.inventory.count(BERRIES)), (Some(Block::BlueberryBush), 3));
    for p in barley {
        look_at(&mut sim, p);
        for _ in 0..20 {
            sim.tick(&Input { use_held: true, ..Default::default() });
        }
    }
    let count = |item| sim.inventory.count(item);
    assert_eq!((count(Item::Grain), count(Item::Block(Block::Dirt))), (6, 5));
    // Nor does the next click.
    look_at(&mut sim, p);
    sim.tick(&Input::default());
    sim.tick(&Input { use_held: true, ..Default::default() });
    let dirt = sim.inventory.count(Item::Block(Block::Dirt));
    assert_eq!((sim.world.at(p), dirt), (Some(Block::BlueberryBush), 5));
}
