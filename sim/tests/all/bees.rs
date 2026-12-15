use crate::common::{self, BERRIES, load};
use glam::{IVec3, Vec3};
use taiga_sim::bees::Hive;
use taiga_sim::{Block, DAY, Input, Item, Sim};

/// Noon, in the first days.
const SUMMER: f64 = 1.5 * DAY;
const MIDWINTER: f64 = 14.5 * DAY;

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick(&Input::default());
    }
}

/// A world whose only nest is on a trunk by the player, who looks at it.
fn at_hive(time: f64, honey: f32) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.time = time;
    let mut sim = load(&sim.save(), 2).unwrap();
    (sim.animals.spawning, sim.collapses) = (false, false);
    sim.animals.all.clear();
    wait(&mut sim, 3.0);
    let feet = sim.player.pos.floor().as_ivec3();
    let trunk = feet - IVec3::Z * 3;
    for y in 0..5 {
        sim.world.set(trunk + IVec3::Y * y, Block::PineLog);
    }
    let p = trunk + IVec3::new(0, 2, 1);
    sim.world.set(p, Block::Air);
    sim.hives = vec![Hive::new(p, IVec3::NEG_Z, honey)];
    let to = p.as_vec3() + Vec3::new(0.5, 0.6, 0.3) - sim.player.eye(1.0);
    sim.player.yaw = to.x.atan2(-to.z);
    sim.player.pitch = to.normalize().y.asin();
    wait(&mut sim, 1.1);
    (sim, p)
}

fn click(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Input::default() });
    sim.tick(&Input::default());
}

#[test]
fn honey_is_taken_a_comb_at_a_time_and_bees_sting() {
    let (mut sim, p) = at_hive(SUMMER, 2.5);
    assert_eq!(sim.world.at(p), Some(Block::Hive2));
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Honey), sim.world.at(p)), (1, Some(Block::Hive1)));
    let health = sim.vitals.health;
    wait(&mut sim, 5.0);
    assert!(sim.vitals.health < health - 5.0);
    click(&mut sim);
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Honey), sim.world.at(p)), (2, Some(Block::Hive)));
    // Each comb gives wax too.
    assert_eq!(sim.inventory.count(Item::Wax), 2);
    // It's food, which keeps.
    sim.vitals.food = 50.0;
    assert!(Item::Honey.food().is_some() && Item::Honey.keeps() > BERRIES.keeps());
}

#[test]
fn smoke_and_cold_calm_bees() {
    let (mut sim, p) = at_hive(SUMMER, 2.5);
    let fire = p - IVec3::Y * 2 + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 300.0);
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Honey), sim.hives[0].angry), (1, 0.0));

    let (mut sim, _) = at_hive(MIDWINTER, 2.5);
    click(&mut sim);
    assert_eq!((sim.inventory.count(Item::Honey), sim.hives[0].angry), (1, 0.0));
}

#[test]
fn honey_is_made_while_flowers_bloom_and_eaten_in_winter() {
    let (mut sim, _) = at_hive(SUMMER, 1.0);
    let flower = sim.player.pos.floor().as_ivec3();
    let made = |sim: &mut Sim, flowers: f32| {
        let before = sim.hives[0].honey;
        for _ in 0..20 {
            // However many there are.
            (sim.hives[0].flowers, sim.hives[0].blossoms) = (flowers, vec![flower]);
            wait(sim, 1.0);
        }
        sim.hives[0].honey - before
    };
    let (none, few, many) = (made(&mut sim, 0.0), made(&mut sim, 5.0), made(&mut sim, 50.0));
    // In the rain they stay in, with some seeds.
    if sim.hives[0].out {
        assert!(none == 0.0 && few > 0.0 && many > 2.0 * few, "{none} {few} {many}");
    }
    let (mut sim, _) = at_hive(MIDWINTER, 1.0);
    wait(&mut sim, 5.0);
    assert!(!sim.hives[0].out && sim.hives[0].honey < 1.0 && sim.hives[0].bees);
    sim.hives[0].honey = 0.0001;
    wait(&mut sim, 5.0);
    assert!(!sim.hives[0].bees);
}

#[test]
fn nests_are_saved_and_do_not_come_back_once_broken() {
    let (mut sim, p) = at_hive(SUMMER, 2.5);
    let loaded = load(&sim.save(), 2).unwrap();
    assert_eq!((loaded.hives[0].place, loaded.hives[0].honey), (p, sim.hives[0].honey));
    for _ in 0..90 {
        sim.tick(&Input { dig: true, ..Input::default() });
    }
    assert!(!sim.world.at(p).unwrap().is_hive() && sim.hives[0].gone && sim.hives[0].angry > 0.0);
    common::fetch(&mut sim);
    assert_eq!([Item::Honey, Item::Wax].map(|item| sim.inventory.count(item)), [2; 2]);
    wait(&mut sim, 3.0);
    let mut loaded = load(&sim.save(), 2).unwrap();
    wait(&mut loaded, 3.0);
    assert!(!loaded.world.at(p).unwrap().is_hive());
}

#[test]
fn a_nest_comes_down_with_its_tree() {
    let (mut sim, p) = at_hive(SUMMER, 2.5);
    sim.world.set(p - IVec3::Z, Block::Air);
    wait(&mut sim, 1.1);
    assert!(sim.hives[0].gone && sim.world.at(p) == Some(Block::Air));
    let dropped = |item: Item| sim.drops.iter().any(|d| d.item == item && d.batch.count == 2);
    assert!(dropped(Item::Honey) && dropped(Item::Wax));
}

#[test]
fn flowers_bloom_in_the_warm_seasons() {
    let flowers = |time: f64| {
        let mut sim = common::new(3);
        sim.time = time;
        let mut sim = load(&sim.save(), 3).unwrap();
        sim.animals.spawning = false;
        sim.world.grass_age = 4.0 * DAY;
        wait(&mut sim, 5.0);
        let p = sim.player.pos.floor().as_ivec3();
        let near = || -24..24;
        let all = near().flat_map(|x| near().flat_map(move |z| (-4..6).map(move |y| p + IVec3::new(x, y, z))));
        all.filter(|&p| sim.world.at(p).is_some_and(Block::is_flower)).count()
    };
    let (summer, winter) = (flowers(SUMMER), flowers(MIDWINTER));
    assert!(summer > 5 && winter == 0, "{summer} {winter}");
}

/// A hive that the player just put down, with this many flowers around it.
fn built(time: f64, flowers: i32) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.time = time;
    let mut sim = load(&sim.save(), 2).unwrap();
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    sim.animals.all.clear();
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-18..=18).flat_map(|x| (-18..=18).map(move |z| (x, z))) {
        for y in -3..8 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air });
        }
    }
    sim.player.pitch = -0.6;
    sim.inventory.add(Item::Block(Block::Beehive), 1);
    click(&mut sim);
    let p = sim.hives.iter().find(|h| h.is_built()).expect("it was built").place;
    assert_eq!((sim.world.at(p), sim.inventory.count(Item::Block(Block::Beehive))), (Some(Block::Beehive), 0));
    let seed = sim.world.seed();
    let near = (-14..=14).flat_map(|x| (-14..=14).map(move |z| feet + IVec3::new(x, 0, z)));
    let blooms = near.filter(|f| taiga_sim::flowers::flower(seed, f.x, f.z).is_some() && f.x != p.x);
    for f in blooms.take(flowers as usize).collect::<Vec<_>>() {
        sim.world.set(f, Block::Buttercup);
    }
    (sim, p)
}

/// Let bright days pass, as rain keeps bees in.
fn bright(sim: &mut Sim, seconds: f32, until: impl Fn(&Sim) -> bool) -> bool {
    let mut left = seconds;
    while left > 0.0 && !until(sim) {
        (sim.vitals.health, sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0, 100.0);
        wait(sim, 1.0);
        left -= 1.0;
    }
    until(sim)
}

#[test]
fn wild_bees_move_into_a_hive_near_enough_flowers_and_make_honey() {
    let (mut sim, p) = built(0.4 * DAY, 60);
    let hive = move |sim: &Sim| sim.hives.iter().find(|h| h.place == p).unwrap().clone();
    assert!(!hive(&sim).bees);
    assert!(bright(&mut sim, 4.0 * DAY as f32, |sim| hive(sim).bees), "{:?}", hive(&sim));
    assert!(bright(&mut sim, 4.0 * DAY as f32, |sim| hive(sim).honey > 0.05), "{:?}", hive(&sim));
    let i = sim.hives.iter().position(|h| h.place == p).unwrap();
    sim.hives[i].honey = 1.5;
    wait(&mut sim, 2.0);
    assert_eq!(sim.world.at(p), Some(Block::Beehive1));
    let mut loaded = load(&sim.save().reread().unwrap(), 2).unwrap();
    assert!(hive(&loaded).is_built() && hive(&loaded).bees && hive(&loaded).honey > 1.0);
    (loaded.player.pitch, loaded.player.yaw) = (sim.player.pitch, sim.player.yaw);
    wait(&mut loaded, 1.5);
    click(&mut loaded);
    assert_eq!((loaded.inventory.count(Item::Honey), loaded.world.at(p)), (1, Some(Block::Beehive)));
    assert!(hive(&loaded).bees);
}

#[test]
fn bees_do_not_move_in_without_flowers() {
    let (mut sim, p) = built(0.4 * DAY, 5);
    let moved = move |sim: &Sim| sim.hives.iter().any(|h| h.place == p && h.bees);
    assert!(!bright(&mut sim, 1.5 * DAY as f32, moved));
}

#[test]
fn a_hive_can_be_taken_along() {
    let (mut sim, p) = built(0.4 * DAY, 0);
    for _ in 0..120 {
        sim.tick(&Input { dig: true, ..Input::default() });
    }
    common::fetch(&mut sim);
    wait(&mut sim, 1.5);
    assert_ne!(sim.world.at(p), Some(Block::Beehive));
    assert_eq!(sim.inventory.count(Item::Block(Block::Beehive)), 1);
    assert!(!sim.hives.iter().any(|h| h.is_built()));
}
