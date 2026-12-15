//! Placing and breaking blocks, and what's on them.

use crate::common::{self, BERRIES};
use glam::{IVec3, Vec3};
use taiga_sim::Point;
use taiga_sim::{Block, Input, Item, Metal, SLOTS, Sim, TORCH};

/// On flat ground. Returns where the player's feet are.
fn on_ground() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet)
}

fn look_at(sim: &mut Sim, at: impl Into<Point>) {
    let to = (at.into() - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
}

/// A block with something on it, two blocks away. It's dug out from the side.
fn dig_out_under(on_top: Block) -> (Sim, IVec3) {
    let (mut sim, feet) = on_ground();
    let p = feet - IVec3::Z * 2;
    sim.world.set(p, Block::Dirt);
    sim.world.set(p + IVec3::Y, on_top);
    if on_top.fire() > 0.0 {
        sim.fires.insert(p + IVec3::Y, 500.0);
    }
    look_at(&mut sim, p.as_vec3() + 0.5);
    assert_eq!(sim.target().map(|t| t.pos), Some(p));
    for _ in 0..600 {
        if sim.world.at(p) == Some(Block::Air) {
            break;
        }
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    assert_eq!(sim.world.at(p), Some(Block::Air));
    (sim, p + IVec3::Y)
}

fn lying(sim: &Sim, item: Item) -> u32 {
    sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum()
}

#[test]
fn what_grows_on_a_block_is_not_lost_with_it() {
    for (plant, item, count) in [
        (Block::RipeBarley, Item::Grain, 3),
        (Block::RipeBlueberryBush, BERRIES, 3),
        (Block::Pebbles, Item::Rock, 2),
        (Block::CopperNugget, Item::Nugget(Metal::Copper), 1),
        (Block::IronNugget, Item::Nugget(Metal::Iron), 1),
        (Block::Mushroom, Item::Mushroom, 1),
    ] {
        let (sim, p) = dig_out_under(plant);
        assert_eq!((sim.world.at(p), lying(&sim, item)), (Some(Block::Air), count), "{plant:?}");
    }
}

#[test]
fn a_campfire_does_not_float() {
    for fire in [Block::Campfire, Block::LitCampfire, Block::Coals] {
        let (sim, p) = dig_out_under(fire);
        assert_eq!((sim.world.at(p), lying(&sim, Item::Block(Block::Campfire))), (Some(Block::Air), 1), "{fire:?}");
        assert!(sim.fires.is_empty());
    }
}

#[test]
fn a_torch_is_put_in_place_of_tall_grass() {
    for up in [0.5, 1.2] {
        let (mut sim, feet) = on_ground();
        let p = feet - IVec3::Z * 2;
        sim.world.set(p - IVec3::Y, Block::Grass);
        sim.world.set(p, Block::TallGrass5);
        sim.world.set(p + IVec3::Y, Block::TallGrassTop5);
        sim.inventory.add(TORCH, 1);
        look_at(&mut sim, p.as_vec3() + Vec3::new(0.5, up, 0.5));
        sim.tick(&Input { use_held: true, ..Default::default() });
        assert!(sim.world.at(p).is_some_and(|b| b.torch().is_some()), "{up}: {:?}", sim.world.at(p));
        assert_eq!(sim.world.at(p + IVec3::Y), Some(Block::Air));
    }
}

#[test]
fn nothing_is_taken_out_of_a_crate_without_room_for_it() {
    let (mut sim, feet) = on_ground();
    let p = feet - IVec3::Z * 2;
    sim.world.set(p, Block::Crate);
    look_at(&mut sim, p.as_vec3() + 0.5);
    sim.inventory.add(Item::Stick, 100);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    assert_eq!(sim.crates[&p].pile.count(), 100);
    sim.inventory.add(Item::Hatchet, SLOTS as u32);
    for _ in 0..120 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!((sim.crates[&p].pile.count(), sim.drops.len()), (100, 0));
}
