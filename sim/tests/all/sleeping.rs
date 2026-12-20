use crate::common::{self, clear_year, fetch};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::{Animal, Block, DAY, Input, Item, Point, RECIPES, Sim};

const BED: Item = Item::Block(Block::Bed);
const USE: Input =
    Input { use_held: true, walk: Vec2::ZERO, jump: false, run: false, crouch: false, dig: false, flies: 0.0 };

/// In a cabin of planks, 4 by 2 by 4 blocks of air inside, in a corner of it. Returns that corner.
fn cabin(hour: f32) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = clear_year(&sim) + f64::from(hour) / 24.0 * DAY;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-1..=4).flat_map(|x| (-1..=2).flat_map(move |y| (-1..=4).map(move |z| (x, y, z)))) {
        let inside = (0..4).contains(&x) && (0..2).contains(&y) && (0..4).contains(&z);
        sim.world.set(feet + IVec3::new(x, y, z), if inside { Block::Air } else { Block::Planks });
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    sim.tick(&Input::default());
    (sim, feet)
}

fn light_fire(sim: &mut Sim, p: IVec3, seconds: f32) {
    sim.world.set(p, Block::LitCampfire);
    sim.fires.insert(p, seconds);
    // A hole for the smoke.
    for y in 2..60 {
        sim.world.set(p + IVec3::Y * y, Block::Air);
    }
}

/// Craft a bed and put it to the south of the player, and let go.
fn make_bed(sim: &mut Sim) {
    let recipe = RECIPES.iter().find(|r| r.makes.0 == BED).unwrap();
    for (need, count) in recipe.needs {
        sim.inventory.add(need.items()[0], *count);
    }
    assert!(sim.inventory.craft(recipe));
    look(sim, 0.9);
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == BED)).unwrap();
    sim.inventory.select(slot);
    sim.tick(&USE);
    sim.tick(&Input::default());
    assert_eq!(sim.inventory.count(BED), 0, "it wasn't placed");
}

/// South, and this far down.
fn look(sim: &mut Sim, down: f32) {
    (sim.player.yaw, sim.player.pitch) = (std::f32::consts::PI, -down);
}

fn lie_down(sim: &mut Sim) {
    look(sim, 0.9);
    sim.tick(&USE);
    sim.tick(&Input::default());
}

/// Go to bed, and get up again.
fn sleep_a_little(sim: &mut Sim) {
    lie_down(sim);
    assert!(sim.sleep.is_some());
    sim.tick(&Input::default());
    sim.tick(&USE);
    sim.tick(&Input::default());
    assert!(sim.sleep.is_none());
}

fn beds(sim: &Sim) -> usize {
    sim.world.changes().filter(|(_, b)| b.bed().is_some()).count()
}

/// Until they wake up. Returns for how many hours they slept.
fn sleep(sim: &mut Sim) -> f64 {
    assert!(sim.sleep.is_some(), "they aren't asleep");
    let start = sim.time;
    while sim.sleep.is_some() {
        sim.tick(&Input::default());
    }
    (sim.time - start) / DAY * 24.0
}

#[test]
fn a_bed_is_placed_and_taken_whole() {
    let (mut sim, _) = cabin(12.0);
    make_bed(&mut sim);
    assert_eq!(beds(&sim), 2);
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(beds(&loaded), 2);
    look(&mut sim, 0.9);
    for _ in 0..70 {
        sim.tick(&Input { dig: beds(&sim) > 0, ..Default::default() });
    }
    fetch(&mut sim);
    assert_eq!((beds(&sim), sim.inventory.count(BED)), (0, 1));
}

#[test]
fn a_bed_needs_room_for_both_halves() {
    let (mut sim, feet) = cabin(12.0);
    sim.world.set(feet + IVec3::new(0, 0, 2), Block::Planks);
    sim.inventory.add(BED, 1);
    look(&mut sim, 0.9);
    sim.tick(&USE);
    assert_eq!((beds(&sim), sim.inventory.count(BED)), (0, 1));
}

#[test]
fn sleeping_lasts_until_morning_and_uses_up_fuel_and_food() {
    let (mut sim, feet) = cabin(21.0);
    let fire = feet + IVec3::new(3, 0, 3);
    light_fire(&mut sim, fire, 900.0);
    make_bed(&mut sim);
    lie_down(&mut sim);
    let hours = sleep(&mut sim);
    assert!((8.9..9.1).contains(&hours), "{hours}");
    assert!((sim.day() - 1) % 24 == 1 && (sim.hour() - 6.0).abs() < 0.1 && sim.death.is_none());
    assert!((530.0..545.0).contains(&sim.fires[&fire]), "{}", sim.fires[&fire]);
    assert!((60.0..66.0).contains(&sim.vitals.food), "{:?}", sim.vitals);
}

#[test]
fn nobody_sleeps_by_day() {
    let (mut sim, _) = cabin(12.0);
    make_bed(&mut sim);
    lie_down(&mut sim);
    assert!(sim.sleep.is_none());
}

#[test]
fn the_cold_wakes_before_it_kills() {
    let (mut sim, feet) = cabin(21.0);
    sim.time += 10.0 * DAY;
    light_fire(&mut sim, feet + IVec3::new(3, 0, 3), 20.0);
    make_bed(&mut sim);
    lie_down(&mut sim);
    assert!(sleep(&mut sim) < 8.0);
    assert!(sim.vitals.warmth < 30.0 && sim.vitals.health == 100.0, "{:?}", sim.vitals);
    lie_down(&mut sim);
    assert!(sim.sleep.is_none(), "they went on sleeping, in the cold");
}

#[test]
fn hunger_and_wolves_wake() {
    let (mut sim, feet) = cabin(21.0);
    light_fire(&mut sim, feet + IVec3::new(3, 0, 3), 900.0);
    make_bed(&mut sim);
    sim.vitals.food = 5.0;
    lie_down(&mut sim);
    assert!(sleep(&mut sim) < 2.0);
    assert!(sim.vitals.food == 0.0 && sim.vitals.health > 99.0);

    sim.vitals.food = 100.0;
    // Fire would keep the wolf away.
    sim.world.set(feet + IVec3::new(3, 0, 3), Block::Campfire);
    sim.fires.clear();
    lie_down(&mut sim);
    sim.animals.all.push(Animal::at(Kind::Wolf, feet.as_vec3() + Vec3::new(2.5, 0.0, 0.5)));
    assert!(sleep(&mut sim) < 1.0);
    assert!(sim.since_hurt < 0.1 && sim.death.is_none());
}

#[test]
fn moving_gets_up() {
    let (mut sim, _) = cabin(21.0);
    make_bed(&mut sim);
    look(&mut sim, 0.9);
    let walk = Input { walk: Vec2::Y, ..Default::default() };
    // Keys that were down already don't.
    for _ in 0..20 {
        sim.tick(&Input { use_held: true, ..walk });
    }
    assert!(sim.sleep.is_some());
    sim.tick(&Input::default());
    assert!(sim.sleep.is_some());
    sim.tick(&walk);
    assert!(sim.sleep.is_none());
    sim.tick(&Input::default());
    lie_down(&mut sim);
    assert!(sim.sleep.is_some());
    // Clicking does too, without going right back to bed.
    for _ in 0..20 {
        sim.tick(&USE);
        assert!(sim.sleep.is_none());
    }
}

#[test]
fn snow_buries_a_bed() {
    let (mut sim, feet) = cabin(12.0);
    make_bed(&mut sim);
    let foot = feet + IVec3::Z;
    for y in 2..40 {
        sim.world.set(foot + IVec3::Y * y, Block::Air);
        sim.world.set(foot + IVec3::new(0, y, 1), Block::Air);
    }
    for _ in 0..600 {
        sim.time = 23.0 / 24.0 * DAY;
        sim.vitals.warmth = 100.0;
        sim.tick(&Input::default());
    }
    sim.world.add_snow(8.0);
    sim.tick(&Input::default());
    assert!(sim.world.buried(foot) > 4, "{}", sim.world.buried(foot));
    assert!(!sim.world.at(foot + IVec3::Y * 2).unwrap().is_snow());
    lie_down(&mut sim);
    assert!(sim.sleep.is_none());
}

#[test]
fn a_bed_is_in_the_way() {
    let (mut sim, feet) = cabin(12.0);
    make_bed(&mut sim);
    look(&mut sim, 0.0);
    let walk = Input { walk: Vec2::Y, ..Default::default() };
    for _ in 0..60 {
        sim.tick(&walk);
    }
    assert!(sim.player.pos.z - feet.z < 1.0 && sim.player.pos.y < feet.y as f32 + 0.1, "{}", sim.player.pos);
    // The ceiling is too low to jump.
    for z in 0..3 {
        sim.world.set(feet + IVec3::new(0, 2, z), Block::Air);
    }
    for _ in 0..60 {
        sim.tick(&Input { jump: true, ..walk });
    }
    assert!(sim.player.pos.z - feet.z > 1.0, "they can't jump onto it");
}

/// Dead, and back again.
fn die(sim: &mut Sim) {
    sim.vitals.health = 0.0;
    sim.tick(&Input::default());
    assert!(sim.death.is_some());
    sim.respawn();
    assert!(sim.death.is_none());
}

fn is_inside(sim: &Sim, corner: IVec3) -> bool {
    let d = sim.player.pos.floor().as_ivec3() - corner;
    (0..4).contains(&d.x) && (0..2).contains(&d.y) && (0..4).contains(&d.z)
}

/// Far enough for the bed to be unloaded.
fn go_far_away(sim: &mut Sim, corner: IVec3) {
    sim.player.pos = sim.world.prepare(corner.x + 500, corner.z);
    sim.tick(&Input::default());
    assert!(sim.world.at(corner).is_none());
}

#[test]
fn you_respawn_by_your_bed() {
    let (mut sim, corner) = cabin(23.0);
    make_bed(&mut sim);
    assert_eq!(sim.bed(), None, "nobody has slept in it");
    sleep_a_little(&mut sim);
    go_far_away(&mut sim, corner);
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    die(&mut sim);
    assert!(is_inside(&sim, corner), "{} isn't by {corner}", sim.player.pos);
    let pos = sim.player.pos;
    for _ in 0..30 {
        sim.tick(&Input::default());
    }
    assert!(sim.player.pos.distance(pos) < 0.1, "they didn't stay put");
    sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
    sim.tick(&Input { walk: Vec2::NEG_Y, ..Default::default() });
    assert_ne!(sim.player.pos, pos, "they're stuck");
}

#[test]
fn the_last_bed_slept_in_is_yours() {
    let (mut sim, corner) = cabin(23.0);
    make_bed(&mut sim);
    sleep_a_little(&mut sim);
    let other = corner + IVec3::new(3, 0, 1);
    sim.world.set(other, Block::BedSouth);
    sim.world.set(other + IVec3::Z, Block::BedHeadSouth);
    sim.player.pos = Point::from(corner.as_vec3() + Vec3::new(3.5, 0.001, 0.5));
    // By day they can't sleep in it, so it isn't theirs.
    let night = std::mem::replace(&mut sim.time, clear_year(&sim) + 0.5 * DAY);
    lie_down(&mut sim);
    assert_ne!(sim.bed(), Some(other + IVec3::Z));
    sim.time = night;
    sleep_a_little(&mut sim);
    assert_eq!(sim.bed(), Some(other + IVec3::Z));
    die(&mut sim);
    let x = sim.player.pos.x - corner.x;
    assert!(x >= 2.0, "{x}");
    // It's gone, and the other one isn't theirs any more.
    sim.world.set(other, Block::Air);
    sim.tick(&Input::default());
    assert_eq!((sim.bed(), beds(&sim)), (None, 1));
}

#[test]
fn without_a_bed_you_respawn_near_where_you_started() {
    let (mut sim, corner) = cabin(23.0);
    make_bed(&mut sim);
    sleep_a_little(&mut sim);
    sim.world.set(corner + IVec3::Z, Block::Air);
    assert_eq!(beds(&sim), 0);
    go_far_away(&mut sim, corner);
    die(&mut sim);
    // Near there, as the cabin is in the way: in the next clearing.
    assert!(!is_inside(&sim, corner));
    assert!(sim.player.pos.distance(corner.as_vec3()) < 500.0, "{}", sim.player.pos);
}
