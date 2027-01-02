use crate::common::{self, butcher};
use glam::{IVec3, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Piece, Point, Sim};

pub const DAYTIME: f64 = 12.0 / 24.0 * DAY;
pub const NIGHT: f64 = 23.0 / 24.0 * DAY;
pub const fn raw_fish(piece: Piece) -> Item {
    Item::Meat(Meat::Fish(piece), Cure::Raw)
}

/// The middle of a lake, with the player on a post in it, and where they stand.
pub fn lake(time: f64) -> (Sim, IVec3) {
    let IVec3 { x, z, .. } = common::lake();
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = time;
    sim.world.prepare(x, z);
    let feet = IVec3::new(x, WATER_LEVEL + 1, z);
    sim.world.set(feet - IVec3::Y, Block::Stone);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    common::settle(&mut sim);
    (sim, feet)
}

pub fn add(sim: &mut Sim, feet: IVec3, at: [f32; 3]) {
    add_kind(sim, Kind::Perch, feet, at);
}

pub fn add_kind(sim: &mut Sim, kind: Kind, feet: IVec3, at: [f32; 3]) {
    sim.entities.animals.push(Animal::at(kind, feet.as_vec3() + Vec3::from(at) + Vec3::new(0.5, 0.0, 0.5)));
}

pub fn wait(sim: &mut Sim, seconds: u32) {
    for _ in 0..seconds * 60 {
        wait_a_tick(sim);
    }
}

fn wait_a_tick(sim: &mut Sim) {
    (sim.entities.me.vitals.food, sim.entities.me.vitals.warmth) = (100.0, 100.0);
    sim.tick(&Input::default());
}

fn is_wet(sim: &Sim, fish: &Animal) -> bool {
    sim.world.at((fish.pos + Vec3::Y * 0.2).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn fish_stay_in_the_water() {
    for (time, asleep) in [(DAYTIME, false), (NIGHT, true)] {
        let (mut sim, feet) = lake(time);
        for i in 0..6 {
            add(&mut sim, feet, [i as f32 - 3.0, -2.0, 5.0]);
        }
        let start: Vec<_> = sim.entities.animals.iter().map(|a| a.pos).collect();
        for _ in 0..30 {
            wait(&mut sim, 1);
            assert_eq!(sim.entities.animals.len(), 6);
            assert!(sim.entities.animals.iter().all(|a| is_wet(&sim, a) && a.health == a.kind.health()));
        }
        assert!(sim.entities.animals.iter().all(|a| a.asleep == asleep));
        let swam = sim.entities.animals.iter().zip(&start).filter(|(a, p)| a.walked > 10.0 && a.pos != **p).count();
        assert!(if asleep { swam == 0 } else { swam == 6 }, "{swam}");
    }
}

#[test]
fn fish_can_be_speared_and_eaten() {
    for (kind, meat) in
        [(Kind::Perch, (Piece::Medium, 2)), (Kind::Salmon, (Piece::Medium, 8)), (Kind::Pike, (Piece::Large, 1))]
    {
        let (mut sim, feet) = lake(DAYTIME);
        sim.entities.me.inventory.add(Item::Spear, 1);
        add_kind(&mut sim, kind, feet, [0.0, -0.8, -2.0]);
        let fish = sim.entities.animals[0].pos + Vec3::Y * 0.2;
        let to = fish - sim.entities.me.player.eye(1.0);
        sim.entities.me.player.look(0.0, (to.y / to.length()).asin());
        sim.tick(&Input { dig: true, ..Default::default() });
        wait(&mut sim, 4);
        butcher(&mut sim);
        assert_eq!(sim.entities.me.inventory.count(raw_fish(meat.0)), meat.1, "{kind:?}");
    }
}

/// A pike, and two other fish near it. Returns how many of those are left after a while, and how fed the pike is.
fn hunt(food: f32, kind: Kind, young: bool) -> (usize, f32) {
    let (mut sim, feet) = lake(DAYTIME);
    add_kind(&mut sim, Kind::Pike, feet, [0.0, -2.0, 12.0]);
    sim.entities.animals[0].food = food;
    for x in [-1.0, 1.0] {
        add_kind(&mut sim, kind, feet, [x, -2.0, 20.0]);
        let fish = sim.entities.animals.last_mut().unwrap();
        if young {
            // One that was just born is worth nothing yet.
            fish.life.age /= 4.0;
            fish.health = fish.life.health(kind);
        }
    }
    wait(&mut sim, 15);
    let pike = sim.entities.animals.iter().find(|a| a.kind == Kind::Pike).unwrap();
    // It leaves nothing.
    assert!(sim.entities.drops.is_empty() && is_wet(&sim, pike));
    (sim.entities.animals.iter().filter(|a| a.kind == kind).count(), pike.food)
}

#[test]
fn hungry_pike_hunt_perch_and_no_salmon() {
    let (left, food) = hunt(0.2, Kind::Perch, false);
    assert!(left < 2 && food > 0.5, "{left} {food}");
    assert_eq!(hunt(0.95, Kind::Perch, false), (2, 0.95));
    // Not even young ones.
    assert_eq!(hunt(0.2, Kind::Salmon, true), (2, 0.2));
}

#[test]
fn perch_flee_from_pike() {
    let (mut sim, feet) = lake(DAYTIME);
    add_kind(&mut sim, Kind::Pike, feet, [0.0, -2.0, 12.0]);
    sim.entities.animals[0].food = 1.0;
    add(&mut sim, feet, [0.0, -2.0, 14.0]);
    wait(&mut sim, 3);
    let all = &sim.entities.animals;
    assert!(all[0].pos.distance(all[1].pos) > 4.0);
}

/// How high over the lake salmon got, and the sim after that.
fn leaping(frozen: bool) -> (f32, Sim) {
    let (mut sim, feet) = lake(DAYTIME);
    // Walled in, so that they don't just swim out from under the ice.
    for (x, z) in (-16i32..=16).flat_map(|x| (-16i32..=16).map(move |z| (x, z))) {
        let ys = match x.abs().max(z.abs()) {
            16 => -14..3,
            _ if frozen => -1..0,
            _ => 0..0,
        };
        ys.for_each(|y| sim.world.set(feet + IVec3::new(x, y, z), Block::Stone));
    }
    // The player's post is in the way too.
    if !frozen {
        sim.world.set(feet - IVec3::Y, Block::Water);
    }
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(-15.5, 3.001, -15.5));
    for i in 0..6 {
        add_kind(&mut sim, Kind::Salmon, feet, [i as f32 - 3.0, -3.0, 8.0]);
    }
    let mut highest = f32::MIN;
    for _ in 0..100 * 60 {
        wait_a_tick(&mut sim);
        let heights = sim.entities.animals.iter().map(|a| a.pos.y - feet.y as f32);
        highest = heights.fold(highest, f32::max);
    }
    (highest, sim)
}

#[test]
fn salmon_leap_out_of_the_water_and_back() {
    let (highest, mut sim) = leaping(false);
    assert!((0.6..2.0).contains(&highest), "{highest}");
    wait(&mut sim, 1);
    assert_eq!(sim.entities.animals.len(), 6);
    let mut settled = sim.entities.animals.iter().filter(|a| a.leap.is_none());
    assert!(settled.all(|a| is_wet(&sim, a) && a.health == a.kind.health()));
}

#[test]
fn salmon_stay_under_ice() {
    let (highest, _) = leaping(true);
    assert!(highest < -1.0, "{highest}");
}

#[test]
fn fish_flee_from_swimmers() {
    let (mut sim, feet) = lake(DAYTIME);
    add(&mut sim, feet, [0.0, -2.0, -1.0]);
    sim.entities.me.player.pos.x += 1.5;
    wait(&mut sim, 5);
    assert!(sim.entities.animals[0].pos.distance(sim.entities.me.player.pos) > 2.0);
}

#[test]
fn fish_die_out_of_water() {
    let (mut sim, feet) = lake(DAYTIME);
    for (x, z) in (-8..=8).flat_map(|x| (-8..=8).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
    }
    add(&mut sim, feet, [1.0, 0.0, 0.0]);
    wait(&mut sim, 5);
    assert!(!sim.entities.animals[0].is_dead());
    wait(&mut sim, 15);
    assert!(sim.entities.animals[0].is_dead());
}

#[test]
fn fish_wriggle_back_into_water_nearby() {
    let (mut sim, feet) = lake(DAYTIME);
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
    }
    add(&mut sim, feet, [1.0, 0.0, 0.0]);
    wait(&mut sim, 20);
    assert!(sim.entities.animals.iter().any(|a| is_wet(&sim, a)));
}

#[test]
fn ice_does_not_catch_fish() {
    let (mut sim, feet) = lake(DAYTIME);
    add(&mut sim, feet, [0.0, -0.9, -4.0]);
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, -1, z), Block::Stone);
    }
    wait(&mut sim, 5);
    let fish = &sim.entities.animals[0];
    assert!(is_wet(&sim, fish) && fish.health == fish.kind.health());
}

/// Throw a spear into a lake, and wait until it's still.
fn throw_in(pitch: f32, depth: Option<i32>) -> (Sim, IVec3) {
    let (mut sim, feet) = lake(DAYTIME);
    if let Some(depth) = depth {
        for (x, z) in (-4..=4).flat_map(|x| (-20..=4).map(move |z| (x, z))) {
            sim.world.set(feet + IVec3::new(x, -1 - depth, z), Block::Stone);
        }
    }
    sim.entities.me.inventory.add(Item::Spear, 1);
    sim.entities.me.player.look(0.0, pitch);
    for _ in 0..30 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    wait(&mut sim, 15);
    (sim, feet)
}

#[test]
fn spears_sink_and_stand_in_the_bottom() {
    for (pitch, depth) in [(-0.3, Some(1)), (-0.6, Some(2)), (-0.1, Some(3)), (-0.3, None), (-0.8, None)] {
        let (mut sim, _) = throw_in(pitch, depth);
        let [spear] = &sim.entities.drops[..] else { panic!("{} drops", sim.entities.drops.len()) };
        let at = spear.pos;
        assert!(!spear.flying && sim.world.is_in_water(at), "{pitch} {depth:?}");
        assert!(
            sim.world.at((at - Point::from(Vec3::Y * 0.1)).floor().as_ivec3()).is_some_and(Block::is_solid),
            "{pitch} {depth:?}"
        );
        assert!(spear.points.is_some_and(|way| way.y < -0.7), "{pitch} {depth:?} {:?}", spear.points);
        wait(&mut sim, 5);
        assert_eq!(sim.entities.drops[0].pos, at);
        // Whoever gets there has it back.
        sim.entities.me.player.pos = at;
        sim.tick(&Input::default());
        assert!(sim.entities.drops.is_empty() && sim.entities.me.inventory.count(Item::Spear) == 1);
    }
}

#[test]
fn dropped_spears_sink_but_other_things_float() {
    let (mut sim, feet) = lake(DAYTIME);
    for item in [Item::Spear, Item::Stick] {
        sim.entities.me.inventory.add(item, 1);
        sim.throw(true);
        wait(&mut sim, 1);
    }
    wait(&mut sim, 15);
    let y = |item| sim.entities.drops.iter().find(|d| d.item() == item).map(|d| d.pos.y - feet.y as f32);
    assert!(y(Item::Spear).unwrap() < -2.0 && y(Item::Stick).unwrap() > -0.5);
    assert!(sim.entities.drops.iter().all(|d| d.points.is_none()));
}

#[test]
fn arrows_float() {
    let (mut sim, feet) = lake(DAYTIME);
    sim.entities.me.inventory.add(Item::Bow, 1);
    sim.entities.me.inventory.add(Item::Arrow, 1);
    sim.entities.me.player.look(0.0, -0.6);
    for _ in 0..80 {
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    wait(&mut sim, 15);
    let [arrow] = &sim.entities.drops[..] else { panic!("{} drops", sim.entities.drops.len()) };
    assert!(!arrow.flying && arrow.points.is_none() && arrow.pos.y > feet.y as f32 - 0.5);
}
