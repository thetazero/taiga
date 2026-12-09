use glam::{Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::generate::{WATER_LEVEL, ground, level};
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Sim, Sound};

const NOON: f64 = 0.5 * DAY;

/// By a lake, with the player about 40 blocks from its middle, which is returned.
fn lake(time: f64) -> (Sim, Vec2) {
    let deep = |x: i32, z: i32| ground(1, x, z) <= WATER_LEVEL - 3 && level(1, x, z) == WATER_LEVEL;
    let mut middles = (-40..40).flat_map(|x| (-40..40).map(move |z| (x * 12, z * 12)));
    let (x, z) = middles
        .find(|&(x, z)| (-3..=3).all(|dx| (-3..=3).all(|dz| deep(x + dx * 5, z + dz * 5))))
        .expect("there's a lake");
    let mut sim = Sim::new(1, 5);
    sim.animals.spawning = false;
    sim.time = time;
    sim.player.pos = sim.world.prepare(x - 40, z);
    while !sim.world.is_settled() {
        tick(&mut sim, 1);
    }
    sim.time = time;
    (sim, Vec2::new(x as f32 + 0.5, z as f32 + 0.5))
}

fn add(sim: &mut Sim, at: Vec2) {
    let pos = sim.world.place_to_float(at).expect("there's open water");
    sim.animals.all.push(Animal::at(Kind::Goose, pos));
}

fn tick(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        (sim.vitals.health, sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

fn geese(sim: &Sim) -> impl Iterator<Item = &Animal> {
    sim.animals.all.iter().filter(|a| a.kind == Kind::Goose)
}

fn is_afloat(sim: &Sim, a: &Animal) -> bool {
    sim.world.at((a.pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn geese_stay_on_the_water_together() {
    let (mut sim, middle) = lake(NOON);
    for i in 0..5 {
        add(&mut sim, middle + Vec2::from_angle(i as f32) * 4.0);
    }
    let mut afloat = 0;
    for _ in 0..60 {
        sim.time = NOON;
        tick(&mut sim, 60);
        afloat += geese(&sim).filter(|a| is_afloat(&sim, a)).count();
    }
    assert!(afloat > 200, "{afloat}");
    let first = sim.animals.all[0].pos;
    assert!(geese(&sim).all(|a| a.pos.distance(first) < 30.0));
}

#[test]
fn geese_fly_from_the_player_to_other_water() {
    let (mut sim, middle) = lake(NOON);
    add(&mut sim, middle);
    tick(&mut sim, 1);
    let start = sim.animals.all[0].pos;
    sim.player.pos = start + Vec3::X * 2.0;
    tick(&mut sim, 1);
    sim.player.pos = start - Vec3::X * 60.0;
    tick(&mut sim, 12 * 60);
    let goose = &sim.animals.all[0];
    assert!(goose.pos.distance(start) > 12.0 && is_afloat(&sim, goose), "{start} {}", goose.pos);
}

#[test]
fn geese_give_meat() {
    let (mut sim, middle) = lake(NOON);
    add(&mut sim, middle);
    sim.animals.all[0].health = 0.0;
    tick(&mut sim, 3 * 60);
    let meat = Item::Meat(Meat::Game, Cure::Raw);
    assert!(sim.animals.all.is_empty());
    assert!(sim.drops.iter().any(|d| d.item == meat && d.batch.count == 2));
}

#[test]
fn geese_fly_south_in_autumn() {
    let (mut sim, middle) = lake(2.5 * DAY);
    for i in 0..5 {
        add(&mut sim, middle + Vec2::from_angle(i as f32) * 4.0);
    }
    // When all of them have to be gone.
    sim.time = 5.5 * DAY;
    sim.animals.spawning = true;
    let mut honks = 0;
    let mut flying = None;
    for _ in 0..12 * 60 {
        tick(&mut sim, 1);
        honks += sim.noises.iter().filter(|n| n.sound == Sound::Honk).count();
        let flock = sim.animals.flocks.iter().find(|f| f.geese.len() >= 5 && f.geese[0].pos.z > middle.y - 20.0);
        flying = flock.map(|f| f.geese[0].pos).or(flying);
    }
    assert_eq!(geese(&sim).count(), 0);
    let at = flying.expect("there's a flock");
    assert!(at.z > middle.y + 60.0 && at.y > WATER_LEVEL as f32 + 25.0, "{middle} {at}");
    assert!(honks > 5, "{honks}");
}

#[test]
fn geese_come_back_to_land_on_water() {
    let (mut sim, middle) = lake(NOON);
    let goal = Vec3::new(middle.x, WATER_LEVEL as f32 + 1.0, middle.y);
    sim.add_flock(goal + Vec3::new(20.0, 45.0, 180.0), 6, false, Some(goal));
    // They're not lost if it's saved meanwhile.
    let save = sim.save();
    assert_eq!(save.lines().filter(|l| l.starts_with("roamer goose")).count(), 6);
    tick(&mut sim, 30 * 60);
    assert!(sim.animals.flocks.is_empty());
    assert_eq!(geese(&sim).filter(|a| is_afloat(&sim, a)).count(), 6);
}

#[test]
fn flocks_fly_by_only_when_the_seasons_change() {
    for (day, north, south) in [(1.35, false, false), (4.35, false, true), (8.4, false, false), (14.35, true, false)] {
        let mut sim = Sim::new(1, 2);
        sim.time = day * DAY;
        let (mut seen_north, mut seen_south) = (false, false);
        for _ in 0..340 * 60 {
            tick(&mut sim, 1);
            sim.won = false;
            for v in sim.animals.flocks.iter().map(|f| f.geese[0].velocity) {
                seen_north |= v.z < -5.0;
                seen_south |= v.z > 5.0;
            }
        }
        assert_eq!((seen_north, seen_south), (north, south), "{day}");
    }
}

#[test]
fn worlds_from_before_there_were_geese_get_them() {
    let mut sim = Sim::new(1, 2);
    tick(&mut sim, 1);
    let is_old = |l: &&str| !l.contains("goose") && *l != "geese";
    let old: Vec<_> = sim.save().lines().map(String::from).collect();
    let old: Vec<_> = old.iter().map(String::as_str).filter(is_old).collect();
    let mut sim = Sim::load(&(old.join("\n") + "\n"), 2).unwrap();
    tick(&mut sim, 60 * 60);
    assert!(sim.animals.ecology.roamers.iter().any(|r| r.kind == Kind::Goose));
}

#[test]
fn goslings_swim_after_their_mother() {
    let (mut sim, at) = lake(NOON);
    add(&mut sim, at);
    add(&mut sim, at + Vec2::X * 14.0);
    sim.animals.all[0].life.id = 7;
    (sim.animals.all[1].life.age, sim.animals.all[1].life.mother) = (1.0, 7);
    let apart = |sim: &Sim| sim.animals.all[0].pos.distance(sim.animals.all[1].pos);
    tick(&mut sim, 60 * 15);
    for _ in 0..20 {
        tick(&mut sim, 60);
        assert!(apart(&sim) < 5.5, "{}", apart(&sim));
    }
}
