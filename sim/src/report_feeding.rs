//! How much tame animals eat, and how much of it they find themselves, for #1626. It only reports, and takes long:
//! `KINDS=sheep:4,wolf:2 Z=0 STORE=1 cargo test --release -p taiga-sim report_feeding -- --ignored --nocapture`.

use crate::animals::{Animal, Kind};
use crate::ecology::Ecology;
use crate::food::{Batch, Stored};
use crate::plants::{self, Growth};
use crate::populations::Populations;
use crate::regions::Regions;
use crate::regions::kinds::Food;
use crate::snow::Past;
use crate::{Block, Cure, DAY, Input, Item, Meat, Piece, Sim, TICK_RATE};
use glam::{IVec3, Vec3};
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    /// How many days' worth of food each `Life::id` was given.
    static GIVEN: RefCell<BTreeMap<u32, f32>> = const { RefCell::new(BTreeMap::new()) };
}

pub(crate) fn note_given(id: u32, days: f32) {
    GIVEN.with_borrow_mut(|g| *g.entry(id).or_default() += days);
}

fn number(name: &str, or: f64) -> f64 {
    std::env::var(name).map_or(or, |v| v.parse().unwrap())
}

/// The first land without water along x at this z, and how much grass it bears of what's usual along there.
fn land_at(seed: u32, z: i32) -> (i32, f32) {
    let borne = |x: i32| -> Option<f32> {
        let mut sum = 0.0;
        for (dx, dz) in (-4..=4).flat_map(|x| (-4..=4).map(move |z| (x * 12, z * 12))) {
            sum += crate::forage::borne_on_new_land(seed, x + dx, z + dz)?[Food::Grass as usize];
        }
        Some(sum / 81.0)
    };
    let all: Vec<_> = (0..120).filter_map(|i| Some((i * 96, borne(i * 96)?))).collect();
    let mean = all.iter().map(|a| a.1).sum::<f32>() / all.len() as f32;
    // As much as is usual, so not the worst or the best.
    let best = all.iter().take(20).min_by(|a, b| (a.1 - mean).abs().total_cmp(&(b.1 - mean).abs())).unwrap();
    (best.0, best.1 / mean)
}

#[derive(Default)]
struct Sums {
    burned: f32,
    gained: f32,
    lowest: f32,
}

#[test]
#[ignore = "it's a report"]
fn report_feeding() {
    let seed = number("SEED", 1.0) as u32;
    let z = (number("Z", 0.0) * f64::from(crate::torus::AROUND)) as i32;
    let (x, usual) = land_at(seed, z);
    let stores = number("STORE", 1.0) > 0.0;
    let mut sim = Sim::new(seed, number("RADIUS", 5.0) as i32);
    sim.goes_on = true;
    (sim.player.pos.x, sim.player.pos.z) = ((x as f32).into(), (z as f32).into());
    sim.time = number("FROM", 0.4) * DAY;
    sim.world.time = sim.time;
    sim.populations = Populations::new(sim.world.land.clone());
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    sim.animals.ecology = Ecology::on(sim.world.land.clone());
    sim.animals.all.clear();
    for _ in 0..3 {
        sim.stream();
        while !sim.world.is_settled() {
            sim.stream();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let ground = sim.world.ground(x, z).expect("it's loaded");
    let home = IVec3::new(x, ground + 1, z);
    sim.player.pos = crate::paths::center(home);
    println!("at {x} {ground} {z}, grass is {usual:.2} of usual there, stores {stores}");
    // A roof on posts, over two crates.
    for (dx, dz) in (-3i32..=3).flat_map(|x| (-3i32..=3).map(move |z| (x, z))) {
        for y in -3..5 {
            let is_post = dx.abs() == 3 && dz.abs() == 3 && y < 3;
            let is_post = is_post || number("PEN", 0.0) > 0.0 && (dx.abs() == 3 || dz.abs() == 3) && y < 3;
            let block = if y < 0 || y == 3 || is_post { Block::Planks } else { Block::Air };
            sim.world.set(home + IVec3::new(dx, y, dz), block);
        }
    }
    let crates =
        [(IVec3::new(2, 0, 0), Item::Fiber), (IVec3::new(-2, 0, 0), Item::Meat(Meat::Game(Piece::Medium), Cure::Raw))];
    let fill = |sim: &mut Sim| {
        for (at, item) in crates.iter().filter(|_| stores) {
            let mut stored = Stored::new(*item);
            stored.pile.add(Batch { rot: 0.0, count: 3000 });
            if sim.world.at(home + at) != Some(Block::Crate) {
                sim.world.set(home + at, Block::Crate);
            }
            sim.crates.insert(home + at, stored);
        }
    };
    fill(&mut sim);
    let kinds = std::env::var("KINDS").unwrap_or("sheep:4,wolf:2".into());
    let mut ids: BTreeMap<u32, Kind> = BTreeMap::new();
    for part in kinds.split(',') {
        let (name, count) = part.split_once(':').unwrap();
        let kind = Kind::ALL.into_iter().find(|k| k.name() == name).expect(name);
        for i in 0..count.parse::<i32>().unwrap() {
            let mut a = Animal::at(kind, crate::paths::center(home + IVec3::new(i % 3 - 1, 0, 2)));
            (a.life.tame, a.food) = (true, 0.9);
            let id = sim.animals.ecology.name(&mut a.life);
            ids.insert(id, kind);
            sim.animals.all.push(a);
        }
    }
    sim.keep_loaded();
    let days = number("DAYS", 24.0);
    let mut sums: BTreeMap<u32, Sums> = ids.keys().map(|id| (*id, Sums { lowest: 1.0, ..Sums::default() })).collect();
    let mut food: BTreeMap<u32, f32> = BTreeMap::new();
    let started = std::time::Instant::now();
    for second in 0..(days * DAY) as u32 {
        for _ in 0..TICK_RATE as u32 {
            (sim.vitals, sim.death) = (Default::default(), None);
            sim.tick(&Input::default());
            for a in sim.animals.all.iter().filter(|a| ids.contains_key(&a.life.id)) {
                let endures = a.kind.species().endures;
                let sum = sums.get_mut(&a.life.id).unwrap();
                let by = (a.food - food.insert(a.life.id, a.food).unwrap_or(a.food)) * endures;
                if by > 0.0 {
                    sum.gained += by
                } else {
                    sum.burned -= by
                }
                sum.lowest = sum.lowest.min(a.food);
                if a.is_dead() && a.dead_for < 0.02 {
                    println!("DIED day {:.2} {:?} food {:.2} feels {:.0}", sim.time / DAY, a.kind, a.food, a.feels);
                }
            }
        }
        // Nothing hunts them, and they don't get lost: this is about food.
        sim.animals.all.retain(|a| a.life.tame || !matches!(a.kind, Kind::Wolf | Kind::Bear | Kind::Eagle | Kind::Owl));
        for a in sim.animals.all.iter_mut().filter(|a| a.food > 0.0 && ids.contains_key(&a.life.id)) {
            a.health = a.life.health(a.kind);
        }
        if second % 60 == 0 {
            fill(&mut sim);
            // As a keeper would: snow off the floor, and a way in, down to the ground.
            if number("SHOVEL", 0.0) > 0.0 {
                let far = 8;
                for (dx, dz) in (-far..=far).flat_map(|x| (-far..=far).map(move |z| (x, z))) {
                    for y in 0..14 {
                        let p = home + IVec3::new(dx, y, dz);
                        if sim.world.at(p).is_some_and(|b| b.is_snow()) {
                            sim.world.set(p, Block::Air);
                        }
                    }
                }
            }
        }
        if (second + 1) % DAY as u32 == 0 {
            for kind in ids.values().copied().collect::<std::collections::HashSet<_>>() {
                let its: Vec<u32> = ids.iter().filter(|i| *i.1 == kind).map(|i| *i.0).collect();
                let all: Vec<&Animal> =
                    sim.animals.all.iter().filter(|a| its.contains(&a.life.id) && !a.is_dead()).collect();
                let n = its.len() as f32;
                let given: f32 = GIVEN.with_borrow_mut(|g| its.iter().filter_map(|id| g.remove(id)).sum());
                let of = |f: fn(&Sums) -> f32| its.iter().map(|id| f(&sums[id])).sum::<f32>() / n;
                println!(
                    "DAY {:.1} {} alive {} burned {:.2} found {:.2} given {:.2} food {:.2} lowest {:.2} far {:.0} out {:.0} snow {}",
                    sim.time / DAY,
                    kind.name(),
                    all.len(),
                    of(|s| s.burned),
                    of(|s| s.gained) - given / n,
                    given / n,
                    all.iter().map(|a| a.food).sum::<f32>() / all.len().max(1) as f32,
                    its.iter().map(|id| sums[id].lowest).fold(1.0, f32::min),
                    all.iter().map(|a| a.pos.distance(crate::paths::center(home))).fold(0.0, f32::max),
                    sim.weather().outdoors(sim.player.pos),
                    sim.world.buried(home + IVec3::X * 8),
                );
            }
            let tops: Vec<_> = (-12..=12)
                .map(|dx| {
                    let up = (0..14).rev().find(|y| {
                        sim.world.at(home + IVec3::new(dx, *y, 0)).is_some_and(|b| b.is_snow() || b.is_solid())
                    });
                    up.map_or(".".into(), |y| {
                        format!(
                            "{y}{}",
                            if sim.world.at(home + IVec3::new(dx, y, 0)).unwrap().is_snow() { "s" } else { "" }
                        )
                    })
                })
                .collect();
            println!("TOPS {}", tops.join(" "));
            for a in sim.animals.all.iter().filter(|a| ids.contains_key(&a.life.id) && !a.is_dead()) {
                let d = a.pos - crate::paths::center(home);
                println!(
                    "WHERE {} food {:.2} at {:.0} {:.0} {:.0} asleep {} store {:?} doing nothing {} in snow {}",
                    a.kind.name(),
                    a.food,
                    d.x,
                    d.y,
                    d.z,
                    a.asleep,
                    a.store.map(|s| s - home),
                    a.finds_nothing,
                    sim.world.is_in_loose_snow(a.middle())
                );
            }
            println!(
                "TIME {:.2} ms/tick",
                started.elapsed().as_secs_f64() * 1000.0 / f64::from((second + 1) * TICK_RATE as u32)
            );
            sums.values_mut().for_each(|s| *s = Sums { lowest: 1.0, ..Sums::default() });
            if sim.animals.all.iter().all(|a| !ids.contains_key(&a.life.id) || a.is_dead()) {
                return;
            }
        }
    }
}

/// What each eats in a day where it's warm and in the cold, and how many crops ripen in a row in a year.
#[test]
#[ignore = "it's a report"]
fn report_needs() {
    for kind in Kind::ALL.into_iter().filter(|k| k.is_tamable()) {
        let hay = 1.0 / (kind.filled_by_piece(kind.fodder().feeds()) * kind.species().endures);
        let cold = [6.0, -10.0, -20.0, -30.0].map(|t| hay * kind.burns(t));
        println!(
            "{} pieces a day at 6, -10, -20, -30: {cold:.1?}, lives {} days, lives {} years",
            kind.name(),
            kind.species().endures,
            kind.species().lives
        );
    }
    let seed = number("SEED", 1.0) as u32;
    for part in [-0.12f32, -0.06, 0.0, 0.03, 0.06, 0.09, 0.12, 0.18, 0.25] {
        let p = Vec3::new(0.0, 66.0, part * crate::torus::AROUND as f32);
        let past = Past::new(seed, 3.0 * crate::climate::YEAR);
        let ground = past.ground(p, false);
        let (soils, step) = ground.topmost();
        let mean = |from: f64, to: f64| {
            let its: Vec<f32> = past
                .temperatures(p)
                .enumerate()
                .filter(|(i, _)| {
                    let day = *i as f64 * f64::from(step) / DAY;
                    day >= from && day < to
                })
                .map(|t| t.1)
                .collect();
            its.iter().sum::<f32>() / its.len() as f32
        };
        let mut out = format!("lat {part:+.2}: winter {:.0}°, rest {:.0}°;", mean(9.0, 19.33), mean(0.0, 9.0));
        for (name, fit, days) in [("dirt", 0.5, 2.0), ("dark", 1.0, 2.0), ("dark+bone", 1.0, 2.0 / plants::FERTILIZED)]
        {
            let needs = plants::Needs { days, ..plants::BARLEY };
            // From spring on, for a year.
            let start = (19.33 * DAY / f64::from(step)) as usize;
            let (mut growth, mut ripe, mut frozen) = (Growth::default(), 0, false);
            let mut killed = 0;
            for i in 0..soils.len() {
                let soil = soils[(start + i) % soils.len()];
                frozen = plants::is_soil_frozen(soil, frozen);
                if growth.is_dead() {
                    killed += 1;
                    growth = Growth::default();
                }
                if frozen && growth.grown == 0.0 {
                    continue;
                }
                growth.pass(&needs, (soil, frozen), Some(1.0), fit, step);
                if growth.grown >= 1.0 {
                    (ripe, growth) = (ripe + 1, Growth::default());
                }
            }
            out += &format!(" {name} {ripe} harvests ({killed} frozen);");
        }
        println!("{out}");
    }
}
