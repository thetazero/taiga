use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::caves::Cave;
use taiga_sim::climate::{SPRING, WINTER};
use taiga_sim::places::same;
use taiga_sim::torus::near;
use taiga_sim::{Animal, Block, DAY, Input, Point, Sim, made};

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
        sim.entities.me.player.pos = Point::from(cave.mouth.as_vec3() + Vec3::new(0.5, 3.0, 0.5));
        sim.entities.me.vitals.warmth = 100.0;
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
    let mut sim = at_cave(WINTER + 2.0 * DAY, &cave);
    let blown_in = |sim: &Sim| {
        let mut count = 0;
        for (&(x, z), hollow) in cave.hollows.iter().filter(|(_, h)| !h.open) {
            for p in (hollow.floor..=hollow.ceiling).map(|y| IVec3::new(x, y, z)) {
                if at(sim, p).is_thin_snow() || at(sim, p).is_snow() {
                    count += 1;
                    let under = at(sim, p - IVec3::Y);
                    // Or what's under it stands in snow up to there.
                    let is_full = sim.world.buried(p - IVec3::Y) == 8;
                    assert!(under.is_solid() || is_full, "{p} floats on {under:?}");
                }
            }
            assert!(!at(sim, IVec3::new(x, hollow.ceiling, z)).is_solid());
        }
        count
    };
    assert!(blown_in(&sim) > 4, "{}", blown_in(&sim));
    sim.world.add_snow(-40.0);
    assert_eq!(blown_in(&sim), 0);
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
            sim.entities.animals.push(bear);
            None
        } else {
            let (start, bed) = sim.settle(Kind::Bear, Point::from(mouth + Vec3::X * 20.0)).expect("there's a cave");
            assert!(same(start, cave.mouth));
            Some(bed)
        };
        for _ in 0..60 * 90 {
            // Away from it, but near enough for it to be loaded.
            sim.entities.me.player.pos = Point::from(mouth + Vec3::Y * 40.0);
            sim.entities.me.vitals.warmth = 100.0;
            sim.tick(&Input::default());
            if bed.is_some() || sim.entities.animals[0].asleep {
                break;
            }
        }
        let at = bed.unwrap_or_else(|| sim.entities.animals[0].pos);
        let p = near((at + Vec3::Y * 0.1).floor().as_ivec3(), cave.mouth);
        let hollow = cave.hollows.get(&(p.x, p.z)).expect("it's in the cave");
        assert!(!hollow.open && p.y == hollow.floor, "{p} {hollow:?}");
        assert!(!walks || sim.entities.animals[0].asleep);
        assert!(sim.world.find(Block::is_dug_out).is_empty(), "nothing is dug");
        if walks {
            // And out again.
            sim.entities.animals[0].hibernating = false;
            sim.time = SPRING + 0.5 * DAY;
            for _ in 0..60 * 60 {
                sim.entities.me.player.pos = Point::from(mouth + Vec3::Y * 40.0);
                sim.entities.me.vitals.warmth = 100.0;
                sim.tick(&Input::default());
            }
            let p = near(sim.entities.animals[0].pos.floor().as_ivec3(), cave.mouth);
            assert!(cave.hollows.get(&(p.x, p.z)).is_none_or(|h| h.open) || p.distance_squared(cave.mouth) < 100);
        }
    }
}
