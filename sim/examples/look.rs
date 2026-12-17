//! Someone on the plank bridge of the showcase, who stays, or steps off once it creaks; and the open roof without its pillar.
use glam::{IVec3, Vec3};
use taiga_sim::{
    Block::{self, *},
    Input, Point, Sim, worlds,
};
fn live(s: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        s.vitals.warmth = 100.0;
        s.vitals.health = 100.0;
        s.vitals.food = 100.0;
        s.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}
fn main() {
    let o = IVec3::new(-103, 58, 558);
    let v = IVec3::new;
    for what in std::env::args().skip(2) {
        let mut s = worlds::read(std::path::Path::new(&std::env::args().nth(1).unwrap()), None, 5).unwrap();
        s.animals.spawning = false;
        let (p, size) = if what == "tower" {
            (o + v(24, 8, -24), v(4, 0, 4))
        } else if what == "roof" {
            (o + v(-4, 5, 6), v(6, 0, 6))
        } else {
            (o + v(20, 0, 17), v(9, 0, 1))
        };
        let count = |s: &Sim| {
            (-size.x..=size.x)
                .flat_map(|x| (-size.z..=size.z).map(move |z| v(x, 0, z)))
                .filter(|d| s.world.at(p + *d).is_some_and(|b: Block| b != Air))
                .count()
        };
        let stand = |s: &mut Sim, at: IVec3| s.player.pos = Point::from(at.as_vec3() + Vec3::new(0.5, 0.01, 0.5));
        stand(&mut s, o + v(5, 0, 17));
        live(&mut s, 60 * 40);
        println!("{what}: {} blocks, {} creaks", count(&s), s.creaks.len());
        if what == "mine" {
            for x in -8..=8i32 {
                for z in -8..=8i32 {
                    for y in -12..-8 {
                        s.world.set(o + v(x - 34, y, z + 14), Air);
                    }
                }
            }
        } else if what == "tower" {
            for x in -4..=4 {
                for z in -4..=4 {
                    for y in 1..4 {
                        if (x, z) != (3, 3) {
                            s.world.set(o + v(24 + x, y, z - 24), Air);
                        }
                    }
                }
            }
        } else if what == "roof" {
            for y in 0..5 {
                s.world.set(v(p.x, o.y + y, p.z), Air);
            }
        } else {
            stand(&mut s, p + IVec3::Y);
        }
        let others = |s: &Sim| {
            let full = |lo: IVec3, hi: IVec3| {
                (lo.x..=hi.x)
                    .flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| v(x, y, z))))
                    .filter(|d| s.world.at(o + *d).is_some_and(|b| b != Air))
                    .count()
            };
            [full(v(-20, 0, -30), v(4, 8, -14)), full(v(11, 0, 16), v(29, 0, 18)), full(v(20, 0, -28), v(28, 23, -20))]
        };
        println!("  hall, plank bridge, tower: {:?}", others(&s));
        let mut was = (count(&s), vec![], 0);
        for t in 1..=320 {
            if t % 40 == 0 {
                println!("  hall, plank bridge, tower: {:?}", others(&s));
            }
            live(&mut s, 15);
            if what == "tower" && (t == 1 || t % 80 == 0) {
                for y in (-2..26).rev() {
                    println!(
                        "  {:3} {}",
                        y,
                        (12..=36)
                            .map(|x| if (-32..=-16).any(|z| s.world.at(o + v(x, y, z)).is_some_and(|b| b.is_solid())) {
                                '#'
                            } else {
                                '.'
                            })
                            .collect::<String>()
                    );
                }
            }
            let now = (count(&s), s.creaks.iter().map(|c| c.at - p).collect::<Vec<_>>(), s.falling_blocks.len().min(1));
            if what == "steps off" && !now.1.is_empty() && t < 60 {
                stand(&mut s, o + v(5, 0, 17));
            }
            if now != was {
                println!(
                    "  {:.2} s: {} blocks, creaks {:?}, {} falling",
                    t as f32 / 4.0,
                    now.0,
                    now.1.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
                    s.falling_blocks.len()
                );
                was = now;
            }
        }
    }
}
