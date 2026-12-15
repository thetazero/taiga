use crate::common;
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::burrows::Burrow;
use taiga_sim::climate::{SPRING, WINTER};
use taiga_sim::ecology::Ecology;
use taiga_sim::save::{Batch, Crate, Dropped, Stored};
use taiga_sim::{Animal, Block, Crowd, Cure, DAY, Input, Item, Meat, Sim};

const NOON: f64 = 12.0 / 24.0 * DAY;
const NIGHT: f64 = 23.5 / 24.0 * DAY;

fn new(time: f64) -> Sim {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = time;
    wait(&mut sim, 1);
    sim
}

fn wait(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        (sim.vitals.food, sim.vitals.warmth, sim.vitals.health) = (100.0, 100.0, 100.0);
        sim.tick(&Input::default());
    }
}

/// Add an animal on the ground, where it doesn't hear the player.
fn add(sim: &mut Sim, kind: Kind) {
    let (x, z) = (sim.player.pos.x + 14.0, sim.player.pos.z);
    let y = sim.world.land.ground(x.floor() as i32, z.floor() as i32);
    sim.animals.all.push(Animal::at(kind, (sim.player.pos + Vec3::X * 14.0).with_y(y as f32 + 1.5)));
}

fn burrow(sim: &Sim) -> &Burrow {
    assert_eq!(sim.animals.burrows.len(), 1);
    &sim.animals.burrows[0]
}

fn is_open(sim: &Sim, p: IVec3) -> bool {
    !sim.world.at(p).unwrap().is_solid()
}

#[test]
fn animals_sleep_at_their_hours() {
    for (kind, time, asleep) in
        [(Kind::Deer, NIGHT, true), (Kind::Deer, NOON, false), (Kind::Wolf, NOON, true), (Kind::Wolf, NIGHT, false)]
    {
        let mut sim = new(time);
        add(&mut sim, kind);
        let animal = &mut sim.animals.all[0];
        animal.food = 0.95;
        // Wolves keep their distance. Not into the water on the other side.
        animal.pos.x -= 14.0 + 36.0;
        animal.previous_pos = animal.pos;
        wait(&mut sim, 5);
        assert_eq!(sim.animals.all[0].asleep, asleep, "{kind:?} {time}");
    }
}

#[test]
fn a_burrow_is_dug_slept_in_left_and_dug_out_again() {
    let mut sim = new(NIGHT);
    add(&mut sim, Kind::Hare);
    for _ in 0..90 {
        if sim.animals.all[0].asleep {
            break;
        }
        wait(&mut sim, 1);
    }
    let hare = &sim.animals.all[0];
    assert!(hare.asleep);
    let way = burrow(&sim).way.clone();
    assert!(way.iter().all(|&p| is_open(&sim, p)));
    let bed = *way.last().unwrap();
    assert_eq!((hare.pos + Vec3::Y * 0.1).floor().as_ivec3(), bed);
    assert!(sim.world.at(bed + IVec3::Y).unwrap().is_solid(), "it's under ground");
    let mounds = burrow(&sim).dug.iter().filter(|d| d.1 == Block::Air).count();
    assert!(mounds > 0);

    let loaded = common::load(&sim.save(), 3).unwrap();
    assert_eq!(burrow(&loaded).way, way);
    assert_eq!(burrow(&loaded).dug, burrow(&sim).dug);

    let dug = burrow(&sim).dug.clone();
    sim.cave_in(0);
    for &(p, was) in &dug {
        let buried_alive = p == bed;
        assert!(buried_alive || sim.world.at(p).unwrap().is_solid() == was.is_solid(), "{p} {was:?}");
    }
    // It digs itself out in the morning.
    sim.time = DAY + 8.0 / 24.0 * DAY;
    wait(&mut sim, 60);
    let hare = &sim.animals.all[0];
    let out = way.iter().skip(1).all(|p| (hare.pos + Vec3::Y * 0.1).floor().as_ivec3() != *p);
    assert!(!hare.asleep && out, "{} {bed}", hare.pos);

    // Once it's out, nothing is left after another.
    sim.animals.all.clear();
    sim.cave_in(0);
    for (p, was) in dug {
        assert_eq!(sim.world.at(p).unwrap().is_solid(), was.is_solid());
        if was.is_solid() {
            assert_eq!(sim.world.at(p), Some(was));
            assert!(sim.world.changes().all(|c| c.0 != p), "as if it had never been dug");
        }
    }
}

#[test]
fn a_family_shares_its_burrow() {
    let mut sim = new(NIGHT);
    for _ in 0..3 {
        add(&mut sim, Kind::Hare);
    }
    wait(&mut sim, 120);
    burrow(&sim);
    assert!(sim.animals.all.iter().all(|a| a.asleep));
}

#[test]
fn empty_burrows_go_away_and_holes_of_the_player_stay() {
    let mut sim = new(NOON);
    let feet = sim.player.pos.floor().as_ivec3() + IVec3::new(-12, 0, 0);
    let y = sim.world.land.ground(feet.x, feet.z);
    let hole = feet.with_y(y);
    sim.world.set(hole, Block::Air);
    let near = sim.player.pos + Vec3::X * 14.0;
    sim.settle(Kind::Hare, near).unwrap();
    let dug = burrow(&sim).dug.clone();
    for _ in 0..40 {
        if sim.animals.burrows.is_empty() {
            break;
        }
        wait(&mut sim, 240);
    }
    assert!(sim.animals.burrows.is_empty());
    assert!(dug.iter().all(|&(p, was)| was == Block::Air || !is_open(&sim, p)));
    assert!(is_open(&sim, hole));
}

#[test]
fn chipmunks_and_bears_hibernate_if_they_are_fat() {
    let mut e = Ecology::on(common::land());
    e.advance(&Vec2::ZERO.into(), WINTER - 100.0, &Crowd::default());
    let mut fat = false;
    for chipmunk in e.roamers.iter_mut().filter(|r| matches!(r.kind, Kind::Chipmunk | Kind::Bear)) {
        fat = !fat;
        chipmunk.food = if fat { 0.95 } else { 0.4 };
    }
    e.advance(&Vec2::ZERO.into(), WINTER + 100.0, &Crowd::default());
    let sleeping = |e: &Ecology| e.roamers.iter().filter(|r| r.hibernating).count();
    let before = sleeping(&e);
    assert!(before > 5);
    for r in &e.roamers {
        let hibernates = matches!(r.kind, Kind::Chipmunk | Kind::Bear);
        assert!(!r.hibernating || (hibernates && r.food > 0.65), "{r:?}");
    }
    e.advance(&Vec2::ZERO.into(), SPRING - 100.0, &Crowd::default());
    assert!(sleeping(&e) >= before, "they live on their fat");
    e.advance(&Vec2::ZERO.into(), SPRING + 100.0, &Crowd::default());
    assert_eq!(sleeping(&e), 0);
}

#[test]
fn hibernating_animals_sleep_by_day() {
    let mut sim = new(NOON);
    add(&mut sim, Kind::Chipmunk);
    sim.animals.all[0].hibernating = true;
    wait(&mut sim, 90);
    assert!(sim.animals.all[0].asleep);
    burrow(&sim);
    let loaded = common::load(&sim.save(), 3).unwrap();
    assert!(loaded.animals.all[0].hibernating);
}

#[test]
fn bears_dig_a_den_only_for_the_winter() {
    let mut sim = new(NIGHT);
    add(&mut sim, Kind::Bear);
    wait(&mut sim, 60);
    assert!(sim.animals.all[0].asleep && sim.animals.burrows.is_empty());
    sim.time = NOON;
    sim.animals.all[0].hibernating = true;
    wait(&mut sim, 240);
    let bear = &sim.animals.all[0];
    let den = burrow(&sim);
    let bed = *den.way.last().unwrap();
    assert!(bear.asleep && bear.pos.floor().as_ivec3() == bed, "{} {:?}", bear.pos, den.way);
    assert!(is_open(&sim, bed) && is_open(&sim, bed + IVec3::Y));
    sim.animals.all[0].hibernating = false;
    sim.time = NOON;
    wait(&mut sim, 60);
    assert!(sim.animals.all[0].pos.y > bed.y as f32 + 0.9, "it's still in there");
}

/// Five of something in a crate.
fn stored(at: IVec3, item: Item) -> Crate {
    let batches = vec![Batch { rot: 0.0, count: 5 }];
    Crate { at, stored: Stored { item: item.name().into(), batches, ..Stored::default() } }
}

#[test]
fn rats_tunnel_into_a_pantry_and_eat_unless_its_floor_is_hard() {
    for (floor, gets_in) in [(Block::Dirt, true), (Block::Planks, false), (Block::Stone, false)] {
        let mut sim = new(NIGHT);
        let middle = sim.player.pos.floor().as_ivec3() + IVec3::new(14, 0, 0);
        for (x, z) in (-9..=9).flat_map(|x: i32| (-9..=9).map(move |z: i32| (x, z))) {
            // Up to over the trees, or what's left of them falls on the rat.
            for y in -4..40 {
                let wall = i32::max(x.abs(), z.abs()) == 2 && (0..3).contains(&y);
                let inside = i32::max(x.abs(), z.abs()) <= 2;
                let block = match y {
                    _ if wall || (y == 3 && inside) => Block::Planks,
                    -1 if inside => floor,
                    ..0 => Block::Dirt,
                    _ => Block::Air,
                };
                sim.world.set(middle + IVec3::new(x, y, z), block);
            }
        }
        let meat = Item::Meat(Meat::Game, Cure::Raw);
        sim.world.set(middle, Block::Crate);
        let mut save = sim.save();
        save.state.crates.push(stored(middle, meat));
        let mut sim = common::load(&save, 3).unwrap();
        sim.animals.spawning = false;
        let pos = middle.as_vec3() + Vec3::new(6.5, 0.0, 0.5);
        sim.animals.all.push(Animal::at(Kind::Rat, pos));
        wait(&mut sim, 60);
        let left = sim.crates.get(&middle).map_or(0, |s| s.pile.count());
        assert_eq!(left < 5, gets_in, "{floor:?} {left}");
        assert!(floor == Block::Dirt || (0..3).all(|x| sim.world.at(middle + IVec3::new(x, -1, 0)) == Some(floor)));
    }
}

#[test]
fn hungry_rats_eat_food_that_lies_around_also_by_a_pantry_they_cant_get_into() {
    for (item, food, eats) in [
        (Item::Meat(Meat::Game, Cure::Dried), 0.45, true),
        (Item::Grain, 0.45, true),
        (Item::Grain, 1.0, false),
        (Item::Hide, 0.45, false),
    ] {
        let mut sim = new(NIGHT);
        let middle = sim.player.pos.floor().as_ivec3() + IVec3::new(14, 0, 0);
        for (x, z) in (-9..=9).flat_map(|x: i32| (-9..=9).map(move |z: i32| (x, z))) {
            // Up to over the trees, or what's left of them falls on the rat.
            for y in -4..40 {
                // Planks all around the crate, which is nearer.
                let pantry = IVec3::new(x - 3, y - 1, z).abs().max_element() <= 1;
                let block = if y < 0 { Block::Dirt } else { Block::Air };
                sim.world.set(middle + IVec3::new(x, y, z), if pantry { Block::Planks } else { block });
            }
        }
        let (store, lies) = (middle + IVec3::new(3, 1, 0), middle.as_vec3() + Vec3::new(-2.9, 0.1, 0.9));
        sim.world.set(store, Block::Crate);
        let mut save = sim.save();
        save.state.crates.push(stored(store, Item::Grain));
        save.state.drops.push(Dropped { item: item.name().into(), count: 3, pos: lies.into(), ..Dropped::default() });
        let mut sim = common::load(&save, 3).unwrap();
        sim.animals.spawning = false;
        let mut rat = Animal::at(Kind::Rat, middle.as_vec3() + Vec3::new(6.5, 0.0, 0.5));
        rat.food = food;
        sim.animals.all.push(rat);
        wait(&mut sim, 60);
        let left: u32 = sim.drops.iter().filter(|d| d.item == item).map(|d| d.batch.count).sum();
        assert_eq!(left < 3, eats, "{item:?} {food} {left}");
        assert_eq!(sim.crates[&store].pile.count(), 5);
    }
}

#[test]
fn rats_go_in_by_the_door_rather_than_dig() {
    for has_door in [true, false] {
        let mut sim = new(NIGHT);
        let middle = sim.player.pos.floor().as_ivec3() + IVec3::new(14, 0, 0);
        let ground = (-9..=9).flat_map(|x: i32| (-9..=9).map(move |z: i32| middle + IVec3::new(x, -1, z)));
        let ground: Vec<_> = ground.collect();
        for p in &ground {
            for y in -4..40 {
                let at = *p - middle;
                let out = at.x.abs().max(at.z.abs());
                // The way in is on the far side, so digging would be quicker.
                let is_door = has_door && at.x == -5 && at.z == 0 && y < 2;
                let block = match y {
                    ..0 => Block::Dirt,
                    0..4 if !is_door && (out == 5 || y == 3 && out < 5) => Block::Planks,
                    _ => Block::Air,
                };
                sim.world.set(p.with_y(middle.y + y), block);
            }
        }
        sim.world.set(middle, Block::Crate);
        let mut save = sim.save();
        save.state.crates.push(stored(middle, Item::Grain));
        let mut sim = common::load(&save, 3).unwrap();
        sim.animals.spawning = false;
        sim.animals.all.push(Animal::at(Kind::Rat, middle.as_vec3() + Vec3::new(7.5, 0.0, 0.5)));
        wait(&mut sim, 60);
        assert!(sim.crates.get(&middle).map_or(0, |s| s.pile.count()) < 5, "{has_door}");
        let whole = ground.iter().all(|p| sim.world.at(*p) == Some(Block::Dirt));
        assert_eq!(whole, has_door);
    }
}
