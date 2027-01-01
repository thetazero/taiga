use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::climate::WINTER;
use taiga_sim::dragons::{Attack, Strike};
use taiga_sim::kills::Grip;
use taiga_sim::young::Life;
use taiga_sim::{Action, Animal, Block, DAY, Input, Point, Sim, TICK};

/// How far the floor reaches to each side.
const WIDE: i32 = 32;

/// A wide floor with a dragon of so many years in the middle of it, which lives there, and the player so far off.
fn field(years: f32, food: f32, off: f32) -> (Sim, IVec3) {
    let mut sim = common::new(4);
    sim.animals.spawning = false;
    (sim.collapses, sim.flows) = (false, false);
    sim.time = 0.5 * DAY;
    common::settle(&mut sim);
    sim.time = 0.5 * DAY;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    for (x, z) in (-WIDE..=WIDE).flat_map(|x| (-WIDE..=WIDE).map(move |z| (x, z))) {
        for y in -2..24 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air });
        }
    }
    let mut dragon = Animal::at(Kind::IceDragon, feet.as_vec3());
    dragon.life = Life::aged(years);
    (dragon.food, dragon.health) = (food, dragon.life.health(dragon.kind));
    sim.entities.animals.push(dragon);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(off, 0.001, 0.5));
    (sim, feet)
}

fn until(sim: &mut Sim, seconds: f32, done: impl FnMut(&Sim) -> bool) {
    let mut done = done;
    for _ in 0..(seconds / TICK) as u32 {
        sim.tick(&Input::default());
        if done(sim) {
            return;
        }
    }
    panic!("it didn't in {seconds} s");
}

fn has_ice(sim: &Sim, feet: IVec3) -> bool {
    let mut cells =
        (-WIDE..=WIDE).flat_map(|x| (-WIDE..=WIDE).flat_map(move |z| (0..6).map(move |y| IVec3::new(x, y, z))));
    cells.any(|p| sim.world.at(feet + p) == Some(Block::IceBlock))
}

#[test]
fn it_defends_its_lair_with_ice_and_claws() {
    let (mut sim, feet) = field(100.0, 1.0, 20.0);
    let mut ice = false;
    until(&mut sim, 60.0, |sim| {
        ice = ice || has_ice(sim, feet);
        sim.entities.me.death.is_some()
    });
    assert_eq!(sim.died_of().as_deref(), Some("An ice dragon killed you."));
    assert!(ice, "there's none where it landed");
    assert!(sim.entities.animals[0].kill.is_none(), "it carries the player home");
}

#[test]
fn its_breath_takes_warmth() {
    let (mut sim, _) = field(100.0, 1.0, 10.0);
    let dragon = &mut sim.entities.animals[0];
    let way = (sim.entities.me.player.pos + Vec3::Y * 1.5 - dragon.mouth()).normalize();
    dragon.attack = Some(Attack { strike: Strike::Cold, time: 0.0, way });
    until(&mut sim, 5.0, |sim| sim.entities.animals[0].attack.is_none());
    assert!((30.0..90.0).contains(&sim.entities.me.vitals.warmth), "{}", sim.entities.me.vitals.warmth);
}

#[test]
fn a_hungry_one_catches_a_deer() {
    let (mut sim, feet) = field(100.0, 0.4, 20.0);
    // It only hunts where it's below freezing.
    sim.time = WINTER + 4.5 * DAY;
    // In a pen, so that it's quick.
    for (x, z) in (-16i32..=16).flat_map(|x| (-16i32..=16).map(move |z| (x, z))) {
        if x.abs().max(z.abs()) == 16 {
            (0..4).for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Stone));
        }
    }
    // Or it'd hunt the player.
    sim.rules.cheats = true;
    sim.act(&Action::Spectate);
    sim.entities.animals.push(Animal::at(Kind::Deer, feet.as_vec3() + Vec3::new(12.0, 0.0, 8.0)));
    until(&mut sim, 60.0, |sim| sim.entities.animals[0].has_in_grip(Grip::Held));
    assert!(sim.entities.animals[1].is_dead());
}
