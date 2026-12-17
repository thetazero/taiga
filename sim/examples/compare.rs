//! The stress of many scenes in the showcase, as the game solves it and the slow way: `compare SHOWCASE.taiga [WHICH]`.
use glam::{IVec3, Vec3};
use taiga_sim::{
    Block::{self, *},
    ChunkPos, Input, Point, Sim,
    stress::{Compared, Trial},
    worlds,
};
const V: fn(i32, i32, i32) -> IVec3 = IVec3::new;
type Change = Box<dyn Fn(&mut Sim)>;
fn main() {
    let o = V(-103, 58, 558);
    let mut args = std::env::args().skip(1);
    let (file, which) = (args.next().unwrap(), args.next().unwrap_or_default());
    let fill = move |a: IVec3, b: IVec3, block: Block| -> Change {
        Box::new(move |s| {
            for x in a.x..=b.x {
                for y in a.y..=b.y {
                    for z in a.z..=b.z {
                        s.world.set(o + V(x, y, z), block);
                    }
                }
            }
        })
    };
    let cut = |keep: (i32, i32)| -> Change {
        Box::new(move |s| {
            for x in -4..=4 {
                for z in -4..=4 {
                    for y in 1..4 {
                        if (x, z) != keep {
                            s.world.set(o + V(24 + x, y, z - 24), Air);
                        }
                    }
                }
            }
        })
    };
    let weigh = |at: IVec3, weight: f32| -> Change {
        Box::new(move |s| {
            s.world.loads.insert(o + at, weight);
        })
    };
    let scenes: Vec<(&str, IVec3, Vec<(&str, Change)>)> = vec![
        (
            "tower",
            V(24, 0, -24),
            vec![
                ("one block out", fill(V(21, 1, -27), V(21, 1, -27), Air)),
                ("one column left", cut((3, 3))),
                ("mended", fill(V(21, 1, -27), V(27, 3, -21), StoneBricks)),
            ],
        ),
        (
            "plank bridge",
            V(20, 0, 17),
            vec![
                ("someone on it", weigh(V(20, 0, 17), 12.0)),
                ("someone heavy", weigh(V(20, 0, 17), 30.0)),
                ("a plank out", fill(V(20, 0, 17), V(20, 0, 17), Air)),
                ("cut in two", fill(V(20, 0, 16), V(20, 0, 18), Air)),
            ],
        ),
        (
            "open roof",
            V(-4, 5, 6),
            vec![
                ("pillar out", fill(V(-4, 0, 6), V(-4, 4, 6), Air)),
                ("a corner out", fill(V(-10, 0, 0), V(-10, 4, 0), Air)),
            ],
        ),
        (
            "mine",
            V(-34, -10, 14),
            vec![
                ("a dig", fill(V(-34, -8, 14), V(-34, -8, 14), Air)),
                ("a pillar out", fill(V(-38, -12, 10), V(-37, -9, 11), Air)),
                ("all pillars out", fill(V(-42, -12, 6), V(-26, -9, 22), Air)),
                ("thin ceiling", fill(V(-42, -12, 6), V(-26, -4, 22), Air)),
            ],
        ),
        (
            "hall",
            V(-8, 0, -22),
            vec![
                ("pillars out", fill(V(-19, 0, -29), V(3, 6, -15), Air)),
                ("a wall out", fill(V(-20, 0, -30), V(4, 6, -30), Air)),
            ],
        ),
        (
            "dirt pole",
            V(38, 0, 24),
            vec![
                ("bitten", fill(V(38, 3, 24), V(38, 3, 24), StoneBricks)),
                ("a beam on it", fill(V(38, 19, 24), V(46, 19, 24), SpruceLogX)),
            ],
        ),
    ];
    let mut bad = 0;
    for (name, at, changes) in scenes.into_iter().filter(|s| s.0.contains(&which)) {
        let mut s: Sim = worlds::read(std::path::Path::new(&file), None, 6).unwrap();
        s.animals.spawning = false;
        s.collapses = false;
        s.player.pos = Point::from((o + at + V(0, 12, 0)).as_vec3() + Vec3::splat(0.5));
        let here = ChunkPos::of_block((o + at).x, (o + at).z);
        while (-3..=3).any(|x| (-3..=3).any(|z| s.world.chunk(ChunkPos::new(here.x + x, here.z + z)).is_none())) {
            s.player.body = Some(s.player.pos);
            s.tick(&Input::default());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        s.world.loads.clear();
        let mut trial = Trial::default();
        let mut tell = |s: &Sim, what: &str, c: Compared| {
            let is_bad = c.wrongly > 0 || c.differ > 0 || c.shatter_differ > 0 || c.apart.0 > 0.05 * c.apart.3.max(1.0);
            bad += usize::from(is_bad);
            println!(
                "{} {name}, {what}: told in {:.0} ms, all in {:.0}, not {:.0}; {} wrongly; off by {:.3} at most ({:.3}, not {:.3}, {}, {:?}); {} over, {} differ; {} shatter, {} differ; same first {}",
                if is_bad { "BAD " } else { "good" },
                c.fast_ms,
                c.full_ms,
                c.slow_ms,
                c.wrongly,
                c.apart.0,
                c.apart.2,
                c.apart.3,
                c.apart.1 - o,
                s.world.at(c.apart.1),
                c.over,
                c.differ,
                c.shatter,
                c.shatter_differ,
                c.first.0 == c.first.1
            );
            if std::env::var("SAID").is_ok() {
                println!("{}", c.said)
            }
        };
        tell(&s, "new", trial.compare(&s.world, here));
        for (what, change) in changes {
            change(&mut s);
            tell(&s, what, trial.compare(&s.world, here));
        }
    }
    println!("{bad} bad");
}
