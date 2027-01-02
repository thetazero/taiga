//! Clothes: putting them on, what they do, and wearing them out.

use crate::common::{self, click};
use taiga_sim::{
    ALL_SLOTS, ARMOR, CLOTHES, CLOTHES_FROM, FUR_CLOTHES, Group, Input, Inventory, Item, LINEN_CLOTHES, Metal, RECIPES,
    SLOTS, Sim, Sound, WOOL_CLOTHES, vitals, worn_in,
};

fn dressed() -> Inventory {
    dressed_in(CLOTHES)
}

fn dressed_in(clothes: [Item; 4]) -> Inventory {
    let mut inventory = Inventory::default();
    for item in clothes {
        inventory.add(item, 1);
        inventory.send_across(0);
        assert!(inventory.wears(item));
    }
    inventory
}

#[test]
fn a_set_is_made_of_a_few_leather_fur_wool_or_linen() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Leather, 7);
    inventory.add(Item::Fur, 7);
    inventory.add(Item::Wool, 7);
    inventory.add(Item::Flax, 14);
    inventory.craft_all(RECIPES.iter().find(|r| r.makes.0 == Item::Linen).unwrap());
    let is_worn = |item: Item| item != Item::Skis && worn_in(item).is_some_and(|i| i != ARMOR);
    for recipe in RECIPES.iter().filter(|r| r.group == Group::Clothes && is_worn(r.makes.0)) {
        assert!(inventory.craft(recipe));
    }
    assert!(
        CLOTHES
            .iter()
            .chain(&FUR_CLOTHES)
            .chain(&WOOL_CLOTHES)
            .chain(&LINEN_CLOTHES)
            .all(|&item| inventory.count(item) == 1)
    );
    assert_eq!([Item::Leather, Item::Fur, Item::Wool, Item::Linen].map(|i| inventory.count(i)), [0; 4]);
}

#[test]
fn a_set_keeps_the_player_warm_for_longer() {
    let lost = dressed().heat_lost();
    assert!((lost - 0.8).abs() < 1e-4);
    assert!(vitals::warming(-1.5, lost) > 0.0 && vitals::warming(-2.0, lost) < 0.0);
    let lasts = -100.0 / vitals::warming(-15.0, lost);
    assert!((lasts - 240.0).abs() < 10.0, "{lasts}");
    // Each helps, and warming up is faster too.
    let mut inventory = dressed();
    for i in CLOTHES_FROM..ARMOR {
        let before = inventory.heat_lost();
        inventory.send_across(i);
        assert!(inventory.heat_lost() > before);
    }
    assert_eq!(inventory.heat_lost(), 1.0);
    assert!(vitals::warming(20.0, lost) > vitals::warming(20.0, 1.0));
}

#[test]
fn fur_is_warmer_than_leather_and_enough_above_minus_7() {
    let lost = dressed_in(FUR_CLOTHES).heat_lost();
    assert!(vitals::warming(-7.0, lost) > 0.0 && vitals::warming(-8.0, lost) < 0.0);
    for (leather, fur) in CLOTHES.into_iter().zip(FUR_CLOTHES) {
        let lost = |item| {
            let mut inventory = Inventory::default();
            inventory.add(item, 1);
            inventory.send_across(0);
            inventory.heat_lost()
        };
        assert!(lost(fur) < lost(leather));
        assert_eq!(worn_in(fur), worn_in(leather));
        assert!(fur.durability() >= leather.durability());
    }
}

#[test]
fn linen_helps_but_less_than_leather() {
    let [none, linen, leather] =
        [Inventory::default(), dressed_in(LINEN_CLOTHES), dressed()].map(|inventory| inventory.heat_lost());
    assert!(leather < linen && linen < none - 0.1, "{linen}");
    // It lasts clearly longer in the cold, if not for long.
    let lasts = |lost: f32| 1.0 / -vitals::warming(-5.0, lost);
    assert!(lasts(linen) > lasts(none) * 1.1, "{} {}", lasts(linen), lasts(none));
}

#[test]
fn fur_is_put_on_in_exchange_for_leather() {
    let mut sim = common::new(1);
    sim.animals.spawning = false;
    sim.entities.me.player.look(0.0, 1.5);
    sim.entities.me.inventory = dressed();
    sim.entities.me.inventory.add(Item::FurCoat, 1);
    click(&mut sim);
    assert!(sim.entities.me.inventory.wears(Item::FurCoat) && !sim.entities.me.inventory.wears(Item::LeatherCoat));
    assert_eq!(sim.entities.me.inventory.held(), Some(Item::LeatherCoat));
    let loaded = common::load(&sim.save(), 1).unwrap();
    assert!(loaded.entities.me.inventory.wears(Item::FurCoat) && loaded.entities.me.inventory.wears(Item::LeatherHat));
}

#[test]
fn only_clothes_are_worn_and_each_in_its_place() {
    let mut inventory = Inventory::default();
    inventory.add(Item::Rock, 3);
    inventory.add(Item::LeatherBoots, 2);
    for i in CLOTHES_FROM..ALL_SLOTS {
        inventory.swap(0, i);
        assert_eq!(inventory.slots()[0], Some((Item::Rock, 3)));
    }
    inventory.swap(1, CLOTHES_FROM);
    assert!(!inventory.wears(Item::LeatherBoots));
    inventory.swap(1, ARMOR - 1);
    assert!(inventory.wears(Item::LeatherBoots) && inventory.slots()[1].is_none());
    // Nor is it put on by trading places.
    inventory.swap(ARMOR - 1, 0);
    assert!(inventory.wears(Item::LeatherBoots) && inventory.slots()[0] == Some((Item::Rock, 3)));
    // With some on already, others are just sent across.
    inventory.send_across(2);
    assert_eq!((inventory.slots()[2], inventory.count(Item::LeatherBoots)), (None, 2));
}

#[test]
fn clothes_in_hand_are_put_on_and_saved_and_dropped() {
    let mut sim = common::new(1);
    sim.animals.spawning = false;
    // At the sky, so that there's nothing else to use.
    sim.entities.me.player.look(0.0, 1.5);
    sim.entities.me.inventory.add(Item::LeatherCoat, 1);
    click(&mut sim);
    assert!(sim.entities.me.inventory.wears(Item::LeatherCoat) && sim.entities.me.inventory.held().is_none());
    let loaded = common::load(&sim.save(), 1).unwrap();
    assert!(loaded.entities.me.inventory.wears(Item::LeatherCoat));
    sim.respawn();
    assert!(
        !sim.entities.me.inventory.wears(Item::LeatherCoat)
            && sim.entities.drops.iter().any(|d| d.item() == Item::LeatherCoat)
    );
}

#[test]
fn clothes_wear_out_in_the_cold() {
    let mut sim = common::new(1);
    sim.animals.spawning = false;
    sim.entities.me.inventory = dressed();
    // A spare, which isn't worn yet.
    sim.entities.me.inventory.add(Item::LeatherHat, 1);
    let soak = |sim: &mut Sim| {
        for _ in 0..600 {
            sim.heal();
            let p = sim.entities.me.player.pos.floor().as_ivec3();
            (0..2).for_each(|y| {
                sim.world.set(p + glam::IVec3::Y * y, taiga_sim::Block::Water);
            });
            sim.tick(&Input::default());
        }
    };
    soak(&mut sim);
    assert!(sim.felt() < vitals::COMFORTABLE);
    let worn = |sim: &Sim| (CLOTHES_FROM..ARMOR).map(|i| sim.entities.me.inventory.condition_in(i)).collect::<Vec<_>>();
    assert!(worn(&sim).iter().all(|c| c.is_some_and(|c| c < 1.0)), "{:?}", worn(&sim));
    assert_eq!(sim.entities.me.inventory.condition_in(0), Some(1.0));
    assert_eq!(worn(&common::load(&sim.save(), 1).unwrap()), worn(&sim));

    let mut save = sim.save();
    save.state.inventory.slots.iter_mut().find(|s| s.slot == CLOTHES_FROM as u32).unwrap().worn =
        Item::LeatherHat.durability().unwrap() - 1;
    let mut sim = common::load(&save, 1).unwrap();
    soak(&mut sim);
    // The spare is put on.
    assert!(sim.entities.me.inventory.wears(Item::LeatherHat) && sim.entities.me.inventory.wears(Item::LeatherCoat));
    assert!(sim.entities.me.inventory.condition_in(CLOTHES_FROM).is_some_and(|c| c > 0.9));
    assert_eq!(sim.entities.me.inventory.slots()[..SLOTS].iter().flatten().count(), 0);
}

#[test]
fn clothes_are_heard_when_they_wear_out() {
    let mut sim = common::new(1);
    sim.animals.spawning = false;
    sim.entities.me.inventory = dressed();
    sim.entities.me.inventory.set_worn_in(CLOTHES_FROM + 1, Item::LeatherCoat.durability().unwrap() - 3);
    let mut heard = 0;
    for _ in 0..900 {
        sim.heal();
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        (0..2).for_each(|y| {
            sim.world.set(p + glam::IVec3::Y * y, taiga_sim::Block::Water);
        });
        sim.tick(&Input::default());
        heard += sim.noises.iter().filter(|n| n.sound == Sound::Tear).count();
    }
    assert_eq!(heard, 1);
    assert!(!sim.entities.me.inventory.wears(Item::LeatherCoat));
}

#[test]
fn insulation_is_full_in_furs() {
    let close = |inventory: Inventory, to: f32| assert!((inventory.insulation() - to).abs() < 1e-4);
    close(Inventory::default(), 0.0);
    close(dressed(), 2.0 / 3.0);
    close(dressed_in(FUR_CLOTHES), 1.0);
}

#[test]
fn armor_is_put_on_over_a_coat_and_saved() {
    let armor = Item::Armor(Metal::Copper);
    let mut sim = common::new(1);
    sim.animals.spawning = false;
    sim.entities.me.player.look(0.0, 1.5);
    sim.entities.me.inventory = dressed();
    sim.entities.me.inventory.add(armor, 1);
    click(&mut sim);
    let mut save = sim.save();
    assert!(
        common::load(&save, 1).unwrap().entities.me.inventory.wears(armor)
            && sim.entities.me.inventory.wears(Item::LeatherCoat)
    );
    // Before there was armor, that slot was the cursor's.
    let slot = save.state.inventory.slots.iter_mut().find(|s| s.slot == ARMOR as u32).unwrap();
    (slot.item, slot.count, slot.worn) = ("rock".into(), 3, 0);
    assert_eq!(common::load(&save, 1).unwrap().entities.me.inventory.count(Item::Rock), 3);
}
