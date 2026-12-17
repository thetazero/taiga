//! Builds a world to try the stress prototype in: `showcase FILE.taiga`.
use glam::{IVec3, Vec3};
use taiga_sim::{
    Block::{self, *},
    ChunkPos, Input, Item, Point, Rules, Sim,
    stress::Push,
    worlds::Saver,
};
const W: i32 = 6;
const V: fn(i32, i32, i32) -> IVec3 = IVec3::new;
fn main() {
    let file = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let mut s = Sim::new(4, 10);
    s.collapses = false;
    s.forced_weather = taiga_sim::Forced::named("clear");
    while (-9..=9).any(|x| {
        (-9..=9i32).any(|z| {
            x * x + z * z < 90
                && s.world
                    .chunk(ChunkPos::new(
                        ChunkPos::containing(s.player.pos).x + x,
                        ChunkPos::containing(s.player.pos).z + z,
                    ))
                    .is_none()
        })
    }) {
        s.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let start = s.player.pos.floor().as_ivec3();
    // The flattest spot around.
    let height = |s: &Sim, x: i32, z: i32| {
        (0..200)
            .rev()
            .find(|&y| s.world.at(V(x, y, z)).is_some_and(|b| b.is_stone() || b.earth().is_some() || b.is_wet()))
            .unwrap_or(0)
    };
    let (o, _) = (-6..=6)
        .flat_map(|x| (-6..=6).map(move |z| (x * 10, z * 10)))
        .map(|(x, z)| {
            let hs: Vec<i32> = (-4..=4)
                .flat_map(|a| (-3..=3).map(move |b| (a * 11, b * 11)))
                .map(|(a, b)| height(&s, start.x + x + a, start.z + z + b))
                .collect();
            let wet = (-4..=4)
                .flat_map(|a| (-3..=3).map(move |b| (a * 11, b * 11)))
                .filter(|(a, b)| {
                    let (x, z) = (start.x + x + a, start.z + z + b);
                    s.world.at(V(x, height(&s, x, z), z)).is_some_and(|b| b.is_wet())
                })
                .count() as i32;
            let mid = hs.iter().sum::<i32>() / hs.len() as i32;
            (V(start.x + x, mid + 3, start.z + z), hs.iter().map(|h| (h - mid).abs()).sum::<i32>() + wet * 20)
        })
        .min_by_key(|c| c.1)
        .unwrap();
    for x in (-60..=60).step_by(20) {
        for z in (-50..=50).step_by(20) {
            s.clear_trees(o.x + x, o.z + z, 16);
        }
    }
    for x in -62..=62i32 {
        for z in -50..=50i32 {
            let out = (x.abs() - 50).max(z.abs() - 38).max(0);
            let h = height(&s, o.x + x, o.z + z) + 1 - o.y;
            let to = h * out / 12;
            for y in -14..40 {
                let p = o + V(x, y, z);
                let was = s.world.at(p).unwrap();
                let b = if y >= to {
                    if y < to + 30 && y >= to.min(h) { Air } else { was }
                } else if y == to - 1 {
                    LushGrass
                } else if y >= h - 2 && y < to {
                    Dirt
                } else {
                    was
                };
                if b != was {
                    s.world.set(p, b);
                }
            }
        }
    }
    let mut spots: Vec<(&str, IVec3)> = vec![];
    let put = |s: &mut Sim, x: i32, y: i32, z: i32, b: Block| s.world.set(o + V(x, y, z), b);

    // A log cabin with a pitched roof.
    spots.push(("log cabin", V(-40, 0, -24)));
    for x in -5..=5i32 {
        for z in -4..=4i32 {
            let (ex, ez) = (x.abs() == 5, z.abs() == 4);
            put(&mut s, x - 40, -1, z - 24, StoneBricks);
            for y in 0..4 {
                if ex && ez {
                    put(&mut s, x - 40, y, z - 24, SpruceLog)
                } else if ex || ez {
                    put(
                        &mut s,
                        x - 40,
                        y,
                        z - 24,
                        if y == 1 && (x.abs() == 2 || (ex && z == 0)) {
                            Glass
                        } else if ez {
                            SpruceLogX
                        } else {
                            SpruceLogZ
                        },
                    )
                }
            }
            if ex {
                for y in 4..8 - (z.abs() - 0).max(0).min(4) {
                    put(&mut s, x - 40, y, z - 24, Planks)
                }
            }
        }
    }
    for y in 0..2 {
        put(&mut s, -40, y, -20, if y == 0 { Door } else { DoorTop })
    }
    for x in -6..=6 {
        for i in 0..=5 {
            let y = 3 + i;
            for z in [5 - i, i - 5] {
                put(&mut s, x - 40, y, z - 24, PinePlanks)
            }
        }
    }
    put(&mut s, -43, 0, -26, Chest);
    put(&mut s, -37, 0, -26, Torch);

    // A hall with pillars, in stone and wood.
    spots.push(("great hall with pillars", V(-8, 0, -22)));
    for x in -12..=12i32 {
        for z in -8..=8i32 {
            let e = x.abs() == 12 || z.abs() == 8;
            put(&mut s, x - 8, -1, z - 22, StoneBricks);
            for y in 0..7 {
                if e {
                    put(
                        &mut s,
                        x - 8,
                        y,
                        z - 22,
                        if (2..5).contains(&y) && (x + z) % 4 == 2 { Glass } else { StoneBricks },
                    )
                } else if x % 6 == 0 && z.abs() == 3 {
                    put(&mut s, x - 8, y, z - 22, SpruceLog)
                }
            }
            put(&mut s, x - 8, 7, z - 22, Planks);
            if e && (x + z) % 2 == 0 {
                put(&mut s, x - 8, 8, z - 22, StoneBricks)
            }
        }
    }
    for x in -1..=1 {
        for y in 0..4 {
            put(&mut s, x - 8, y, -14, Air)
        }
    }
    for x in [-9, -3, 3, 9] {
        put(&mut s, x - 8, 0, -22, Torch)
    }

    // A tower with a balcony.
    spots.push(("tower with a balcony", V(24, 18, -24)));
    for y in 0..24 {
        for x in -4..=4i32 {
            for z in -4..=4i32 {
                let d = x.abs().max(z.abs());
                let b = if d == 3 {
                    Some(if y % 6 == 3 && (x == 0 || z == 0) { Glass } else { StoneBricks })
                } else if y % 6 == 5 && d < 3 {
                    Some(Planks)
                } else if d == 4 && (y == 17) {
                    Some(StoneBricks)
                } else if d == 4 && y == 23 && (x + z) % 2 == 0 {
                    Some(StoneBricks)
                } else if d == 4 && y == 22 {
                    Some(StoneBricks)
                } else {
                    None
                };
                if let Some(b) = b {
                    put(&mut s, x + 24, y, z - 24, b)
                }
            }
        }
    }
    for y in 0..3 {
        put(&mut s, 24, y, -21, Air)
    }
    for y in 18..20 {
        put(&mut s, 24, y, -21, Air)
    }

    // A ravine with three bridges.
    for x in -14..=14i32 {
        for z in -2..=36i32 {
            if x.abs() <= 8 - ((z - 17).abs() - 15).max(0) {
                for y in -9..0 {
                    if x.abs() <= 7 + y / 4 + 1 {
                        put(&mut s, x + 20, y, z, Air)
                    }
                }
            }
        }
    }
    spots.push(("stone arch bridge", V(20, 2, 6)));
    for x in -10..=10i32 {
        for z in 4..=8 {
            let under = (x * x) / 14;
            put(&mut s, x + 20, 0, z, StoneBricks);
            for y in -under.min(8)..0 {
                put(&mut s, x + 20, y, z, StoneBricks)
            }
            if z == 4 || z == 8 {
                put(&mut s, x + 20, 1, z, StoneWall)
            }
        }
    }
    spots.push(("plank bridge, nothing under it", V(20, 2, 17)));
    for x in -9..=9 {
        for z in 16..=18 {
            put(&mut s, x + 20, 0, z, Planks)
        }
    }
    spots.push(("log bridge on trestles", V(20, 2, 28)));
    for x in -10..=10i32 {
        for z in 27..=29 {
            put(&mut s, x + 20, 0, z, SpruceLogX);
            if x.abs() == 4 {
                for y in -9..0 {
                    put(&mut s, x + 20, y, z, SpruceLog)
                }
            }
        }
    }

    for side in [-1, 1] {
        for x in 7..=11 {
            for (a, b) in [(4, 8), (16, 18), (27, 29)] {
                for z in a..=b {
                    for y in -9..0 {
                        put(&mut s, 20 + side * x, y, z, StoneBricks)
                    }
                }
            }
        }
    }
    // A mine: a way down, a hall with pillars left standing, and one without.
    spots.push(("mine with pillars, 8 under", V(-34, -10, 14)));
    for x in -9..=9i32 {
        for z in -9..=9i32 {
            for y in -12..-8 {
                let pillar = [-3, -4, 3, 4].contains(&x) && [-3, -4, 3, 4].contains(&z);
                put(&mut s, x - 34, y, z + 14, if pillar { Stone } else { Air })
            }
            for y in -8..-3 {
                put(&mut s, x - 34, y, z + 14, Stone)
            }
            put(&mut s, x - 34, -13, z + 14, Stone)
        }
    }
    for i in 0..12 {
        for z in 13..=15 {
            for y in 0..4 {
                put(&mut s, -14 - i, -1 - i + y, z, Air)
            }
            put(&mut s, -14 - i, -2 - i, z, Stone)
        }
    }
    for (x, z) in [(-7, -7), (0, 0), (7, 7), (-7, 7), (7, -7)] {
        put(&mut s, x - 34, -12, z + 14, Torch)
    }

    // To try things on.
    spots.push(("wide roof on one pillar: knock it out", V(-4, 2, 4)));
    for x in -W..=W {
        for z in -W..=W {
            if x.abs() == W && z.abs() == W || (x, z) == (0, 0) {
                for y in 0..5 {
                    put(&mut s, x - 4, y, z + 6, SpruceLog)
                }
            }
            put(&mut s, x - 4, 5, z + 6, Planks)
        }
    }
    spots.push(("planks sticking out 3, 4, 5", V(40, 2, 8)));
    for (i, n) in [3, 4, 5].into_iter().enumerate() {
        let z = 4 + 4 * i as i32;
        for y in 0..4 {
            for x in 0..2 {
                put(&mut s, 36 + x, y, z, StoneBricks)
            }
        }
        for x in 0..n {
            put(&mut s, 38 + x, 3, z, Planks)
        }
    }
    spots.push(("dirt pole and dirt pile", V(42, 8, 24)));
    for y in 0..20 {
        put(&mut s, 38, y, 24, Dirt)
    }
    for y in 0..8i32 {
        for x in -7..=7i32 {
            for z in -7..=7i32 {
                if x.abs() + z.abs() <= 7 - y {
                    put(&mut s, 47 + x - 1, y, 24 + z, Dirt)
                }
            }
        }
    }

    for (name, at) in &spots {
        let p = o + *at;
        println!("{name}: {:?}", Push::now(&s.world, ChunkPos::of_block(p.x, p.z)));
    }
    let pole: Vec<_> = (0..5).map(|y| o + V(-4, y, 6)).collect();
    for p in &pole {
        s.world.set(*p, Air)
    }
    println!("that roof without its pillar: {:?}", Push::now(&s.world, ChunkPos::of_block(o.x - 4, o.z + 6)));
    for p in &pole {
        s.world.set(*p, SpruceLog)
    }
    for i in [Item::Block(Torch), Item::Block(Planks)] {
        s.inventory.add(i, 8);
    }
    for n in ["steel pick", "steel axe", "bronze pick", "bronze axe"] {
        if let Some(i) = Item::named(n) {
            s.inventory.add(i, 1);
            println!("gave {n}")
        }
    }
    // Let it settle, as it will in the game.
    s.rules = Rules { cheats: true, hardcore: false };
    s.player.pos = Point::from((o + V(0, 0, 34)).as_vec3() + Vec3::new(0.5, 0.05, 0.5));
    s.player.yaw = 0.0;
    s.player.pitch = -0.1;
    s.collapses = true;
    s.time += taiga_sim::DAY * ((10.5 / 24.0 - (s.time / taiga_sim::DAY).fract()).rem_euclid(1.0));
    let count = |s: &Sim| {
        (-50..50)
            .flat_map(|x| (-40..40).flat_map(move |z| (-13..30).map(move |y| V(x, y, z))))
            .filter(|p| s.world.at(o + *p).is_some_and(|b| b.is_solid()))
            .count()
    };
    let (before, time) = (count(&s), s.time);
    let mut fell = 0;
    for _ in 0..60 * 200 {
        s.vitals.warmth = 100.0;
        s.vitals.food = 100.0;
        s.vitals.health = 100.0;
        s.tick(&Input::default());
        fell = fell.max(s.falling_blocks.len());
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    println!(
        "settled: {before} blocks, then {}, at most {fell} falling at once, {} creaks at {:?}",
        count(&s),
        s.creaks.len(),
        s.creaks.iter().map(|c| c.at - o).collect::<Vec<_>>()
    );
    s.forced_weather = None;
    // The first morning from then that stays dry.
    let dry = |day: f64| {
        (0..6).all(|h| {
            let l = taiga_sim::Weather::new(s.world.seed(), time + (day + f64::from(h) / 24.0) * taiga_sim::DAY)
                .at(o.as_vec3());
            l.precipitation < 0.01 && l.clouds < 0.5
        })
    };
    s.time = time + (0..30).map(f64::from).find(|&d| dry(d)).unwrap_or(0.0) * taiga_sim::DAY;
    Rules::write(&s.rules, &file).ok();
    Saver::new(file.clone(), None).finish(&mut s).unwrap();
    println!("middle at {o}, player {:?}", s.player.pos);
}
