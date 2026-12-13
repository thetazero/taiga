//! Food going bad, and keeping it from that.

use crate::common::{self, BERRIES, DRIED_BERRIES, fetch};
use glam::{IVec3, Vec3};
use taiga_sim::climate::{SPRING, WINTER};
use taiga_sim::food::{CRATE_HOLDS, HANDFUL, RACK_HOLDS};
use taiga_sim::{Block, Cure, DAY, Input, Inventory, Item, Meat, Sim};

const RAW_MEAT: Item = Item::Meat(Meat::Game, Cure::Raw);
const ROAST_MEAT: Item = Item::Meat(Meat::Game, Cure::Roast);
const SMOKED_MEAT: Item = Item::Meat(Meat::Game, Cure::Smoked);
const DRIED_MEAT: Item = Item::Meat(Meat::Game, Cure::Dried);
const SALTED_MEAT: Item = Item::Meat(Meat::Game, Cure::Salted);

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
    let to: Vec3 = ((feet + CRATE).as_vec3() + 0.5 - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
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
        press(&mut sim, feet, 5, 60);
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
    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.count(BERRIES), 5);
    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.count(BERRIES), 5);
    press(&mut sim, feet, 1, 600);
    assert_eq!((sim.inventory.count(BERRIES), sim.inventory.count(Item::Grain)), (full + 5, 3));
    assert!(sim.crates.is_empty());
    for _ in 0..90 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    assert_eq!(sim.world.at(feet + CRATE), Some(Block::Air));
    fetch(&mut sim);
    assert_eq!((sim.inventory.count(Item::Grain), sim.inventory.count(Item::Block(Block::Crate))), (3, 1));
    assert!(sim.crates.is_empty());
}

#[test]
fn a_click_takes_a_handful_and_holding_takes_the_rest() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(BERRIES, 30);
    click(&mut sim, feet, 0);
    // The hand is empty, so what's taken ends up in it.
    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.held(), Some(BERRIES));
    assert_eq!((sim.inventory.count(BERRIES), sim.crates[&(feet + CRATE)].pile.count()), (HANDFUL, 30 - HANDFUL));
    click(&mut sim, feet, 0);
    assert_eq!((sim.inventory.count(BERRIES), sim.crates[&(feet + CRATE)].pile.count()), (0, 30));
    press(&mut sim, feet, 0, 180);
    assert_eq!(sim.inventory.count(BERRIES), 30);
    assert!(sim.crates.is_empty());
}

#[test]
fn what_is_in_a_crate_is_seen_by_looking_at_it() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(BERRIES, 3);
    // It's looked at, but empty.
    click(&mut sim, feet, 1);
    assert_eq!(sim.stored_in_reach(), None);
    click(&mut sim, feet, 0);
    let (block, stored) = sim.stored_in_reach().unwrap();
    assert_eq!((block, stored.item, stored.pile.count()), (Block::Crate, BERRIES, 3));
    sim.player.yaw += std::f32::consts::PI;
    assert_eq!(sim.stored_in_reach(), None);
}

#[test]
fn the_oldest_is_eaten_first_and_goes_bad_first() {
    let (mut sim, _) = room(DAY / 2.0);
    sim.inventory.add(Item::Mushroom, 2);
    wait(&mut sim, 0.2, None);
    let old = sim.inventory.rot(Item::Mushroom);
    assert!(old > 0.05, "{old}");
    sim.inventory.add(Item::Mushroom, 3);
    assert_eq!(sim.inventory.rot(Item::Mushroom), old);
    sim.inventory.take(Item::Mushroom, 2);
    assert_eq!(sim.inventory.rot(Item::Mushroom), 0.0);
}

#[test]
fn saving_keeps_how_old_food_is() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(Item::Mushroom, 2);
    sim.inventory.add(BERRIES, 9);
    click(&mut sim, feet, 1);
    wait(&mut sim, 0.2, None);
    sim.inventory.add(Item::Mushroom, 3);
    let mut loaded = common::load(&sim.save(), 2).unwrap();
    assert_eq!(loaded.crates, sim.crates);
    assert_eq!(loaded.inventory.rot(Item::Mushroom), sim.inventory.rot(Item::Mushroom));
    loaded.inventory.take(Item::Mushroom, 2);
    assert_eq!((loaded.inventory.rot(Item::Mushroom), loaded.inventory.count(Item::Mushroom)), (0.0, 3));
}

#[test]
fn rock_salt_is_dug_for_salt() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.inventory.add(Item::Pick, 1);
    sim.world.set(feet + CRATE, Block::RockSalt);
    let to: Vec3 = ((feet + CRATE).as_vec3() + 0.5 - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
    for _ in 0..120 {
        if sim.world.at(feet + CRATE) == Some(Block::RockSalt) {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
    }
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(Item::Salt), 2);
}

#[test]
fn salting_uses_up_salt_and_food_then_keeps_much_longer() {
    let (mut sim, feet) = room(DAY);
    sim.world.set(feet + CRATE, Block::SpruceLog);
    sim.inventory.add(Item::Salt, 3);
    sim.inventory.add(BERRIES, 1);
    sim.inventory.add(RAW_MEAT, 4);
    spoil(&mut sim.inventory, 0.2);
    let rot = sim.inventory.rot(RAW_MEAT);
    press(&mut sim, feet, 0, 60);
    let count = |sim: &Sim, item| sim.inventory.count(item);
    assert_eq!([Item::Salt, RAW_MEAT, SALTED_MEAT, BERRIES].map(|i| count(&sim, i)), [0, 1, 3, 1]);
    assert!(rot > 0.0 && sim.inventory.rot(SALTED_MEAT) >= rot, "it's no fresher for it");

    spoil(&mut sim.inventory, 2.0);
    assert_eq!((count(&sim, RAW_MEAT), count(&sim, SALTED_MEAT)), (0, 3));
    let saved = common::load(&sim.save(), 2).expect("it loads");
    assert_eq!(count(&saved, SALTED_MEAT), 3);
}

#[test]
fn without_anything_to_salt_the_salt_stays() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.world.set(feet + CRATE, Block::SpruceLog);
    sim.inventory.add(Item::Salt, 3);
    sim.inventory.add(BERRIES, 5);
    press(&mut sim, feet, 0, 60);
    assert_eq!((sim.inventory.count(Item::Salt), sim.inventory.count(BERRIES)), (3, 5));
}

#[test]
fn meat_in_a_smoky_room_is_smoked() {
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

    // More of it sets it back.
    let before = smoked(&sim);
    sim.inventory.add(RAW_MEAT, 5);
    click(&mut sim, feet, 0);
    assert!(smoked(&sim) < before * 0.6);

    wait(&mut sim, 0.25, fire);
    assert_eq!(sim.crates[&(feet + CRATE)].item, SMOKED_MEAT);
}

#[test]
fn any_meat_can_be_smoked_dried_and_salted() {
    for meat in Meat::ALL {
        let raw = Item::Meat(meat, Cure::Raw);
        for (cure, fire) in [(Cure::Smoked, Some(IVec3::new(0, 0, 2))), (Cure::Dried, None)] {
            let (mut sim, feet) = rack(WINTER + DAY, raw);
            // How long it takes is the same for anything, and has tests of its own.
            let stored = sim.crates.get_mut(&(feet + CRATE)).expect("it's on the rack");
            *if fire.is_some() { &mut stored.smoked } else { &mut stored.dried } = 0.9;
            wait(&mut sim, 0.06, fire.map(|f| feet + f));
            assert_eq!(sim.crates[&(feet + CRATE)].item, Item::Meat(meat, cure));
            assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates, sim.crates);
        }

        let (mut sim, feet) = room(DAY);
        sim.world.set(feet + CRATE, Block::SpruceLog);
        sim.inventory.add(Item::Salt, 1);
        sim.inventory.add(raw, 1);
        press(&mut sim, feet, 0, 60);
        assert_eq!(sim.inventory.count(Item::Meat(meat, Cure::Salted)), 1);
    }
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
        wait(&mut sim, 0.4, Some(up - IVec3::Y * 2));
        assert_eq!(sim.crates[&up].item, item, "with {between:?} in between");
    }
}

#[test]
fn it_takes_a_rack_and_smoke_to_smoke_food() {
    for (block, smoky) in [(Block::Rack, false), (Block::Crate, true)] {
        let (mut sim, feet) = room(WINTER + DAY);
        sim.world.set(feet + CRATE, block);
        sim.inventory.add(RAW_MEAT, 8);
        click(&mut sim, feet, 0);
        wait(&mut sim, 0.4, smoky.then_some(feet + IVec3::new(0, 0, 2)));
        let stored = &sim.crates[&(feet + CRATE)];
        assert_eq!((stored.item, stored.smoked), (RAW_MEAT, 0.0), "{block:?}");
    }
}

#[test]
fn a_rack_holds_only_so_much_and_gives_it_back() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.world.set(feet + CRATE, Block::Rack);
    sim.inventory.add(RAW_MEAT, RACK_HOLDS + 3);
    click(&mut sim, feet, 0);
    assert_eq!((sim.inventory.count(RAW_MEAT), sim.crates[&(feet + CRATE)].pile.count()), (3, RACK_HOLDS));
    sim.inventory.select(5);
    for _ in 0..90 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    fetch(&mut sim);
    let count = |item| sim.inventory.count(item);
    assert_eq!((count(RAW_MEAT), count(Item::Block(Block::Rack))), (RACK_HOLDS + 3, 1));
    assert!(sim.crates.is_empty());
}

/// A room with a rack of fresh food in it.
fn rack(time: f64, item: Item) -> (Sim, IVec3) {
    let (mut sim, feet) = room(time);
    sim.world.set(feet + CRATE, Block::Rack);
    sim.inventory.add(item, 5);
    click(&mut sim, feet, 0);
    (sim, feet)
}

#[test]
fn hide_dries_to_rawhide_for_windows_and_is_smoked_to_leather() {
    let (mut sim, feet) = rack(DAY, Item::Hide);
    assert_eq!(sim.inventory.count(Item::Hide), 0);
    wait(&mut sim, 0.52, None);
    let stored = |sim: &Sim| (sim.crates[&(feet + CRATE)].item, sim.crates[&(feet + CRATE)].pile.count());
    assert_eq!(stored(&sim), (Item::Rawhide, 5));
    assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates, sim.crates);

    click(&mut sim, feet, 0);
    assert_eq!(sim.inventory.count(Item::Rawhide), 5);
    sim.inventory.add(Item::Stick, 4);
    let window = Item::Block(Block::Window);
    let recipe = taiga_sim::RECIPES.iter().find(|r| r.makes.0 == window).expect("there's one");
    assert!(sim.inventory.craft(recipe));
    assert_eq!(sim.inventory.count(window), 1);

    click(&mut sim, feet, 0);
    wait(&mut sim, 0.4, Some(feet + IVec3::new(0, 0, 2)));
    assert_eq!(stored(&sim), (Item::Leather, 4));
    assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates, sim.crates);
}

#[test]
fn rain_keeps_hides_from_drying_but_does_not_ruin_them() {
    let (mut sim, feet) = rack(when(true), Item::Hide);
    for y in 1..80 {
        sim.world.set(feet + CRATE + IVec3::Y * y, Block::Air);
    }
    wait(&mut sim, 0.1, None);
    let stored = &sim.crates[&(feet + CRATE)];
    assert!(stored.item == Item::Hide && stored.dried < 0.01 && stored.pile.rotten() == 0, "{stored:?}");
}

/// A time in late summer from which it rains, or doesn't, for a while.
fn when(rainy: bool) -> f64 {
    let (sim, _) = room(0.0);
    let rain = |time: f64| taiga_sim::Weather::new(sim.world.seed(), time).at(sim.player.pos).rain;
    let fits = |time: f64| if rainy { rain(time) > 0.5 } else { rain(time) == 0.0 };
    let summer = |time: f64| taiga_sim::climate::season(time) == taiga_sim::Season::LateSummer;
    let mut times = (0..40_000).map(|i| f64::from(i) * 40.0);
    times.find(|&t| summer(t) && (0..24).all(|i| fits(t + f64::from(i) * 10.0))).expect("there's such weather")
}

#[test]
fn food_hung_under_a_roof_dries_slowly_in_any_weather() {
    let kinds = [
        (RAW_MEAT, DRIED_MEAT),
        (Item::Mushroom, Item::DriedMushroom),
        (BERRIES, DRIED_BERRIES),
        (Item::Grain, Item::DriedGrain),
    ];
    for (time, (item, dried)) in [when(true), when(false), WINTER + DAY, when(true)].into_iter().zip(kinds) {
        let (mut sim, feet) = rack(time, item);
        wait(&mut sim, 0.25, None);
        let stored = &sim.crates[&(feet + CRATE)];
        assert!(stored.item == item && (0.4..0.6).contains(&stored.dried), "{stored:?}");
        assert_eq!(common::load(&sim.save(), 2).expect("it loads").crates, sim.crates);
        // It's nearly done.
        sim.crates.get_mut(&(feet + CRATE)).expect("it's on the rack").dried = 0.95;
        wait(&mut sim, 0.04, None);
        let stored = &sim.crates[&(feet + CRATE)];
        assert_eq!((stored.item, stored.pile.rotten()), (dried, 0));
        assert!(dried.keeps() > item.keeps().map(|k| k * 3.0));
        assert_eq!(Item::named(dried.name()), Some(dried));
    }
}

#[test]
fn rain_ruins_only_food_hung_in_the_open() {
    for (rainy, roof, ruined) in [(true, false, true), (true, true, false), (false, false, false)] {
        let (mut sim, feet) = rack(when(rainy), Item::Grain);
        let above = feet + CRATE + IVec3::Y;
        // Nothing over it, unless there's a roof.
        for y in above.y..255 {
            sim.world.set(above.with_y(y), Block::Air);
        }
        if roof {
            sim.world.set(above + IVec3::Y, Block::Planks);
        }
        wait(&mut sim, 0.25, None);
        let stored = &sim.crates[&(feet + CRATE)];
        let expected = if ruined { 5 } else { 0 };
        assert_eq!(stored.pile.rotten(), expected, "rainy: {rainy}, roof: {roof}");
        assert_eq!(stored.dried > 0.3, !ruined);
    }
}

#[test]
fn food_dries_while_the_player_is_away() {
    let (mut sim, feet) = rack(WINTER + DAY, RAW_MEAT);
    wait(&mut sim, 0.01, None);
    sim.player = taiga_sim::Player::at(sim.world.prepare(feet.x + 500, feet.z));
    wait(&mut sim, 0.6, None);
    assert_eq!(sim.world.at(feet + CRATE), None);
    assert_eq!(sim.crates[&(feet + CRATE)].item, DRIED_MEAT);
}

#[test]
fn dried_grain_is_ground() {
    let (mut sim, feet) = room(DAY / 2.0);
    sim.world.set(feet + CRATE, Block::Mill);
    sim.inventory.add(Item::DriedGrain, 3);
    sim.inventory.select(0);
    let to = ((feet + CRATE).as_vec3() + Vec3::new(0.5, 0.1, 0.5) - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((sim.inventory.count(Item::DriedGrain), sim.inventory.count(Item::Flour)), (2, 1));
}

/// On flat ground with a row of something to pick, looking at the first.
fn row(block: Block) -> (Sim, [IVec3; 3]) {
    let (mut sim, feet) = room(DAY / 2.0);
    let cells = [0, 1, 2].map(|x| feet + IVec3::new(x, 0, 2));
    for p in cells {
        sim.world.set(p, block);
    }
    sim.world.set(feet + CRATE, Block::Air);
    (sim, cells)
}

fn look_at(sim: &mut Sim, p: IVec3) {
    let to = (p.as_vec3() + Vec3::new(0.5, 0.2, 0.5) - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
}

#[test]
fn a_long_click_picks_berries_without_building_over_the_bush() {
    let (mut sim, [p, ..]) = row(Block::RipeBlueberryBush);
    sim.inventory.add(Item::Block(Block::Dirt), 5);
    look_at(&mut sim, p);
    for _ in 0..30 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!((sim.world.at(p), sim.inventory.count(BERRIES)), (Some(Block::BlueberryBush), 3));
    // The next click does build.
    sim.tick(&Input::default());
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.world.at(p), Some(Block::Dirt));
}

#[test]
fn barley_is_harvested_with_the_button_held() {
    let (mut sim, cells) = row(Block::RipeBarley);
    for p in cells {
        look_at(&mut sim, p);
        for _ in 0..20 {
            sim.tick(&Input { use_held: true, ..Default::default() });
        }
    }
    assert_eq!(sim.inventory.count(Item::Grain), 9);
}

#[test]
fn meat_is_roasted_with_the_button_held() {
    for meat in [RAW_MEAT, DRIED_MEAT] {
        let (mut sim, feet) = room(DAY / 2.0);
        let fire = feet + CRATE;
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 900.0);
        sim.inventory.add(meat, 4);
        look_at(&mut sim, fire);
        for _ in 0..60 {
            sim.tick(&Input { use_held: true, ..Default::default() });
        }
        assert_eq!(sim.inventory.count(ROAST_MEAT), 4);
    }
}
