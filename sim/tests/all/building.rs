//! Placing and breaking blocks, and what's on them.

use crate::common::{self, BERRIES};
use glam::{IVec3, Vec3};
use taiga_sim::{Block, Input, Item, Metal, Point, SLOTS, Sim, TORCH};

/// On flat ground. Returns where the player's feet are.
fn on_ground() -> (Sim, IVec3) {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, y, z) in (-4..=4).flat_map(|x| (-4..=6).flat_map(move |y| (-4..=4).map(move |z| (x, y, z)))) {
        sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
    }
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    (sim, feet)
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
    sim.entities.me.player.look_at(p.as_vec3() + 0.5);
    assert_eq!(sim.target().map(|t| t.pos), Some(p));
    for _ in 0..600 {
        if sim.world.at(p) != Some(Block::Dirt) {
            break;
        }
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    // Rocks come down to where it was.
    let left = if on_top == Block::Pebbles { on_top } else { Block::Air };
    assert_eq!(sim.world.at(p), Some(left));
    (sim, p + IVec3::Y)
}

fn lying(sim: &Sim, item: Item) -> u32 {
    sim.entities.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum()
}

#[test]
fn what_grows_on_a_block_is_not_lost_with_it() {
    for (plant, item, count) in [
        (Block::RipeBarley, Item::Grain, 3),
        (Block::RipeBlueberryBush, BERRIES, 3),
        (Block::Pebbles, Item::Rock, 0),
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
        sim.entities.me.inventory.add(TORCH, 1);
        sim.entities.me.player.look_at(p.as_vec3() + Vec3::new(0.5, up, 0.5));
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
    sim.entities.me.player.look_at(p.as_vec3() + 0.5);
    sim.entities.me.inventory.add(Item::Stick, 100);
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
    assert_eq!(sim.crates[&p].pile.count(), 100);
    sim.entities.me.inventory.add(Item::Hatchet, SLOTS as u32);
    for _ in 0..120 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert_eq!((sim.crates[&p].pile.count(), sim.entities.drops.len()), (100, 0));
}

#[test]
fn rugs_are_laid_on_floors_of_fur_and_come_off_with_them() {
    let rug = Item::Block(Block::Rug);
    let (mut sim, feet) = on_ground();
    sim.entities.me.inventory.add(Item::Fur, 1);
    let recipe = taiga_sim::RECIPES.iter().find(|r| r.makes.0 == rug).unwrap();
    assert!(sim.entities.me.inventory.craft(recipe));
    common::hold(&mut sim, rug);
    let at = feet - IVec3::Z * 2;
    sim.world.set(at - IVec3::Y, Block::Planks);
    sim.entities.me.player.look_at(at.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
    common::click(&mut sim);
    assert_eq!((sim.world.at(at), sim.entities.me.inventory.count(rug)), (Some(Block::Rug), 1));

    // Not on half a block, which it would float over.
    let slab = feet + IVec3::new(2, 0, -1);
    sim.world.set(slab, Block::Slab);
    sim.entities.me.player.look_at(slab.as_vec3() + Vec3::new(0.5, 0.5, 0.5));
    common::click(&mut sim);
    assert_eq!((sim.world.at(slab + IVec3::Y), sim.entities.me.inventory.count(rug)), (Some(Block::Air), 1));

    let (sim, at) = dig_out_under(Block::Rug);
    assert_eq!((sim.world.at(at), lying(&sim, rug) + sim.entities.me.inventory.count(rug)), (Some(Block::Air), 1));
}
