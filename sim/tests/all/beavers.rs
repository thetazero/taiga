use crate::common::{self, butcher};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Point, Sim, Sound, Stage};

/// A shore in summer, with a beaver on land by it, and the player far off.
fn shore() -> (Sim, Point) {
    let land = common::land();
    let deep = |x: i32, z: i32| land.ground(x, z) <= WATER_LEVEL - 3 && land.level(x, z) == WATER_LEVEL;
    let dry = |x: i32, z: i32| (WATER_LEVEL..WATER_LEVEL + 2).contains(&land.ground(x, z));
    let mut places = (-60..60).flat_map(|x| (-60..60).map(move |z| (x * 8 + 1, z * 8)));
    let (x, z) = places
        .find(|&(x, z)| (0..4).all(|i| dry(x - i, z)) && (8..20).all(|i| (-8..=8).all(|side| deep(x + i, z + side))))
        .expect("there's a shore");
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.time = 12.0 / 24.0 * DAY;
    sim.player.pos = sim.world.prepare(x - 25, z);
    common::settle(&mut sim);
    let feet = sim.world.prepare(x, z);
    sim.animals.all.clear();
    sim.animals.all.push(Animal::at(Kind::Beaver, feet));
    (sim, feet)
}

fn tick(sim: &mut Sim) {
    (sim.vitals.food, sim.vitals.warmth) = (100.0, 100.0);
    sim.tick(&Input::default());
}

fn swims(sim: &Sim) -> bool {
    sim.world.at((sim.animals.all[0].pos + Vec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::is_water)
}

#[test]
fn beavers_go_in_and_out_of_the_water() {
    let (mut sim, start) = shore();
    let (mut swam, mut changes, mut was) = (0, 0, false);
    let seconds = 400;
    for _ in 0..seconds * 60 {
        sim.time = 12.0 / 24.0 * DAY;
        sim.animals.all[0].food = 0.9;
        tick(&mut sim);
        let now = swims(&sim);
        swam += usize::from(now);
        changes += usize::from(now != was);
        was = now;
        let beaver = &sim.animals.all[0];
        assert!(!now || beaver.velocity.y.abs() < 9.0);
        assert!(beaver.pos.distance(start) < 80.0, "{} {start}", beaver.pos);
    }
    assert!(swam > seconds * 6 && swam < seconds * 54, "{swam}");
    assert!((4..200).contains(&changes), "{changes}");
}

#[test]
fn beavers_flee_into_the_water() {
    let (mut sim, feet) = shore();
    sim.player.pos = Point::from(feet - Point::from(Vec3::X * 2.5));
    sim.player.pos.y += 0.5;
    let mut slaps = 0;
    for _ in 0..8 * 60 {
        tick(&mut sim);
        for noise in sim.noises.iter().filter(|n| n.sound == Sound::Slap) {
            slaps += 1;
            assert!(noise.at.distance(sim.animals.all[0].pos) < 1.5);
        }
    }
    assert!(swims(&sim), "{} {feet}", sim.animals.all[0].pos);
    // Not all the time that it flees.
    assert!((1..=2).contains(&slaps), "{slaps}");
}

#[test]
fn beavers_float_and_get_on_top_of_ice() {
    let (mut sim, feet) = shore();
    let at = sim.world.place_to_float(feet.xz() + Vec2::X * 14.0).unwrap();
    sim.animals.all[0] = Animal::at(Kind::Beaver, at - Point::from(Vec3::Y * 1.5));
    for _ in 0..3 * 60 {
        tick(&mut sim);
    }
    let pos = sim.animals.all[0].pos;
    assert!(swims(&sim) && (pos.y - at.y).abs() < 0.05, "{pos} {at}");
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        sim.world.set(pos.floor().as_ivec3() + IVec3::new(x, 0, z), Block::ThickIce);
    }
    tick(&mut sim);
    assert!(sim.animals.all[0].pos.y >= WATER_LEVEL as f32 + 1.0);
}

#[test]
fn beavers_can_be_hunted() {
    let (mut sim, feet) = shore();
    sim.player.pos = Point::from(feet - Point::from(Vec3::X * 2.0));
    sim.player.pos.y = feet.y;
    sim.inventory.add(Item::Spear, 1);
    let to = feet + Vec3::Y * 0.25 - sim.player.eye(1.0);
    sim.player.look(90f32.to_radians(), (to.y / to.length()).asin());
    sim.tick(&Input { dig: true, ..Default::default() });
    for _ in 0..4 * 60 {
        tick(&mut sim);
    }
    butcher(&mut sim);
    assert_eq!(sim.inventory.count(Item::Meat(Meat::Game, Cure::Raw)), 2);
    assert_eq!(sim.inventory.count(Item::Fur), 1);
}

fn pile(sim: &Sim, i: usize) -> usize {
    sim.world.pile_of(&sim.animals.ecology.lodges.all[i])
}

fn clear_pile(sim: &mut Sim, i: usize) {
    let stack = sim.animals.ecology.lodges.all[i].stack.clone();
    for p in stack {
        if sim.world.at(p) == Some(Block::Branches) {
            sim.world.set(p, Block::Water);
        }
    }
}

/// The stumps around a lodge.
fn stumps(sim: &Sim, i: usize) -> Vec<IVec3> {
    let middle = sim.animals.ecology.lodges.all[i].middle;
    let columns = (-34..=34).flat_map(|x| (-34..=34).map(move |z| (x, z)));
    let cells = columns.flat_map(|(x, z)| (-4..12).map(move |y| middle + IVec3::new(x, y, z)));
    cells.filter(|p| sim.world.at(*p) == Some(Block::Stump)).collect()
}

/// A lodge on a day of the year, with the player some blocks behind it, and no animals but a beaver
/// that's just come up in front of it.
fn lodge(day: f64, far: f32) -> (Sim, usize) {
    let mut sim = common::new(5);
    sim.time = day * DAY;
    sim.tick(&Input::default());
    let lodges = &sim.animals.ecology.lodges.all;
    // At a lake: ponds have all kinds of banks.
    let at_lake = |i: &usize| lodges[*i].middle.y <= WATER_LEVEL + 1;
    let i =
        (0..lodges.len()).filter(at_lake).min_by_key(|&i| lodges[i].middle.length_squared()).expect("there are some");
    let (middle, out) = (lodges[i].middle, lodges[i].out);
    let behind = |far: f32| (middle.x - out.x * far as i32, middle.z - out.z * far as i32);
    // It's only caught up once all the land around it is loaded.
    let (x, z) = behind(5.0);
    sim.player.pos = sim.world.prepare(x, z);
    let is_caught_up = |sim: &Sim| sim.animals.ecology.lodges.all[i].until.is_some_and(|until| until >= day * DAY);
    for _ in 0..3000 {
        if sim.world.is_settled() && is_caught_up(&sim) {
            break;
        }
        tick(&mut sim);
    }
    assert!(is_caught_up(&sim), "its land is never all loaded");
    let (x, z) = behind(far);
    sim.player.pos = sim.world.prepare(x, z);
    common::settle(&mut sim);
    let l = &sim.animals.ecology.lodges.all[i];
    let at = (l.middle + l.out * 6).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    sim.animals.spawning = false;
    sim.animals.all = vec![Animal::at(Kind::Beaver, at)];
    (sim, i)
}

#[test]
fn lodges_are_dry_inside_with_a_way_in_from_underwater() {
    for day in [1.5, 12.5] {
        let (mut sim, i) = lodge(day, 30.0);
        // It would break the ice.
        sim.animals.all.clear();
        for _ in 0..10 * 60 {
            tick(&mut sim);
        }
        let l = &sim.animals.ecology.lodges.all[i];
        let at = |p: IVec3| sim.world.at(p).unwrap();
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            let p = l.middle + IVec3::new(x, 0, z);
            assert_eq!(
                (at(p), at(p + IVec3::Y), at(p + IVec3::Y * 2)),
                (Block::Air, Block::Air, Block::Lodge),
                "{day}"
            );
        }
        let way_in = at(l.middle + l.out - IVec3::Y);
        assert!(way_in == Block::Water || (day > 9.0 && way_in.is_ice()), "{day}: {way_in:?}");
        assert!((1..=6).all(|i| at(l.middle + l.out * i - IVec3::Y * 2) == Block::Water));
        assert_eq!(at(l.middle + l.out * 6 - IVec3::Y).is_ice(), day > 9.0);
        let felled = stumps(&sim, i);
        assert!(felled.len() >= 2 && felled.iter().all(|p| !at(*p + IVec3::Y).is_log()));
        assert_eq!(pile(&sim, i), 0, "nobody brought any");
        // It holds. Elsewhere, a branch may break under its snow.
        let near = |p: Point| p.distance(l.middle.as_vec3()) < 20.0;
        assert!(sim.falling_blocks.iter().all(|f| f.block.is_leaves() && !near(f.pos)), "{day}");
        assert!(!sim.creaks.iter().any(|c| near(c.at.as_vec3().into())), "{day}");

        let loaded = common::load(&sim.save(), 5).unwrap();
        let again = &loaded.animals.ecology.lodges.all[i];
        // What they did for real until now isn't caught up.
        assert_eq!((again.middle, again.until), (l.middle, Some(sim.time)));
        assert_eq!(loaded.world.at(l.middle + IVec3::Y * 2), sim.world.at(l.middle + IVec3::Y * 2));
    }
}

#[test]
fn beavers_stay_in_their_lodge_in_winter() {
    let (mut sim, i) = lodge(12.5, 30.0);
    let middle = sim.animals.ecology.lodges.all[i].middle.as_vec3();
    for _ in 0..20 * 60 {
        tick(&mut sim);
    }
    let l = &sim.animals.ecology.lodges.all[i];
    let holes = [l.middle + l.out - IVec3::Y, l.middle + l.out * 6 - IVec3::Y];
    let (mut left, mut back) = (false, false);
    for _ in 0..300 * 60 {
        sim.time = 12.5 * DAY;
        tick(&mut sim);
        let pos = sim.animals.all[0].pos;
        left |= pos.y < middle.y - 1.0;
        back |= left && pos.y > middle.y - 0.1;
        // In the room, or under the ice.
        assert!(pos.distance(middle) < 9.0 && pos.y < middle.y + 0.1, "{pos} {middle}");
    }
    assert!(left, "it never went to eat");
    assert!(holes.iter().all(|&p| sim.world.at(p).is_some_and(Block::is_water)), "its way in froze over");
    assert!(back, "it never went back");
}

#[test]
fn beavers_sleep_in_their_lodge_and_come_out() {
    let (mut sim, i) = lodge(1.0, 30.0);
    let middle = sim.animals.ecology.lodges.all[i].middle.as_vec3();
    for _ in 0..60 * 60 {
        sim.time = 1.0 * DAY;
        tick(&mut sim);
    }
    assert!(sim.animals.all[0].asleep && sim.animals.all[0].pos.distance(middle) < 2.5);
    let mut sim = common::load(&sim.save(), 5).unwrap();
    sim.animals.spawning = false;
    for _ in 0..60 * 60 {
        sim.time = 1.5 * DAY;
        tick(&mut sim);
    }
    assert!(sim.animals.all[0].pos.distance(middle) > 2.6, "{}", sim.animals.all[0].pos);
}

#[test]
fn beavers_fell_trees_for_their_pile() {
    let day = 7.5;
    let (mut sim, i) = lodge(day, 45.0);
    clear_pile(&mut sim, i);
    let before = stumps(&sim, i);
    // Over snowy banks, the way out of the water may be too long to find.
    sim.world.add_snow(-40.0);
    for _ in 0..600 * 60 {
        sim.time = day * DAY;
        (sim.animals.all[0].food, sim.animals.all[0].fetches) = (0.9, true);
        tick(&mut sim);
        if pile(&sim, i) > 1 {
            break;
        }
    }
    assert!(pile(&sim, i) > 1, "it took logs of it");
    let stump = stumps(&sim, i).into_iter().find(|p| !before.contains(p)).expect("it felled one");
    // It creaks first.
    (0..20 * 60).for_each(|_| tick(&mut sim));
    let log = |y: i32| sim.world.at(stump + IVec3::Y * y).is_some_and(Block::is_log);
    // Deep snow beside the lowest one may hold that.
    assert!(!(2..20).any(log), "the tree came down");
}

#[test]
fn beavers_get_around_their_lodge() {
    for (back, aside) in [(-5, 0), (-3, 4), (-3, -4), (0, 5)] {
        let (mut sim, i) = lodge(12.5, 30.0);
        let l = &sim.animals.ecology.lodges.all[i];
        let (middle, side) = (l.middle.as_vec3(), IVec3::new(-l.out.z, 0, l.out.x));
        let p = l.middle + l.out * back + side * aside;
        let y = (0..8).find(|y| !sim.world.at(p + IVec3::Y * *y).unwrap().is_solid()).unwrap();
        sim.animals.all[0] = Animal::at(Kind::Beaver, (p + IVec3::Y * y).as_vec3() + Vec3::new(0.5, 0.1, 0.5));
        let is_in = |pos: Point| pos.distance(middle) < 9.0 && pos.y < middle.y + 0.1;
        for _ in 0..50 * 60 {
            tick(&mut sim);
            if is_in(sim.animals.all[0].pos) {
                break;
            }
        }
        let pos = sim.animals.all[0].pos;
        assert!(is_in(pos), "{back} {aside}: {pos} {middle}");
    }
}

#[test]
fn trees_grow_back_where_beavers_felled_them() {
    let (mut sim, i) = lodge(0.5, 45.0);
    let felled = stumps(&sim, i);
    let beside = felled.iter().flat_map(|t| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, z)| (t.x + x, t.z + z)));
    let land = sim.world.land.clone();
    let g = beside
        .map(|(x, z)| IVec3::new(x, land.ground(x, z), z))
        .find(|g| sim.grow_at(*g, Block::BirchSapling, Stage::Full))
        .expect("one has room");
    let tree = |sim: &Sim| -> Vec<_> {
        let cells = (-2..=2).flat_map(|x| (-2..=2).flat_map(move |z| (1..14).map(move |y| g + IVec3::new(x, y, z))));
        cells.filter(|p| sim.world.at(*p).is_some_and(|b| b.is_log() || b.is_leaves())).collect()
    };
    let before = tree(&sim);
    assert!(before.len() > 8, "{before:?}");
    let mut loaded = common::load(&sim.save(), 5).unwrap();
    tick(&mut loaded);
    while !loaded.world.is_settled() {
        tick(&mut loaded);
    }
    assert_eq!(tree(&loaded), before);
}

#[test]
fn beavers_gnaw_at_houses() {
    let day = 7.5;
    let (mut sim, i) = lodge(day, 45.0);
    clear_pile(&mut sim, i);
    let middle = sim.animals.ecology.lodges.all[i].middle;
    sim.clear_trees(middle.x, middle.z, 50);
    // Posts, wherever there's ground by the water.
    let mut posts = Vec::new();
    for (x, z) in (-20..=20).step_by(3).flat_map(|x| (-20..=20).step_by(3).map(move |z| (middle.x + x, middle.z + z))) {
        let p = IVec3::new(x, sim.world.land.ground(x, z) + 1, z);
        if !sim.world.land.is_wet(x, z) && sim.world.at(p - IVec3::Y).is_some_and(Block::is_solid) {
            (0..3).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::BirchLog));
            posts.push(p);
        }
    }
    let gnawed = (0..600 * 60).any(|_| {
        sim.time = day * DAY;
        (sim.animals.all[0].food, sim.animals.all[0].fetches) = (0.9, true);
        tick(&mut sim);
        posts.iter().any(|&p| sim.world.at(p) == Some(Block::Stump))
    });
    assert!(gnawed, "{} posts", posts.len());
}

/// A lodge in autumn without a pile, with spruce logs lying on land some way from it, and nothing to fell.
fn lodge_with_logs(count: u32) -> (Sim, usize) {
    let (mut sim, i) = lodge(6.5, 45.0);
    clear_pile(&mut sim, i);
    let l = &sim.animals.ecology.lodges.all[i];
    let (middle, out) = (l.middle, l.out);
    sim.clear_trees(middle.x, middle.z, 50);
    // Over snowy banks, the way out of the water may be too long to find.
    sim.world.add_snow(-40.0);
    sim.drops.clear();
    let land = sim.world.land.clone();
    let on_land = |p: &IVec3| !land.is_wet(p.x, p.z);
    let at = (12..30).map(|far| middle - out * far).find(on_land).expect("there's land behind it");
    sim.inventory.add(LOG, count);
    sim.throw(true);
    sim.drops[0].pos = sim.world.prepare(at.x, at.z) + Vec3::Y * 0.1;
    (sim, i)
}

const LOG: Item = Item::Block(Block::SpruceLog);

fn lying(sim: &Sim) -> u32 {
    sim.drops.iter().filter(|d| d.item == LOG).map(|d| d.batch.count).sum()
}

/// Let time pass on a warm day until something is so, with beavers that want logs. Returns whether it is.
fn until(sim: &mut Sim, seconds: u32, is: impl Fn(&Sim) -> bool) -> bool {
    (0..seconds * 60).any(|_| {
        sim.time = 6.5 * DAY;
        sim.animals.all.iter_mut().for_each(|a| (a.food, a.fetches) = (0.9, true));
        tick(sim);
        is(sim)
    })
}

fn carries(sim: &Sim) -> bool {
    sim.animals.all.iter().any(|a| a.carries == Some(Block::SpruceLog))
}

#[test]
fn beavers_carry_logs_to_their_pile() {
    let (mut sim, i) = lodge_with_logs(2);
    let pile = |sim: &Sim| pile(sim, i);
    for left in (0..2).rev() {
        let before = pile(&sim);
        assert!(until(&mut sim, 120, carries), "it never took one");
        assert_eq!((lying(&sim), pile(&sim)), (left, before));
        let from = sim.animals.all[0].pos;
        assert!(until(&mut sim, 120, |sim| !carries(sim)), "it never got there: {}", sim.animals.all[0].pos);
        assert_eq!(lying(&sim), left);
        assert_eq!(pile(&sim), before + 1);
        // The pile is underwater, in front of the lodge.
        let (l, pos) = (&sim.animals.ecology.lodges.all[i], sim.animals.all[0].pos);
        let front = (l.middle + l.out * 6).as_vec3() + 0.5;
        assert!(pos.y < l.middle.y as f32 - 2.0 && (pos - front.into()).with_y(0.0).length() < 3.0, "{pos} {front}");
        assert!(pos.distance(from) > 8.0, "{from} {pos}");
    }
    // And it comes out again.
    let surface = sim.animals.ecology.lodges.all[i].middle.y as f32 - 1.5;
    assert!(until(&mut sim, 30, |sim| sim.animals.all[0].pos.y > surface));
}

#[test]
fn beavers_that_are_killed_drop_their_log() {
    let (mut sim, i) = lodge_with_logs(1);
    assert!(until(&mut sim, 120, carries) && lying(&sim) == 0);
    sim.animals.all[0].health = 0.0;
    let at = sim.animals.all[0].pos;
    tick(&mut sim);
    assert!(!carries(&sim) && lying(&sim) == 1);
    assert!(sim.drops.iter().any(|d| d.item == LOG && d.pos.distance(at) < 2.0));
    // That stays when the carcass is gone, after 12 hours.
    assert!(!until(&mut sim, 5, |sim| sim.animals.all.is_empty()));
    sim.animals.all[0].dead_for = (DAY / 2.0) as f32 - 1.0;
    assert!(until(&mut sim, 2, |sim| sim.animals.all.is_empty()));
    assert_eq!((lying(&sim), pile(&sim, i)), (1, 0));
}

#[test]
fn logs_that_beavers_carry_are_not_lost() {
    let (mut sim, i) = lodge_with_logs(1);
    assert!(until(&mut sim, 120, carries));
    let mut loaded = common::load(&sim.save(), 5).unwrap();
    assert!(carries(&loaded) && lying(&loaded) == 0);
    loaded.animals.spawning = false;
    assert!(until(&mut loaded, 120, |sim| !carries(sim)));
    assert!(pile(&loaded, i) == 1 && lying(&loaded) == 0);
}
