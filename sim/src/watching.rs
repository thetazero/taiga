//! What wild animals do all day in a real world, kind by kind: how they spend it, where they are, how well fed they are,
//! and what they die of. It only reports, and takes a while:
//! `FROM=1 DAYS=1 cargo test --release report_what_animals_do -- --ignored --nocapture`.

use crate::animals::{Animal, Kind};
use crate::hash::HashMap;
use crate::regions::Regions;
use crate::{DAY, Input, Point, Sim, TICK_RATE};
use std::collections::BTreeMap;

/// How many seconds one that's awake may stay within `STUCK` blocks before it counts as staying put.
const LONG: u32 = 120;
const STUCK: f32 = 1.5;

#[derive(Default)]
struct Watched {
    /// In seconds.
    all: f64,
    does: BTreeMap<&'static str, f64>,
    food: f64,
    died: BTreeMap<&'static str, u32>,
    /// How far it went, in blocks.
    went: f64,
    meals: u32,
    /// Where some were that stayed put, for looking at them.
    put: Vec<String>,
}

struct Known {
    kind: Kind,
    pos: Point,
    /// Where it was when it last went anywhere, and how many seconds ago that was.
    stayed: (Point, u32),
    food: f32,
}

/// What's in the cells around it, from its feet up, each with how high it's stood on: north is up, and it's in the middle.
fn around(sim: &Sim, a: &Animal) -> String {
    let p = (a.pos + glam::Vec3::Y * 0.01).floor().as_ivec3();
    let cell = |p: glam::IVec3| {
        let name = sim.world.at(p).map_or("-".into(), |b| format!("{b:?}"));
        format!("{name} {:.2}", sim.world.standing_height(p.x, p.y, p.z))
    };
    let row = |y: i32, z: i32| {
        let cells: Vec<_> = (-1..=1).map(|x| format!("{:>18}", cell(p + glam::IVec3::new(x, y, z)))).collect();
        format!("        y{:+} {}", y, cells.concat())
    };
    let rows: Vec<_> = (-1..=2).rev().flat_map(|y| (-1..=1).map(move |z| (y, z))).map(|(y, z)| row(y, z)).collect();
    rows.join("\n")
}

/// What it died of.
fn died_of(sim: &Sim, a: &Animal) -> &'static str {
    match a {
        _ if a.eaten => "eaten",
        _ if a.food <= 0.0 => "starved",
        _ if a.life.is_over(a.kind) => "of age",
        _ if sim.feels(a.middle()) < a.kind.species().stands => "froze",
        _ if a.kind.swims() && !sim.world.is_in_water(a.middle()) => "on land",
        _ if a.since_hit < 30.0 => "killed",
        _ => "?",
    }
}

/// What can be said of it right now.
fn does(sim: &Sim, a: &Animal, stayed: u32) -> Vec<&'static str> {
    let wet = sim.world.is_in_water(a.middle());
    let inside = !a.body().touched(&sim.world).is_empty();
    let all = [
        (a.asleep, "asleep"),
        (a.asleep && a.home.is_some(), "in burrow"),
        (a.fear > 0.0, "scared"),
        (a.airborne > 0.5, "in the air"),
        (wet, "in water"),
        (inside && !a.kind.swims(), "INSIDE"),
        (a.finds_nothing && !a.asleep, "finds no food"),
        (a.blocked && !a.asleep, "blocked"),
        (stayed > LONG && !a.asleep && !a.hibernating, "stays put"),
        (a.foe.is_some(), "angry"),
        (a.bound.is_some(), "moving on"),
        (sim.feels(a.middle()) < a.kind.species().stands, "too cold"),
        (a.food < 0.25, "hungry"),
        (a.is_young(), "young"),
    ];
    all.into_iter().filter(|a| a.0).map(|a| a.1).collect()
}

#[test]
#[ignore = "it's a report"]
fn report_what_animals_do() {
    let env = |name: &str, or: f64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let mut sim = Sim::new(env("SEED", 1.0) as u32, env("RADIUS", 10.0) as i32);
    sim.time = env("FROM", 0.3) * DAY;
    sim.world.time = sim.time;
    (sim.player.pos.x, sim.player.pos.z) = ((env("X", 0.0) as f32).into(), (env("Z", 0.0) as f32).into());
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    let settle = |sim: &mut Sim| {
        for _ in 0..3 {
            sim.stream();
            while !sim.world.is_settled() {
                sim.stream();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    };
    settle(&mut sim);
    let p = sim.player.pos;
    let ground = sim.world.place_to_stand(p).unwrap_or(p);
    sim.player.pos = ground;
    let mut known: HashMap<u32, Known> = HashMap::default();
    let mut kinds: Vec<Watched> = Kind::ALL.iter().map(|_| Watched::default()).collect();
    let of = |kind: Kind| Kind::ALL.iter().position(|k| *k == kind).unwrap();
    let seconds = (env("DAYS", 1.0) * DAY) as u32;
    let mut traced = Vec::new();
    for second in 0..seconds {
        for tick in 0..TICK_RATE as u32 {
            for a in sim.animals.all.iter().filter(|a| traced.contains(&a.tag()) && tick % 3 == 0) {
                let p = a.pos.raw();
                println!(
                    "      #{} {:.2} {:.2} {:.2} v {:.2} {:.2} {:.2} ground {} blocked {} hops {} dug {:?} looked {:?} {:?}",
                    a.tag(),
                    p.x,
                    p.y,
                    p.z,
                    a.velocity.x,
                    a.velocity.y,
                    a.velocity.z,
                    a.on_ground,
                    a.blocked,
                    a.hops,
                    a.dug_at.map(|at| sim.ticks.wrapping_sub(at)),
                    a.looked[crate::paths::Aim::Meal as usize].saturating_sub(sim.ticks),
                    a.route.as_ref().map(|r| (r.aim, r.arrives, r.next(), r.end())),
                );
            }
            sim.vitals = Default::default();
            sim.death = None;
            sim.tick(&Input::default());
        }
        let mut now: HashMap<u32, Known> = HashMap::default();
        traced.clear();
        for a in sim.animals.all.iter().filter(|a| !a.life.tame) {
            let w = &mut kinds[of(a.kind)];
            let before = known.remove(&a.tag());
            if a.is_dead() {
                if before.is_some() {
                    *w.died.entry(died_of(&sim, a)).or_default() += 1;
                }
                continue;
            }
            let mut stayed = (a.pos, 0);
            if let Some(b) = &before {
                w.went += f64::from(b.pos.distance(a.pos));
                w.meals += u32::from(a.food > b.food + 0.02);
                if b.stayed.0.distance(a.pos) < STUCK && !a.asleep && a.food <= b.food {
                    stayed = (b.stayed.0, b.stayed.1 + 1);
                }
            }
            w.all += 1.0;
            w.food += f64::from(a.food);
            for what in does(&sim, a, stayed.1) {
                *w.does.entry(what).or_default() += 1.0;
            }
            if stayed.1 == LONG + 1 && w.put.len() < 12 && !(a.dug_at.is_some_and(|at| at + 90 > sim.ticks)) {
                let p = a.pos.raw();
                if std::env::var("CELLS").is_ok() {
                    println!(
                        "  trace #{} {} {:?} inside {:?}\n{}",
                        a.tag(),
                        a.kind.name(),
                        a.size(),
                        a.body().touched(&sim.world),
                        around(&sim, a)
                    );
                    traced.push(a.tag());
                }
                w.put.push(format!(
                    "{}day {:.2} at {:.1} {:.1} {:.1}{}: meal {:?} food {:.2} fear {:.1} {:?} on {:?} in {:?} route {:?}",
                    if std::env::var("CELLS").is_ok() { format!("\n{}\n    ", around(&sim, a)) } else { String::new() },
                    sim.time / DAY,
                    p.x,
                    p.y,
                    p.z,
                    if a.gets_about(&sim.world) { "" } else { ", which it can't leave" },
                    a.meal.map(|(q, bark)| (
                        q,
                        bark,
                        sim.world.at(q),
                        sim.world.snow_hiding(q),
                        sim.world.at(q + glam::IVec3::Y)
                    )),
                    a.food,
                    a.fear,
                    does(&sim, a, 0),
                    sim.world.at((a.pos + glam::Vec3::NEG_Y * 0.1).floor().as_ivec3()),
                    sim.world.at((a.pos + glam::Vec3::Y * 0.1).floor().as_ivec3()),
                    a.route.as_ref().map(|r| (r.aim, r.arrives, r.next())),
                ));
            }
            now.insert(a.tag(), Known { kind: a.kind, pos: a.pos, stayed, food: a.food });
        }
        for gone in known.values() {
            *kinds[of(gone.kind)].died.entry("(left)").or_default() += 1;
        }
        known = now;
        if second % 240 == 0 {
            eprintln!("{second} s of {seconds}, {} animals", known.len());
        }
    }
    println!("from day {}, {:.1} C", env("FROM", 0.3), sim.weather().outdoors(sim.player.pos));
    for kind in Kind::ALL {
        let waits = sim.populations.waiting(kind);
        if waits > 0 {
            println!("{waits} of {} should be here, but there's no place for them", kind.name());
        }
    }
    for (kind, w) in Kind::ALL.into_iter().zip(&kinds).filter(|(_, w)| w.all > 0.0) {
        let percent = |v: f64| 100.0 * v / w.all;
        print!("\n{} x{:.1}: food {:.2}, ", kind.name(), w.all / f64::from(seconds), w.food / w.all);
        let a_day = DAY / w.all;
        print!("{:.0} blocks and {:.1} meals a day each;", w.went * a_day, f64::from(w.meals) * a_day);
        w.does.iter().for_each(|(what, s)| print!(" {what} {:.1}%,", percent(*s)));
        println!(" ends: {:?}", w.died);
        w.put.iter().for_each(|p| println!("    put {p}"));
    }
}
