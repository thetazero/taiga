use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::young::Life;
use taiga_sim::{Block, Input, Point, Sim, TICK, spiders};

/// A cave in stone with a spider on its far wall, and the player behind planks, who stands on dirt.
fn cave() -> (Sim, IVec3) {
    let mut sim = common::new(8);
    sim.animals.spawning = false;
    (sim.collapses, sim.flows) = (false, false);
    common::settle(&mut sim);
    let feet = sim.entities.me.player.pos.floor().as_ivec3().with_y(24);
    for (x, z) in (-6..=16).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        for y in -3..=8 {
            let is_open = (-3..=13).contains(&x) && (-3..=3).contains(&z) && (0..=5).contains(&y);
            sim.world.set(feet + IVec3::new(x, y, z), if is_open { Block::Air } else { Block::Stone });
        }
    }
    for (y, z) in (0..=5).flat_map(|y| (-3..=3).map(move |z| (y, z))) {
        sim.world.set(feet + IVec3::new(3, y, z), Block::Planks);
    }
    let spider = spiders::put_at(&sim.world, feet + IVec3::new(13, 3, 0), Vec3::NEG_X, Life::default());
    sim.entities.animals.push(spider);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    (sim, feet)
}

fn until(sim: &mut Sim, seconds: f32, input: &Input, mut done: impl FnMut(&Sim) -> bool) -> bool {
    (0..(seconds / TICK) as u32).any(|_| {
        sim.tick(input);
        done(sim)
    })
}

#[test]
fn one_comes_through_planks_for_who_mines_and_webs_them() {
    let (mut sim, feet) = cave();
    let walks = Input { walk: glam::Vec2::Y, run: true, ..Default::default() };
    assert!(
        !until(&mut sim, 8.0, &walks, |sim| sim.entities.animals[0].is_locked_on()),
        "that was only someone walking"
    );
    assert_eq!(sim.world.at(feet + IVec3::new(3, 0, 0)), Some(Block::Planks));

    // Into the rock under them.
    sim.entities.me.player.pitch = -1.5;
    let mines = Input { dig: true, ..Default::default() };
    assert!(until(&mut sim, 5.0, &mines, |sim| sim.entities.animals[0].is_locked_on()));
    let (mut webbed, mut hurt) = (false, false);
    assert!(
        until(&mut sim, 60.0, &mines, |sim| {
            let at = sim.entities.me.player.pos.floor().as_ivec3();
            webbed |= (0..2).any(|y| sim.world.at(at + IVec3::Y * y) == Some(Block::Web));
            hurt |= sim.entities.me.player.health < 60.0;
            webbed && hurt
        }),
        "webbed: {webbed}, hurt: {hurt}"
    );
}
