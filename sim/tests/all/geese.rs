use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::nests::Nest;
use taiga_sim::{Animal, Block, DAY, Flat, Input, Player, Point, Sim};

const NOON: f64 = 0.5 * DAY;
/// How far from the middle of the pond the player is.
const SHORE: f32 = 34.0;

/// A big pond, with the player on its shore. Returns its middle, on the water.
fn pond() -> (Sim, Point) {
    let mut sim = common::new(5);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, z) in (-38i32..=38).flat_map(|x| (-38i32..=38).map(move |z| (x, z))) {
        let is_wet = x.abs().max(z.abs()) <= 30;
        for y in -5..24 {
            let block = match y {
                0.. => Block::Air,
                -4..0 if is_wet => Block::Water,
                _ => Block::Dirt,
            };
            sim.world.set(middle + IVec3::new(x, y, z), block);
        }
    }
    let middle = middle.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    sim.entities.me.player = Player::at(middle - Vec3::X * SHORE);
    sim.time = NOON;
    tick(&mut sim, 30);
    (sim, middle.into())
}

fn add(sim: &mut Sim, at: Flat) {
    let pos = sim.world.place_to_float(at).expect("there's open water");
    sim.entities.animals.push(Animal::at(Kind::Goose, pos));
}

fn tick(sim: &mut Sim, ticks: u32) {
    for _ in 0..ticks {
        sim.heal();
        sim.tick(&Input::default());
    }
}

fn geese(sim: &Sim) -> impl Iterator<Item = &Animal> {
    sim.entities.animals.iter().filter(|a| a.kind == Kind::Goose)
}

fn is_afloat(sim: &Sim, a: &Animal) -> bool {
    sim.world.at((a.pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn geese_stay_on_the_water_together() {
    let (mut sim, middle) = pond();
    for i in 0..5 {
        add(&mut sim, middle.xz() + Vec2::from_angle(i as f32) * 4.0);
    }
    let mut afloat = 0;
    for _ in 0..60 {
        sim.time = NOON;
        tick(&mut sim, 60);
        afloat += geese(&sim).filter(|a| is_afloat(&sim, a)).count();
    }
    // Of 300, so mostly.
    assert!(afloat > 150, "{afloat}");
    let first = sim.entities.animals[0].pos;
    assert!(geese(&sim).all(|a| a.pos.distance(first) < 30.0));
}

#[test]
fn geese_fly_from_the_player_to_other_water() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz());
    tick(&mut sim, 1);
    let start = sim.entities.animals[0].pos;
    sim.entities.me.player.pos = start + Vec3::X * 2.0;
    tick(&mut sim, 1);
    sim.entities.me.player = Player::at(middle - Point::from(Vec3::X * SHORE));
    let landed = (0..12 * 60).any(|_| {
        tick(&mut sim, 1);
        let goose = &sim.entities.animals[0];
        goose.pos.distance(start) > 12.0 && is_afloat(&sim, goose)
    });
    assert!(landed, "{start} {}", sim.entities.animals[0].pos);
}

#[test]
fn a_flock_bursts_up_and_lands_together() {
    let (mut sim, middle) = pond();
    for i in 0..6 {
        add(&mut sim, middle.xz() + Vec2::from_angle(i as f32) * 3.0);
    }
    tick(&mut sim, 1);
    let from = sim.entities.animals[0].pos;
    sim.entities.me.player.pos = from + Vec3::X * 2.0;
    tick(&mut sim, 1);
    sim.entities.me.player = Player::at(middle - Point::from(Vec3::X * SHORE));
    // They're up from the next tick on.
    tick(&mut sim, 1);
    assert_eq!(geese(&sim).filter(|a| a.airborne > 0.0).count(), 6);
    let down = (0..12 * 60).any(|_| {
        tick(&mut sim, 1);
        geese(&sim).all(|a| a.airborne == 0.0)
    });
    let first = sim.entities.animals[0].pos;
    assert!(down && first.distance(from) > 8.0, "{from} {first}");
    let apart = geese(&sim).map(|a| a.pos.distance(first)).fold(0.0, f32::max);
    assert!(apart < 16.0, "{apart}");
}

#[test]
fn geese_flee_from_what_jays_warn_of() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz() + Vec2::X * 14.0);
    let start = sim.entities.animals[0].pos;
    // Farther than the goose notices it itself.
    let wolf = middle + Vec3::X * 32.0;
    sim.entities.animals.push(Animal::at(Kind::Wolf, wolf));
    sim.entities.animals.push(Animal::at(Kind::Jay, middle + Vec3::X * 33.0 + Vec3::Z * 6.0));
    tick(&mut sim, 180);
    assert!(geese(&sim).next().unwrap().pos.distance(wolf) > start.distance(wolf) + 3.0);
}

#[test]
fn geese_nest_ashore() {
    let (mut sim, middle) = pond();
    sim.animals.ecology.nests = vec![Nest::new(Kind::Goose, 900_000, middle.xz() + Vec2::X * 20.0)];
    tick(&mut sim, 600);
    let place = sim.animals.ecology.nests[0].place.expect("there's a place for it");
    assert!(sim.world.at(place).is_some_and(Block::is_nest));
    assert!(!sim.world.at(place - IVec3::Y).is_some_and(Block::is_water));
}

#[test]
fn geese_come_back_to_land_on_water() {
    let (mut sim, goal) = pond();
    sim.add_flock(goal + Vec3::new(20.0, 45.0, 180.0), 6, false, Some(goal));
    // They're not lost if it's saved meanwhile.
    let save = sim.save();
    assert_eq!(save.state.animals.iter().filter(|a| a.kind == "goose").count(), 6);
    let landed = (0..40 * 60).any(|_| {
        tick(&mut sim, 1);
        geese(&sim).filter(|a| is_afloat(&sim, a)).count() == 6
    });
    assert!(landed && sim.animals.flocks.is_empty());
}

#[test]
fn goslings_swim_after_their_mother() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz());
    add(&mut sim, middle.xz() + Vec2::X * 14.0);
    sim.entities.animals[0].life.id = 7;
    (sim.entities.animals[1].life.age, sim.entities.animals[1].life.mother) = (1.0, 7);
    tick(&mut sim, 15 * 60);
    for _ in 0..20 {
        tick(&mut sim, 60);
        let apart = sim.entities.animals[0].pos.distance(sim.entities.animals[1].pos);
        assert!(apart < 8.0, "{apart}");
    }
}

#[test]
fn a_flock_goes_for_a_swim_elsewhere_and_comes_back() {
    let (mut sim, middle) = pond();
    // Another pond, with land between.
    let other = middle + Vec3::X * -92.0;
    let corner = other.floor().as_ivec3();
    for (x, z) in (-14i32..=14).flat_map(|x| (-14i32..=14).map(move |z| (x, z))) {
        for y in -5..24 {
            let block = match y {
                0.. => Block::Air,
                -4..0 => Block::Water,
                _ => Block::Dirt,
            };
            sim.world.set(corner + IVec3::new(x, y, z), block);
        }
    }
    for i in 0..5 {
        add(&mut sim, middle.xz() + Vec2::from_angle(i as f32) * 4.0);
    }
    // Late enough that each that goes is gone by then.
    let is_out = |sim: &mut Sim, hour: f64| {
        let day = (sim.time / DAY).floor() + 1.0;
        sim.time = (day + hour / 24.0) * DAY;
        (0..2 * 60).any(|_| {
            tick(sim, 1);
            !sim.animals.flocks.is_empty()
        })
    };
    let lands = |sim: &mut Sim| {
        let landed = (0..60 * 60).any(|_| {
            tick(sim, 1);
            sim.animals.flocks.is_empty() && geese(sim).all(|a| a.airborne == 0.0)
        });
        assert!(landed && geese(sim).count() == 5);
        sim.entities.animals.iter().find(|a| a.kind == Kind::Goose).unwrap().pos
    };
    assert!((0..12).any(|_| is_out(&mut sim, 19.6)), "it goes out now and then");
    let there = lands(&mut sim);
    assert!(there.distance(middle) > 50.0, "{there}");
    assert!(is_out(&mut sim, 7.1), "it always comes back");
    let back = lands(&mut sim);
    assert!(back.distance(middle) < 45.0, "{back}");
}
