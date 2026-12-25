//! Draws all of a world's land and water from above, and tells how much there is of what.
//!
//! `waters FILE.ppm SEED [PIXELS]`. The north is up. Mountains are light, and rivers are drawn wider than they are.
//! `waters FILE.ppm SEED PIXELS X Z WIDTH` draws the columns that are really there around a place instead.

use glam::Vec2;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use taiga_sim::generate::{WATER_LEVEL, glimpse, ground, is_wet, level, top};
use taiga_sim::rivers::{all_springs, runs_near};
use taiga_sim::torus::AROUND;
use taiga_sim::{Block, overview};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, seed, rest @ ..] = &args[..] else { panic!("waters FILE.ppm SEED [PIXELS]") };
    let seed: u32 = seed.parse().expect("a seed");
    let size: usize = rest.first().map_or(2000, |v| v.parse().expect("how many pixels"));
    if let [_, x, z, width] = rest {
        let [x, z, width] = [x, z, width].map(|v| v.parse().expect("a number of blocks"));
        return close_up(file, seed, size, (x, z), width);
    }
    let started = Instant::now();
    let springs = all_springs(seed);
    println!("rivers took {:.2} s", started.elapsed().as_secs_f32());
    let started = Instant::now();
    let all = overview::overview((size, size), &AtomicBool::new(false), |p| glimpse(seed, p.x, p.y)).unwrap();
    println!("glimpses took {:.2} s", started.elapsed().as_secs_f32());
    let share =
        |is: &dyn Fn(usize) -> bool| 100.0 * (0..all.len()).filter(|&i| is(i)).count() as f32 / all.len() as f32;
    // North of where the ocean starts.
    let inland = |i: usize| (i / size) as f32 / (size as f32) < 0.6;
    let up = |i: usize| all[i].height - WATER_LEVEL as f32;
    let of_land = share(&|i| inland(i) && up(i) >= 0.0) / 100.0;
    println!(
        "ocean and lakes {:.1}%, lakes inland {:.1}%",
        share(&|i| up(i) < 0.0),
        share(&|i| inland(i) && up(i) < 0.0) / 0.6
    );
    println!("of the land inland, bogs {:.1}%", share(&|i| inland(i) && all[i].top == Block::BogMoss) / of_land);
    for (from, to) in [(0.0, 5.0), (5.0, 15.0), (15.0, 30.0), (30.0, 60.0), (60.0, 100.0), (100.0, 400.0)] {
        println!("  {from} to {to} up: {:.1}%", share(&|i| inland(i) && (from..to).contains(&up(i))) / of_land);
    }
    println!("wooded {:.1}%", 100.0 * all.iter().map(|g| g.wooded).sum::<f32>() / all.len() as f32);

    let mut pixels: Vec<[f32; 3]> = (0..all.len())
        .map(|i| {
            let up = up(i);
            if up < 0.0 {
                let deep = (-up / 40.0).min(1.0);
                return [40.0 - 25.0 * deep, 95.0 - 50.0 * deep, 150.0 - 50.0 * deep];
            }
            // Lit from the north west.
            let other = if i > size { all[i - size - 1].height } else { all[i].height };
            let light = (1.0 + (all[i].height - other) * 0.02 * size as f32 / 2000.0).clamp(0.55, 1.5);
            let high = (up / 160.0).min(1.0).sqrt();
            let low = if all[i].top == Block::BogMoss { [120.0, 95.0, 60.0] } else { [70.0, 110.0, 60.0] };
            let top = [225.0, 220.0, 215.0];
            [0, 1, 2].map(|c| ((low[c] + (top[c] - low[c]) * high) * light).min(255.0))
        })
        .collect();
    let started = Instant::now();
    let (mut long, mut most, mut wide) = (0.0, 0, 0.0);
    let scale = size as f32 / AROUND as f32;
    for run in runs_near(seed, 0, 0, AROUND / 2 - 1) {
        let far = run.from.distance(run.to);
        long += far;
        most = most.max(run.flow);
        wide += if run.flow >= 100 { far } else { 0.0 };
        let half = (run.half[0] * scale).max(0.25 + 0.04 * (run.flow as f32).sqrt());
        for step in 0..=(far * scale * 2.0) as usize {
            let p = run.from.lerp(run.to, step as f32 / (far * scale * 2.0).max(1.0)) + AROUND as f32 / 2.0;
            let p = p * scale;
            let reach = half.ceil() as i32;
            for (dx, dz) in (-reach..=reach).flat_map(|x| (-reach..=reach).map(move |z| (x, z))) {
                let q = (p + Vec2::new(dx as f32, dz as f32)).floor();
                let cover = (half + 0.5 - p.distance(q + 0.5)).clamp(0.0, 1.0);
                let (x, z) = (q.x.rem_euclid(size as f32) as usize, q.y.rem_euclid(size as f32) as usize);
                let pixel = &mut pixels[z.min(size - 1) * size + x.min(size - 1)];
                [40.0, 95.0, 170.0].iter().zip(pixel).for_each(|(to, c)| *c += (to - *c) * cover);
            }
        }
    }
    println!("drawing rivers took {:.2} s", started.elapsed().as_secs_f32());
    let gives: u32 = springs.iter().map(|s| s.tier.gives()).sum();
    println!(
        "{} springs give {gives}; rivers are {:.0} km long, {:.1} km of that with 100 or more; the biggest has {most}",
        springs.len(),
        long / 1000.0,
        wide / 1000.0
    );
    write_to(file, size, &pixels);
}

fn write_to(file: &str, size: usize, pixels: &[[f32; 3]]) {
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).expect("a file to write to"));
    write!(out, "P6 {size} {size} 255\n").unwrap();
    pixels.iter().for_each(|p| out.write_all(&p.map(|c| c as u8)).unwrap());
}

fn close_up(file: &str, seed: u32, size: usize, (x, z): (i32, i32), width: i32) {
    let step = width as f32 / size as f32;
    let at = |i: usize| ((i as f32 - size as f32 / 2.0) * step) as i32;
    let row = |row: usize| {
        let of = |column: usize| {
            let (x, z) = (x + at(column), z + at(row));
            let y = ground(seed, x, z);
            if is_wet(seed, x, z) {
                let (level, deep) = (level(seed, x, z), level(seed, x, z) - y);
                let dark = (deep as f32 / 14.0).min(1.0);
                // Each step of a river is a bit lighter or darker.
                let odd = if level > WATER_LEVEL { 30.0 + 25.0 * (level % 2) as f32 } else { 0.0 };
                return [35.0 + odd - 20.0 * dark, 100.0 + odd - 60.0 * dark, 175.0 + odd - 70.0 * dark];
            }
            let light =
                1.0 + (y - ground(seed, x - step.ceil() as i32, z - step.ceil() as i32)) as f32 * 0.09 / step.max(1.0);
            let color = match top(seed, x, z).1 {
                Block::BogMoss => [120.0, 95.0, 60.0],
                Block::Peat | Block::Mud | Block::Clay => [95.0, 80.0, 65.0],
                Block::Stone | Block::Gravel => [150.0, 150.0, 150.0],
                Block::Lichen | Block::SandyLichen | Block::Sand => [170.0, 165.0, 130.0],
                Block::LushGrass | Block::Grass => [95.0, 145.0, 65.0],
                _ => [70.0, 110.0, 60.0],
            };
            let high = ((y - WATER_LEVEL) as f32 / 160.0).clamp(0.0, 1.0) * 60.0;
            color.map(|c: f32| ((c + high) * light.clamp(0.5, 1.6)).min(255.0))
        };
        (0..size).map(of).collect::<Vec<_>>()
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let next = || Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|&i| i < size);
        std::iter::from_fn(next).map(|i| (i, row(i))).collect::<Vec<_>>()
    };
    let mut rows: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(&work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    rows.sort_unstable_by_key(|r| r.0);
    write_to(file, size, &rows.into_iter().flat_map(|r| r.1).collect::<Vec<_>>());
}
