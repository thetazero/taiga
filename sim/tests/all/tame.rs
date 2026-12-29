//! Tame deer, geese and hares, and how they get through a winter.

use crate::common::{self, load};
use glam::{IVec3, Vec3, Vec3Swizzles};
use taiga_sim::animals::Kind;
use taiga_sim::food::{Batch, Stored};
use taiga_sim::nests::{Egg, HATCHES, Nest};
use taiga_sim::player::EYE_HEIGHT;
use taiga_sim::torches::{Placed, TorchKind};
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Piece, Player, Point, Sim};

const NOON: f64 = 1.5 * DAY;
const MIDWINTER: f64 = 14.5 * DAY;
const MEAT: Item = Item::Meat(Meat::Game(Piece::Medium), Cure::Raw);

/// On a wide floor of stone, with nothing else around, and an animal this far in front of the player, who looks at it.
fn with(kind: Kind, time: f64, away: f32) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.time = time;
    let mut sim = load(&sim.save(), 3).unwrap();
    (sim.animals.spawning, sim.collapses, sim.flows) = (false, false, false);
    sim.animals.all.clear();
    let feet = sim.player.pos.floor().as_ivec3();
    common::level(&mut sim, feet, 14, -4..12, Block::Stone);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    let pos = sim.player.pos - Point::from(Vec3::Z * away);
    sim.animals.all.push(Animal::at(kind, pos));
    (sim.player.yaw, sim.player.pitch) = (0.0, -0.35);
    (sim, feet)
}

fn wait(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        (sim.vitals.health, sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

/// A closed shed of planks around the middle, with fodder in it.
fn shelter(sim: &mut Sim, feet: IVec3, fodder: Item) -> IVec3 {
    for (x, y, z) in (-2i32..=2).flat_map(|x| (0..=3).flat_map(move |y| (-2i32..=2).map(move |z| (x, y, z)))) {
        let is_wall = x.abs() == 2 || z.abs() == 2 || y == 3;
        sim.world.set(feet + IVec3::new(x, y, z), if is_wall { Block::Planks } else { Block::Air });
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Planks);
    }
    let crate_at = feet + IVec3::new(1, 0, 1);
    sim.world.set(crate_at, Block::Crate);
    let mut stored = Stored::new(fodder);
    stored.pile.add(Batch { rot: 0.0, count: 60 });
    sim.crates.insert(crate_at, stored);
    crate_at
}

fn tame(animal: &mut Animal) {
    (animal.life.tame, animal.food) = (true, 0.6);
}

/// Put walls around the player and the animal, so near that it's always in reach, or take them down.
fn pen(sim: &mut Sim, feet: IVec3, wall: Block) {
    for (x, z) in (-2i32..=2).flat_map(|x| (-4i32..=1).map(move |z| (x, z))) {
        if x.abs() == 2 || [-4, 1].contains(&z) {
            (0..3).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), wall));
        }
    }
}

/// Hold what's in hand out to the animal, wherever it walks, for this long or until it's tame.
fn feed(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        let animal = &sim.animals.all[0];
        if animal.life.tame {
            break;
        }
        let to = animal.pos + Vec3::Y * (animal.kind.size().1 / 2.0) - (sim.player.pos + Vec3::Y * EYE_HEIGHT);
        (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.atan2(to.xz().length()));
        sim.tick(&Input { use_held: true, ..Input::default() });
    }
}

#[test]
fn one_that_is_fed_enough_is_tame() {
    for (kind, item) in [
        (Kind::Deer, common::BERRIES),
        (Kind::Goose, Item::Grain),
        (Kind::Deer, Item::Fiber),
        (Kind::Hare, Item::Fiber),
    ] {
        let (mut sim, feet) = with(kind, NOON, 2.0);
        pen(&mut sim, feet, Block::Planks);
        sim.inventory.add(item, 50);
        (sim.vitals.food, sim.animals.all[0].food) = (50.0, 0.5);
        feed(&mut sim, 10);
        assert!(sim.animals.all[0].life.tame, "{kind:?}");
        let left = sim.inventory.count(item);
        assert!((30..50).contains(&left), "{left}");
        assert!(sim.animals.all[0].food > 0.5 && sim.vitals.food <= 50.0);
        // It stays, also by someone who holds out nothing, and comes along with whoever does.
        sim.inventory.take(item, left);
        wait(&mut sim, 3.0);
        assert!(sim.animals.all[0].pos.distance(sim.player.pos) < 7.0, "{kind:?}");
        pen(&mut sim, feet, Block::Air);
        sim.inventory.add(item, 1);
        sim.player.pos += Vec3::Z * 8.0;
        wait(&mut sim, 8.0);
        assert!(sim.animals.all[0].pos.distance(sim.player.pos) < 3.5, "{kind:?} {}", sim.animals.all[0].pos);
    }
}

#[test]
fn a_wolf_bites_who_feeds_it_until_it_is_tame_and_then_never_hunts_players() {
    let (mut sim, feet) = with(Kind::Wolf, NOON, 2.0);
    pen(&mut sim, feet, Block::Planks);
    sim.inventory.add(MEAT, 30);
    sim.animals.all[0].food = 0.5;
    let mut hurt = false;
    for _ in 0..15 {
        feed(&mut sim, 1);
        // Once it no longer charges from there, it backs off, and they go after it.
        let wolf = sim.animals.all[0].pos;
        sim.player.pos = wolf + (sim.player.pos - wolf).with_y(0.0).normalize() * 2.0;
        hurt |= sim.vitals.health < 100.0;
        sim.vitals.health = 100.0;
    }
    let wolf = &sim.animals.all[0];
    assert!(hurt && wolf.life.tame, "hurt: {hurt}, {} hearts", wolf.life.hearts);
    // Also hungry and at night.
    sim.inventory.take(MEAT, sim.inventory.count(MEAT));
    sim.time = 1.98 * DAY;
    sim.animals.all[0].food = 0.3;
    for _ in 0..10 * 60 {
        sim.tick(&Input::default());
        assert_eq!(sim.vitals.health, 100.0);
    }
    // It comes to who holds out meat, and eats what's in a crate.
    pen(&mut sim, feet, Block::Air);
    sim.inventory.add(MEAT, 1);
    sim.player.pos += Vec3::Z * 8.0;
    wait(&mut sim, 8.0);
    assert!(sim.animals.all[0].pos.distance(sim.player.pos) < 3.5, "{}", sim.animals.all[0].pos);
    sim.inventory.take(MEAT, 1);
    let mut stored = Stored::new(MEAT);
    stored.pile.add(Batch { rot: 0.0, count: 60 });
    let crate_at = feet + IVec3::new(2, 0, 6);
    sim.world.set(crate_at, Block::Crate);
    sim.crates.insert(crate_at, stored);
    wait(&mut sim, 15.0);
    assert!(sim.crates[&crate_at].pile.count() < 60 && sim.animals.all[0].food > 0.3);
}

#[test]
fn a_moose_with_one_heart_is_still_there_after_the_player_was_away_and_after_loading() {
    let (mut sim, feet) = with(Kind::Moose, NOON, 2.0);
    sim.inventory.add(Item::Fiber, 64);
    sim.animals.all[0].food = 0.5;
    pen(&mut sim, feet, Block::Planks);
    feed(&mut sim, 20);
    let had = sim.animals.all[0].life.hearts;
    assert!((1.0..2.0).contains(&had), "{had} at {}", sim.animals.all[0].pos - Point::from(feet.as_vec3()));
    sim.animals.spawning = true;
    let is_there = |sim: &Sim| {
        let is_it = |a: &Animal| a.kind == Kind::Moose && a.life.hearts == had && !a.life.tame;
        sim.animals.all.iter().any(|a| is_it(a) && a.pos.distance(feet.as_vec3()) < 7.0)
    };
    assert!(is_there(&sim));
    sim.player.pos += Vec3::new(200.0, 0.0, 0.0);
    sim.world.prepare(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
    wait(&mut sim, 40.0);
    assert!(is_there(&sim));
    let sim = load(&sim.save().reread().unwrap(), 3).unwrap();
    assert!(is_there(&sim));
}

#[test]
fn it_gets_more_for_as_long_as_the_button_is_held() {
    let (mut sim, _) = with(Kind::Deer, NOON, 2.0);
    sim.inventory.add(Item::Fiber, 50);
    sim.animals.all[0].food = 0.5;
    for _ in 0..60 {
        sim.tick(&Input { use_held: true, ..Input::default() });
    }
    assert!(sim.inventory.count(Item::Fiber) < 48);
}

#[test]
fn tame_ones_are_still_there_after_the_player_was_away_and_after_loading() {
    let (mut sim, feet) = with(Kind::Deer, NOON, 1.0);
    shelter(&mut sim, feet, Item::Fiber);
    sim.animals.spawning = true;
    tame(&mut sim.animals.all[0]);
    sim.animals.all[0].life.age = 50.0;
    let is_home = |sim: &Sim| {
        let mut tame = sim.animals.all.iter().filter(|a| a.life.tame);
        let home = tame.next().is_some_and(|a| a.pos.distance(feet.as_vec3()) < 4.0 && a.life.age >= 50.0);
        home && tame.next().is_none()
    };
    sim.player.pos += Vec3::new(200.0, 0.0, 0.0);
    sim.world.prepare(sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
    wait(&mut sim, 60.0);
    assert!(is_home(&sim));
    let mut sim = load(&sim.save().reread().unwrap(), 3).unwrap();
    assert!(is_home(&sim));
    wait(&mut sim, 10.0);
    assert!(is_home(&sim));
}

/// How much is left in the crate.
fn fodder(sim: &Sim) -> u32 {
    sim.crates.values().map(|s| s.pile.count()).sum()
}

#[test]
fn a_goose_goes_in_to_its_fodder_and_out_again_through_a_flap() {
    let (mut sim, feet) = with(Kind::Goose, NOON, 5.0);
    shelter(&mut sim, feet, Item::Grain);
    sim.world.set(feet - IVec3::Z * 2, Block::PineFlap);
    tame(&mut sim.animals.all[0]);
    sim.animals.all[0].food = 0.4;
    sim.player.pos += Vec3::Z * 10.0;
    let is_in = |sim: &Sim| {
        let to = (sim.animals.all[0].pos.floor().as_ivec3() - feet).abs();
        to.x < 2 && to.z < 2
    };
    let ate = (0..60).any(|_| {
        wait(&mut sim, 1.0);
        fodder(&sim) < 60
    });
    assert!(ate && is_in(&sim), "{}", sim.animals.all[0].pos);
    sim.animals.all[0].food = 1.0;
    let left = (0..240).any(|_| {
        wait(&mut sim, 1.0);
        !is_in(&sim)
    });
    assert!(left);
}

/// Where there are eggs in a shed, and how many.
fn nest(sim: &Sim, feet: IVec3) -> Option<(IVec3, u32)> {
    // They may have made it on the crate.
    let floor = (-2..=2).flat_map(|x| (-2..=2).map(move |z| IVec3::new(x, 0, z)));
    let around = floor.flat_map(|d| [feet + d, feet + d + IVec3::Y]);
    around.filter_map(|p| Some((p, sim.world.at(p)?.eggs()?.into()))).find(|&(_, eggs)| eggs > 0)
}

/// Whether one is alive some days later, or once it's done, and how much of its fodder is left.
fn winters(
    kind: Kind,
    fire: bool,
    count: usize,
    days: f64,
    is_done: fn(&Sim, IVec3) -> bool,
) -> (bool, u32, Sim, IVec3) {
    let (mut sim, feet) = with(kind, MIDWINTER, 0.0);
    let store = shelter(&mut sim, feet, Item::Fiber);
    let at = feet.as_vec3() + Vec3::new(0.5, 0.01, 0.5);
    sim.animals.all.clear();
    for i in 0..count {
        sim.animals
            .all
            .push(Animal::at(kind, at + Vec3::new((i % 3) as f32 * 0.4 - 0.4, 0.0, (i / 3 % 3) as f32 * 0.4)));
        tame(&mut sim.animals.all[i]);
        // Hungry, but fat enough to lay.
        sim.animals.all[i].food = 0.72;
    }
    sim.animals.spawning = true;
    sim.player.pos += Vec3::new(0.0, 0.0, 10.0);
    for _ in 0..(days * DAY) as u32 / 4 {
        if is_done(&sim, feet) {
            break;
        }
        if fire {
            let torch = feet + IVec3::new(-1, 0, -1);
            sim.world.set(torch, Block::LitTorch);
            sim.torches.insert(torch, Placed { kind: TorchKind::Torch, left: 100.0, lit: true });
        }
        wait(&mut sim, 4.0);
    }
    let left = sim.crates.get(&store).map_or(0, |s| s.pile.count());
    (sim.animals.all.iter().any(|a| a.life.tame), left, sim, feet)
}

#[test]
fn geese_stay_in_a_warm_shed_and_give_eggs_and_feathers() {
    // Each lays about an egg a day, so with this many, it doesn't take long.
    let (lives, left, sim, feet) =
        winters(Kind::Goose, true, 27, 1.0, |sim, feet| nest(sim, feet).is_some() && fodder(sim) < 60);
    assert!(lives && left < 60, "{left}");
    assert_eq!(sim.animals.all.iter().filter(|a| a.life.tame).count(), 27);
    let (nest, eggs) = nest(&sim, feet).expect("there's an egg");
    // From right above it, which is in the shed.
    let mut sim = load(&sim.save().reread().unwrap(), 3).unwrap();
    sim.player = Player::at(nest.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    sim.player.pitch = -1.55;
    wait(&mut sim, 1.0);
    sim.tick(&Input { use_held: true, ..Input::default() });
    assert_eq!(sim.world.at(nest), Some(Block::Nest));
    assert_eq!([Item::Egg, Item::Feather].map(|item| sim.inventory.count(item)), [eggs; 2]);
}

#[test]
fn a_tame_goose_sits_on_eggs_that_nobody_takes_until_they_hatch() {
    // When wild ones are away, and also if another laid them.
    let (mut sim, feet) = with(Kind::Goose, MIDWINTER, 0.0);
    shelter(&mut sim, feet, Item::Fiber);
    let goose = &mut sim.animals.all[0];
    goose.pos = Point::from(feet.as_vec3() + Vec3::new(1.5, 0.01, -0.5));
    tame(goose);
    goose.life.id = 900_000;
    let place = feet - IVec3::X;
    // Its own bed, and two for the goslings.
    for bed in [place, place - IVec3::Z, feet - IVec3::Z] {
        sim.world.set(bed, Block::SmallBed);
    }
    let mut nest = Nest::new(Kind::Goose, 0, (place.as_vec3().xz() + 0.5).into());
    // It takes longer than it's warm for without her.
    let egg = Egg { tame: true, ..Egg::warmed(HATCHES - 180.0) };
    (nest.place, nest.built, nest.eggs) = (Some(place), true, vec![egg; 2]);
    sim.animals.ecology.nests = vec![nest];
    sim.animals.spawning = true;
    sim.player.pos += Vec3::Z * 10.0;
    let chicks =
        |sim: &Sim| sim.animals.all.iter().filter(|a| a.is_chick() && a.life.tame).cloned().collect::<Vec<_>>();
    let hatched = (0..400).any(|_| {
        wait(&mut sim, 1.0);
        chicks(&sim).len() == 2
    });
    assert!(hatched, "{:?}", sim.animals.ecology.nests);
    let mut sim = load(&sim.save().reread().unwrap(), 3).unwrap();
    wait(&mut sim, 5.0);
    let chicks = chicks(&sim);
    assert_eq!(chicks.len(), 2);
    let is_home = |c: &Animal| c.pos.distance(feet.as_vec3()) < 3.0;
    assert!(chicks.iter().all(|c| c.life.mother == 900_000 && is_home(c)));
}

/// A storm doesn't pass, and deer, one of them tame, are out in it for some days, or in a heated shed.
fn storm(sheltered: bool, days: f64) -> Sim {
    let storm = common::worst_storm(&common::new(3));
    let (mut sim, feet) = with(Kind::Deer, storm, 0.0);
    assert!(sim.weather().outdoors(feet.as_vec3()) < -45.0);
    shelter(&mut sim, feet, Item::Fiber);
    let fire = feet + IVec3::new(-1, 0, -1);
    sim.world.set(fire, Block::LitCampfire);
    // Or they'd choke on the smoke.
    sim.world.set(fire + IVec3::Y * 3, Block::Air);
    let hold = |sim: &mut Sim, seconds: f64| {
        for _ in 0..(seconds / 4.0) as u32 {
            sim.fires.insert(fire, 300.0);
            wait(sim, 4.0);
            sim.time = storm;
        }
    };
    sim.animals.all.clear();
    sim.player.pos += Vec3::Z * 10.0;
    // It takes the shed a while to get warm.
    if sheltered {
        hold(&mut sim, 60.0);
    }
    let at = feet.as_vec3() + if sheltered { Vec3::new(0.5, 0.01, 0.5) } else { Vec3::new(8.5, 0.01, 0.5) };
    sim.animals.all = vec![Animal::at(Kind::Deer, at), Animal::at(Kind::Deer, at)];
    tame(&mut sim.animals.all[0]);
    sim.animals.all[1].food = 0.6;
    hold(&mut sim, days * DAY);
    sim
}

#[test]
fn storms_weaken_wild_and_tame_ones_outdoors_but_not_in_a_heated_shed() {
    let health = |sim: &Sim| sim.animals.all.iter().map(|a| a.health).collect::<Vec<_>>();
    let out = health(&storm(false, 0.2));
    assert!(out.len() == 2 && out.iter().all(|&h| h < 0.92 * Kind::Deer.health() && h > 0.0), "{out:?}");
    assert!((out[0] - out[1]).abs() < 2.0, "{out:?}");
    let warm = health(&storm(true, 0.2));
    assert!(warm.len() == 2 && warm.iter().all(|&h| h > 0.99 * Kind::Deer.health()), "{warm:?}");
}

#[test]
fn they_come_home_to_their_beds_at_night() {
    let (mut sim, feet) = with(Kind::Goose, NOON, 0.0);
    let (small, large) = (feet + IVec3::new(5, 0, 2), feet + IVec3::new(-6, 0, 2));
    sim.world.set(small, Block::SmallBed);
    sim.world.set(large, Block::LargeBedEast);
    sim.world.set(large + IVec3::X, Block::LargeBedWest);
    sim.animals.all.push(Animal::at(Kind::Deer, sim.player.pos));
    sim.animals.all.iter_mut().for_each(tame);
    wait(&mut sim, 3.0);
    assert!(sim.animals.all.iter().all(|a| !a.wants_bed() && !a.asleep));
    // They're still theirs after loading.
    let mut sim = load(&sim.save().reread().unwrap(), 3).unwrap();
    sim.animals.spawning = false;
    assert!(sim.animals.all.iter().all(|a| !a.wants_bed()));
    // It's dark, but not yet so late that they'd sleep wherever they are.
    sim.time = MIDWINTER + 0.3 * DAY;
    let middles = [small.as_vec3() + Vec3::new(0.5, 0.0, 0.5), large.as_vec3() + Vec3::new(1.0, 0.0, 0.5)];
    let is_home = |sim: &Sim| sim.animals.all.iter().zip(middles).all(|(a, bed)| a.asleep && a.pos.distance(bed) < 0.4);
    for _ in 0..30 {
        if is_home(&sim) {
            break;
        }
        wait(&mut sim, 1.0);
    }
    assert!(is_home(&sim), "{:?}", sim.animals.all.iter().map(|a| (a.pos, a.asleep)).collect::<Vec<_>>());
}

/// Whether a tame hare that has a bed on bare ground in a storm sleeps in that before long, or in a burrow, on such ground.
fn sleeps_in_a_storm(ground: Block, in_bed: bool) -> bool {
    let storm = common::worst_storm(&common::new(3));
    let (mut sim, feet) = with(Kind::Hare, storm, 0.0);
    common::level(&mut sim, feet, 14, -4..12, ground);
    let bed = feet + IVec3::X * 2;
    sim.world.set(bed, Block::SmallBed);
    tame(&mut sim.animals.all[0]);
    sim.player.pos += Vec3::Z * 12.0;
    (0..120).any(|_| {
        wait(&mut sim, 1.0);
        sim.time = storm;
        let hare = &sim.animals.all[0];
        let is_there = if in_bed {
            hare.pos.distance(bed.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) < 0.6
        } else {
            hare.pos.y < feet.y as f32 - 0.5
        };
        hare.asleep && !hare.wants_bed() && is_there
    })
}

#[test]
fn a_hare_whose_bed_is_too_cold_sleeps_in_a_burrow_if_it_can_dig_one() {
    assert!(sleeps_in_a_storm(Block::Dirt, false));
    assert!(sleeps_in_a_storm(Block::Stone, true));
}
