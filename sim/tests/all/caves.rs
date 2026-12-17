use crate::common;
use glam::{IVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::HashSet;
use taiga_sim::animals::Kind;
use taiga_sim::caves::{self, Cave};
use taiga_sim::climate::{SPRING, WINTER, YEAR};
use taiga_sim::ecology::{Ecology, Roamer};
use taiga_sim::places::same;
use taiga_sim::torus::near;
use taiga_sim::{Animal, Block, Crowd, DAY, Input, Point, Sim, depths, made};

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

/// A world at some time, around a cave.
fn at_cave(time: f64, cave: &Cave) -> Sim {
    let mut sim = common::new(4);
    sim.time = time;
    sim = common::load(&sim.save(), 4).expect("it was just saved");
    sim.animals.spawning = false;
    loop {
        sim.player.pos = Point::from(cave.mouth.as_vec3() + Vec3::new(0.5, 3.0, 0.5));
        sim.vitals.warmth = 100.0;
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            return sim;
        }
    }
}

/// Snow blows in a bit, isn't deep enough to keep anyone out, lies on something, and melts again.
#[test]
fn snow_in_cave_mouths() {
    let cave = made::cave();
    let mut blown_in = 0;
    {
        let sim = at_cave(WINTER + 2.0 * DAY, &cave);
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(_, h)| !h.open) {
            for y in hollow.floor..=hollow.ceiling {
                let p = IVec3::new(x, y, z);
                if at(&sim, p).is_thin_snow() || at(&sim, p).is_snow() {
                    blown_in += 1;
                    let under = at(&sim, p - IVec3::Y);
                    assert!(under.is_solid(), "{p} floats on {under:?}");
                }
            }
            assert!(!at(&sim, IVec3::new(x, hollow.ceiling, z)).is_solid());
        }
    }
    assert!(blown_in > 4, "{blown_in}");
    let mut sim = at_cave(YEAR + 0.5 * DAY, &cave);
    let snow = |sim: &Sim| {
        let snowy = |&(&(x, z), h): &(&(i32, i32), &caves::Hollow)| {
            let block = at(sim, IVec3::new(x, h.floor, z));
            !h.open && (block.is_thin_snow() || block.is_snow())
        };
        cave.hollows.iter().filter(snowy).count()
    };
    sim.world.add_snow(8.0);
    assert!(snow(&sim) > 2);
    sim.world.add_snow(-20.0);
    assert_eq!(snow(&sim), 0);
}

#[test]
fn bears_hibernate_in_caves() {
    let cave = &made::cave();
    // One that was there when the player came, and one that walks in.
    for walks in [false, true] {
        // Before snow drifts close it.
        let mut sim = at_cave(6.0 * DAY, cave);
        let mouth = cave.mouth.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        let bed = if walks {
            let mut bear = Animal::at(Kind::Bear, mouth);
            (bear.hibernating, bear.food) = (true, 0.9);
            sim.animals.all.push(bear);
            None
        } else {
            let (start, bed) = sim.settle(Kind::Bear, Point::from(mouth + Vec3::X * 20.0)).expect("there's a cave");
            assert!(same(start, cave.mouth));
            Some(bed)
        };
        for _ in 0..60 * 90 {
            // Away from it, but near enough for it to be loaded.
            sim.player.pos = Point::from(mouth + Vec3::Y * 40.0);
            sim.vitals.warmth = 100.0;
            sim.tick(&Input::default());
            if bed.is_some() || sim.animals.all[0].asleep {
                break;
            }
        }
        let at = bed.unwrap_or_else(|| sim.animals.all[0].pos);
        let p = near((at + Vec3::Y * 0.1).floor().as_ivec3(), cave.mouth);
        let hollow = cave.hollows.get(&(p.x, p.z)).expect("it's in the cave");
        assert!(!hollow.open && p.y == hollow.floor, "{p} {hollow:?}");
        assert!(!walks || sim.animals.all[0].asleep);
        assert!(sim.animals.burrows.iter().all(|b| b.dug.is_empty()), "nothing is dug");
        if walks {
            // And out again.
            sim.animals.all[0].hibernating = false;
            sim.time = SPRING + 0.5 * DAY;
            for _ in 0..60 * 60 {
                sim.player.pos = Point::from(mouth + Vec3::Y * 40.0);
                sim.vitals.warmth = 100.0;
                sim.tick(&Input::default());
            }
            let p = near(sim.animals.all[0].pos.floor().as_ivec3(), cave.mouth);
            assert!(cave.hollows.get(&(p.x, p.z)).is_none_or(|h| h.open) || p.distance_squared(cave.mouth) < 100);
        }
    }
}

#[test]
fn bears_far_away_hibernate_in_caves_one_in_each() {
    let mut e = Ecology::on(common::land());
    e.advance(&Vec2::ZERO.into(), WINTER - 100.0, &Crowd::default());
    let cave = made::cave();
    let mouth = cave.mouth.as_vec3().xz();
    let mut bears: Vec<_> = e.roamers.iter_mut().filter(|r| r.kind == Kind::Bear).collect();
    for (i, bear) in bears.iter_mut().enumerate() {
        (bear.food, bear.pos) = (0.95, (mouth + Vec2::X * 4.0 * i as f32).into());
    }
    e.advance(&Vec2::ZERO.into(), WINTER + 100.0, &Crowd::default());
    let in_cave = |r: &&Roamer| {
        let p = near(r.pos.with_y(0.0).floor().as_ivec3(), cave.mouth);
        r.hibernating && cave.hollows.get(&(p.x, p.z)).is_some_and(|h| !h.open) && r.pos.raw().fract().x.abs() == 0.5
    };
    let beds: Vec<_> = e.roamers.iter().filter(in_cave).map(|r| r.pos.floor().as_ivec2()).collect();
    assert!(!beds.is_empty());
    assert_eq!(HashSet::<_>::from_iter(&beds).len(), beds.len());
}

/// A stream runs through a deep cave to a lake, which neither freezes, runs out nor fills the cave.
#[test]
fn water_in_deep_caves_stays_where_it_is() {
    let systems = depths::near(1, 1415, -2479, 1);
    let (system, water) = systems.iter().find_map(|s| Some((s, s.water.as_ref()?))).expect("one has a lake");
    let spring = water.springs[0].0;
    let mut sim = Sim::new(1, 3);
    let middle = (water.lake + spring) / 2;
    sim.player.pos = sim.world.prepare(middle.x, middle.z);
    common::settle(&mut sim);
    for _ in 0..60 * 6 {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
    assert_eq!(sim.world.at(spring + IVec3::Y), Some(Block::Water));
    assert_eq!(sim.world.at(water.lake), Some(Block::Water), "it's as high as before");
    assert_eq!(sim.world.at(water.lake + IVec3::Y), Some(Block::Air));
    let spilled = system
        .hollows
        .iter()
        .filter(|((x, z), _)| water.wet_at(*x, *z).is_none())
        .flat_map(|(&(x, z), spans)| spans.iter().map(move |s| IVec3::new(x, s[0], z)));
    assert_eq!(spilled.filter(|&p| sim.world.at(p).is_some_and(Block::is_wet)).count(), 0);
}
