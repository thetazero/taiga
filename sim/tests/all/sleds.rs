//! Sleds carry crates with what's in them, easily on snow.

use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::food::CRATE_HOLDS;
use taiga_sim::sleds::{Loaded, Puller};
use taiga_sim::{Animal, Block, DAY, Input, Item, Player, Point, Sim, Sled, Vessel};

/// How many fit on one.
const CRATES: usize = 4;

const LOG: Item = Item::Block(Block::SpruceLog);
const CRATE: Item = Item::Block(Block::Crate);

/// On flat, open ground, looking along -z.
fn flat(snow: Option<Block>) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-12..=12).flat_map(|x| (-20..=14).map(move |z| (x, z))) {
        for y in -4..12 {
            let block = match y {
                0 => snow.unwrap_or(Block::Air),
                y if y < 0 => Block::Dirt,
                _ => Block::Air,
            };
            sim.world.set(middle + IVec3::new(x, y, z), block);
        }
    }
    sim.player = Player::at(middle.as_vec3() + Vec3::new(0.5, 1.0, 8.5));
    walk(&mut sim, Vec2::ZERO, 1.0);
    (sim, middle)
}

fn walk(sim: &mut Sim, walk: Vec2, seconds: f32) -> f32 {
    let start = sim.player.pos;
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input { walk, ..Default::default() });
    }
    (sim.player.pos - start).with_y(0.0).length()
}

fn look_at(sim: &mut Sim, p: impl Into<Point>) {
    let to = (p.into() - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
}

fn hold(sim: &mut Sim, item: Option<Item>) {
    let slot = sim.inventory.slots().iter().position(|s| s.map(|s| s.0) == item).expect("there's such a slot");
    sim.inventory.select(slot);
}

fn press(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

fn dig(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    sim.tick(&Input::default());
}

/// Put a sled two blocks ahead.
fn place(sim: &mut Sim) {
    sim.inventory.add(Item::Sled, 1);
    hold(sim, Some(Item::Sled));
    let ahead = sim.player.pos + Vec3::new(0.0, -0.2, -2.0);
    look_at(sim, ahead);
    press(sim);
    walk(sim, Vec2::ZERO, 0.5);
    assert_eq!((sim.sleds.len(), sim.inventory.count(Item::Sled)), (1, 0));
}

fn look_at_frame(sim: &mut Sim) {
    let p = sim.sleds[0].drawn(1.0).0 + Vec3::Y * 0.15;
    look_at(sim, p);
}

/// Put crates full of logs on it, and take its rope.
fn load(sim: &mut Sim) -> u32 {
    sim.inventory.add(CRATE, CRATES as u32);
    sim.inventory.add(LOG, 1000);
    for _ in 0..CRATES {
        hold(sim, Some(CRATE));
        look_at_frame(sim);
        press(sim);
    }
    assert_eq!(sim.inventory.count(CRATE), 0);
    hold(sim, Some(LOG));
    for i in 0..CRATES {
        let at = sim.sleds[0].drawn(1.0).0 + taiga_sim::Sled::turn(sim.sleds[0].yaw) * sim.sleds[0].crate_at(i);
        look_at(sim, at + Vec3::Y * 0.6);
        press(sim);
    }
    let left = sim.inventory.count(LOG);
    sim.inventory.take(LOG, left);
    1000 - left
}

fn take_rope(sim: &mut Sim) {
    // Where the frame sticks out at the side.
    let side = taiga_sim::Sled::turn(sim.sleds[0].yaw) * Vec3::new(0.0, 0.2, 0.71);
    let at = sim.sleds[0].drawn(1.0).0 + side;
    look_at(sim, at);
    press(sim);
}

#[test]
fn loaded_sleds_are_easier_than_carrying_but_not_in_summer() {
    let pulled = |snow| {
        let (mut sim, _) = flat(snow);
        place(&mut sim);
        let logs = load(&mut sim);
        assert!(logs as f32 * LOG.weight() > 3.8 * CRATE_HOLDS, "{logs}");
        take_rope(&mut sim);
        assert!(sim.sleds[0].pulled.is_some());
        // Away from it.
        (sim.player.yaw, sim.player.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        let start = sim.sleds[0].pos;
        let far = walk(&mut sim, Vec2::Y, 4.0);
        assert!(sim.sleds[0].pulled.is_some() && sim.sleds[0].pos.distance(start) > 0.3);
        (far, logs)
    };
    let carried = |snow, logs| {
        let (mut sim, _) = flat(snow);
        sim.inventory.add(LOG, logs);
        sim.player.yaw = std::f32::consts::FRAC_PI_2;
        walk(&mut sim, Vec2::Y, 4.0)
    };
    for snow in [Block::of_snow(3, true), Block::of_snow(3, false)] {
        let (far, logs) = pulled(Some(snow));
        let with_all = carried(Some(snow), logs);
        assert!(far > 1.5 * with_all, "{far} and {with_all} on {snow:?}");
    }
    let (far, logs) = pulled(None);
    assert!(far < carried(None, logs));
}

#[test]
fn full_crates_are_loaded_and_unloaded() {
    let (mut sim, middle) = flat(Some(Block::of_snow(2, true)));
    place(&mut sim);
    let p = middle + IVec3::new(2, 0, 7);
    sim.world.set(p, Block::Crate);
    sim.inventory.add(LOG, 9);
    hold(&mut sim, Some(LOG));
    look_at(&mut sim, p.as_vec3() + 0.5);
    press(&mut sim);
    assert_eq!(sim.crates[&p].pile.count(), 9);
    dig(&mut sim, 120);
    assert_eq!((sim.world.at(p), sim.crates.len()), (Some(Block::Air), 0));
    let on_sled = |sim: &Sim| sim.sleds[0].crates.iter().flatten().filter_map(|l| l.stored.clone()).collect::<Vec<_>>();
    assert_eq!(on_sled(&sim)[0].pile.count(), 9);

    // It's all saved.
    let loaded = common::load(&sim.save(), 4).expect("it loads");
    assert_eq!(on_sled(&loaded), on_sled(&sim));
    assert!((loaded.sleds[0].pos - sim.sleds[0].pos).length() < 0.01);

    // The sled can't be taken with it.
    take_rope(&mut sim);
    take_rope(&mut sim);
    dig(&mut sim, 120);
    assert_eq!(sim.sleds.len(), 1);
    let i = sim.sleds[0].crates.iter().position(Option::is_some).expect("there's one");
    let at = sim.sleds[0].drawn(1.0).0 + taiga_sim::Sled::turn(sim.sleds[0].yaw) * sim.sleds[0].crate_at(i);
    look_at(&mut sim, at + Vec3::Y * 0.5);
    dig(&mut sim, 300);
    let (&p, stored) = sim.crates.iter().next().expect("it's on the ground");
    assert_eq!((sim.world.at(p), stored.pile.count()), (Some(Block::Crate), 9));
    assert!(sim.drops.is_empty() && on_sled(&sim).is_empty());

    look_at_frame(&mut sim);
    dig(&mut sim, 60);
    walk(&mut sim, Vec2::ZERO, 1.0);
    assert!(sim.sleds.is_empty());
    let dropped = sim.drops.iter().filter(|d| d.item == Item::Sled).count() as u32;
    assert_eq!(dropped + sim.inventory.count(Item::Sled), 1);
}

#[test]
fn sleds_stay_where_they_are_left_and_get_up_hills() {
    let (mut sim, middle) = flat(Some(Block::of_snow(3, true)));
    for x in -12..=12 {
        for z in -20..=0 {
            sim.world.set(middle + IVec3::new(x, 0, z), Block::Dirt);
        }
    }
    place(&mut sim);
    let start = sim.sleds[0].pos;
    walk(&mut sim, Vec2::ZERO, 2.0);
    // The snow under it may melt.
    assert!((sim.sleds[0].pos - start).with_y(0.0).length() < 0.01);
    take_rope(&mut sim);
    // Around it, up the step.
    (sim.player.yaw, sim.player.pitch) = (0.6, 0.0);
    for _ in 0..240 {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input { walk: Vec2::Y, jump: true, ..Default::default() });
    }
    let sled = &sim.sleds[0];
    assert!(sled.pulled.is_some() && sled.pos.y >= middle.y as f32 + 1.0, "{} from {middle}", sled.pos);
    assert!(sled.pos.z - middle.z < 0.0);
}

/// On a lake on a day, with a sled and nothing else by them.
fn on_ice(day: f64) -> (Sim, IVec3) {
    let p = common::shallows();
    let mut sim = common::new(3);
    sim.time = day * DAY;
    sim.player.pos = Point::from(p.as_vec3() + Vec3::new(0.5, 1.01, 0.5));
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(p.x, p.z);
    clear_snow(&mut sim, p);
    (sim, p)
}

/// Snow on the ice is in the way.
fn clear_snow(sim: &mut Sim, p: IVec3) {
    for (x, y, z) in (-4..=4).flat_map(|x| (1..4).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        let above = p + IVec3::new(x, y, z);
        if sim.world.at(above).is_some_and(Block::is_snow) {
            sim.world.set(above, Block::Air);
        }
    }
}

#[test]
fn heavy_sleds_break_thin_ice_and_are_hauled_out() {
    let days = (0..200).map(|i| 6.0 + f64::from(i) * 0.03);
    let is_thin = |day: &f64| {
        let (sim, p) = on_ice(*day);
        (-1..=1).all(|x| (-3..=1).all(|z| sim.world.at(p + IVec3::new(x, 0, z)) == Some(Block::Ice)))
    };
    let thin = days.into_iter().find(is_thin).expect("ice");
    let holes = |sim: &Sim, p: IVec3| {
        let around = (-1..=1).flat_map(|x| (-3..=1).map(move |z| p + IVec3::new(x, 0, z)));
        around.filter(|&q| sim.world.at(q).is_some_and(Block::is_water)).count()
    };

    let (mut sim, p) = on_ice(thin);
    place(&mut sim);
    assert_eq!(holes(&sim, p), 0, "it's empty");
    // Ice rarely gets that thick.
    let (mut thick, q) = on_ice(11.0);
    for (x, z) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x, z))) {
        thick.world.set(q + IVec3::new(x, 0, z), Block::Planks);
    }
    place(&mut thick);
    load(&mut thick);
    walk(&mut thick, Vec2::ZERO, 2.0);
    assert_eq!(holes(&thick, q), 0, "planks hold it");

    // Not by hand, as the player would fall in with all of it.
    sim.sleds[0].crates = thick.sleds[0].crates.clone();
    walk(&mut sim, Vec2::ZERO, 2.0);
    assert!(holes(&sim, p) > 0);
    let sled = &sim.sleds[0];
    assert_eq!(sled.crates, thick.sleds[0].crates, "nothing is lost");
    let top = p.y as f32 + 1.0;
    assert!(sled.pos.y < top - 0.5, "it sinks: {} of {top}", sled.pos.y);

    // It floats once it's unloaded, and comes out where the ice holds it.
    for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
        let at = p + IVec3::new(x, 0, z);
        if sim.world.at(at) == Some(Block::Ice) {
            sim.world.set(at, Block::Planks);
        }
    }
    sim.sleds[0].crates = Default::default();
    walk(&mut sim, Vec2::ZERO, 3.0);
    assert!(sim.sleds[0].pos.y > top - 0.5, "it floats: {} of {top}", sim.sleds[0].pos.y);
    // Some may have fallen.
    clear_snow(&mut sim, p);
    take_rope(&mut sim);
    assert!(sim.sleds[0].pulled.is_some());
    (sim.player.yaw, sim.player.pitch) = (std::f32::consts::PI, 0.0);
    walk(&mut sim, Vec2::Y, 2.0);
    assert!(sim.sleds[0].pulled.is_some() && sim.sleds[0].pos.y >= top, "{} of {top}", sim.sleds[0].pos.y);
}

#[test]
fn sleds_come_out_of_deep_snow() {
    let (mut sim, middle) = flat(None);
    place(&mut sim);
    // As much as falls in days that the player is away.
    for (x, y, z) in (-1..=1).flat_map(|x| (0..3).flat_map(move |y| (5..=7).map(move |z| (x, y, z)))) {
        sim.world.set(middle + IVec3::new(x, y, z), Block::Snow);
    }
    walk(&mut sim, Vec2::ZERO, 0.5);
    let y = sim.sleds[0].pos.y;
    assert!(y > middle.y as f32 + 2.5, "{y} of {}", middle.y);
}

#[test]
fn sleds_glide_over_the_edges_of_steps() {
    let (mut sim, middle) = flat(Some(Block::of_snow(3, true)));
    for (x, z) in (1..=12).flat_map(|x| (-20..=14).map(move |z| (x, z))) {
        sim.world.set(middle + IVec3::new(x, 0, z), Block::Air);
        sim.world.set(middle + IVec3::new(x, -1, z), Block::of_snow(3, true));
    }
    place(&mut sim);
    load(&mut sim);
    take_rope(&mut sim);
    let glides = sim.slows();
    // Its middle is over the edge.
    sim.sleds[0].pos.x = (middle.x as f32 + 1.2).into();
    walk(&mut sim, Vec2::ZERO, 0.1);
    assert!(sim.sleds[0].pulled.is_some() && sim.sleds[0].pos.y > middle.y as f32, "it's still up there");
    assert!(sim.slows() < glides + 0.01, "{} and {glides}", sim.slows());
}

#[test]
fn they_float_without_bobbing() {
    let (mut sim, middle) = flat(None);
    sim.flows = false;
    for (x, z) in (-12..=12).flat_map(|x| (-20..=0).map(move |z| (x, z))) {
        sim.world.set(middle + IVec3::new(x, -1, z), Block::Water);
        // Shallow to one side, and deep to the other.
        if x > 0 {
            (2..=3).for_each(|y| sim.world.set(middle + IVec3::new(x, -y, z), Block::Water));
        }
    }
    for x in [-6.5, 6.5] {
        sim.sleds.push(Sled::at(middle.as_vec3() + Vec3::new(x, 0.0, -8.5), 0.0));
    }
    walk(&mut sim, Vec2::ZERO, 4.0);
    let start: Vec<_> = sim.sleds.iter().map(|s| s.pos).collect();
    for _ in 0..60 {
        sim.tick(&Input::default());
        for (sled, start) in sim.sleds.iter().zip(&start) {
            assert!(sled.pos.distance(*start) < 0.005, "from {start} to {}", sled.pos);
            let deep = middle.y as f32 - 0.125 - sled.pos.y;
            assert!((0.03..0.1).contains(&deep), "{deep}");
        }
    }
}

#[test]
fn loaded_ones_sink_and_come_up_when_emptied() {
    let (mut sim, middle) = flat(None);
    sim.flows = false;
    for (x, y, z) in (-12..=12).flat_map(|x| (1..=3).flat_map(move |y| (-20..=0).map(move |z| (x, -y, z)))) {
        sim.world.set(middle + IVec3::new(x, y, z), Block::Water);
    }
    place(&mut sim);
    load(&mut sim);
    let full = std::mem::take(&mut sim.sleds[0].crates);
    let sled = |x: f32, crates| {
        let mut sled = Sled::at(middle.as_vec3() + Vec3::new(x, 0.0, -8.5), 0.0);
        sled.crates = crates;
        sled
    };
    let just_crates = std::array::from_fn(|i| (i < 4).then(Loaded::default));
    let one_full = std::array::from_fn(|i| full[0].clone().filter(|_| i == 0));
    sim.sleds = vec![sled(-6.5, Default::default()), sled(-2.5, just_crates), sled(2.5, one_full), sled(6.5, full)];
    walk(&mut sim, Vec2::ZERO, 6.0);
    let depth = |sim: &Sim, i: usize| middle.y as f32 - sim.sleds[i].pos.y;
    for i in 0..4 {
        let deep = depth(&sim, i);
        assert!(if i < 2 { deep < 0.3 } else { deep > 2.9 }, "sled {i} is {deep} deep");
    }
    sim.sleds[3].crates = Default::default();
    walk(&mut sim, Vec2::ZERO, 4.0);
    assert!(depth(&sim, 3) < 0.3, "{}", depth(&sim, 3));
}

/// How far a sled with four crates of logs gets in this many seconds: with the player, or a tame deer that they lead.
fn hauled(snow: Option<Block>, by_deer: bool, seconds: f32) -> f32 {
    let (mut sim, middle) = flat(snow);
    place(&mut sim);
    load(&mut sim);
    take_rope(&mut sim);
    if by_deer {
        harness(&mut sim);
        sim.inventory.add(Item::Fiber, 1);
        hold(&mut sim, Some(Item::Fiber));
    }
    // Along z, where it's open the farthest.
    sim.player.pos = Point::from(sim.sleds[0].pos - Point::from(Vec3::Z * 2.0));
    let start = sim.sleds[0].pos;
    (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
    for _ in 0..(seconds * 60.0) as u32 {
        // Not out of its sight, nor off the open ground.
        let waits = by_deer && sim.player.pos.distance(sim.animals.all[0].pos) > 6.0;
        let ahead = sim.player.pos.z - middle.z > -18.0 && !waits;
        walk(&mut sim, if ahead { Vec2::Y } else { Vec2::ZERO }, 0.017);
    }
    assert!(sim.sleds[0].pulled.is_some());
    (sim.sleds[0].pos - start).with_y(0.0).length()
}

/// Tie the sled that the player pulls to a tame deer, which is put next to it.
fn harness(sim: &mut Sim) {
    let mut deer = Animal::at(Kind::Deer, sim.sleds[0].pos + Vec3::X * 2.0);
    (deer.life.tame, deer.food) = (true, 1.0);
    sim.animals.all = vec![deer];
    sim.inventory.add(Item::Stick, 1);
    hold(sim, Some(Item::Stick));
    press_deer(sim);
    assert!(matches!(sim.sleds[0].pulled, Some(Puller::Animal(_))), "{:?}", sim.sleds[0].pulled);
}

fn press_deer(sim: &mut Sim) {
    let deer = sim.animals.all[0].pos;
    sim.player.pos = deer + Vec3::Z * 1.8;
    look_at(sim, deer + Vec3::Y * 0.9);
    press(sim);
}

#[test]
fn deer_haul_faster_than_players() {
    for snow in [Some(Block::of_snow(3, true)), Some(Block::of_snow(3, false)), None] {
        let [alone, with_deer] = [false, true].map(|by_deer| hauled(snow, by_deer, 5.0));
        let times = if snow.is_some() { 1.1 } else { 2.5 };
        assert!(with_deer > times * alone, "{with_deer} and {alone} on {snow:?}");
    }
}

#[test]
fn a_deer_waits_with_its_sled_until_the_rope_is_taken_back() {
    let (mut sim, _) = flat(Some(Block::of_snow(3, true)));
    place(&mut sim);
    take_rope(&mut sim);
    harness(&mut sim);
    let before = sim.sleds[0].pos;
    walk(&mut sim, Vec2::ZERO, 10.0);
    assert!(sim.sleds[0].pos.distance(before) < 0.5);
    // It's still in harness after loading.
    let mut sim = common::load(&sim.save().reread().unwrap(), 4).unwrap();
    walk(&mut sim, Vec2::ZERO, 0.5);
    assert!(matches!(sim.sleds[0].pulled, Some(Puller::Animal(_))));
    press_deer(&mut sim);
    assert!(matches!(sim.sleds[0].pulled, Some(Puller::Player(_))));
    press_deer(&mut sim);
    assert!(matches!(sim.sleds[0].pulled, Some(Puller::Animal(_))));
    sim.animals.all[0].health = 0.0;
    walk(&mut sim, Vec2::ZERO, 0.1);
    assert_eq!(sim.sleds[0].pulled, None);
}

#[test]
fn deer_are_milked_in_harness() {
    let (mut sim, _) = flat(None);
    place(&mut sim);
    take_rope(&mut sim);
    harness(&mut sim);
    sim.animals.all[0].life.milk = 1.0;
    sim.inventory.add(Item::Block(Block::Pot), 1);
    hold(&mut sim, Some(Item::Block(Block::Pot)));
    press_deer(&mut sim);
    assert!(sim.inventory.slots().iter().flatten().any(|s| s.0 == Item::Milk(Vessel::Pot)));
    assert!(matches!(sim.sleds[0].pulled, Some(Puller::Animal(_))));
}

#[test]
fn only_tame_grown_deer_are_harnessed() {
    for (kind, tame, age) in [(Kind::Deer, false, 1000.0), (Kind::Deer, true, 1.0), (Kind::Goose, true, 1000.0)] {
        let (mut sim, _) = flat(None);
        place(&mut sim);
        take_rope(&mut sim);
        let mut animal = Animal::at(kind, sim.sleds[0].pos + Vec3::X * 2.0);
        (animal.life.tame, animal.life.age) = (tame, age);
        sim.animals.all = vec![animal];
        press_deer(&mut sim);
        assert!(!matches!(sim.sleds[0].pulled, Some(Puller::Animal(_))), "{kind:?}, tame: {tame}, {age} days old");
    }
}
