use crate::common::{self, BERRIES, DRIED_BERRIES, butcher};
use crate::fish::{DAYTIME, NIGHT, RAW_FISH, add, add_kind, lake, wait};
use glam::IVec3;
use std::f32::consts::PI;
use taiga_sim::animals::Kind;
use taiga_sim::{Block, CHEST_FROM, Cure, Input, Item, Meat, Need, OFF_HAND, ON_CURSOR, OpenChest, RECIPES, Sim};

/// Have bait on the rod, as by clicking it in the inventory.
fn put_bait(sim: &mut Sim, bait: Item, count: u32) {
    sim.inventory.add(bait, count);
    let has = |item| sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == item)).unwrap();
    let (from, rod) = (has(bait), has(Item::FishingRod));
    sim.inventory.lift(from, false);
    sim.inventory.put_down(rod, false);
}

/// What's on the rod in a slot.
fn bait_in(sim: &Sim, slot: usize) -> Option<(Item, u32)> {
    sim.inventory.bait(slot).map(|(item, batch)| (item, batch.count))
}

/// On a lake, with a rod, this bait, and a school of fish, about where it's cast.
fn fishing(time: f64, bait: Item) -> (Sim, IVec3) {
    let (mut sim, feet) = lake(time);
    sim.inventory.add(Item::FishingRod, 1);
    put_bait(&mut sim, bait, 2);
    for i in 0..4 {
        add(&mut sim, feet, [i as f32 * 1.5 - 2.0, -2.5, -12.0]);
    }
    sim.player.look(0.0, -0.2);
    (sim, feet)
}

fn click(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

fn is_bitten(sim: &Sim) -> bool {
    sim.line.as_ref().is_some_and(|line| line.bitten.is_some())
}

/// Returns whether a fish bites within a time.
fn bites(sim: &mut Sim, seconds: u32, input: impl Fn(u32) -> Input) -> bool {
    (0..seconds * 60).any(|i| {
        (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
        sim.tick(&input(i));
        is_bitten(sim)
    })
}

fn quietly(_: u32) -> Input {
    Input::default()
}

#[test]
fn rods_are_made_of_sticks_and_fiber() {
    let recipe = RECIPES.iter().find(|r| r.makes.0 == Item::FishingRod).expect("it can be made");
    assert!(recipe.needs.iter().all(|n| [Item::Stick, Item::Fiber].map(Need::One).contains(&n.0)));
}

#[test]
fn a_click_in_time_catches_a_fish() {
    for bait in [BERRIES, Item::Meat(Meat::Game, Cure::Dried)] {
        let (mut sim, _) = fishing(DAYTIME, bait);
        click(&mut sim);
        assert_eq!(bait_in(&sim, 0), Some((bait, 1)));
        assert!(bites(&mut sim, 60, quietly));
        // The player's reaction.
        for _ in 0..30 {
            sim.tick(&Input::default());
        }
        click(&mut sim);
        wait(&mut sim, 1);
        assert!(sim.line.is_none());
        // It lies at the player's feet.
        assert_eq!(sim.animals.all.len(), 4);
        let fish = sim.animals.all.iter().find(|a| a.is_dead()).unwrap();
        assert!(fish.pos.distance(sim.player.pos) < 1.0, "{}", fish.pos);
        butcher(&mut sim);
        assert_eq!((sim.inventory.count(RAW_FISH), bait_in(&sim, 0)), (1, Some((bait, 1))));
        assert_eq!(sim.animals.all.len(), 3);
        assert!(sim.inventory.condition(Item::FishingRod).unwrap() < 1.0);
    }
}

const MEAT: Item = Item::Meat(Meat::Game, Cure::Raw);

/// Cast, and then have one fish of a kind see the bait.
fn fishing_for(kind: Kind, bait: Item) -> Sim {
    let (mut sim, feet) = fishing(DAYTIME, bait);
    sim.animals.all.clear();
    click(&mut sim);
    wait(&mut sim, 3);
    add_kind(&mut sim, kind, feet, [-2.0, -2.5, -11.0]);
    sim.animals.all[0].yaw = PI;
    sim
}

#[test]
fn pike_and_salmon_can_be_caught() {
    for (kind, bait, meat) in [(Kind::Pike, MEAT, 4), (Kind::Salmon, MEAT, 2), (Kind::Salmon, BERRIES, 2)] {
        let mut sim = fishing_for(kind, bait);
        assert!(bites(&mut sim, 20, quietly), "{kind:?}, {bait:?}");
        click(&mut sim);
        wait(&mut sim, 1);
        butcher(&mut sim);
        assert_eq!((sim.inventory.count(RAW_FISH), sim.animals.all.len()), (meat, 0), "{kind:?}, {bait:?}");
    }
}

#[test]
fn pike_only_take_meat() {
    for bait in [BERRIES, DRIED_BERRIES] {
        let mut sim = fishing_for(Kind::Pike, bait);
        assert!(!bites(&mut sim, 20, quietly));
    }
}

#[test]
fn big_fish_get_at_bait_in_a_corner() {
    let mut sim = fishing_for(Kind::Pike, MEAT);
    let line = sim.line.as_mut().unwrap();
    let float = line.pos.floor().as_ivec3();
    (line.pos.x, line.pos.z) = ((float.x as f32 + 0.99).into(), (float.z as f32 + 0.99).into());
    for y in -5..=0 {
        for side in [IVec3::X, IVec3::Z] {
            sim.world.set(float + side + IVec3::Y * y, Block::Stone);
        }
    }
    assert!(bites(&mut sim, 20, quietly));
}

#[test]
fn too_late_the_bait_is_gone() {
    let (mut sim, _) = fishing(DAYTIME, BERRIES);
    click(&mut sim);
    assert!(bites(&mut sim, 60, quietly));
    wait(&mut sim, 2);
    assert!(!is_bitten(&sim) && sim.line.as_ref().unwrap().on.is_none());
    // Nothing bites without any.
    assert!(!bites(&mut sim, 20, quietly));
    click(&mut sim);
    wait(&mut sim, 1);
    assert_eq!((sim.inventory.count(RAW_FISH), bait_in(&sim, 0)), (0, Some((BERRIES, 1))));
    assert_eq!(sim.animals.all.len(), 4);
}

#[test]
fn nothing_bites_without_fish_that_are_awake() {
    let (mut sim, _) = fishing(DAYTIME, BERRIES);
    sim.animals.all.clear();
    click(&mut sim);
    assert!(!bites(&mut sim, 30, quietly));
    let (mut sim, _) = fishing(NIGHT, BERRIES);
    wait(&mut sim, 5);
    click(&mut sim);
    assert!(!bites(&mut sim, 20, quietly));
}

#[test]
fn bait_comes_back_if_nothing_bit() {
    let (mut sim, _) = fishing(DAYTIME, BERRIES);
    sim.animals.all.clear();
    click(&mut sim);
    wait(&mut sim, 3);
    let floats = sim.line.as_ref().unwrap();
    assert!(floats.floats && floats.pos.distance(sim.player.pos) > 4.0, "{}", floats.pos - sim.player.pos);
    click(&mut sim);
    wait(&mut sim, 1);
    assert_eq!(bait_in(&sim, 0), Some((BERRIES, 2)));
    // Or if the rod is put away.
    click(&mut sim);
    assert_eq!(bait_in(&sim, 0), Some((BERRIES, 1)));
    sim.inventory.select(5);
    wait(&mut sim, 1);
    assert!(sim.line.is_none() && bait_in(&sim, 0) == Some((BERRIES, 2)));
}

#[test]
fn bait_on_the_line_is_saved() {
    let (mut sim, _) = fishing(DAYTIME, BERRIES);
    click(&mut sim);
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(bait_in(&loaded, 0), Some((BERRIES, 2)));
}

#[test]
fn noise_scares_fish_off_the_bait() {
    let (mut sim, _) = fishing(DAYTIME, BERRIES);
    click(&mut sim);
    assert!(bites(&mut sim, 60, quietly));
    // Jump down from a little higher.
    sim.player.pos.y += 1.5;
    sim.animals.all.iter_mut().for_each(|a| a.pos.y = a.pos.y.min(sim.player.pos.y - 2.0));
    let line = sim.line.as_ref().unwrap().pos;
    let near = line.distance(sim.player.pos) < 9.0;
    for _ in 0..50 {
        sim.tick(&Input::default());
    }
    assert!(near && !is_bitten(&sim) && sim.line.as_ref().unwrap().on.is_some());
}

#[test]
fn fish_bite_through_a_hole_in_ice() {
    let (mut sim, feet) = lake(DAYTIME);
    sim.inventory.add(Item::FishingRod, 1);
    put_bait(&mut sim, BERRIES, 1);
    let hole = IVec3::new(0, 0, -2);
    for p in (-7..=7).flat_map(|x| (-7..=7).map(move |z| IVec3::new(x, 0, z))).filter(|p| *p != hole) {
        sim.world.set(feet + p - IVec3::Y, Block::Stone);
    }
    for i in 0..4 {
        add(&mut sim, feet, [i as f32 - 2.0, -3.0, -5.0]);
    }
    sim.player.look(0.0, -0.7);
    click(&mut sim);
    assert!(bites(&mut sim, 60, quietly), "{}", sim.line.unwrap().pos - feet.as_vec3().into());
}

#[test]
fn only_bait_on_the_rod_is_used() {
    let (mut sim, _) = lake(DAYTIME);
    sim.inventory.add(Item::FishingRod, 1);
    sim.inventory.add(BERRIES, 2);
    sim.inventory.swap(1, OFF_HAND);
    sim.inventory.add(MEAT, 2);
    click(&mut sim);
    assert!(sim.line.as_ref().unwrap().on.is_none());
    assert_eq!((sim.inventory.count(BERRIES), sim.inventory.count(MEAT)), (2, 2));
}

#[test]
fn bait_is_put_on_and_taken_off() {
    let (mut sim, _) = lake(DAYTIME);
    sim.inventory.add(Item::FishingRod, 1);
    put_bait(&mut sim, BERRIES, 5);
    assert_eq!((bait_in(&sim, 0), sim.inventory.on_cursor()), (Some((BERRIES, 5)), None));
    // More of it, one by one.
    sim.inventory.add(BERRIES, 3);
    sim.inventory.lift(1, false);
    sim.inventory.put_down(0, true);
    assert_eq!((bait_in(&sim, 0), sim.inventory.on_cursor()), (Some((BERRIES, 6)), Some((BERRIES, 2))));
    sim.inventory.put_down(1, false);
    // Another kind is exchanged for it.
    put_bait(&mut sim, MEAT, 2);
    assert_eq!((bait_in(&sim, 0), sim.inventory.on_cursor()), (Some((MEAT, 2)), Some((BERRIES, 6))));
    sim.inventory.put_down(1, false);
    assert_eq!(sim.inventory.count(BERRIES), 8);
    // What isn't bait trades places with the rod.
    sim.inventory.add(Item::Stick, 1);
    sim.inventory.lift(2, false);
    sim.inventory.put_down(0, false);
    assert_eq!((bait_in(&sim, 0), bait_in(&sim, ON_CURSOR)), (None, Some((MEAT, 2))));
    sim.inventory.put_down(2, false);
    sim.inventory.lift(2, true);
    assert_eq!((bait_in(&sim, 2), sim.inventory.on_cursor()), (None, Some((MEAT, 2))));
    assert_eq!(sim.inventory.count(Item::FishingRod), 1);
}

#[test]
fn bait_is_kept_when_the_rod_is_gone() {
    for wears_out in [false, true] {
        let (mut sim, _) = lake(DAYTIME);
        sim.inventory.add(Item::FishingRod, 1);
        put_bait(&mut sim, BERRIES, 5);
        if wears_out {
            sim.inventory.wear(Item::FishingRod, 1000);
        } else {
            sim.throw(true);
        }
        assert_eq!((sim.inventory.count(Item::FishingRod), sim.inventory.count(BERRIES)), (0, 5));
        assert_eq!(sim.inventory.ages(BERRIES).iter().map(|b| b.count).sum::<u32>(), 5);
    }
}

#[test]
fn bait_goes_bad_on_the_rod() {
    let (mut sim, _) = lake(DAYTIME);
    sim.inventory.add(Item::FishingRod, 1);
    put_bait(&mut sim, BERRIES, 5);
    sim.inventory.spoil(15.0, BERRIES.keeps().unwrap() * 0.5);
    assert!((0.4..0.6).contains(&sim.inventory.bait(0).unwrap().1.rot));
    sim.inventory.spoil(15.0, BERRIES.keeps().unwrap());
    assert_eq!((bait_in(&sim, 0), sim.inventory.count(Item::Rotten)), (None, 5));
}

#[test]
fn rods_keep_their_bait_in_chests() {
    let (mut sim, feet) = lake(DAYTIME);
    sim.world.set(feet + IVec3::Z, Block::Chest);
    sim.open_chest = Some(OpenChest::At(feet + IVec3::Z));
    sim.inventory.add(Item::FishingRod, 1);
    put_bait(&mut sim, BERRIES, 5);
    let weight = sim.inventory.weight();
    sim.with_chest(|sim| sim.inventory.send_across(0));
    let chest = sim.inventory_and_chest();
    assert_eq!(chest.bait(CHEST_FROM).map(|b| b.1.count), Some(5));
    assert!((chest.chest().unwrap().weight() - weight).abs() < 0.001 && sim.inventory.weight() == 0.0);
    // Out again, by trading places.
    sim.with_chest(|sim| sim.inventory.swap(CHEST_FROM, 3));
    assert_eq!((bait_in(&sim, 3), sim.inventory.count(Item::FishingRod)), (Some((BERRIES, 5)), 1));
    // It's put on there too, as much as the chest can hold.
    sim.with_chest(|sim| sim.inventory.send_across(3));
    sim.inventory.add(BERRIES, 1000);
    sim.inventory.lift(0, false);
    sim.with_chest(|sim| sim.inventory.put_down(CHEST_FROM, false));
    let chest = sim.inventory_and_chest();
    assert!((9.9..10.01).contains(&chest.chest().unwrap().weight()));
    let on_rod = chest.bait(CHEST_FROM).unwrap().1.count;
    assert_eq!(on_rod + sim.inventory.count(BERRIES), 1005);
    // Neither is lost when it's too heavy to go back in.
    sim.with_chest(|sim| sim.inventory.lift(CHEST_FROM, true));
    assert!(sim.inventory.on_cursor().is_some());
}
