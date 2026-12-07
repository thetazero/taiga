use glam::{IVec3, Vec3};
use std::collections::{HashSet, VecDeque};
use taiga_sim::caves::{self, Cave};
use taiga_sim::climate::{WINTER, YEAR};
use taiga_sim::{Block, DAY, Input, Sim};

fn at(sim: &Sim, p: IVec3) -> Block {
    sim.world.at(p).expect("it's loaded")
}

/// A world at some time, around a cave.
fn at_cave(time: f64, cave: &Cave) -> Sim {
    let mut sim = Sim::new(1, 4);
    sim.time = time;
    sim = Sim::load(&sim.save(), 4).expect("it was just saved");
    sim.animals.spawning = false;
    loop {
        sim.player.pos = cave.mouth.as_vec3() + Vec3::new(0.5, 3.0, 0.5);
        sim.vitals.warmth = 100.0;
        sim.tick(&Input::default());
        if sim.world.is_settled() {
            return sim;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// There are some within a few minutes' walk, in any world, but not everywhere.
#[test]
fn some_hillsides_have_caves() {
    for seed in 0..6 {
        let count = caves::near(seed, -1500, -1500, 3000).len();
        assert!((5..150).contains(&count), "seed {seed}: {count}");
    }
}

/// All of a cave can be walked to from its mouth, and it's under a roof.
#[test]
fn caves_can_be_walked_into() {
    for cave in caves::near(1, -600, -600, 1200) {
        let mouth = (cave.mouth.x, cave.mouth.z);
        let mut seen = HashSet::from([mouth]);
        let mut queue = VecDeque::from([mouth]);
        while let Some((x, z)) = queue.pop_front() {
            let floor = cave.hollows[&(x, z)].floor;
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                let near = |h: &caves::Hollow| (h.floor - floor).abs() <= 1 && h.ceiling > h.floor;
                if cave.hollows.get(&next).is_some_and(near) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        let left = cave.hollows.len() - seen.len();
        assert!(left * 20 < cave.hollows.len(), "{}: can't get to {left}", cave.mouth);
        let roofed = cave.hollows.values().filter(|h| !h.open).count();
        assert!(roofed > 60, "{}: {roofed}", cave.mouth);
    }
}

/// Snow blows in a bit, isn't deep enough to keep anyone out, lies on something, and melts again.
#[test]
fn snow_in_cave_mouths() {
    let mut mouths = caves::near(1, -400, -400, 800);
    mouths.sort_by_key(|c| c.mouth.y);
    let mut blown_in = 0;
    for cave in &mouths[..2] {
        let sim = at_cave(WINTER + 2.0 * DAY, cave);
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
    let mut sim = at_cave(YEAR + 0.5 * DAY, &mouths[0]);
    let snow = |sim: &Sim| {
        let snowy = |&(&(x, z), h): &(&(i32, i32), &caves::Hollow)| {
            let block = at(sim, IVec3::new(x, h.floor, z));
            !h.open && (block.is_thin_snow() || block.is_snow())
        };
        mouths[0].hollows.iter().filter(snowy).count()
    };
    sim.world.add_snow(8.0);
    assert!(snow(&sim) > 2);
    sim.world.add_snow(-20.0);
    assert_eq!(snow(&sim), 0);
}
