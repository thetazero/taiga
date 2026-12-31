//! Trains: an engine car pulls what's coupled to it along rails.

use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::block::EngineSize;
use taiga_sim::food::{Batch, CRATE_HOLDS, Stored};
use taiga_sim::sleds::{Loaded, SledKind};
use taiga_sim::trains::{Link, Motor};
use taiga_sim::{Action, Block, Input, Item, Player, Sim, Sled};

const LOG: Item = Item::Block(Block::SpruceLog);
const ENGINE: Item = Item::Block(Block::MediumEngine);
/// How far apart coupled cars are.
const APART: f32 = 4.0;

/// Flat, open ground, and the cell in the middle of it, over the ground.
fn flat() -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in -2..8 {
            sim.world.set(middle + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    sim.entities.me.player = Player::at(middle.as_vec3() + Vec3::new(3.5, 0.0, 10.5));
    pass(&mut sim, Vec2::ZERO, 0.5);
    (sim, middle)
}

fn pass(sim: &mut Sim, walk: Vec2, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.entities.me.vitals.warmth = 100.0;
        sim.tick(&Input { walk, ..Default::default() });
    }
}

/// Click on a point with something in hand, or nothing.
fn click(sim: &mut Sim, item: Option<Item>, at: Vec3) {
    if let Some(item) = item {
        sim.entities.me.inventory.add(item, 1);
        assert!(sim.entities.me.inventory.take_in_hand(item), "there's no {item:?}");
    } else {
        let empty = (0..9).find(|&slot| sim.entities.me.inventory.slots()[slot].is_none()).unwrap();
        sim.entities.me.inventory.select(empty);
    }
    let to = (at - sim.entities.me.player.eye(1.0)).normalize();
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

/// Along z from the first, towards -z.
fn lay(sim: &mut Sim, first: IVec3, count: i32) {
    (0..count).for_each(|i| sim.world.set(first - IVec3::Z * i, Block::SteelRails));
}

/// Put a train there, with its engine car first, that's headed for -z, and has as many cars, full of crates.
fn put_train(sim: &mut Sim, at: IVec3, cars: usize) {
    for i in 0..=cars {
        let pos = at.as_vec3() + Vec3::new(0.5, 0.1, 0.5 + APART * i as f32);
        let mut car = Sled::at(pos, 0.0);
        (car.kind, car.links) = (SledKind::TrainCar, [Link::Coupled; 2]);
        if i == 0 {
            (car.kind, car.links[0]) = (SledKind::EngineCar, Link::Open);
            car.motor = Some(Motor::new(EngineSize::Medium.holds()));
        } else {
            for place in &mut car.crates {
                let mut stored = Stored::new(LOG);
                stored.pile.add(Batch { rot: 0.0, count: (CRATE_HOLDS / LOG.weight()) as u32 });
                *place = Some(Loaded { stored: Some(stored), chest: None, ..Default::default() });
            }
        }
        if i == cars {
            car.links[1] = Link::Open;
        }
        sim.entities.sleds.push(car);
    }
}

/// Have the player drive, looking ahead.
fn board(sim: &mut Sim) {
    sim.entities.sleds[0].rider = Some(sim.entities.me.id);
    (sim.entities.me.player.seated, sim.entities.me.player.yaw, sim.entities.me.player.pitch) =
        (true, sim.entities.sleds[0].yaw, 0.0);
}

fn is_coupled(sim: &Sim) -> bool {
    sim.entities.sleds[0].links.contains(&Link::Coupled) && sim.entities.sleds[1].links.contains(&Link::Coupled)
}

/// All that a player does with one, from putting it on rails to a save.
#[test]
fn trains_are_put_together_driven_and_taken_apart() {
    let (mut sim, middle) = flat();
    lay(&mut sim, middle + IVec3::Z * 14, 36);
    let on = |z: f32| middle.as_vec3() + Vec3::new(0.5, 0.1, z);
    sim.entities.me.player.pos = (middle.as_vec3() + Vec3::new(2.5, 0.0, 9.0)).into();
    click(&mut sim, Some(Item::EngineCar), on(6.5));
    click(&mut sim, Some(Item::TrainCar), on(11.5));
    assert_eq!(
        sim.entities.sleds.iter().map(|s| s.kind).collect::<Vec<_>>(),
        [SledKind::EngineCar, SledKind::TrainCar]
    );
    let empty = sim.entities.sleds[0].weight();
    let floor = |sim: &Sim, i: usize| (sim.entities.sleds[i].pos + Vec3::Y * 0.31).raw();

    // Without an engine, it goes nowhere.
    let at = floor(&sim, 0);
    click(&mut sim, None, at);
    assert_eq!(sim.entities.sleds[0].rider, Some(sim.entities.me.id));
    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (sim.entities.sleds[0].yaw, 0.0);
    let start = sim.entities.sleds[0].pos;
    pass(&mut sim, Vec2::Y, 1.0);
    assert!(sim.entities.sleds[0].pos.distance(start) < 0.01);
    sim.act(&Action::GetOut);
    sim.tick(&Input::default());
    sim.entities.me.player.pos = (middle.as_vec3() + Vec3::new(2.5, 0.0, 9.0)).into();
    pass(&mut sim, Vec2::ZERO, 0.3);

    click(&mut sim, Some(ENGINE), at);
    assert_eq!(sim.entities.sleds[0].weight(), empty + ENGINE.weight());
    click(&mut sim, Some(Item::Coal), at + Vec3::Y * 0.3);
    assert!(sim.entities.sleds[0].motor.unwrap().burns());
    let at = floor(&sim, 1);
    let before = sim.entities.sleds[1].weight();
    for block in [Block::Crate, Block::Chest] {
        click(&mut sim, Some(Item::Block(block)), at);
    }
    let on_it = [Block::Crate, Block::Chest].map(|block| Item::Block(block).weight());
    assert!((sim.entities.sleds[1].weight() - before - on_it[0] - on_it[1]).abs() < 0.001);
    // What's in the chest weighs on it too.
    let chest = sim.entities.sleds[1].pos
        + sim.entities.sleds[1].turned(1.0) * sim.entities.sleds[1].crate_at(1)
        + Vec3::Y * 0.3;
    click(&mut sim, None, chest.raw());
    assert!(sim.entities.me.open_chest.is_some());
    sim.entities.me.inventory.add(Item::Rock, 5);
    let slot = sim.entities.me.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == Item::Rock)).unwrap();
    sim.with_chest(|sim| sim.entities.me.inventory.send_across(slot));
    assert!((sim.entities.sleds[1].weight() - before - on_it[0] - on_it[1] - 5.0 * Item::Rock.weight()).abs() < 0.001);
    sim.entities.me.open_chest = None;

    // They couple as the engine car backs into the other.
    board(&mut sim);
    let backs = if sim.entities.sleds[0].yaw.cos() > 0.0 { Vec2::NEG_Y } else { Vec2::Y };
    for _ in 0..30 {
        if !is_coupled(&sim) {
            pass(&mut sim, backs, 0.1);
        }
    }
    assert!(is_coupled(&sim), "{:?}", sim.entities.sleds.iter().map(|s| (s.pos, s.links)).collect::<Vec<_>>());
    pass(&mut sim, -backs, 2.0);
    pass(&mut sim, Vec2::ZERO, 0.1);
    let apart = sim.entities.sleds[0].pos.distance(sim.entities.sleds[1].pos);
    assert!((apart - APART).abs() < 0.02 && (sim.entities.sleds[1].pos.z - middle.z) < 9.0, "{apart}");

    let saved = common::load(&sim.save(), 4).unwrap();
    assert_eq!(saved.entities.sleds.len(), sim.entities.sleds.len());
    for (was, is) in sim.entities.sleds.iter().zip(&saved.entities.sleds) {
        assert_eq!((is.kind, is.links, &is.crates, is.pos), (was.kind, was.links, &was.crates, was.pos));
        assert_eq!(is.motor.map(|m| m.fuel), was.motor.map(|m| m.fuel));
    }

    // Its brakes are on once nobody drives it. A click uncouples them, and another couples them again.
    sim.act(&Action::GetOut);
    sim.tick(&Input::default());
    pass(&mut sim, Vec2::ZERO, 2.0);
    let (a, b) = (sim.entities.sleds[0].pos, sim.entities.sleds[1].pos);
    let link = a.lerp(b, 0.5);
    sim.entities.me.player.pos = link + Vec3::new(2.0, -0.1, 0.0);
    pass(&mut sim, Vec2::ZERO, 0.2);
    for coupled in [false, true, false] {
        click(&mut sim, None, (link + Vec3::Y * 0.3).raw());
        assert_eq!(is_coupled(&sim), coupled);
    }
    board(&mut sim);
    pass(&mut sim, -backs, 1.0);
    assert!(sim.entities.sleds[1].pos.distance(b) < 0.1 && sim.entities.sleds[0].pos.distance(a) > 1.0);
}

/// A step up, a bend, a junction and the end of the line.
#[test]
fn trains_stay_together_wherever_rails_go() {
    let (mut sim, middle) = flat();
    let first = middle + IVec3::Z * 23;
    lay(&mut sim, first, 24);
    // Over a block, and around to the right after that.
    for z in 6..9 {
        sim.world.set(middle + IVec3::Z * z, Block::Dirt);
        sim.world.set(middle + IVec3::new(0, 1, z), Block::SteelRails);
    }
    for x in 0..16 {
        sim.world.set(middle + IVec3::X * x, Block::SteelRailsX);
    }
    // A line that goes off to the left, which it passes.
    for z in 1..6 {
        sim.world.set(middle + IVec3::new(8, 0, -z), Block::SteelRails);
    }
    sim.world.set(middle + IVec3::X * 16, Block::Stone);
    put_train(&mut sim, middle + IVec3::Z * 13, 2);
    board(&mut sim);
    let ended = |sim: &Sim| sim.entities.sleds[0].pos.x - middle.x > 14.1;
    for _ in 0..1200 {
        sim.entities.me.vitals.warmth = 100.0;
        sim.entities.me.player.pitch = 0.0;
        sim.tick(&Input { walk: Vec2::Y, ..Default::default() });
        for pair in sim.entities.sleds.windows(2) {
            // It's shorter straight across the bend.
            let apart = pair[0].pos.distance(pair[1].pos);
            assert!((2.5..4.6).contains(&apart), "{} and {}", pair[0].pos, pair[1].pos);
        }
        if ended(&sim) {
            break;
        }
    }
    assert!(ended(&sim), "{}", sim.entities.sleds[0].pos);
    pass(&mut sim, Vec2::Y, 0.5);
    let at: Vec<_> = sim.entities.sleds.iter().map(|car| car.pos - taiga_sim::Point::from(middle.as_vec3())).collect();
    assert!((14.1..14.4).contains(&at[0].x), "its front is at the stone: {at:?}");
    for (i, pos) in at.iter().enumerate() {
        assert!((at[0].x - pos.x - APART * i as f32).abs() < 0.05 && (pos.z - 0.5).abs() < 0.01, "{at:?}");
    }
    assert!((0..16).all(|x| sim.world.at(middle + IVec3::X * x) == Some(Block::SteelRailsX)), "steel holds it");
}

/// Through a tunnel that's as wide and as high as it has to be, with a bend, where snow has blown in.
#[test]
fn trains_need_a_gap_three_blocks_wide() {
    let (mut sim, middle) = flat();
    lay(&mut sim, middle + IVec3::Z * 20, 21);
    (0..24).for_each(|x| sim.world.set(middle + IVec3::X * x, Block::SteelRailsX));
    let by_rails = |x: i32, z: i32| (x.abs() <= 1 && z >= -1) || (z.abs() <= 1 && x >= -1);
    for (x, z) in (-3..24).flat_map(|x| (-3..6).map(move |z| (x, z))) {
        for y in if by_rails(x, z) { 3..4 } else { 0..4 } {
            sim.world.set(middle + IVec3::new(x, y, z), Block::Stone);
        }
    }
    let snow = middle + IVec3::new(5, 0, 1);
    sim.world.set(snow, Block::Snow);
    sim.world.set(snow + IVec3::Y, Block::Snow4);
    let rock = middle + IVec3::new(14, 1, -1);
    sim.world.set(rock, Block::Stone);
    put_train(&mut sim, middle + IVec3::Z * 9, 1);
    board(&mut sim);
    let drive = |sim: &mut Sim, seconds: f32| {
        pass(sim, Vec2::Y, seconds);
        sim.entities.sleds[0].pos - taiga_sim::Point::from(middle.as_vec3())
    };
    let at = drive(&mut sim, 12.0);
    assert!((11.9..12.3).contains(&at.x), "it stops at the block beside the rails: {at}");
    assert!(is_coupled(&sim));
    assert_eq!([snow, snow + IVec3::Y].map(|p| sim.world.at(p)), [Some(Block::Snow3), Some(Block::Air)]);
    sim.world.set(rock, Block::Air);
    let at = drive(&mut sim, 3.0);
    assert!(at.x > 15.0, "{at}");
}
