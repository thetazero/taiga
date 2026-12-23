use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::caves::{self, Cave};
use taiga_sim::climate::{SPRING, WINTER, YEAR};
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
                    // Or what's under it stands in snow up to there.
                    let is_full = sim.world.buried(p - IVec3::Y) == 8;
                    assert!(under.is_solid() || is_full, "{p} floats on {under:?}");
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
