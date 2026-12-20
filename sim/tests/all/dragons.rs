use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::climate::WINTER;
use taiga_sim::dragons::{Attack, Strike};
use taiga_sim::kills::Grip;
use taiga_sim::young::Life;
use taiga_sim::{Animal, Block, DAY, Input, Point, Sim, TICK};

/// A wide floor with a dragon of so many years in the middle of it, which lives there, and the player so far off.
fn field(years: f32, food: f32, off: f32) -> (Sim, IVec3) {
    let mut sim = common::new(8);
    sim.animals.spawning = false;
    (sim.collapses, sim.flows) = (false, false);
    sim.time = 0.5 * DAY;
    while !sim.world.is_settled() {
        sim.tick(&Input::default());
    }
    sim.time = 0.5 * DAY;
    let feet = sim.player.pos.floor().as_ivec3();
    for (x, z) in (-60..=60).flat_map(|x| (-60..=60).map(move |z| (x, z))) {
        for y in -2..30 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Stone } else { Block::Air });
        }
    }
    let mut dragon = Animal::at(Kind::IceDragon, feet.as_vec3());
    dragon.life = Life::aged(years);
    (dragon.food, dragon.health) = (food, dragon.life.health(dragon.kind));
    sim.animals.all.push(dragon);
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(off, 0.001, 0.5));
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
    let mut cells = (-60..=60).flat_map(|x| (-60..=60).flat_map(move |z| (0..6).map(move |y| IVec3::new(x, y, z))));
    cells.any(|p| sim.world.at(feet + p) == Some(Block::IceBlock))
}

#[test]
fn it_defends_its_lair_with_ice_and_claws() {
    let (mut sim, feet) = field(100.0, 1.0, 20.0);
    let mut ice = false;
    until(&mut sim, 60.0, |sim| {
        ice |= has_ice(sim, feet);
        sim.death.is_some()
    });
    assert_eq!(sim.death, Some("An ice dragon killed you."));
    assert!(ice, "there's none where it landed");
    assert!(sim.animals.all[0].kill.is_none(), "it carries the player home");
}

#[test]
fn its_breath_takes_warmth() {
    let (mut sim, _) = field(100.0, 1.0, 10.0);
    let dragon = &mut sim.animals.all[0];
    let way = (sim.player.pos + Vec3::Y * 1.5 - dragon.mouth()).normalize();
    dragon.attack = Some(Attack { strike: Strike::Cold, time: 0.0, way });
    until(&mut sim, 5.0, |sim| sim.animals.all[0].attack.is_none());
    assert!((30.0..90.0).contains(&sim.vitals.warmth), "{}", sim.vitals.warmth);
}

#[test]
fn a_hungry_one_carries_a_deer_home_and_eats_it() {
    let (mut sim, feet) = field(100.0, 0.5, 45.0);
    // It only hunts where it's below freezing.
    sim.time = WINTER + 4.5 * DAY;
    // The player is where it can't see them.
    for p in (-2..=2).flat_map(|x| (-2..=2).flat_map(move |z| (0..4).map(move |y| IVec3::new(x, y, z)))) {
        if p.x.abs() == 2 || p.z.abs() == 2 || p.y == 3 {
            sim.world.set(feet + IVec3::new(45, 0, 0) + p, Block::Stone);
        }
    }
    sim.animals.all.push(Animal::at(Kind::Deer, feet.as_vec3() + Vec3::new(16.0, 0.0, 14.0)));
    let home = sim.animals.all[0].pos;
    let mut high = 0.0f32;
    until(&mut sim, 90.0, |sim| {
        let [dragon, rest @ ..] = &sim.animals.all[..] else { panic!("it's gone") };
        if let [deer] = rest {
            if dragon.has_in_grip(Grip::Held) {
                assert!(deer.pos.distance(dragon.pos) < 4.0, "it isn't in its claws");
                high = high.max(deer.pos.y - home.y);
            }
            assert!(dragon.food < 0.53 || deer.gone_in() < 2.0, "it ate on the way");
        }
        dragon.food > 0.55
    });
    assert!(high > 1.0, "it didn't fly with it");
    let deer = &sim.animals.all[1];
    assert!(deer.pos.distance(home) < 6.0 && deer.gone_in() < 2.0, "it isn't eaten at home");
}
