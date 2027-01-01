use crate::common::{self, BERRIES, click, load};
use glam::{IVec3, Vec3};
use taiga_sim::bees::Hive;
use taiga_sim::chunk::SIZE;
use taiga_sim::{ARMOR, Block, DAY, Input, Item, Metal, Sim};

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
    sim.entities.animals.clear();
    wait(&mut sim, 3.0);
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    let trunk = feet - IVec3::Z * 3;
    for y in 0..5 {
        sim.world.set(trunk + IVec3::Y * y, Block::PineLog);
    }
    let p = trunk + IVec3::new(0, 2, 1);
    sim.world.set(p, Block::Air);
    sim.hives = vec![Hive::new(p, IVec3::NEG_Z, honey)];
    sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.6, 0.3));
    wait(&mut sim, 1.1);
    (sim, p)
}

#[test]
fn honey_is_taken_a_comb_at_a_time_and_bees_sting_unless_there_is_smoke() {
    let (mut sim, p) = at_hive(SUMMER, 3.0);
    let fire = p - IVec3::Y * 2 + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 300.0);
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Honey), sim.hives[0].angry), (1, 0.0));
    sim.world.set(fire, Block::Air);
    sim.fires.clear();
    (sim.entities.me.inventory, sim.hives[0].honey) = (Default::default(), 2.5);
    sim.entities.me.inventory.add(Item::Armor(Metal::Copper), 1);
    sim.entities.me.inventory.send_across(0);
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Honey), sim.world.at(p)), (1, Some(Block::Hive1)));
    let health = sim.entities.me.player.health;
    wait(&mut sim, 5.0);
    assert!(sim.entities.me.player.health < health - 5.0);
    assert!(sim.entities.me.inventory.condition_in(ARMOR).unwrap() < 1.0, "armor helps against stings");
    click(&mut sim);
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Honey), sim.world.at(p)), (2, Some(Block::Hive)));
    // Each comb gives wax too.
    assert_eq!(sim.entities.me.inventory.count(Item::Wax), 2);
    // It's food, which keeps.
    assert!(Item::Honey.kcal().is_some() && Item::Honey.keeps() > BERRIES.keeps());
}

#[test]
fn honey_is_made_while_flowers_bloom_and_eaten_in_winter() {
    let (mut sim, _) = at_hive(SUMMER, 1.0);
    // They stay in when it rains.
    sim.forced_weather = taiga_sim::Forced::named("clear");
    let flower = sim.entities.me.player.pos.floor().as_ivec3();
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
    assert!(sim.hives[0].out && none == 0.0 && few > 0.0 && many > 2.0 * few, "{none} {few} {many}");
    let (mut sim, _) = at_hive(MIDWINTER, 2.0);
    sim.hives[0].honey = 2.0;
    click(&mut sim);
    assert_eq!((sim.entities.me.inventory.count(Item::Honey), sim.hives[0].angry), (1, 0.0), "it's too cold to sting");
    wait(&mut sim, 5.0);
    assert!(!sim.hives[0].out && sim.hives[0].honey < 1.0 && sim.hives[0].bees);
    sim.hives[0].honey = 0.0001;
    wait(&mut sim, 5.0);
    assert!(!sim.hives[0].bees);
}

#[test]
fn nests_are_saved_and_do_not_come_back_once_broken() {
    let (mut sim, p) = at_hive(SUMMER, 20.5);
    let loaded = load(&sim.save(), 2).unwrap();
    assert_eq!((loaded.hives[0].place, loaded.hives[0].honey), (p, sim.hives[0].honey));
    for _ in 0..90 {
        sim.tick(&Input { dig: true, ..Input::default() });
    }
    assert!(!sim.world.at(p).unwrap().is_hive() && sim.hives[0].gone && sim.hives[0].angry > 0.0);
    common::fetch(&mut sim);
    assert_eq!(
        [Item::Honey, Item::Wax].map(|item| sim.entities.me.inventory.count(item)),
        [20; 2],
        "all that was in it"
    );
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
    assert_eq!(sim.hives[0].honey, 0.0, "or it would be there again if bees come back");
    let dropped = |item: Item| sim.entities.drops.iter().any(|d| d.item == item && d.batch.count == 2);
    assert!(dropped(Item::Honey) && dropped(Item::Wax));
}

#[test]
fn flowers_bloom_in_the_warm_seasons() {
    let flowers = |time: f64| {
        let mut sim = common::new(3);
        sim.time = time;
        let mut sim = load(&sim.save(), 3).unwrap();
        sim.animals.spawning = false;
        wait(&mut sim, 1.0);
        if time == SUMMER {
            sim.world.let_grow(4.0);
        }
        wait(&mut sim, 5.0);
        let p = sim.entities.me.player.pos.floor().as_ivec3();
        let near = || -14..14;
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
    sim.entities.animals.clear();
    // In the middle of a chunk, so that all land in reach of the hive is loaded.
    let middle = |v: i32| v.div_euclid(SIZE) * SIZE + SIZE / 2;
    let start = sim.entities.me.player.pos.floor().as_ivec3();
    sim.entities.me.player.pos = sim.world.prepare(middle(start.x), middle(start.z));
    sim.entities.me.player.previous_pos = sim.entities.me.player.pos;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 18, -3..8, Block::Stone);
    sim.entities.me.player.pitch = -0.6;
    sim.entities.me.inventory.add(Item::Block(Block::Beehive), 1);
    click(&mut sim);
    let p = sim.hives.iter().find(|h| h.is_built()).expect("it was built").place;
    assert_eq!(
        (sim.world.at(p), sim.entities.me.inventory.count(Item::Block(Block::Beehive))),
        (Some(Block::Beehive), 0)
    );
    let near = (-14..=14).flat_map(|x| (-14..=14).map(move |z| feet + IVec3::new(x, 0, z)));
    let blooms = near.filter(|f| f.x != p.x);
    for f in blooms.take(flowers as usize).collect::<Vec<_>>() {
        sim.world.set(f, Block::Buttercup);
    }
    (sim, p)
}

/// Let time pass until something is so, for at most so many seconds. Returns whether it is.
fn bright(sim: &mut Sim, seconds: f32, until: impl Fn(&Sim) -> bool) -> bool {
    let mut left = seconds;
    while left > 0.0 && !until(sim) {
        sim.heal();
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
    assert_eq!(hive(&sim).flowers, 60.0);
    assert!(bright(&mut sim, 4.0 * DAY as f32, |sim| hive(sim).honey > 0.05), "{:?}", hive(&sim));
    let i = sim.hives.iter().position(|h| h.place == p).unwrap();
    sim.hives[i].honey = 1.5;
    wait(&mut sim, 2.0);
    assert_eq!(sim.world.at(p), Some(Block::Beehive1));
    let mut loaded = load(&sim.save().reread().unwrap(), 2).unwrap();
    assert!(hive(&loaded).is_built() && hive(&loaded).bees && hive(&loaded).honey > 1.0);
    (loaded.entities.me.player.pitch, loaded.entities.me.player.yaw) =
        (sim.entities.me.player.pitch, sim.entities.me.player.yaw);
    wait(&mut loaded, 1.5);
    click(&mut loaded);
    assert_eq!((loaded.entities.me.inventory.count(Item::Honey), loaded.world.at(p)), (1, Some(Block::Beehive)));
    assert!(hive(&loaded).bees);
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
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::Beehive)), 1);
    assert!(!sim.hives.iter().any(|h| h.is_built()));
}
