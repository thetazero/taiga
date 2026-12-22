//! Reports for the audit of how animals and food are counted (#951). None of them checks anything: they print numbers.
//! `cargo test --release -p taiga-sim --lib watching_accounts::NAME -- --ignored --nocapture`

use super::*;
use crate::Input;
use crate::chunk::all_columns;
use crate::ways::Ways;
use std::collections::BTreeMap;

fn env(name: &str, or: f64) -> f64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

fn kinds() -> impl Iterator<Item = Kind> {
    Kind::ALL.into_iter().filter(|k| is_number(*k))
}

fn go(sim: &mut Sim, x: f32) {
    sim.player.pos.x = x.into();
    let crowd = sim.whereabouts();
    sim.world.forage.shares = sim.populations.shares(&crowd, sim.world.load_radius());
    for _ in 0..3 {
        sim.stream();
        while !sim.world.is_settled() {
            sim.stream();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    sim.tick_numbers();
}

/// As numbers, and real: with eggs, those that wait, and those that fly in or off. The young count for less, as in `Head`.
fn count(sim: &Sim, kind: Kind) -> (f64, f64) {
    let numbers = sim.populations.regions().unwrap().count_all(number(kind).unwrap());
    let flying = sim.animals.flocks.iter().filter(|f| f.lives_here || f.goal.is_some()).flat_map(|f| &f.geese);
    let real = sim.animals.all.iter().chain(flying).filter(|a| a.kind == kind && is_wild(a));
    let real: f64 = real.map(|a| f64::from(a.counts())).sum();
    let eggs = sim.animals.ecology.nests.iter().filter(|n| n.kind == kind).map(|n| n.birds()).sum::<usize>();
    let waiting = sim.populations.waiting.iter().filter(|h| h.kind == kind).map(|h| f64::from(h.grown)).sum::<f64>();
    (numbers, real + eggs as f64 + waiting)
}

fn all(sim: &Sim) -> Vec<(Kind, f64, f64)> {
    kinds().map(|k| (k, count(sim, k).0, count(sim, k).1)).collect()
}

/// How much there is of each food in the whole world, in kcal, and of how much there can be.
fn food(saved: &SavedNumbers) -> Vec<(String, f64, f64)> {
    let sum = |i: usize| {
        let of = |shares: &[f32], full: &[f32]| {
            let (share, full) = (shares.get(i).copied().unwrap_or(0.0), full.get(i).copied().unwrap_or(0.0));
            (f64::from(share) * f64::from(full), f64::from(full))
        };
        saved.regions.iter().fold((0.0, 0.0), |(has, full), r| {
            let (a, b) = (of(&r.food, &r.full), of(&r.loaded, &r.loaded_full));
            (has + a.0 + b.0, full + a.1 + b.1)
        })
    };
    saved.foods.iter().enumerate().map(|(i, name)| (name.to_string(), sum(i).0, sum(i).1)).collect()
}

/// A world is saved and loaded, `TIMES` in a row, as the game does it: chunks that were generated are looked at. Before
/// that, the player was at `PLACES` places, 600 blocks apart.
#[test]
#[ignore = "it's a report"]
fn reload() {
    let seed = env("SEED", 1.0) as u32;
    let radius = env("RADIUS", 6.0) as i32;
    let mut sim = Sim::new(seed, radius);
    sim.time = env("FROM", 20.5) * DAY;
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    let x = sim.player.pos.x.raw();
    for i in (0..env("PLACES", 1.0) as i32).rev() {
        go(&mut sim, x + i as f32 * 600.0);
    }
    let mut last = all(&sim);
    let first = last.clone();
    let saved = sim.save();
    let mut meals = food(saved.state.numbers.as_ref().unwrap());
    println!("{} regions", saved.state.numbers.as_ref().unwrap().regions.len());
    for time in 0..env("TIMES", 1.0) as u32 {
        let save = sim.save();
        sim = Sim::load(&save, radius).unwrap();
        let (land, seen) = (sim.world.land.clone(), Seen::of(&sim.world.chunks));
        let regions = Regions::on(&land, &Regions::unsaved(land.seed), |ways| {
            if env("LOOKS", 1.0) > 0.0 {
                seen.change(ways)
            }
        });
        sim.populations.set(regions, &sim.world.chunks);
        let now = all(&sim);
        let numbers = sim.populations.regions().unwrap().saved();
        println!("load {time}: {} regions", numbers.regions.len());
        for ((kind, a, b), (_, c, d)) in last.iter().zip(&now) {
            let more = c + d - a - b;
            if more.abs() > 0.5 {
                println!(
                    "  {:12} {:>10.1} -> {:>10.1}  {more:>+9.1}  real {b:.0} -> {d:.0}",
                    kind.name(),
                    a + b,
                    c + d
                );
            }
        }
        let next = food(&numbers);
        for ((name, a, x), (_, b, y)) in meals.iter().zip(&next) {
            if (a - b).abs() > 1e-4 * x || (x - y).abs() > 1e-4 * x {
                println!("  {name:18} {:.3} of {:.3} Mkcal -> {:.3} of {:.3}", a / 1e6, x / 1e6, b / 1e6, y / 1e6);
            }
        }
        (last, meals) = (now, next);
    }
    for ((kind, a, b), (_, c, d)) in first.iter().zip(&last) {
        println!("total {:12} {:>10.1} {:>+9.2}", kind.name(), a + b, c + d - a - b);
    }
}

/// The land near the start changes between saving and loading in some ways. What was in its square before, and is now.
#[test]
#[ignore = "it's a report"]
fn changed_land() {
    let seed = env("SEED", 1.0) as u32;
    let land = crate::Land::new(seed);
    let file = Regions::unsaved(seed);
    let new = Regions::new(&land);
    let mut saved = new.saved();
    let few = ["hare", "rat", "wolf", "perch", "salmon"];
    // Few are left, as after some hunger. What a new world has instead is easy to tell from that.
    saved.regions.iter_mut().for_each(|r| {
        r.animals.iter_mut().for_each(|n| *n *= 0.5);
        r.food.iter_mut().for_each(|n| *n *= 0.5);
    });
    // The biggest region in the square of the start, by its first chunk.
    let pos = |i: i32| ChunkPos { x: i % crate::ways::CHUNKS, z: i / crate::ways::CHUNKS };
    const SIDE: i32 = crate::regions::SIDE;
    let here = saved.regions.iter().filter(|r| !r.swims).map(|r| (r.chunk as i32, pos(r.chunk as i32), r));
    let here =
        here.filter(|(_, p, _)| p.x / SIDE == 0 && p.z / SIDE == 0).max_by(|a, b| a.2.full[0].total_cmp(&b.2.full[0]));
    let (_, at, _) = here.expect("there's land");
    println!("first chunk {} {}", at.x, at.z);
    let square = |p: ChunkPos| (p.x / SIDE, p.z / SIDE);
    let in_square = |s: &SavedNumbers, name: &str| {
        let k = s.kinds.iter().position(|k| k == name).unwrap();
        let some = s.regions.iter().filter(|r| {
            square(pos((r.chunk % (crate::ways::CHUNKS * crate::ways::CHUNKS) as u32) as i32)) == square(at)
        });
        some.map(|r| f64::from(r.animals[k])).sum::<f64>()
    };
    let show = |what: &str, s: &SavedNumbers| {
        let counts = few.map(|name| format!("{name} {:.1}", in_square(s, name)));
        println!("{what:44} {}", counts.join(", "));
    };
    show("saved", &saved);
    type Change = Box<dyn Fn(&mut Ways)>;
    let mid = at.z / SIDE * SIDE + 10;
    let left = at.x / SIDE * SIDE;
    let changes: Vec<(&str, Change)> = vec![
        ("nothing changed", Box::new(|_| ())),
        ("its first chunk is water now", Box::new(move |w| w.set(at, false, true))),
        (
            "a moat a chunk wide cuts it in two",
            Box::new(move |w| (left..left + SIDE).for_each(|x| w.set(ChunkPos { x, z: mid }, false, true))),
        ),
        ("a pond was dug in one chunk", Box::new(move |w| w.set(ChunkPos { x: at.x + 3, z: at.z + 3 }, true, true))),
    ];
    for (what, change) in changes {
        let mut again = Regions::on(&land, &file, |ways| change(ways));
        again.restore(&saved);
        show(what, &again.saved());
        // The same change to a world that isn't loaded anew.
        let mut other = new.clone();
        other.restore(&saved);
        let mut ways = other.ways.clone();
        change(&mut ways);
        other.change(ways);
        show("   by `Regions::change`", &other.saved());
    }
}

/// How many bushes on loaded land bear berries, and how much grass there is, next to the numbers, as the player goes away
/// and comes back `TIMES` times, or stays for as long with `STAYS=1`.
#[test]
#[ignore = "it's a report"]
fn plants_and_numbers() {
    let mut sim = Sim::new(env("SEED", 1.0) as u32, env("RADIUS", 6.0) as i32);
    sim.goes_on = true;
    sim.time = env("FROM", 20.4) * DAY;
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    let x = sim.player.pos.x.raw();
    go(&mut sim, x);
    let middle = chunk_of(sim.player.pos.xz());
    // As the bushes are, whatever ate them.
    let show = |sim: &Sim, what: &str| {
        let mut bushes = (0, 0);
        let mut plants = BTreeMap::<&str, usize>::new();
        let mut left = (0.0, 0.0, 0);
        for pos in middle.within(env("RADIUS", 6.0) as i32 - 1) {
            let Some(chunk) = sim.world.chunk(pos) else { continue };
            let before = bushes.0;
            for (x, z) in all_columns() {
                for b in chunk.under_sky(x, z) {
                    if b.is_bush() {
                        bushes = (bushes.0 + 1, bushes.1 + usize::from(b.is_ripe_bush()));
                    } else if b.is_tall_grass() {
                        *plants.entry("grass").or_default() += 1;
                    } else if *b == crate::Block::Shrub {
                        *plants.entry("shrubs").or_default() += 1;
                    }
                }
            }
            let regions = sim.populations.regions().unwrap();
            if let (Some(berries), Some(grass)) = (regions.left(pos, Food::Berries), regions.left(pos, Food::Grass)) {
                left = (left.0 + berries * (bushes.0 - before) as f32, left.1 + grass, left.2 + 1);
            }
        }
        let n = left.2.max(1) as f32;
        println!(
            "{:>6.3} {what:8} bushes {:>4}, ripe {:>4.0}% (numbers {:>4.0}%), {plants:?} (numbers {:>4.0}%)",
            sim.time / DAY,
            bushes.0,
            100.0 * bushes.1 as f32 / bushes.0.max(1) as f32,
            100.0 * left.0 / bushes.0.max(1) as f32,
            100.0 * left.1 / n
        );
    };
    let live = |sim: &mut Sim, seconds: f32| {
        for _ in 0..(seconds * crate::TICK_RATE as f32) as u32 {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
        }
    };
    live(&mut sim, 35.0);
    show(&sim, "start");
    for _ in 0..env("TIMES", 6.0) as u32 {
        let away = if env("STAYS", 0.0) > 0.0 { 0.0 } else { 400.0 };
        go(&mut sim, x + away);
        live(&mut sim, env("SECONDS", 31.0) as f32);
        go(&mut sim, x);
        live(&mut sim, 5.0);
        show(&sim, "back");
    }
}

/// How much more or less what one catches gives it than the same prey gives to numbers.
#[test]
#[ignore = "it's a report"]
fn meals() {
    println!("hunter,prey,kcal");
    let grown = crate::young::Life::default();
    for hunter in kinds() {
        for prey in Kind::ALL.into_iter().filter(|p| p.is_hunted_by(hunter) && is_number(*p)) {
            let feeds = prey.worth(&grown, 0.8);
            println!("{},{},{:.1}", hunter.name(), prey.name(), kcal(hunter, feeds));
        }
    }
}

/// Who waits for room on loaded land, and for how long, over `DAYS`. They're neither numbers nor real.
#[test]
#[ignore = "it's a report"]
fn waiting() {
    let mut sim = Sim::new(env("SEED", 1.0) as u32, env("RADIUS", 10.0) as i32);
    sim.goes_on = true;
    sim.time = env("FROM", 20.4) * DAY;
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    let x = sim.player.pos.x.raw();
    go(&mut sim, x);
    let show = |sim: &Sim| {
        let mut all = BTreeMap::<&str, usize>::new();
        sim.populations.waiting.iter().for_each(|h| *all.entry(h.kind.name()).or_default() += 1);
        let real = sim.animals.all.iter().filter(|a| is_wild(a)).count();
        println!("{:.2} real {real}, waiting {} {all:?}", sim.time / DAY, sim.populations.waiting.len());
    };
    show(&sim);
    for _ in 0..(env("DAYS", 2.0) * 4.0) as u32 {
        sim.live_alone(0.25);
        show(&sim);
    }
}

/// How fed the real ones are before the player goes 2 km off, and once they're back, if all were starving or fat.
#[test]
#[ignore = "it's a report"]
fn hunger_is_forgotten() {
    for food in [0.1, 1.0] {
        let mut sim = Sim::new(env("SEED", 1.0) as u32, env("RADIUS", 8.0) as i32);
        sim.time = env("FROM", 2.4) * DAY;
        sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
        let x = sim.player.pos.x.raw();
        go(&mut sim, x);
        sim.animals.all.iter_mut().filter(|a| is_wild(a)).for_each(|a| a.food = food);
        let show = |sim: &Sim, what: &str| {
            let all: Vec<_> = sim.animals.all.iter().filter(|a| is_wild(a)).collect();
            let sum = all.iter().map(|a| a.food).sum::<f32>();
            let kcal = all
                .iter()
                .map(|a| kcal(a.kind, a.food * a.kind.species().needs * a.kind.species().endures))
                .sum::<f32>();
            println!("{what:8} {} real, fed {:.2}, {kcal:.0} kcal in them", all.len(), sum / all.len() as f32);
        };
        show(&sim, "before");
        go(&mut sim, x + 2000.0);
        go(&mut sim, x);
        show(&sim, "back");
    }
}
