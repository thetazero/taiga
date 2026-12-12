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
    assert_eq!(sim.inventory.count(Item::Honey), 2);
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
    assert!(sim.drops.iter().any(|d| d.item == Item::Honey && d.batch.count == 2));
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
