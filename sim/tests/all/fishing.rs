use crate::common;
use crate::fish::{DAYTIME, NIGHT, RAW_FISH, add, lake, wait};
use glam::IVec3;
use taiga_sim::{Block, Cure, Input, Item, Meat, RECIPES, Sim};

/// On a lake, with a rod, this bait, and a school of fish, about where it's cast.
fn fishing(time: f64, bait: Item) -> (Sim, IVec3) {
    let (mut sim, feet) = lake(time);
    sim.inventory.add(Item::FishingRod, 1);
    sim.inventory.add(bait, 2);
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
    assert!(recipe.needs.iter().all(|n| [Item::Stick, Item::Fiber].contains(&n.0)));
}

#[test]
fn a_click_in_time_catches_a_fish() {
    for bait in [Item::Berries, Item::Meat(Meat::Game, Cure::Dried)] {
        let (mut sim, _) = fishing(DAYTIME, bait);
        click(&mut sim);
        assert_eq!(sim.inventory.count(bait), 1);
        assert!(bites(&mut sim, 60, quietly));
        // The player's reaction.
        for _ in 0..30 {
            sim.tick(&Input::default());
        }
        click(&mut sim);
        wait(&mut sim, 1);
        assert!(sim.line.is_none());
        assert_eq!((sim.inventory.count(RAW_FISH), sim.inventory.count(bait)), (1, 1));
        assert_eq!(sim.animals.all.len(), 3);
        assert!(sim.inventory.condition(Item::FishingRod).unwrap() < 1.0);
    }
}

#[test]
fn too_late_the_bait_is_gone() {
    let (mut sim, _) = fishing(DAYTIME, Item::Berries);
    click(&mut sim);
    assert!(bites(&mut sim, 60, quietly));
    wait(&mut sim, 2);
    assert!(!is_bitten(&sim) && sim.line.as_ref().unwrap().on.is_none());
    // Nothing bites without any.
    assert!(!bites(&mut sim, 20, quietly));
    click(&mut sim);
    wait(&mut sim, 1);
    assert_eq!((sim.inventory.count(RAW_FISH), sim.inventory.count(Item::Berries)), (0, 1));
    assert_eq!(sim.animals.all.len(), 4);
}

#[test]
fn nothing_bites_without_fish_that_are_awake() {
    let (mut sim, _) = fishing(DAYTIME, Item::Berries);
    sim.animals.all.clear();
    click(&mut sim);
    assert!(!bites(&mut sim, 30, quietly));
    let (mut sim, _) = fishing(NIGHT, Item::Berries);
    wait(&mut sim, 5);
    click(&mut sim);
    assert!(!bites(&mut sim, 20, quietly));
}

#[test]
fn bait_comes_back_if_nothing_bit() {
    let (mut sim, _) = fishing(DAYTIME, Item::Berries);
    sim.animals.all.clear();
    click(&mut sim);
    wait(&mut sim, 3);
    let floats = sim.line.as_ref().unwrap();
    assert!(floats.floats && floats.pos.distance(sim.player.pos) > 4.0, "{}", floats.pos - sim.player.pos);
    click(&mut sim);
    wait(&mut sim, 1);
    assert_eq!(sim.inventory.count(Item::Berries), 2);
    // Or if the rod is put away.
    click(&mut sim);
    assert_eq!(sim.inventory.count(Item::Berries), 1);
    sim.inventory.select(5);
    wait(&mut sim, 1);
    assert!(sim.line.is_none() && sim.inventory.count(Item::Berries) == 2);
}

#[test]
fn bait_on_the_line_is_saved() {
    let (mut sim, _) = fishing(DAYTIME, Item::Berries);
    click(&mut sim);
    let mut loaded = common::load(&sim.save(), 3).unwrap();
    wait(&mut loaded, 2);
    assert_eq!(loaded.inventory.count(Item::Berries), 2);
}

#[test]
fn noise_scares_fish_off_the_bait() {
    let (mut sim, _) = fishing(DAYTIME, Item::Berries);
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
    sim.inventory.add(Item::Berries, 1);
    let hole = IVec3::new(0, 0, -2);
    for p in (-7..=7).flat_map(|x| (-7..=7).map(move |z| IVec3::new(x, 0, z))).filter(|p| *p != hole) {
        sim.world.set(feet + p - IVec3::Y, Block::Stone);
    }
    for i in 0..4 {
        add(&mut sim, feet, [i as f32 - 2.0, -3.0, -5.0]);
    }
    sim.player.look(0.0, -0.7);
    click(&mut sim);
    assert!(bites(&mut sim, 60, quietly), "{}", sim.line.unwrap().pos - feet.as_vec3());
}
