//! Whether generated rivers stay in their beds: how much land that was made dry gets wet, though nobody touched it.
//!
//! `floods WORLDS MINUTES THREADS`. `DAM=1` dams each river, to see that floods are found. `AT=SEED,X,Z` only looks there, and
//! `LOADED` is how many chunks around that are loaded.

use glam::IVec3;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use taiga_sim::generate::{WATER_LEVEL, is_wet, level};
use taiga_sim::rivers::places;
use taiga_sim::{Block, DAY, Input, Sim, TICK_RATE};

static LOADED: std::sync::LazyLock<i32> =
    std::sync::LazyLock::new(|| std::env::var("LOADED").map_or(16, |v| v.parse().unwrap()));
/// How far from its bed water is a flood, in blocks: beds are ragged.
const BESIDE: i32 = 2;

struct Spot {
    seed: u32,
    kind: &'static str,
    at: (i32, i32),
    day: f64,
}

/// Dry columns that are wet now, those of them that aren't right by where water was made, and how many are wet at all.
fn count(sim: &Sim, seed: u32) -> (usize, HashSet<(i32, i32)>, usize, usize) {
    let all: Vec<_> = sim.world.surfaces().map(|s| (s.x, s.z)).collect();
    let dry: Vec<_> = all.iter().copied().filter(|&(x, z)| !is_wet(seed, x, z)).collect();
    let far =
        |&(x, z): &(i32, i32)| !(-BESIDE..=BESIDE).any(|dx| (-BESIDE..=BESIDE).any(|dz| is_wet(seed, x + dx, z + dz)));
    let risen = sim.world.surfaces().filter(|s| is_wet(seed, s.x, s.z) && s.y > level(seed, s.x, s.z)).count();
    (dry.len(), dry.iter().copied().filter(far).collect(), risen, all.len())
}

fn look(spot: &Spot, minutes: u32) -> String {
    let &Spot { seed, kind, at, day } = spot;
    let mut sim = Sim::new(seed, *LOADED);
    sim.world.waits = true;
    sim.time = day * DAY;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim.player.pos = sim.world.prepare(at.0, at.1);
    let pos = sim.player.pos;
    let tick = |sim: &mut Sim| {
        (sim.vitals.warmth, sim.vitals.food, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.player.pos = pos;
        sim.tick(&Input::default());
    };
    while !sim.world.is_settled() {
        tick(&mut sim);
    }
    if std::env::var("DAM").is_ok() {
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (at.0 + x, at.1 + z))) {
            if is_wet(seed, x, z) {
                let y = level(seed, x, z);
                (y - 4..=y + 1).for_each(|y| sim.world.set(IVec3::new(x, y, z), Block::Stone));
            }
        }
    }
    let mut line = format!("{seed:4} {kind:7} {:6} {:6} day {day:5.1} |", at.0, at.1);
    let mut last = HashSet::new();
    for minute in 0..=minutes {
        if [0, 1, 3, 10, 20, 30, 60].contains(&minute) {
            let (dry, far, risen, all) = count(&sim, seed);
            line += &format!(" {minute}m {dry}/{}/{risen}/{all}", far.len());
            last = far;
        }
        if minute < minutes {
            (0..60 * TICK_RATE as u32).for_each(|_| tick(&mut sim));
        }
    }
    let mut last: Vec<_> = last.into_iter().collect();
    last.sort_unstable();
    line + &format!(" at {:?}", last.iter().step_by((last.len() / 3).max(1)).take(3).collect::<Vec<_>>())
}

fn main() {
    let args: Vec<u32> = std::env::args().skip(1).map(|a| a.parse().expect("floods SEEDS MINUTES THREADS")).collect();
    let &[seeds, minutes, threads] = &args[..] else { panic!("floods SEEDS MINUTES THREADS") };
    let mut spots = Vec::new();
    for seed in 1..=seeds {
        let places = places(seed, 0, 0);
        let mut mouths = places.mouths.clone();
        mouths.sort_by_key(|m| std::cmp::Reverse(m.1));
        // Where it's still higher than the lake, as that's where its water moves.
        let up = |(x, z): (i32, i32)| {
            let mut around: Vec<_> = (-150..150).flat_map(|a| (-150..150).map(move |b| (a, b))).collect();
            around.sort_by_key(|(a, b)| a * a + b * b);
            let mut around = around.into_iter().map(|(a, b)| (x + a, z + b));
            around.find(|&(x, z)| is_wet(seed, x, z) && level(seed, x, z) > WATER_LEVEL + 1)
        };
        let mut found: Vec<(&'static str, (i32, i32))> = Vec::new();
        found.extend(mouths.first().and_then(|m| up(m.0)).map(|p| ("biggest", p)));
        found.extend(mouths.get(mouths.len() / 3).and_then(|m| up(m.0)).map(|p| ("middle", p)));
        found.extend(places.springs.get(5).map(|s| ("spring", (s.x, s.z))));
        found.extend(places.ponds.get(3).map(|&p| ("pond", p)));
        for (kind, at) in found {
            // In summer, and in the middle of winter.
            spots.extend([1.5, WINTER].map(|day| Spot { seed, kind, at, day }));
        }
    }
    if let Ok(at) = std::env::var("AT") {
        let at: Vec<i32> = at.split(',').map(|v| v.parse().expect("SEED,X,Z")).collect();
        spots = [1.5, WINTER].map(|day| Spot { seed: at[0] as u32, kind: "here", at: (at[1], at[2]), day }).into();
    }
    println!("dry columns that got wet / not beside a bed / higher than made / all wet ones");
    let (next, out) = (AtomicUsize::new(0), Mutex::new(()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(spot) = spots.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let line = look(spot, minutes);
                    let _one = out.lock().unwrap();
                    println!("{line}");
                }
            });
        }
    });
}

const WINTER: f64 = 12.0;
