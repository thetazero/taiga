use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::Flat;
use taiga_sim::Point;
use taiga_sim::animals::Kind;
use taiga_sim::nests::Nest;
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Player, Sim, Sound};

const NOON: f64 = 0.5 * DAY;
/// How far from the middle of the pond the player is.
const SHORE: f32 = 34.0;

/// A big pond, with the player on its shore. Returns its middle, on the water.
fn pond() -> (Sim, Point) {
    let mut sim = common::new(5);
    sim.animals.spawning = false;
    sim.collapses = false;
    let middle = sim.player.pos.floor().as_ivec3();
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
    sim.player = Player::at(middle - Vec3::X * SHORE);
    sim.time = NOON;
    tick(&mut sim, 30);
    (sim, middle.into())
}

fn add(sim: &mut Sim, at: Flat) {
    let pos = sim.world.place_to_float(at.into()).expect("there's open water");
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
    let first = sim.animals.all[0].pos;
    assert!(geese(&sim).all(|a| a.pos.distance(first) < 30.0));
}

#[test]
fn geese_fly_from_the_player_to_other_water() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz());
    tick(&mut sim, 1);
    let start = sim.animals.all[0].pos;
    sim.player.pos = start + Vec3::X * 2.0;
    tick(&mut sim, 1);
    sim.player = Player::at(middle - Point::from(Vec3::X * SHORE));
    let landed = (0..12 * 60).any(|_| {
        tick(&mut sim, 1);
        let goose = &sim.animals.all[0];
        goose.pos.distance(start) > 12.0 && is_afloat(&sim, goose)
    });
    assert!(landed, "{start} {}", sim.animals.all[0].pos);
}

#[test]
fn geese_flee_from_what_jays_warn_of() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz() + Vec2::X * 14.0);
    let start = sim.animals.all[0].pos;
    // Farther than the goose notices it itself.
    let wolf = middle + Vec3::X * 32.0;
    sim.animals.all.push(Animal::at(Kind::Wolf, wolf));
    sim.animals.all.push(Animal::at(Kind::Jay, middle + Vec3::X * 33.0 + Vec3::Z * 6.0));
    tick(&mut sim, 180);
    assert!(geese(&sim).next().unwrap().pos.distance(wolf) > start.distance(wolf) + 3.0);
}

#[test]
fn geese_nest_ashore() {
    let (mut sim, middle) = pond();
    sim.animals.ecology.nests = vec![Nest::new(Kind::Goose, 900_000, Flat::from(middle.xz() + Vec2::X * 20.0))];
    tick(&mut sim, 600);
    let place = sim.animals.ecology.nests[0].place.expect("there's a place for it");
    assert!(sim.world.at(place).is_some_and(Block::is_nest));
    assert!(!sim.world.at(place - IVec3::Y).is_some_and(Block::is_water));
}

#[test]
fn geese_give_meat() {
    let (mut sim, middle) = pond();
    add(&mut sim, middle.xz());
    sim.animals.all[0].health = 0.0;
    tick(&mut sim, 3 * 60);
    let meat = Item::Meat(Meat::Game, Cure::Raw);
    assert!(sim.animals.all.is_empty());
    assert!(sim.drops.iter().any(|d| d.item == meat && d.batch.count == 2));
}

#[test]
fn geese_fly_south_in_autumn() {
    let (mut sim, middle) = pond();
    for i in 0..5 {
        add(&mut sim, middle.xz() + Vec2::from_angle(i as f32) * 4.0);
    }
    // When all of them have to be gone, and none fly by.
    sim.time = 9.0 * DAY;
    sim.animals.spawning = true;
    let mut honked = false;
    for _ in 0..8 * 60 {
        tick(&mut sim, 1);
        honked |= sim.noises.iter().any(|n| n.sound == Sound::Honk);
    }
    assert!(honked);
    assert_eq!(geese(&sim).count(), 0);
    let flying: Vec<_> = sim.animals.flocks.iter().flat_map(|f| &f.geese).collect();
    assert_eq!(flying.len(), 5);
    for goose in flying {
        assert!(goose.velocity.z > 0.0 && goose.pos.z > middle.z + 10.0, "{middle} {}", goose.pos);
        assert!(goose.pos.y > middle.y + 5.0, "{middle} {}", goose.pos);
    }
}

#[test]
fn geese_come_back_to_land_on_water() {
    let (mut sim, goal) = pond();
    sim.add_flock(Point::from(goal + Vec3::new(20.0, 45.0, 180.0)), 6, false, Some(goal.into()));
    // They're not lost if it's saved meanwhile.
    let save = sim.save();
    assert_eq!(save.state.roamers.iter().filter(|r| r.kind == "goose").count(), 6);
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
    sim.animals.all[0].life.id = 7;
    (sim.animals.all[1].life.age, sim.animals.all[1].life.mother) = (1.0, 7);
    tick(&mut sim, 15 * 60);
    for _ in 0..20 {
        tick(&mut sim, 60);
        let apart = sim.animals.all[0].pos.distance(sim.animals.all[1].pos);
        assert!(apart < 8.0, "{apart}");
    }
}
