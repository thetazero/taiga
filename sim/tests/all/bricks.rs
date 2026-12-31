//! Bricks and glass: how they're made, and what they're good for.

use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::climate::WINTER;
use taiga_sim::{Block, Input, Item, Point, Sim};

/// The player in the corner of a room, 5 by 3 by 5 blocks of air inside, on a winter's day.
fn room(wall: Block) -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = WINTER;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    for (x, y, z) in (-4..=8).flat_map(|x| (-1..=14).flat_map(move |y| (-4..=8).map(move |z| (x, y, z)))) {
        let is_inside = |p: i32| (0..5).contains(&p);
        let is_room = (-1..=5).contains(&x) && (-1..=5).contains(&z) && y <= 3;
        let block = match () {
            _ if y >= 0 && y < 3 && is_inside(x) && is_inside(z) => Block::Air,
            _ if is_room => wall,
            _ if y < 0 => Block::Dirt,
            _ => Block::Air,
        };
        sim.world.set(feet + IVec3::new(x, y, z), block);
    }
    (sim, feet)
}

fn light(sim: &mut Sim, fire: IVec3, fuel: f32) {
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, fuel);
}

fn look_at(sim: &mut Sim, p: IVec3) {
    sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
}

fn pass(sim: &mut Sim, seconds: f32, input: &Input) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.heal();
        sim.tick(input);
    }
}

#[test]
fn they_are_made_in_a_fire_with_the_button_held() {
    for (from, to) in [
        (Block::Clay, Block::ClayBricks),
        (Block::Stone, Block::StoneBricks),
        (Block::StoneBricks, Block::CrackedStoneBricks),
        (Block::Gravel, Block::Glass),
    ] {
        let (mut sim, feet) = room(Block::Planks);
        let fire = feet + IVec3::new(2, 0, 0);
        sim.world.set(fire, Block::Campfire);
        look_at(&mut sim, fire);
        sim.entities.me.inventory.add(Item::Block(from), 4);
        let held = Input { use_held: true, ..Default::default() };
        let counts = |sim: &Sim| [from, to].map(|b| sim.entities.me.inventory.count(Item::Block(b)));
        light(&mut sim, fire, 900.0);
        pass(&mut sim, 2.0, &held);
        assert_eq!(counts(&sim), [0, 4], "{from:?}");
        // And can be built with.
        assert!(sim.entities.me.inventory.take_in_hand(Item::Block(to)));
        pass(&mut sim, 0.1, &Input::default());
        look_at(&mut sim, feet + IVec3::new(0, 0, 2) - IVec3::Y);
        pass(&mut sim, 0.1, &held);
        let built = (-1..=3).any(|z| sim.world.at(feet + IVec3::new(0, 0, z)) == Some(to));
        assert!(built && counts(&sim)[1] < 4, "{to:?}");
    }
}

#[test]
fn barley_grows_under_glass() {
    for (roof, grows) in [(Block::Glass, true), (Block::Planks, false)] {
        let (mut sim, feet) = room(roof);
        light(&mut sim, feet + IVec3::new(2, 0, 2), 900.0);
        let soil = feet + IVec3::new(0, -1, 2);
        sim.world.set(soil, Block::Soil);
        sim.entities.me.inventory.add(Item::Grain, 1);
        look_at(&mut sim, soil + IVec3::Y);
        pass(&mut sim, 0.1, &Input { use_held: true, ..Default::default() });
        pass(&mut sim, 5.0, &Input::default());
        let crop = sim.crops.get(&(soil + IVec3::Y)).expect("it's sown");
        assert_eq!(crop.sky.is_some(), grows, "{roof:?}");
    }
}
