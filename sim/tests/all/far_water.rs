//! What rivers do far from the player, once land was changed.

use glam::IVec3;
use taiga_sim::{Block, DAY, Input, Sim};

const SEED: u32 = 1;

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
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    // The map is told after a while.
    run(sim, 12.0);
    while !sim.world.is_settled() {
        tick(sim);
    }
}

fn start(x: i32, z: i32) -> Sim {
    let mut sim = Sim::new(SEED, 8);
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

/// A dam across a valley, where what it holds back gets over into the next one.
fn dam() -> Vec<IVec3> {
    let all = (-45..=45).flat_map(|x| (-45..=45).map(move |z| (x, z)));
    let wall = all.filter(|(x, z): &(i32, i32)| (x + z).abs() <= 1 && (x - z).abs() < 62);
    wall.flat_map(|(x, z)| (86..=97).map(move |y| IVec3::new(-292 + x, y, 279 + z))).collect()
}

fn build(sim: &mut Sim, dam: &[IVec3]) -> Vec<IVec3> {
    let is_open = |p: &&IVec3| p.y > taiga_sim::generate::ground(SEED, p.x, p.z);
    let open: Vec<_> = dam.iter().filter(is_open).copied().collect();
    open.iter().for_each(|&p| sim.world.set(p, Block::Stone));
    open
}

/// The river below the dam, and what's above it and in the next valley.
const BELOW: (i32, i32) = (-325, 247);
const POND: (i32, i32) = (-262, 305);
const NEXT: (i32, i32) = (-352, 322);

#[test]
fn dammed_rivers_fill_ponds_and_find_another_way_while_the_player_is_gone() {
    let mut sim = start(-286, 285);
    sim.collapses = false;
    let bed = river(&sim, BELOW, 20);
    let (above, next) = (river(&sim, POND, 20).len(), river(&sim, NEXT, 22).len());
    assert!(bed.len() > 150, "{}", bed.len());
    let dam = build(&mut sim, &dam());
    settle(&mut sim);

    // It's only begun to fill.
    go_away(&mut sim, 0.2);
    let dry = bed.len() - wet(&sim, &bed);
    assert!(dry * 10 > bed.len() * 9, "{dry} of {} dry", bed.len());
    let filling = river(&sim, POND, 20).len();
    assert!(filling > above + 100, "{above} to {filling}");
    assert!(river(&sim, NEXT, 22).len() < next + 20, "not over yet");

    // Even in a game that's loaded.
    let land = sim.world.land.clone();
    sim = Sim::load_on(&sim.save(), 8, Some(land)).unwrap();
    (sim.animals.spawning, sim.collapses) = (false, false);
    settle(&mut sim);
    go_away(&mut sim, 1.5);
    let full = river(&sim, POND, 20).len();
    assert!(full > filling, "{filling} to {full}");
    let over = river(&sim, NEXT, 22).len();
    assert!(over > next + 60, "a new river: {next} to {over}");

    // Break it, and all is as it was, but for a few puddles.
    go(&mut sim, -286, 285);
    dam.iter().for_each(|&p| sim.world.set(p, Block::Air));
    run(&mut sim, 5.0);
    go_away(&mut sim, 0.5);
    let back = wet(&sim, &bed);
    assert!(back * 10 > bed.len() * 8, "{back} of {} back", bed.len());
    assert!(river(&sim, POND, 20).len() < above + 60, "drained: {above} to {}", river(&sim, POND, 20).len());
    assert!(river(&sim, NEXT, 22).len() < next + 60, "dry: {next} to {}", river(&sim, NEXT, 22).len());
}

#[test]
fn canals_stay_wet_far_away() {
    let mut sim = start(-280, -215);
    let before = river(&sim, (-303, -252), 8);
    assert!(before.len() > 20, "{}", before.len());
    for (from, to) in [((-297, -214), (-289, -212)), ((-297, -240), (-295, -212))] {
        for (x, z) in (from.0..=to.0).flat_map(|x| (from.1..=to.1).map(move |z| (x, z))) {
            (54..=64).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Air));
        }
    }
    let canal: Vec<_> = (-232..-216).map(|z| (-296, z)).collect();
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
    let mut sim = start(-280, -215);
    let before = river(&sim, (-280, -215), 150);
    let is_wet = |x, z| before.contains(&(x, z));
    for &(x, z) in before.iter().step_by(40) {
        if let Some((x, z)) = [(x + 1, z), (x - 1, z)].into_iter().find(|c| !is_wet(c.0, c.1)) {
            let y = sim.world.land.ground(x, z) + 1;
            sim.world.set(IVec3::new(x, y, z), Block::Dirt);
        }
    }
    settle(&mut sim);
    go_away(&mut sim, 2.0);
    let after = wet(&sim, &before);
    assert!(after * 100 > before.len() * 97, "{after} of {}", before.len());
}
