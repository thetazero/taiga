//! What tame animals do in a real world, for the audit of taming (#949). It only reports:
//! `DO=keep KIND=deer cargo test --release report_tame -- --ignored --nocapture`.

use crate::animals::{Animal, Kind};
use crate::food::{Batch, Stored};
use crate::regions::Regions;
use crate::sleds::Puller;
use crate::{Block, DAY, Input, Item, Point, Sim, TICK_RATE};
use glam::{IVec3, Vec2, Vec3};
use std::collections::BTreeMap;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn number(name: &str, or: f64) -> f64 {
    env(name).map_or(or, |v| v.parse().unwrap())
}

/// A real world, with all its wild animals.
fn real() -> Sim {
    let mut sim = Sim::new(number("SEED", 1.0) as u32, number("RADIUS", 6.0) as i32);
    sim.goes_on = true;
    sim.time = number("FROM", 1.4) * DAY;
    sim.world.time = sim.time;
    (sim.player.pos.x, sim.player.pos.z) = ((number("X", 0.0) as f32).into(), (number("Z", 0.0) as f32).into());
    sim.populations.set(Regions::new(&sim.world.land), &sim.world.chunks);
    for _ in 0..3 {
        sim.stream();
        while !sim.world.is_settled() {
            sim.stream();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    // In winter there may be too much snow to stand anywhere.
    let (x, z) = (sim.player.pos.x.floor() as i32, sim.player.pos.z.floor() as i32);
    let on_ground = || sim.world.ground(x, z).map(|y| crate::paths::center(IVec3::new(x, y + 1, z)));
    sim.player.pos = sim.world.place_to_stand(sim.player.pos).or_else(on_ground).expect("it's loaded");
    sim.tick_numbers();
    sim
}

fn tick(sim: &mut Sim, input: &Input) {
    (sim.vitals, sim.death) = (Default::default(), None);
    sim.tick(input);
}

fn ground(sim: &Sim, at: Point) -> Point {
    sim.world.place_to_stand(at).expect("there's ground")
}

fn date(sim: &Sim) -> String {
    format!("day {:.2} ({:?} {:.0}°)", sim.time / DAY, sim.season(), sim.weather().outdoors(sim.player.pos))
}

fn does(sim: &Sim, a: &Animal) -> Vec<&'static str> {
    let is_home = a.bed.is_some_and(|bed| a.pos.distance(crate::paths::center(bed)) < 1.6);
    let all = [
        (a.asleep, "asleep"),
        (a.asleep && !is_home, "asleep elsewhere"),
        (sim.is_night() && !a.asleep, "up at night"),
        (is_home, "at its bed"),
        (a.bed.is_none(), "no bed"),
        (a.in_nest, "on eggs"),
        (a.fear > 0.0, "scared"),
        (a.finds_nothing && !a.asleep, "finds no food"),
        (sim.feels(a.middle()) < a.kind.species().stands, "too cold"),
        (a.wants_food(), "sign: hungry"),
        (a.wants_bed(), "sign: bed"),
        (sim.world.is_in_water(a.middle()), "in water"),
        (a.airborne > 0.5, "in the air"),
    ];
    all.into_iter().filter(|a| a.0).map(|a| a.1).collect()
}

fn died_of(sim: &Sim, a: &Animal) -> &'static str {
    match a {
        _ if a.eaten => "eaten",
        _ if a.food <= 0.0 => "starved",
        _ if a.life.is_over(a.kind) => "of age",
        _ if sim.feels(a.middle()) < a.kind.species().stands => "froze",
        _ if a.since_hit < 30.0 => "killed",
        _ => "?",
    }
}

/// Keep some at a home with beds, a crate and a floor of 7 by 7, with a wall if there's to be a HOUSE.
fn keep(kind: Kind) {
    let mut sim = real();
    let (count, days) = (number("COUNT", 1.0) as usize, number("DAYS", 4.0));
    let (beds, house) = (number("BEDS", count as f64) as i32, number("HOUSE", 0.0) > 0.0);
    let (hay, refill) = (number("HAY", 0.0) as u32, number("REFILL", 0.0) > 0.0);
    let crops = number("CROPS", 0.0) as i32;
    let home = sim.player.pos.floor().as_ivec3() + IVec3::X * 6;
    for (x, z) in (-4i32..=4).flat_map(|x| (-4i32..=4).map(move |z| (x, z))) {
        for y in -3..6 {
            let wall = house && (x.abs() == 4 || z.abs() == 4) && y < 3;
            let way_out = z == 0 && x == -4 && y < 2;
            let roof = house && y == 3;
            let block = if y < 0 || (wall && !way_out) || roof { Block::Planks } else { Block::Air };
            sim.world.set(home + IVec3::new(x, y, z), block);
        }
    }
    for i in 0..beds {
        let p = home + IVec3::new(-2 + 2 * (i % 3), 0, -2 + 2 * (i / 3));
        if kind == Kind::Goose {
            sim.world.set(p, Block::SmallBed);
        } else {
            sim.world.set(p, Block::of_large_bed(IVec3::Z));
            sim.world.set(p + IVec3::Z, Block::of_large_bed(-IVec3::Z));
        }
    }
    let store = home + IVec3::new(3, 0, 3);
    let fill = |sim: &mut Sim| {
        let mut stored = Stored::new(Item::Fiber);
        stored.pile.add(Batch { rot: 0.0, count: hay });
        sim.world.set(store, Block::Crate);
        sim.crates.insert(store, stored);
    };
    if hay > 0 {
        fill(&mut sim);
    }
    // Ripe turnips, 8 blocks away.
    let field: Vec<_> = (0..crops).map(|i| home + IVec3::new(-3 + i % 7, 0, 8 + i / 7)).collect();
    for p in &field {
        (0..4).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        sim.world.set(p - IVec3::Y, Block::DarkSoil);
        sim.world.set(*p, Block::Air);
        assert!(sim.sow(p - IVec3::Y, crate::crops::Sown::Turnip), "it's sown");
    }
    let ids: Vec<u32> = (0..count)
        .map(|i| {
            let at = crate::paths::center(home + IVec3::new(i as i32 % 3 - 1, 0, 3));
            let mut a = Animal::at(kind, at);
            (a.life.tame, a.food) = (true, number("FOOD", 0.8) as f32);
            sim.animals.ecology.name(&mut a.life);
            let id = a.life.id;
            sim.animals.all.push(a);
            id
        })
        .collect();
    sim.keep_loaded();
    for i in 0..number("WOLVES", 0.0) as i32 {
        let at = home + IVec3::new(-26, 0, 3 * i);
        let y = sim.world.ground(at.x, at.z).unwrap();
        let mut wolf = Animal::at(Kind::Wolf, crate::paths::center(at.with_y(y + 1)));
        wolf.food = 0.3;
        sim.animals.all.push(wolf);
        // They'd rather have the player.
        let far = home + IVec3::X * 40;
        let y = sim.world.ground(far.x, far.z).unwrap();
        sim.player.pos = crate::paths::center(far.with_y(y + 1));
    }
    let is_sown = |sim: &Sim, p: &IVec3| sim.world.at(*p).is_some_and(|b| b.crop().is_some());
    let eaten = |sim: &Sim| field.iter().filter(|p| !is_sown(sim, p)).count();
    println!("missing crops at first: {} of {}", eaten(&sim), field.len());
    let mut missing = 0;
    println!(
        "{kind:?} x{count}, {beds} beds, house {house}, {hay} hay (weighs {}), refill {refill}",
        Item::Fiber.weight()
    );
    let grass = |sim: &Sim| {
        let around = (-20..=20).flat_map(|x| (-20..=20).flat_map(move |z| (-6..=8).map(move |y| IVec3::new(x, y, z))));
        around.filter(|d| sim.world.at(home + d).is_some_and(|b| b.is_tall_grass())).count()
    };
    let (mut spent, mut seconds): (BTreeMap<&str, u32>, u32) = Default::default();
    let (mut farthest, mut used, mut dead): (f32, u32, BTreeMap<&str, u32>) = Default::default();
    let (mut lowest, mut last) = (1.0f32, hay);
    let mut starts = 0;
    let mut scared: BTreeMap<u32, bool> = BTreeMap::new();
    let started = std::time::Instant::now();
    for second in 0..(days * DAY) as u32 {
        for _ in 0..TICK_RATE as u32 {
            tick(&mut sim, &Input::default());
            for a in sim.animals.all.iter().filter(|a| a.life.tame && a.is_dead() && a.dead_for < 0.02) {
                *dead.entry(died_of(&sim, a)).or_default() += 1;
                println!("   {}: #{} died: {}, {:.0} days old", date(&sim), a.life.id, died_of(&sim, a), a.life.age);
            }
        }
        for a in sim.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()) {
            seconds += 1;
            does(&sim, a).into_iter().for_each(|d| *spent.entry(d).or_default() += 1);
            let was = scared.insert(a.tag, a.fear > 0.0).unwrap_or(false);
            starts += u32::from(!was && a.fear > 0.0);
            farthest = farthest.max(a.pos.distance(crate::paths::center(home)));
            lowest = lowest.min(a.food);
        }
        if eaten(&sim) > missing {
            missing = eaten(&sim);
            println!("   {}: {missing} crops missing", date(&sim));
        }
        let left = sim.crates.get(&store).map_or(0, |s| s.pile.count());
        used += last.saturating_sub(left);
        last = left;
        if refill && left < hay / 2 {
            fill(&mut sim);
            last = hay;
        }
        if (second + 1) % (DAY / number("SHOWN", 2.0)) as u32 == 0 {
            let tame: Vec<_> = sim.animals.all.iter().filter(|a| a.life.tame && !a.is_dead()).collect();
            let shares: Vec<_> =
                spent.iter().map(|(d, s)| format!("{d} {:.0}%", 100.0 * *s as f32 / seconds.max(1) as f32)).collect();
            let eggs: usize = sim.animals.ecology.nests.iter().map(|n| n.eggs.iter().filter(|e| e.tame).count()).sum();
            let food: Vec<_> = tame.iter().take(4).map(|a| format!("{:.2}", a.food)).collect();
            let health: f32 = tame.iter().map(|a| a.health / a.life.health(a.kind)).fold(1.0, f32::min);
            let first = ids.iter().filter(|id| tame.iter().any(|a| a.life.id == **id)).count();
            let ripe = field.iter().filter(|p| sim.world.at(**p).is_some_and(|b| b.crop().is_some())).count();
            println!(
                "{} tame {} (young {}, first {first}), food {} low {lowest:.2} health {health:.2}, eggs {eggs}, milk {:.2}, far {farthest:.0}, frights {starts}, hay used {used}, plants {}, crops {ripe}/{}, chunks {}, {:.2} ms/tick | {}",
                date(&sim),
                tame.len(),
                tame.iter().filter(|a| a.is_young()).count(),
                food.join(" "),
                tame.iter().map(|a| a.life.milk).fold(0.0, f32::max),
                grass(&sim),
                field.len(),
                sim.world.chunks.loaded().count(),
                started.elapsed().as_secs_f64() * 1000.0 / f64::from((second + 1) * TICK_RATE as u32),
                shares.join(", ")
            );
            // Whether snow keeps the first out of its bed.
            if let Some((a, bed)) = tame.first().and_then(|a| Some((a, a.bed?))) {
                let over: Vec<_> = (0..4).map(|y| sim.world.at(bed + IVec3::Y * y).unwrap()).collect();
                let cells = sim.world.animal_bed(bed).0;
                println!(
                    "      its bed: {:.0} away, over it {over:?}, gets there {}",
                    a.pos.distance(crate::paths::center(bed)),
                    a.could_reach(&sim.world, &cells)
                );
            }
            (spent, seconds, farthest, starts, used, lowest) = (BTreeMap::new(), 0, 0.0, 0, 0, 1.0);
        }
    }
    println!("deaths {dead:?}");
}

/// Level land with grass, and nobody else on it.
fn meadow() -> Sim {
    let mut sim = crate::made::sim(1, 6);
    sim.goes_on = true;
    sim.time = number("FROM", 1.4) * DAY;
    sim.world.time = sim.time;
    sim.animals.spawning = false;
    sim.animals.all.clear();
    sim
}

/// Walk up to the nearest wild one with food in hand, and feed it once.
fn approach(kind: Kind) {
    let mut sim = meadow();
    let away = number("AWAY", 30.0) as f32;
    let herd = number("COUNT", 4.0) as usize;
    sim.animals.all.retain(|a| a.kind != kind);
    let start = sim.player.pos;
    for i in 0..herd {
        let at = ground(&sim, start + Vec3::new(away, 0.0, i as f32 * 2.5));
        let mut a = Animal::at(kind, at);
        (a.herd, a.food) = ((kind == Kind::Deer).then_some(77), 0.7);
        sim.animals.all.push(a);
    }
    let item = if number("BARE", 0.0) > 0.0 { Item::Rock } else { Item::Fiber };
    sim.inventory.add(item, 20);
    assert!(sim.inventory.take_in_hand(item));
    let run = number("RUN", 0.0) > 0.0;
    for second in 0..number("SECONDS", 90.0) as u32 {
        for _ in 0..TICK_RATE as u32 {
            let near = sim.animals.all.iter().filter(|a| a.kind == kind && !a.is_dead() && !a.life.tame);
            let me = sim.player.pos;
            let Some(a) = near.min_by(|a, b| a.pos.distance(me).total_cmp(&b.pos.distance(me))) else { break };
            let to = a.middle() - sim.player.eye(1.0);
            (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), (to.y / to.with_y(0.0).length()).atan());
            let far = to.with_y(0.0).length();
            let walk = if far > 1.8 { Vec2::Y } else { Vec2::ZERO };
            let use_held = far < 2.5 && sim.ticks % 30 == 0;
            let jump = sim.player.on_ground && sim.ticks % 40 == 0;
            tick(&mut sim, &Input { walk, run, use_held, jump, ..Default::default() });
        }
        let all: Vec<_> = sim.animals.all.iter().filter(|a| a.kind == kind && !a.is_dead()).collect();
        if second % 5 == 0 {
            let near = all.iter().map(|a| a.pos.distance(sim.player.pos)).fold(f32::INFINITY, f32::min);
            println!(
                "{second}s nearest {near:.1}, tame {}, scared {} of {}, fiber left {}",
                all.iter().filter(|a| a.life.tame).count(),
                all.iter().filter(|a| a.fear > 0.0).count(),
                all.len(),
                sim.inventory.count(Item::Fiber)
            );
        }
    }
}

/// A tame one that came from a herd, when others of that herd are scared by someone, and by its own keeper.
fn herd() {
    for tag in [Some(77), None] {
        let mut sim = meadow();
        sim.animals.spawning = false;
        sim.animals.all.clear();
        let start = sim.player.pos;
        for (x, tame, herd) in [(3.0, true, tag), (12.0, false, Some(77)), (14.0, false, Some(77))] {
            let mut a = Animal::at(Kind::Deer, ground(&sim, start + Vec3::X * x));
            (a.life.tame, a.herd, a.food) = (tame, herd, 0.9);
            sim.animals.all.push(a);
        }
        let mut scared = 0;
        let mut far = 0.0f32;
        for _ in 0..20 * TICK_RATE as u32 {
            tick(&mut sim, &Input { walk: Vec2::Y, run: true, ..Default::default() });
            sim.player.yaw += 0.01;
            let a = sim.animals.all.iter().find(|a| a.life.tame).unwrap();
            scared += u32::from(a.fear > 0.0);
            far = far.max(a.pos.distance(start));
        }
        println!(
            "still in herd {tag:?}: the tame one was scared for {:.1} of 20 s, and got {far:.0} away",
            scared as f32 / 60.0
        );
    }
}

/// One in harness that's left alone with a crate this FAR.
fn harness() {
    let mut sim = meadow();
    // So that it gets hungry.
    sim.animals.spawning = true;
    let start = sim.player.pos;
    let mut a = Animal::at(Kind::Deer, ground(&sim, start + Vec3::X * 4.0));
    (a.life.tame, a.food) = (true, 0.9);
    let id = sim.animals.ecology.name(&mut a.life);
    let mut sled = crate::Sled::at(ground(&sim, start + Vec3::X * 6.0), 0.0);
    sled.pulled = Some(Puller::Animal(id));
    sim.sleds.push(sled);
    sim.animals.all.push(a);
    let p = ground(&sim, start + Vec3::X * number("FAR", 30.0) as f32).floor().as_ivec3();
    let mut stored = Stored::new(Item::Fiber);
    stored.pile.add(Batch { rot: 0.0, count: 400 });
    sim.world.set(p, Block::Crate);
    sim.crates.insert(p, stored);
    for hour in 0..(number("DAYS", 8.0) * 8.0) as u32 {
        for _ in 0..(DAY / 8.0) as u32 * TICK_RATE as u32 {
            tick(&mut sim, &Input::default());
        }
        let Some(a) = sim.animals.all.iter().find(|a| a.life.id == id) else { return println!("gone") };
        if hour % 4 == 0 || a.is_dead() {
            println!(
                "{} food {:.2} health {:.1} far {:.0} tied {} {:?} crate {:?}{}",
                date(&sim),
                a.food,
                a.health / a.life.health(a.kind),
                a.pos.distance(start),
                sim.sleds[0].pulled.is_some(),
                does(&sim, a),
                sim.crates.get(&p).map(|s| s.pile.count()),
                if a.is_dead() { died_of(&sim, a) } else { "" }
            );
        }
    }
}

/// Lead one for some time, by walking with food in hand. How far behind it gets, with and without a sled.
fn lead(kind: Kind) {
    for (pulls, run) in [(false, false), (false, true), (true, false), (true, true)] {
        if pulls && kind != Kind::Deer {
            continue;
        }
        let mut sim = meadow();
        let start = sim.player.pos;
        let mut a = Animal::at(kind, ground(&sim, start + Vec3::X * -3.0));
        (a.life.tame, a.food) = (true, 0.9);
        let id = sim.animals.ecology.name(&mut a.life);
        if pulls {
            let mut sled = crate::Sled::at(ground(&sim, start + Vec3::X * -5.0), 0.0);
            sled.pulled = Some(Puller::Animal(id));
            sim.sleds.push(sled);
        }
        sim.animals.all.push(a);
        sim.inventory.add(Item::Fiber, 5);
        assert!(sim.inventory.take_in_hand(Item::Fiber));
        let mut behind = Vec::new();
        let mut scared = 0;
        for second in 0..60 {
            for _ in 0..TICK_RATE as u32 {
                sim.player.yaw = number("WAY", 1.57) as f32;
                let jump = sim.ticks % 40 == 0;
                tick(&mut sim, &Input { walk: Vec2::Y, run, jump, ..Default::default() });
            }
            let Some(a) = sim.animals.all.iter().find(|a| a.life.id == id) else { break };
            scared += u32::from(a.fear > 0.0);
            if second % 10 == 9 {
                behind.push(format!("{:.0}", a.pos.distance(sim.player.pos)));
            }
        }
        println!(
            "{kind:?} pulls {pulls}, player runs {run}: went {:.0}, behind every 10 s: {behind:?}, scared {scared} s, tied {:?}",
            sim.player.pos.distance(start),
            sim.sleds.first().map(|s| s.pulled.is_some())
        );
    }
}

#[test]
#[ignore = "it's a report"]
fn report_tame() {
    let kind = if env("KIND").as_deref() == Some("goose") { Kind::Goose } else { Kind::Deer };
    match env("DO").as_deref() {
        Some("approach") => approach(kind),
        Some("herd") => herd(),
        Some("harness") => harness(),
        Some("lead") => lead(kind),
        _ => keep(kind),
    }
}
