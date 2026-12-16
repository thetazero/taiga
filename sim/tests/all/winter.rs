//! Farming, the seasons, and getting through a winter.

use crate::common::{self, BERRIES};
use glam::{DVec3, IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::climate::{self, CLOUDS, SPRING, WINTER, YEAR};
use taiga_sim::made;
use taiga_sim::{Animal, Block, Crop, DAY, Input, Item, Point, RECIPES, Season, Sim, Sown, Weather, vitals};

const NOON: f64 = DAY / 2.0;

/// Open, level ground around the player, and the cell that their feet are in.
fn flat(time: f64) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.collapses = false;
    // It may be dug into a river.
    sim.flows = false;
    sim.time = time;
    settle(&mut sim);
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        for y in 0..24 {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
        }
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Dirt);
    }
    (sim, feet)
}

/// Wait until everything is loaded.
fn settle(sim: &mut Sim) {
    loop {
        sim.world.stream(&[taiga_sim::ChunkPos::containing(sim.player.pos)]);
        if sim.world.is_settled() {
            break;
        }
    }
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.vitals = Default::default();
        sim.tick(&Input::default());
    }
}

fn look_at(sim: &mut Sim, at: impl Into<Point>) {
    let to = (at.into() - sim.player.eye(1.0)).normalize();
    (sim.player.yaw, sim.player.pitch) = (to.x.atan2(-to.z), to.y.asin());
}

/// Press and let go of the right mouse button.
fn click(sim: &mut Sim) {
    sim.tick(&Input { use_held: true, ..Default::default() });
    sim.tick(&Input::default());
}

fn hold(sim: &mut Sim, item: Item) {
    let slot = sim.inventory.slots().iter().position(|s| s.is_some_and(|s| s.0 == item)).expect("there's some");
    sim.inventory.select(slot);
}

fn sow(sim: &mut Sim, p: IVec3, growth: f32) {
    sim.world.set(p - IVec3::Y, Block::Soil);
    sim.world.set(p, Block::Barley1);
    sim.crops.insert(p, Crop { growth, ..Default::default() });
}

/// A house with a roof of some block, pitched unless it's leaves. Returns where a fire burns in it.
fn house(sim: &mut Sim, feet: IVec3, roof: Block, floor: Block) -> IVec3 {
    for x in -3i32..=3 {
        for z in -3i32..=3 {
            sim.world.set(feet + IVec3::new(x, -1, z), floor);
            // A greenhouse is low, to keep warm.
            let top = if roof.is_leaves() { 2 } else { 6 - x.abs() };
            for y in 0..top {
                if x.abs() == 3 || z.abs() == 3 {
                    sim.world.set(feet + IVec3::new(x, y, z), Block::SpruceLog);
                }
            }
            sim.world.set(feet + IVec3::new(x, top, z), roof);
        }
    }
    let fire = feet + IVec3::new(0, 0, -2);
    // A hole for the smoke.
    sim.world.set(fire + IVec3::Y * if roof.is_leaves() { 2 } else { 6 }, Block::Air);
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 900.0);
    fire
}

#[test]
fn a_hoe_tills_the_ground() {
    let (mut sim, feet) = flat(NOON);
    let recipe = RECIPES.iter().find(|r| r.makes.0 == Item::Hoe).unwrap();
    for (need, count) in recipe.needs {
        sim.inventory.add(need.items()[0], *count);
    }
    assert!(sim.inventory.craft(recipe));
    hold(&mut sim, Item::Hoe);
    let p = feet + IVec3::X * 2;
    let ground = p - IVec3::Y;
    look_at(&mut sim, p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
    // Neither stone nor what's under snow.
    sim.world.set(ground, Block::Stone);
    click(&mut sim);
    assert_eq!(sim.world.at(ground), Some(Block::Stone));
    sim.world.set(ground, Block::Dirt);
    sim.world.set(p, Block::Snow1);
    click(&mut sim);
    assert_eq!(sim.world.at(ground), Some(Block::Dirt));
    sim.world.set(p, Block::Air);
    assert_eq!(sim.inventory.condition(Item::Hoe), Some(1.0));

    // Holding the button wears it only once.
    for _ in 0..30 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    sim.tick(&Input::default());
    assert_eq!(sim.world.at(ground), Some(Block::Soil));
    let uses = Item::Hoe.durability().unwrap() as f32;
    assert_eq!(sim.inventory.condition(Item::Hoe), Some(1.0 - 1.0 / uses));

    // Grass comes out, and leaves its fiber.
    sim.world.set(ground, Block::Grass);
    sim.world.set(p, Block::TallGrass4);
    sim.world.set(p + IVec3::Y, Block::TallGrassTop4);
    click(&mut sim);
    assert_eq!([-1, 0, 1].map(|y| sim.world.at(p + IVec3::Y * y).unwrap()), [Block::Soil, Block::Air, Block::Air]);
    assert!(sim.drops.iter().any(|d| d.item == Item::Fiber));
}

#[test]
fn barley_is_sown_ripens_and_becomes_bread() {
    let (mut sim, feet) = flat(NOON);
    sim.inventory.add(Item::Grain, 1);
    let p = feet + IVec3::X * 2;
    look_at(&mut sim, p.as_vec3() + Vec3::new(0.5, -0.02, 0.5));
    click(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Air), "it isn't tilled");
    assert_eq!(sim.inventory.count(Item::Grain), 1);
    sim.inventory.add(Item::Hoe, 1);
    hold(&mut sim, Item::Hoe);
    click(&mut sim);
    hold(&mut sim, Item::Grain);
    click(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Barley1));
    assert_eq!(sim.inventory.count(Item::Grain), 0);

    let mut seen = vec![Block::Barley1];
    for _ in 0..4 {
        sim.crops.get_mut(&p).unwrap().growth += Sown::Barley.ripens() / 4.0;
        run(&mut sim, 0.6);
        let block = sim.world.at(p).unwrap();
        if seen.last() != Some(&block) {
            seen.push(block);
        }
    }
    assert_eq!(seen, [Block::Barley1, Block::Barley2, Block::Barley3, Block::RipeBarley]);
    click(&mut sim);
    assert_eq!(sim.world.at(p), Some(Block::Air));
    assert_eq!(sim.inventory.count(Item::Grain), 3);

    // At a fire, grain is of no use.
    let fire = feet - IVec3::X * 2;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 100.0);
    sim.inventory.add(Item::Grain, 1);
    let counts = |sim: &Sim| [Item::Grain, Item::Flour, Item::Dough, Item::Flatbread].map(|i| sim.inventory.count(i));
    look_at(&mut sim, fire.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    click(&mut sim);
    assert_eq!(counts(&sim), [4, 0, 0, 0]);

    // It's ground for as long as the button is held.
    let mill = feet + IVec3::Z * 2;
    sim.world.set(mill, Block::Mill);
    look_at(&mut sim, mill.as_vec3() + Vec3::new(0.5, 0.3, 0.5));
    click(&mut sim);
    assert_eq!(counts(&sim), [3, 1, 0, 0]);
    for _ in 0..90 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    sim.tick(&Input::default());
    assert_eq!(counts(&sim), [0, 4, 0, 0]);

    // With snow that's melted at the fire.
    hold(&mut sim, Item::Flour);
    look_at(&mut sim, fire.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    click(&mut sim);
    assert_eq!(counts(&sim), [0, 4, 0, 0], "there's no water");
    sim.inventory.add(Item::Block(Block::Snow1), 1);
    click(&mut sim);
    assert_eq!((counts(&sim), sim.inventory.count(Item::Block(Block::Snow1))), ([0, 2, 1, 0], 0));

    // Or with water.
    let water = feet - IVec3::Z * 2 - IVec3::Y;
    sim.world.set(water, Block::Water);
    look_at(&mut sim, water.as_vec3() + Vec3::new(0.5, 0.9, 0.5));
    click(&mut sim);
    assert_eq!(counts(&sim), [0, 0, 2, 0]);

    hold(&mut sim, Item::Dough);
    look_at(&mut sim, fire.as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    click(&mut sim);
    assert_eq!(counts(&sim), [0, 0, 1, 1]);
    run(&mut sim, 0.6);
    assert!(sim.crops.is_empty());
}

fn leave(sim: &mut Sim) {
    let (x, z) = (sim.player.pos.x.floor() as i32 + 600, sim.player.pos.z.floor() as i32);
    sim.player.pos = sim.world.prepare(x, z);
}

#[test]
fn barley_in_the_dark_does_not_grow_while_the_player_is_away() {
    let (mut sim, feet) = flat(NOON);
    let (dark, lit) = (feet + IVec3::X * 3, feet - IVec3::X * 3);
    for p in [dark, lit] {
        sow(&mut sim, p, 100.0);
    }
    sim.world.set(dark + IVec3::Y * 2, Block::Planks);
    run(&mut sim, 1.0);
    leave(&mut sim);
    run(&mut sim, 30.0);
    // It's still so after loading.
    let mut sim = common::load(&sim.save(), 4).unwrap();
    sim.animals.spawning = false;
    run(&mut sim, 30.0);
    assert_eq!((sim.world.at(dark), sim.world.at(lit)), (None, None), "they're far away");
    assert_eq!(sim.crops[&dark].growth, 100.0);
    let grown = sim.crops[&lit].growth;
    assert!((155.0..165.0).contains(&grown), "{grown}");
}

#[test]
fn deer_eat_what_is_not_fenced_in() {
    for fenced in [false, true] {
        let (mut sim, feet) = flat(NOON);
        let p = feet + IVec3::X * 12;
        sow(&mut sim, p, 0.0);
        if fenced {
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).filter(|&at| at != (0, 0)) {
                sim.world.set(p + IVec3::new(x, 0, z), Block::Fence);
            }
        }
        sim.animals.all.push(Animal::at(Kind::Deer, p.as_vec3() + Vec3::new(0.5, 0.0, 6.0)));
        run(&mut sim, 40.0);
        assert_eq!(sim.world.at(p) == Some(Block::Barley1), fenced);
    }
}

#[test]
fn crops_are_saved() {
    let (mut sim, feet) = flat(NOON);
    sow(&mut sim, feet + IVec3::X * 3, 12.5);
    (sim.winters, sim.won) = (2, true);
    let loaded = common::load(&sim.save(), 4).unwrap();
    assert_eq!(loaded.crops, sim.crops);
    assert_eq!((loaded.winters, loaded.won), (2, true));
}

#[test]
fn seasons_pass() {
    let (sim, _) = flat(0.0);
    assert_eq!(sim.season(), Season::LateSummer);
    assert_eq!(climate::season(WINTER), Season::Winter);
    assert_eq!(climate::season(SPRING), Season::Spring);
    assert_eq!(climate::season(YEAR), Season::LateSummer);
    let warmest = |time: f64| Weather::new(7, time + 15.0 / 24.0 * DAY).typical(0.0).temperature;
    assert!(warmest(0.0) > 15.0 && warmest(WINTER + 2.0 * DAY) < -5.0);
}

/// How many worlds to look at.
const SEEDS: u32 = 20;

/// Every ten seconds of a year.
fn year() -> impl Iterator<Item = f64> {
    (0..(YEAR / 10.0) as u32).map(|i| f64::from(i) * 10.0)
}

/// The same, in different worlds.
fn years() -> impl Iterator<Item = (u32, f64)> {
    (0..SEEDS).flat_map(|seed| year().map(move |time| (seed, time)))
}

/// Places far apart, low and high.
fn places() -> impl Iterator<Item = Vec3> {
    (0..4).flat_map(|i| [50.0, 100.0, 180.0].map(|y| Vec3::new(i as f32 * 1300.0, y, i as f32 * -700.0)))
}

#[test]
fn it_only_snows_where_it_is_cold() {
    let (mut rains, mut only_higher) = (false, false);
    for (seed, time) in years() {
        let weather = Weather::new(seed, time);
        for p in places() {
            let here = weather.at(p);
            assert!(here.snowfall == 0.0 || here.temperature < 0.0, "{} {here:?}", time / DAY);
            let higher = weather.at(p + Vec3::Y * 50.0);
            assert!(higher.temperature < here.temperature && higher.snowfall >= here.snowfall);
            rains |= here.precipitation > 0.9 && here.snowfall == 0.0;
            only_higher |= higher.snowfall > 0.5 && here.snowfall == 0.0;
        }
    }
    assert!(rains && only_higher);
}

#[test]
fn weather_differs_from_place_to_place() {
    let (mut near, mut far, mut snows_elsewhere) = (0.0f32, 0.0f32, false);
    for (seed, time) in years() {
        let weather = Weather::new(seed, time);
        let [a, b, c] = [0.0, 50.0, 1000.0].map(|x| weather.at(Vec3::new(x + 300.0, 50.0, 300.0)));
        near = near.max((a.precipitation - b.precipitation).abs());
        far = far.max((a.temperature - c.temperature).abs());
        snows_elsewhere |= a.precipitation == 0.0 && c.snowfall > 0.2;
    }
    assert!(near < 0.4 && far > 2.0 && snows_elsewhere, "{near} {far}");
}

/// Storms, snow and clear weather. Some winters are milder.
#[test]
fn winters_are_harsh() {
    let here = START;
    let share = |from: f64, to: f64, is: fn(climate::Local) -> bool| {
        let times = years().filter(|(_, t)| (from..to).contains(t));
        let all: Vec<_> = times.map(|(seed, t)| is(Weather::new(seed, t).at(here))).collect();
        all.iter().filter(|&&is| is).count() as f32 / all.len() as f32
    };
    // Outside of winter, it rains at times instead.
    let rainy = [(0.0, 4.5 * DAY), (20.0 * DAY, YEAR)].map(|(from, to)| share(from, to, |w| w.rain > 0.1));
    assert!(rainy.iter().all(|r| (0.1..0.5).contains(r)), "{rainy:?}");
    let stormy = |from, to| share(from, to, |w| w.storm > 0.5);
    let (winter, snowy) = (stormy(WINTER, SPRING), share(WINTER, SPRING, |w| w.snowfall > 0.1));
    assert!((0.1..0.4).contains(&winter) && (0.3..0.6).contains(&snowy), "{winter} {snowy}");
    assert_eq!(stormy(0.0, 4.5 * DAY) + stormy(20.0 * DAY, YEAR), 0.0);
}

/// It falls as hard right under the clouds as on the ground, if it's as cold there, and it's as cold over them.
#[test]
fn nothing_falls_over_the_clouds() {
    let (mut snows, mut rains) = (false, false);
    for time in year() {
        let weather = Weather::new(common::seed(), time);
        let [ground, under, over] =
            [100.0, CLOUDS.start, CLOUDS.start + 0.1].map(|y| weather.at(Vec3::new(300.0, y, 300.0)));
        assert_eq!((over.precipitation, over.snowfall, over.rain), (0.0, 0.0, 0.0));
        assert_eq!(under.precipitation, ground.precipitation);
        assert!((over.temperature - under.temperature).abs() < 0.2);
        snows |= under.snowfall > 0.5;
        rains |= ground.rain > 0.5;
    }
    assert!(snows && rains);
}

/// Before a storm, it clouds over and the wind rises.
#[test]
fn storms_give_warning() {
    let here = START;
    let mut storms = 0;
    for seed in 0..SEEDS {
        let at = |time: f64| Weather::new(seed, time).at(here);
        let (mut clear, mut stormy) = (f64::MAX, true);
        for time in (0..(YEAR / 2.0) as u32).map(|i| f64::from(i) * 2.0) {
            let weather = at(time);
            if weather.clouds < 0.5 {
                (clear, stormy) = (time, false);
            } else if weather.storm > 0.5 && !stormy {
                // At least an hour.
                assert!(time - clear > DAY / 24.0, "{seed} {}: {}", time / DAY, time - clear);
                assert!(at(time - 10.0).wind > 0.2);
                (storms, stormy) = (storms + 1, true);
            }
        }
    }
    assert!(storms > 30, "{storms}");
}

/// The storms of a winter: when each starts and ends, in days, and how cold it gets.
fn storms(seed: u32) -> Vec<(f64, f64, f32)> {
    let here = START;
    let mut storms: Vec<(f64, f64, f32)> = Vec::new();
    for time in (0..(YEAR / 5.0) as u32).map(|i| f64::from(i) * 5.0) {
        let weather = Weather::new(seed, time).at(here);
        if weather.storm > 0.5 {
            let day = time / DAY;
            match storms.last_mut() {
                // A lull is still the same storm.
                Some(last) if day - last.1 < 0.25 => *last = (last.0, day, last.2.min(weather.temperature)),
                _ => storms.push((day, day, weather.temperature)),
            }
        }
    }
    storms
}

/// To see what they're like: `cargo test -p taiga-sim storms_differ -- --nocapture`.
#[test]
fn storms_differ_in_strength() {
    let all: Vec<_> = (0..SEEDS).flat_map(storms).collect();
    for seed in 0..4 {
        println!("Seed {seed}");
        for (start, end, coldest) in storms(seed) {
            println!("| {start:.1} | {:.1} | {coldest:.0} |", (end - start) * 24.0);
        }
    }
    let (strong, rest): (Vec<&(f64, f64, f32)>, Vec<_>) = all.iter().partition(|s| s.2 < -46.0);
    println!("{} reach -49°C", all.iter().filter(|s| s.2 < -49.0).count());
    let mild = rest.iter().filter(|s: &&&(f64, f64, f32)| s.2 > -32.0).count();
    let length = |storms: &[&(f64, f64, f32)]| storms.iter().map(|s| s.1 - s.0).sum::<f64>() / storms.len() as f64;
    let (strong_length, length) = (length(&strong), length(&rest));
    let coldest = all.iter().map(|s| s.2).fold(0.0, f32::min);
    let count = all.len();
    println!("{} of {count}, {mild} mild, {strong_length} {length} days, {coldest}", strong.len());
    assert!((0.1..0.3).contains(&(strong.len() as f32 / count as f32)));
    assert!(mild * 2 > count);
    assert!(strong_length > 1.5 * length);
    assert!((-53.0..-49.0).contains(&coldest));
}

/// They make it colder by as much everywhere.
#[test]
fn storms_are_worse_in_the_north() {
    for (seed, time) in years() {
        let weather = Weather::new(seed, time);
        let [here, north] = [0.0, -8000.0].map(|z| weather.typical(z));
        assert!((here.temperature - north.temperature - 18.0).abs() < 0.01);
    }
}

/// In the lowlands, where everyone starts.
const START: Vec3 = Vec3::new(37.0, 60.0, 21.0);

/// When it first snows there.
fn first_snow(seed: u32) -> f64 {
    year().find(|&t| Weather::new(seed, t).at(START).snowfall > 0.1).unwrap()
}

#[test]
fn it_hardly_ever_thaws_in_winter() {
    let (mut thaws, mut all) = (0, 0);
    for seed in 0..SEEDS {
        // Until shortly before its end.
        for time in year().filter(|t| (WINTER..18.5 * DAY).contains(t)) {
            thaws += u32::from(Weather::new(seed, time).at(START).temperature > 0.0);
            all += 1;
        }
    }
    println!("it thaws {thaws} of {all}");
    assert!(thaws * 100 < all, "{thaws} of {all}");
}

#[test]
fn it_snows_before_winter() {
    let days: Vec<_> = (0..SEEDS).map(|seed| first_snow(seed) / DAY).collect();
    assert!(days.iter().all(|day| (4.5..10.0).contains(day)), "{days:?}");
    assert!(days.iter().filter(|&&day| day < WINTER / DAY).count() >= 18, "{days:?}");
}

#[test]
fn storms_do_not_put_out_fires() {
    let (mut sim, feet) = flat(WINTER);
    while sim.storm() < 0.9 {
        sim.time += 10.0;
    }
    let fire = house(&mut sim, feet, Block::Planks, Block::Planks);
    let open = feet + IVec3::X * 8;
    sim.world.set(open, Block::LitCampfire);
    sim.fires.insert(open, 900.0);
    run(&mut sim, 1.0);
    assert!([fire, open].iter().all(|f| sim.fires.contains_key(f)));
}

/// Outside is deadly, but a house with two fires in it isn't.
#[test]
fn the_worst_storms_can_be_waited_out() {
    let (mut sim, feet) = flat(WINTER);
    sim.time = common::worst_storm(&sim);
    assert!(sim.weather().outdoors(sim.player.pos) < -46.0);
    run(&mut sim, 20.0);
    let outside = sim.warming();
    assert!(outside < -1.0, "{outside}");
    let fire = house(&mut sim, feet, Block::Planks, Block::Planks) + IVec3::X;
    sim.world.set(fire, Block::LitCampfire);
    sim.fires.insert(fire, 900.0);
    run(&mut sim, 240.0);
    assert!(sim.warming() > 0.0, "{}", sim.heat.felt());
}

#[test]
fn winter_takes_the_berries() {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    sim.time = WINTER - 1.0;
    settle(&mut sim);
    run(&mut sim, 0.5);
    let feet = sim.player.pos.floor().as_ivec3();
    let mut around = (0..96 * 96 * 80).map(|i| feet + IVec3::new(i % 96 - 48, i / 9216 - 40, i / 96 % 96 - 48));
    let p = around.find(|p| sim.world.at(*p).is_some_and(Block::is_ripe_bush)).expect("there are some");
    run(&mut sim, 3.0);
    assert!(sim.world.at(p).is_some_and(|b| b.is_bush() && !b.is_ripe_bush()));
}

#[test]
fn winter_kills_the_unprepared() {
    // Nothing at all; and a warm house, but no food.
    for warm in [false, true] {
        let (mut sim, feet) = flat(WINTER);
        if warm {
            let fire = house(&mut sim, feet, Block::SpruceLog, Block::Planks) + IVec3::X;
            sim.world.set(fire, Block::LitCampfire);
            sim.fires.insert(fire, 900.0);
            sim.vitals.food = 20.0;
        }
        while sim.death.is_none() && sim.time < WINTER + 2.0 * DAY {
            for fuel in sim.fires.values_mut() {
                *fuel = 900.0;
            }
            sim.tick(&Input::default());
        }
        assert_eq!(sim.death, Some(if warm { "You starved." } else { "You froze to death." }));
    }
}

#[test]
fn dying_changes_only_the_player() {
    let (mut sim, feet) = flat(WINTER + NOON);
    house(&mut sim, feet, Block::SpruceLog, Block::Planks);
    // Not where the pond gets to.
    sow(&mut sim, feet - IVec3::X * 8, 0.5);
    sim.animals.all.push(Animal::at(Kind::Deer, feet.as_vec3() + Vec3::X * 10.0));
    run(&mut sim, 1.0);
    sim.world.add_snow(12.0);
    run(&mut sim, 1.0);
    sim.vitals.health = 0.0;
    sim.tick(&Input::default());
    let saved = |sim: &Sim| {
        let mut save = sim.save();
        let state = &mut save.state;
        (state.pos, state.yaw, state.pitch, state.falling) = (DVec3::ZERO, 0.0, 0.0, 0.0);
        (state.health, state.warmth, state.food) = (0.0, 0.0, 0.0);
        (state.death, state.died_at) = (None, None);
        save.lines()
    };
    let before = saved(&sim);
    sim.respawn();
    assert_eq!(saved(&sim), before);
    assert!(!sim.fires.is_empty());
    assert!(!sim.crops.is_empty());
    assert!(!sim.animals.all.is_empty());
}

#[test]
fn deep_snow_does_not_move_or_bury_the_start() {
    for seed in 1..4 {
        {
            let mut sim = made::sim(seed, 4);
            sim.animals.spawning = false;
            let start = sim.player.pos;
            sim.time = WINTER + NOON;
            run(&mut sim, 5.0);
            sim.world.add_snow(12.0);
            run(&mut sim, 1.0);
            sim.vitals.health = 0.0;
            sim.tick(&Input::default());
            sim.respawn();
            for _ in 0..300 {
                sim.tick(&Input::default());
                assert!(!sim.player.is_stuck(&sim.world), "{seed}");
            }
            let pos = sim.player.pos;
            assert!((pos.x, pos.z) == (start.x, start.z), "{seed}: {start} to {pos}");
            assert!(pos.y > start.y + 0.5 && pos.y < start.y + 5.0 && sim.death.is_none(), "{seed}");
        }
    }
}

#[test]
fn living_through_winter_wins() {
    let (mut sim, _) = flat(SPRING - 0.1);
    run(&mut sim, 1.0);
    assert!(sim.won);
    assert_eq!((sim.winters, sim.season()), (1, Season::Spring));
    let time = sim.time;
    sim.tick(&Input::default());
    assert_eq!(sim.time, time);
    sim.carry_on();
    sim.tick(&Input::default());
    assert!(sim.time > time && !sim.won);
}

#[test]
fn snow_is_gone_by_summer() {
    let (mut sim, feet) = flat(SPRING + 1.5 * DAY);
    run(&mut sim, 5.0);
    sim.world.add_snow(6.0);
    let p = feet + IVec3::new(8, 0, 8);
    assert!(sim.world.snow_at(p).is_some());
    while sim.world.snow_at(p).is_some() {
        run(&mut sim, 10.0);
        assert!(sim.time < YEAR);
    }
}

#[test]
fn a_cellar_is_as_cold_as_the_ground_also_from_afar() {
    let (mut sim, feet) = flat(WINTER + DAY);
    let cellar = feet - IVec3::Y * 8;
    sim.world.set(cellar, Block::Crate);
    run(&mut sim, 31.0);
    let outdoors = sim.weather().outdoors(feet.as_vec3());
    let (inside, beside) = (sim.temperature(cellar), sim.temperature(cellar + IVec3::X));
    assert!((inside - beside).abs() < 2.0 && inside > outdoors + 3.0, "{inside} {beside} {outdoors}");

    let item = BERRIES;
    sim.crates.insert(cellar, taiga_sim::food::Stored::new(item));
    leave(&mut sim);
    run(&mut sim, 5.0);
    assert_eq!(sim.world.at(cellar), None);
    let far = sim.temperature(cellar);
    assert!((far - inside).abs() < 4.0 && far > outdoors + 3.0, "{far} {inside}");
}

#[test]
fn swimming_feels_as_cold_as_the_water() {
    let (mut sim, feet) = flat(NOON);
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        (1..=3).for_each(|y| sim.world.set(feet + IVec3::new(x, -y, z), Block::Water));
    }
    sim.player.pos.y -= 2.0;
    run(&mut sim, 1.0);
    assert!(sim.heat.here.in_water);
    let water = sim.temperature((sim.player.pos + Vec3::Y * 0.4).floor().as_ivec3());
    assert!((sim.heat.felt() - water).abs() < 0.1 && water >= 0.0, "{} {water}", sim.heat.felt());
    assert_eq!(sim.warming(), vitals::warming_in_water(sim.heat.felt()));

    // They don't stay wet.
    sim.player.pos = (feet.as_vec3() + Vec3::new(4.5, 0.0, 0.5)).into();
    run(&mut sim, 1.0);
    assert!(!sim.heat.here.in_water);
    assert_eq!(sim.warming(), vitals::warming(sim.heat.felt(), 1.0));
}
