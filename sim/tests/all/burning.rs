use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::{Block, COALS, Cure, Input, Item, Meat, Sim};

/// A player on flat, open ground, next to a campfire that's lit or not. Returns its cell.
fn by_fire(lit: bool) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    let fire = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        for y in -4..10 {
            sim.world.set(fire + IVec3::new(x, y, z), if y < 0 { Block::Dirt } else { Block::Air });
        }
    }
    sim.world.set(fire, if lit { Block::LitCampfire } else { Block::Campfire });
    if lit {
        sim.fires.insert(fire, 60.0);
    }
    (sim, fire)
}

fn stand(sim: &mut Sim, at: Vec3, seconds: u32) {
    sim.player.pos = at;
    for _ in 0..seconds * 60 {
        sim.tick(&Input::default());
    }
}

#[test]
fn standing_in_a_lit_fire_hurts_and_kills() {
    let (mut sim, fire) = by_fire(true);
    let middle = fire.as_vec3() + Vec3::new(0.5, 0.01, 0.5);
    stand(&mut sim, middle, 2);
    assert!((75.0..85.0).contains(&sim.vitals.health), "{:?}", sim.vitals);
    assert!(sim.since_hurt < 0.1 && sim.death.is_none());
    stand(&mut sim, middle, 10);
    assert_eq!(sim.death, Some("You burned to death."));
    let mut loaded = common::load(&sim.save(), 4).unwrap();
    loaded.tick(&Input::default());
    assert_eq!(loaded.death, sim.death);
}

#[test]
fn standing_over_a_lit_fire_hurts() {
    let (mut sim, fire) = by_fire(true);
    // On the block next to it, but mostly over the flames.
    sim.world.set(fire + IVec3::X, Block::Dirt);
    stand(&mut sim, fire.as_vec3() + Vec3::new(0.75, 1.01, 0.5), 1);
    assert!(sim.player.on_ground && sim.vitals.health < 95.0, "{:?}", sim.vitals);
}

#[test]
fn a_fire_that_is_out_does_not_hurt() {
    let (mut sim, fire) = by_fire(false);
    let middle = fire.as_vec3() + Vec3::new(0.5, 0.01, 0.5);
    stand(&mut sim, middle, 3);
    assert_eq!(sim.vitals.health, 100.0);
    // Coals hurt until they go out.
    let (mut sim, _) = by_fire(true);
    sim.fires.insert(fire, 1.0 - COALS);
    stand(&mut sim, middle, 2);
    let health = sim.vitals.health;
    assert!(health < 95.0);
    stand(&mut sim, middle, 2);
    assert!(sim.vitals.health > health);
}

#[test]
fn standing_next_to_a_lit_fire_does_not_hurt() {
    let (mut sim, fire) = by_fire(true);
    for x in [1.15, 1.5, -0.15] {
        stand(&mut sim, fire.as_vec3() + Vec3::new(x, 0.01, 0.5), 2);
        assert_eq!(sim.vitals.health, 100.0, "{x}");
    }
}

#[test]
fn meat_is_not_eaten_at_a_fire_that_is_out() {
    let (mut sim, fire) = by_fire(false);
    let raw = Item::Meat(Meat::Game, Cure::Raw);
    sim.inventory.add(raw, 2);
    sim.vitals.food = 50.0;
    let click = |sim: &mut Sim, at: Vec3| {
        sim.player.pos = fire.as_vec3() + Vec3::new(0.5, 0.0, 2.5);
        let to = (at - sim.player.eye(1.0)).normalize();
        (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
    };
    let there = fire.as_vec3() + Vec3::new(0.5, 0.1, 0.5);
    click(&mut sim, there);
    assert_eq!(sim.inventory.count(raw), 2);
    // Elsewhere, it is.
    click(&mut sim, there + Vec3::Y * 9.0);
    assert_eq!(sim.inventory.count(raw), 1);
}
