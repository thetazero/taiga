//! What becomes of rivers that were changed, once nobody is there.

use crate::common;
use glam::IVec3;
use taiga_sim::torus::wrap;
use taiga_sim::{Block, DAY, Input, Sim, made};

fn tick(sim: &mut Sim) {
    (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
    sim.tick(&Input::default());
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * 60.0) as u32).for_each(|_| tick(sim));
}

/// Wait for what's worked out in the background.
fn settle(sim: &mut Sim) {
    for _ in 0..2 {
        run(sim, 5.0);
        while !sim.world.is_settled() {
            tick(sim);
        }
    }
    // The map is told after a while.
    run(sim, 12.0);
    while !sim.world.is_settled() {
        tick(sim);
    }
}

fn start(x: i32, z: i32) -> Sim {
    let mut sim = common::new(6);
    sim.time = 1.4 * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(x, z);
    settle(&mut sim);
    sim
}

fn go(sim: &mut Sim, x: i32, z: i32) {
    sim.player.pos = sim.world.prepare(x, z);
    settle(sim);
}

/// Far from any of it, for some days.
fn go_away(sim: &mut Sim, days: f64) {
    go(sim, -2300, 285);
    sim.time += days * DAY;
    settle(sim);
}

/// How many of these columns are wet, as seen from afar.
fn wet(sim: &Sim, columns: &[(i32, i32)]) -> usize {
    columns.iter().filter(|c| sim.world.land.is_wet(c.0, c.1)).count()
}

/// The wet columns in a square, above the lakes.
fn river(sim: &Sim, (x, z): (i32, i32), far: i32) -> Vec<(i32, i32)> {
    let all = (x - far..x + far).flat_map(|x| (z - far..z + far).map(move |z| (x, z)));
    all.filter(|&(x, z)| sim.world.land.is_wet(x, z) && sim.world.land.level(x, z) > 50).collect()
}

/// Water doesn't move where no one is, so a river that comes from there brings as much as when someone left.
#[test]
fn rivers_go_on_as_they_were_left() {
    let mut sim = start(made::RIVER, -30);
    sim.collapses = false;
    // How many columns of it run, below where the dam is to be.
    let runs = |sim: &Sim| {
        let below = |x: i32, z: i32| (wrap(x) - made::RIVER).abs() < 20 && (-95..-55).contains(&wrap(z));
        sim.world.surfaces().filter(|s| below(s.x, s.z) && s.velocity.length() > 0.1).count()
    };
    // From farther down, where the dam isn't loaded.
    let come_back = |sim: &mut Sim| {
        go_away(sim, 0.5);
        go(sim, made::RIVER, -150);
        run(sim, 20.0);
    };
    let before = runs(&sim);
    assert!(before > 100, "{before}");
    come_back(&mut sim);
    let after = runs(&sim);
    assert!(after * 10 > before * 7, "{after} of {before} still run");

    go(&mut sim, made::RIVER, -30);
    for (x, z) in (160..=240).flat_map(|x| (-44..=-42).map(move |z| (x, z))) {
        let ground = sim.world.land.ground(x, z);
        (ground + 1..=64).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Stone));
    }
    run(&mut sim, 60.0);
    let dammed = runs(&sim);
    assert!(dammed * 10 < before, "{dammed} of {before} run below a dam");
    // Also in a game that's loaded.
    sim = common::load(&sim.save(), 6).unwrap();
    sim.animals.spawning = false;
    come_back(&mut sim);
    let after = runs(&sim);
    assert!(after * 10 < before, "{after} of {before} run again");
}

#[test]
fn canals_stay_wet_far_away() {
    let mut sim = start(made::RIVER, -52);
    let before = river(&sim, (made::RIVER, -90), 8);
    assert!(before.len() > 20, "{}", before.len());
    for (from, to) in common::canal() {
        for (x, z) in (from.x..=to.x).flat_map(|x| (from.z..=to.z).map(move |z| (x, z))) {
            (from.y..=to.y).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Air));
        }
    }
    let canal: Vec<_> = (-66..-50).map(|z| (185, z)).collect();
    settle(&mut sim);
    go_away(&mut sim, 1.0);
    assert!(wet(&sim, &canal) > 12, "{}", wet(&sim, &canal));
    // It's back in the river by here.
    let below = wet(&sim, &before);
    assert!(below * 10 > before.len() * 8, "{below} of {}", before.len());
}

/// Nothing that's built by one changes where it goes.
#[test]
fn rivers_run_on_past_what_does_not_matter() {
    let mut sim = start(made::RIVER, -52);
    let before = river(&sim, (made::RIVER, -40), 110);
    let is_wet = |x, z| before.contains(&(x, z));
    let mut built = 0;
    for &(x, z) in before.iter().step_by(40) {
        if let Some((x, z)) = [(x + 1, z), (x - 1, z)].into_iter().find(|c| !is_wet(c.0, c.1)) {
            let y = sim.world.land.ground(x, z) + 1;
            sim.world.set(IVec3::new(x, y, z), Block::Dirt);
            built += 1;
        }
    }
    assert!(built > 0);
    settle(&mut sim);
    go_away(&mut sim, 2.0);
    let after = wet(&sim, &before);
    assert!(after * 100 > before.len() * 97, "{after} of {}", before.len());
}
