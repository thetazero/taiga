use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::ice::Water;
use taiga_sim::snow::Past;
use taiga_sim::{Block, DAY, Input, Sim, made};

const LATE_SUMMER: f64 = 1.5;
const WINTER: f64 = 8.0;
const LATE_WINTER: f64 = 12.0;
const SUMMER_AGAIN: f64 = 15.5;

/// By the shore of a lake, where it's one block deep.
fn shallows() -> IVec3 {
    common::lake() - IVec3::X * (made::LAKE as i32 - 1)
}

/// Over some water, on a day.
fn on_day(day: f64, p: IVec3) -> Sim {
    let mut sim = common::new(3);
    sim.time = day * DAY;
    sim.animals.spawning = false;
    go(&mut sim, p);
    reload(&sim, p)
}

fn go(sim: &mut Sim, p: IVec3) {
    sim.player.pos = p.as_vec3() + Vec3::new(0.5, 1.01, 0.5);
    sim.player.velocity = Vec3::ZERO;
}

fn reload(sim: &Sim, p: IVec3) -> Sim {
    let mut sim = common::load(&sim.save(), 3).unwrap();
    sim.animals.spawning = false;
    sim.world.prepare(p.x, p.z);
    sim
}

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals.health = 100.0;
        sim.vitals.warmth = 100.0;
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

#[test]
fn water_is_as_frozen_as_the_season() {
    let p = common::shallows();
    assert_eq!(at(&on_day(LATE_SUMMER, p), p), Block::Water);
    assert!(at(&on_day(WINTER, p), p).is_ice());
    assert_eq!(at(&on_day(LATE_WINTER, p), p), Block::ThickIce);
    assert_eq!(at(&on_day(WINTER, p), p - IVec3::Y), Block::Water, "only the top freezes");
    assert_eq!(at(&on_day(SUMMER_AGAIN, p), p), Block::Water);
}

#[test]
fn there_is_no_ice_in_summer() {
    for seed in 1..=4 {
        let start = made::sim(seed, 3).time;
        for time in [start, 1.2 * DAY, 2.5 * DAY] {
            let mut sim = made::sim(seed, 3);
            sim.time = time;
            let p = shallows();
            go(&mut sim, p);
            let sim = reload(&sim, p);
            for (dx, dz) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let block = sim.world.at(p + IVec3::new(dx, 0, dz));
                assert!(!block.is_some_and(|b| b.is_ice() || b == Block::ThinIce), "seed {seed}, {}", time / DAY);
            }
        }
    }
}

/// Staying there as it freezes goes through the same stages, in order, as coming back later does.
#[test]
fn it_freezes_in_stages_whether_or_not_anyone_is_there() {
    let p = common::shallows();
    let mut sim = on_day(4.0, p);
    let beside = p + IVec3::X * 2;
    // On something that doesn't freeze.
    sim.world.set(p + IVec3::Y, Block::Planks);
    sim.player.pos.y += 1.0;
    let mut stages = vec![at(&sim, beside)];
    let start = sim.time;
    while sim.time < start + 6.0 * DAY && *stages.last().unwrap() != Block::Ice {
        run(&mut sim, 30.0);
        if stages.last() != Some(&at(&sim, beside)) {
            stages.push(at(&sim, beside));
        }
    }
    assert_eq!(stages, [Block::Water, Block::ThinIce, Block::Ice]);
    let later = 4.0 + (sim.time - start) / DAY + 1.0;
    assert!(at(&on_day(later, p), beside).is_ice());
}

#[test]
fn snow_never_floats_on_water() {
    let p = shallows();
    for day in [3.5, 4.0, 12.5, 13.0, 13.5, 14.0] {
        let mut sim = on_day(day, p);
        // So that its snow is saved, and it thaws while it's away.
        sim.world.set(p + IVec3::Y * 20, Block::Planks);
        let mut later = reload(&sim, p);
        later.time += DAY;
        for sim in [&sim, &reload(&later, p)] {
            for (x, z) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let q = p + IVec3::new(x, 0, z);
                if sim.world.at(q).is_some_and(Block::is_water) {
                    assert!(!sim.world.at(q + IVec3::Y).is_some_and(Block::is_snow), "day {day} at {q}");
                }
            }
        }
    }
}

#[test]
fn ice_carries_the_player_unless_it_is_thin() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    while sim.world.at(p + IVec3::Y).is_some_and(Block::is_snow) {
        sim.world.set(p + IVec3::Y, Block::Air);
    }
    run(&mut sim, 1.0);
    assert!(sim.player.pos.y >= p.y as f32 + 1.0);

    sim.world.set(p, Block::ThinIce);
    sim.world.set(p + IVec3::X, Block::ThinIce);
    go(&mut sim, p);
    run(&mut sim, 0.5);
    assert!(sim.player.pos.y < p.y as f32 + 1.0);
    assert_eq!(at(&sim, p), Block::Water);
}

#[test]
fn a_hole_is_still_there_after_loading_and_freezes_over() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    let hole = p + IVec3::X * 2;
    for p in [p + IVec3::X, hole] {
        (1..4).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
    }
    // Dug by hand.
    go(&mut sim, p + IVec3::X);
    sim.player.look(90f32.to_radians(), -1.0);
    let mut digging = 0;
    while at(&sim, hole).is_ice() && at(&sim, p + IVec3::X).is_ice() {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input { dig: true, ..Default::default() });
        digging += 1;
        assert!(digging < 60 * 60, "it doesn't break");
    }
    let hole = if at(&sim, hole).is_ice() { p + IVec3::X } else { hole };
    assert_eq!(at(&sim, hole), Block::Water);
    let mut sim = reload(&sim, p);
    assert!(at(&sim, hole).is_water());
    sim.player.pos += Vec3::new(-6.0, 4.0, 0.0);
    sim.time += 2.0 * DAY;
    assert!(at(&reload(&sim, p), hole).is_ice());
}

/// The floor of a heated room thaws.
#[test]
fn a_fire_in_a_hut_thaws_the_ice() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    for (x, y, z) in (-2i32..=2).flat_map(|x| (1..=4).flat_map(move |y| (-2i32..=2).map(move |z| (x, y, z)))) {
        let wall = x.abs() == 2 || z.abs() == 2 || y == 4;
        sim.world.set(p + IVec3::new(x, y, z), if wall { Block::Planks } else { Block::Air });
    }
    let fire = p + IVec3::new(1, 1, 1);
    sim.world.set(fire - IVec3::Y, Block::Stone);
    sim.world.set(fire, Block::LitCampfire);
    sim.world.set(p, Block::Stone);
    sim.fires.insert(fire, 1e6);
    go(&mut sim, p);
    for _ in 0..30 {
        run(&mut sim, 48.0);
        // Shoveled, or the roof gives way.
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
            (5..8).for_each(|y| sim.world.set(p + IVec3::new(x, y, z), Block::Air));
        }
    }
    assert!(at(&sim, p - IVec3::X).is_water(), "{:?} at {}", at(&sim, p - IVec3::X), sim.heat.air());
    assert!(at(&sim, p - IVec3::X * 3).is_ice());
}

/// The pond, once everything around it is there.
fn pond(day: f64) -> Sim {
    let at = IVec3::new(made::POND.x, 0, made::POND.y);
    let mut sim = common::new(5);
    (sim.time, sim.animals.spawning) = (day * DAY, false);
    let shore = sim.world.prepare(at.x + 22, at.z);
    sim.player.pos = shore;
    let mut sim = common::load(&sim.save(), 5).unwrap();
    sim.animals.spawning = false;
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    run(&mut sim, 3.0);
    sim
}

/// Where the top of the pond is, by column: the topmost block of water or ice.
fn tops(sim: &Sim) -> Vec<IVec3> {
    let reach = -10..=10;
    let columns = reach.clone().flat_map(|x| reach.clone().map(move |z| (made::POND.x + x, made::POND.y + z)));
    let wet = |p: &IVec3| at(sim, *p).is_water() || at(sim, *p).is_ice();
    columns.filter_map(|(x, z)| (0..100).rev().map(|y| IVec3::new(x, y, z)).find(wet)).collect()
}

fn height(sim: &Sim, p: &IVec3) -> f32 {
    p.y as f32 + sim.world.fill(*p)
}

#[test]
fn ponds_come_to_rest() {
    let mut sim = pond(LATE_SUMMER);
    // A wave.
    for p in tops(&sim).into_iter().filter(|p| p.x > made::POND.x + 2) {
        sim.world.set(p + IVec3::Y, Block::Water);
    }
    run(&mut sim, 60.0);
    let before = tops(&sim);
    let heights: Vec<_> = before.iter().map(|p| height(&sim, p)).collect();
    let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), &y| (l.min(y), h.max(y)));
    assert!(before.len() > 200 && high - low < 0.15, "flat: from {low} to {high}");
    run(&mut sim, 5.0);
    let moved = tops(&sim).iter().zip(&heights).map(|(p, y)| (height(&sim, p) - y).abs()).fold(0.0, f32::max);
    assert!(moved < 0.1, "still: {moved}");
}

#[test]
fn ice_stays_where_it_froze_until_it_melts() {
    let mut sim = pond(LATE_WINTER);
    let ice: Vec<_> = tops(&sim).into_iter().filter(|&p| at(&sim, p).is_ice()).collect();
    assert!(ice.len() > 200 && ice.iter().all(|p| p.y == ice[0].y), "flat");
    // The pond drains into a hollow under it, which would fall in.
    sim.collapses = false;
    let (x, z) = (made::POND.x, made::POND.y);
    for (dx, dz) in (-9..=9).flat_map(|dx| (-9..=9).map(move |dz| (dx, dz))) {
        for y in 20..ice[0].y - 1 {
            sim.world.set(IVec3::new(x + dx, y, z + dz), Block::Air);
        }
    }
    run(&mut sim, 20.0);
    let gone: Vec<_> = ice.iter().filter(|&&p| !at(&sim, p).is_ice()).map(|&p| (p, at(&sim, p))).collect();
    assert!(gone.is_empty(), "it stays, but for {} of {}", gone.len(), ice.len());
    let under = IVec3::new(x, ice[0].y - 1, z);
    assert_eq!(at(&sim, under), Block::Air, "the water under it sank");
    sim.time = SUMMER_AGAIN * DAY;
    let mut sim = reload(&sim, under);
    run(&mut sim, 20.0);
    assert!(!ice.iter().any(|&p| at(&sim, p).is_ice()), "it melts");
    assert_eq!(at(&sim, under + IVec3::Y), Block::Air, "and leaves no water in the air");
}

/// Water of each of these depths, on a day.
fn waters(seed: u32, day: f64, depths: [i32; 3]) -> [Water; 3] {
    let air = Past::new(seed, day * DAY).over_water(Vec3::new(0.0, WATER_LEVEL as f32, 0.0));
    depths.map(|depth| air.over(Water::default(), depth, 0.0).0)
}

#[test]
fn deep_water_freezes_last_and_stays_warm_below() {
    for seed in 1..=4 {
        let days: Vec<_> = (30..90).map(|i| waters(seed, f64::from(i) / 10.0, [1, 3, 8])).collect();
        let [one, three, eight] = [0, 1, 2].map(|i| days.iter().position(|w| w[i].ice > 0.02).expect("it freezes"));
        assert!(one <= three && three <= eight, "seed {seed}: {one}, {three}, {eight}");
        let [.., deep] = waters(seed, 10.0, [1, 3, 8]);
        assert!(deep.ice > 0.25 && deep.top == 0.0 && deep.bottom > 2.0 && deep.bottom <= 4.1, "{deep:?}");
    }
}

#[test]
fn water_is_warmest_on_top_in_summer() {
    for seed in 1..=4 {
        // In the afternoon.
        let [.., deep] = waters(seed, 1.6, [1, 3, 8]);
        assert!(deep.top > deep.bottom && deep.bottom > 3.9, "{deep:?}");
    }
}

/// Saves from before water had layers only have its heat.
#[test]
fn old_lakes_are_worked_out_anew() {
    let p = common::shallows();
    let mut sim = on_day(WINTER, p);
    sim.world.set(p + IVec3::Y * 20, Block::Planks);
    let old = |l: &str| {
        l.strip_prefix("waters ").map(|l| {
            let place: Vec<_> = l.splitn(3, ' ').take(2).collect();
            format!("water {} 500*256", place.join(" "))
        })
    };
    let save: String = sim.save().lines().map(|l| old(l).unwrap_or(l.into()) + "\n").collect();
    assert!(save.contains("\nwater "));
    let mut sim = common::load(&save, 3).unwrap();
    sim.world.prepare(p.x, p.z);
    assert!(at(&sim, p).is_ice());
}
