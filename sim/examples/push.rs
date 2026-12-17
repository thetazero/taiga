use glam::IVec3;
use taiga_sim::{
    Block::{self, *},
    ChunkPos, Input, Sim,
    stress::Push,
};
fn main() {
    println!("natural land: worst stress, breaking, floating");
    for seed in [4, 11, 23, 31, 42, 57, 104, 111] {
        let mut s = Sim::new(seed % 100, 6);
        if seed > 100 {
            s.time += taiga_sim::DAY * 12.0;
        }
        s.animals.spawning = false;
        s.collapses = false;
        for _ in 0..1500 {
            s.tick(&Input::default());
        }
        let c = ChunkPos::containing(s.player.pos);
        for (x, z) in [(0, 0), (3, 0), (0, 3), (-3, -3)] {
            println!("  {seed} {x} {z}: {:?}", Push::now(&s.world, ChunkPos::new(c.x + x, c.z + z)));
        }
    }
    if std::env::var("NATURAL").is_ok() {
        return;
    }
    let mut s = Sim::new(4, 4);
    s.animals.spawning = false;
    s.collapses = false;
    for _ in 0..100 {
        s.tick(&Input::default());
    }
    let m = s.player.pos.floor().as_ivec3();
    let m = IVec3::new(m.x.div_euclid(16) * 16 + 8, m.y, m.z.div_euclid(16) * 16 + 8);
    s.clear_trees(m.x, m.z, 26);
    for x in -24..24 {
        for z in -24..24 {
            for y in -40..30 {
                s.world.set(
                    m + IVec3::new(x, y, z),
                    if y < -4 {
                        Stone
                    } else if y < 0 {
                        Dirt
                    } else {
                        Air
                    },
                );
            }
        }
    }
    let c = ChunkPos::of_block(m.x, m.z);
    let mut go = |name: String, b: Vec<(IVec3, Block)>| {
        let was: Vec<_> = b.iter().map(|(p, _)| (*p, s.world.at(m + p).unwrap())).collect();
        for (p, k) in &b {
            s.world.set(m + p, *k);
        }
        println!("{name}: {:?}", Push::now(&s.world, c));
        for (p, k) in was {
            s.world.set(m + p, k);
        }
    };
    let v = IVec3::new;
    if std::env::var("PLAY").is_ok() {
        let cut = |s: &Sim, z: i32| {
            for y in (-30..6).rev() {
                println!(
                    "    {}",
                    (-16..16)
                        .map(|x| match s.world.at(m + v(x, y, z)) {
                            Some(Air) | None => '.',
                            Some(Dirt) => 'd',
                            Some(Stone) => '#',
                            _ => 'o',
                        })
                        .collect::<String>()
                );
            }
        };
        let live = |s: &mut Sim, secs: u32| {
            let t = std::time::Instant::now();
            for _ in 0..secs * 60 {
                s.vitals.warmth = 100.0;
                s.vitals.food = 100.0;
                s.vitals.health = 100.0;
                s.tick(&Input::default());
                std::thread::sleep(std::time::Duration::from_micros(1500));
            }
            t.elapsed()
        };
        s.collapses = true;
        s.player.pos = taiga_sim::Point::from((m + v(20, 0, 20)).as_vec3() + glam::Vec3::new(0.5, 0.1, 0.5));
        // A tree cut through at the bottom.
        let count = |s: &Sim| {
            (-24..24)
                .flat_map(|x| (-24..24).flat_map(move |z| (0..30).map(move |y| v(x, y, z))))
                .filter(|p| s.world.at(m + p).is_some_and(|b| b != Air))
                .count()
        };
        for (name, cut_it) in [("whole", false), ("cut", true)] {
            for x in -24..24 {
                for z in -24..24 {
                    for y in -10..30 {
                        s.world.set(
                            m + v(x, y, z),
                            if y < -4 {
                                Stone
                            } else if y < 0 {
                                Dirt
                            } else {
                                Air
                            },
                        );
                    }
                }
            }
            for y in 0..10 {
                s.world.set(m + v(0, y, 0), SpruceLog);
            }
            for y in 4..12i32 {
                let w = (12 - y) / 3 + 1;
                for x in -w..=w {
                    for z in -w..=w {
                        if x.abs() + z.abs() <= w && (x, z) != (0, 0) || y > 9 && (x, z) == (0, 0) {
                            s.world.set(m + v(x, y, z), SpruceLeaves);
                        }
                    }
                }
            }
            if cut_it {
                s.world.set(m + v(0, 1, 0), Air);
            }
            let before = count(&s);
            let t = live(&mut s, 40);
            println!("tree {name}: {before} blocks, then {} ({t:?})", count(&s));
        }
        for layers in [0, 8, 16, 24] {
            for x in -24..24 {
                for z in -24..24 {
                    for y in -10..30 {
                        s.world.set(
                            m + v(x, y, z),
                            if y < -4 {
                                Stone
                            } else if y < 0 {
                                Dirt
                            } else {
                                Air
                            },
                        );
                    }
                }
            }
            for x in -7..8i32 {
                for z in -7..8i32 {
                    for y in 0..=4 {
                        if y == 4 || x.abs() == 7 || z.abs() == 7 {
                            s.world.set(m + v(x, y, z), Planks);
                        }
                    }
                    for q in 0..layers / 8 {
                        s.world.set(m + v(x, 5 + q, z), Snow);
                    }
                }
            }
            println!("plank roof 13 wide with {layers} layers of snow: {:?}", Push::now(&s.world, c));
        }
        for (name, w, y) in [("15 wide, 4 under", 15, -8), ("23 wide, 12 under", 23, -16)] {
            for x in -24..24 {
                for z in -24..24 {
                    for y in -40..6 {
                        s.world.set(
                            m + v(x, y, z),
                            if y < -4 {
                                Stone
                            } else if y < 0 {
                                Dirt
                            } else {
                                Air
                            },
                        );
                    }
                }
            }
            for x in 0..w {
                for z in 0..w {
                    for q in 0..4 {
                        s.world.set(m + v(x - w / 2, y + q, z - w / 2), Air);
                    }
                }
            }
            for secs in [60, 240, 300, 300] {
                live(&mut s, secs);
                println!("cave {name}, {secs} s later: {} creaks, {} falling", s.creaks.len(), s.falling_blocks.len());
            }
            cut(&s, 0);
        }
        return;
    }
    go("flat".into(), vec![]);
    for (k, ns) in [(Planks, [5, 6, 7]), (SpruceLog, [6, 7, 8]), (Stone, [6, 8, 9]), (Dirt, [1, 2, 3])] {
        for n in ns {
            let mut b: Vec<_> = (0..4).flat_map(|y| [-7, -6].map(|x| (v(x, y, 0), StoneBricks))).collect();
            b.extend((0..n).map(|x| (v(x - 5, 3, 0), k)));
            go(format!("{k:?} {n} out"), b);
        }
    }
    for n in [8, 12, 14] {
        let mut b = vec![];
        for x in 0..n {
            b.push((v(x - 7, 3, 0), Planks));
        }
        for y in 0..4 {
            b.push((v(-8, y, 0), StoneBricks));
            b.push((v(n - 7, y, 0), StoneBricks));
        }
        go(format!("plank bridge {n}"), b);
    }
    for (w, h) in [(5, 4), (7, 4), (9, 4), (13, 4)] {
        let mut b = vec![];
        for x in 0..w + 2 {
            for z in 0..w + 2 {
                for y in 0..=h {
                    let e = x == 0 || z == 0 || x == w + 1 || z == w + 1;
                    if e || y == h {
                        b.push((v(x - 7, y, z - 7), Planks));
                    }
                }
            }
        }
        go(format!("plank house {w} wide, flat roof"), b.clone());
        b.extend((0..h).map(|y| (v(w / 2 - 6, y, w / 2 - 6), SpruceLog)));
        go("  with a pillar".into(), b);
    }
    for (k, h) in [(Dirt, 10), (Dirt, 25), (Planks, 25), (SpruceLog, 29)] {
        go(format!("{k:?} pole {h}"), (0..h).map(|y| (v(0, y, 0), k)).collect());
    }
    let hole = |w: i32, y: i32| {
        (0..w)
            .flat_map(move |x| (0..w).flat_map(move |z| (0..4).map(move |q| (v(x - w / 2, y + q, z - w / 2), Air))))
            .collect::<Vec<_>>()
    };
    for (w, y) in [(5, -8), (9, -8), (15, -8), (5, -16), (9, -16), (15, -16), (21, -16), (21, -30)] {
        go(format!("cave {w} wide, {} under", -y - 4), hole(w, y));
    }
}
