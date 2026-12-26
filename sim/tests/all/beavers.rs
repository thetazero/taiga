use crate::common::{self, butcher};
use glam::{IVec3, Vec2, Vec3};
use std::sync::{Arc, Mutex, PoisonError};
use taiga_sim::animals::Kind;
use taiga_sim::generate::WATER_LEVEL;
use taiga_sim::{Animal, Block, Cure, DAY, Input, Item, Meat, Piece, Point, Save, Sim, Sound, made};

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

/// The branches on the pile of the only lodge.
fn pile(sim: &Sim) -> Vec<IVec3> {
    let middle = sim.animals.ecology.lodges.all[0].middle;
    let around = (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z)));
    let cells = around.flat_map(|(x, z)| (-9..0).map(move |y| middle + IVec3::new(x, y, z)));
    cells.filter(|&p| sim.world.at(p) == Some(Block::Branches)).collect()
}

fn take_pile(sim: &mut Sim) {
    pile(sim).into_iter().for_each(|p| sim.world.set(p, Block::Water));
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
    // It's been on land for a bit.
    (0..70).for_each(|_| tick(&mut sim));
    sim.player.pos = Point::from(feet - Point::from(Vec3::X * 2.5));
    sim.player.pos.y += 0.5;
    let mut plops = 0;
    for _ in 0..8 * 60 {
        tick(&mut sim);
        for noise in sim.noises.iter().filter(|n| n.sound == Sound::Leap) {
            plops += 1;
            assert!(noise.at.distance(sim.animals.all[0].pos) < 1.5);
        }
    }
    assert!(swims(&sim), "{} {feet}", sim.animals.all[0].pos);
    // Not all the time that it swims.
    assert!((1..=2).contains(&plops), "{plops}");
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
    assert_eq!(sim.inventory.count(Item::Meat(Meat::Game(Piece::Large), Cure::Raw)), 3);
    assert_eq!(sim.inventory.count(Item::Fur), 1);
}

/// A world on a day of the year where beavers live at a lake, whose lodge there just turned up as its land was loaded.
fn with_lodge(day: f64) -> Arc<Save> {
    static MADE: Mutex<Vec<(f64, Arc<Save>)>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, save)) = made.iter().find(|m| m.0 == day) {
        return save.clone();
    }
    let mut sim = common::new(1);
    sim.time = day * DAY;
    let shore = common::lake() + IVec3::X * (made::LAKE as i32 - 4);
    sim.player.pos = sim.world.prepare(shore.x + 3, shore.z);
    let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| shore + IVec3::new(x, 0, z) * 32));
    sim.animals.all = around.map(|p| Animal::at(Kind::Beaver, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5))).collect();
    let mut sim = common::load(&sim.save(), 10).unwrap();
    for _ in 0..20 * 60 {
        if !sim.animals.ecology.lodges.all.is_empty() {
            break;
        }
        sim.time = day * DAY;
        tick(&mut sim);
    }
    assert_eq!(sim.animals.ecology.lodges.all.len(), 1);
    sim.animals.all.clear();
    let save = Arc::new(sim.save());
    made.push((day, save.clone()));
    save
}

/// A lodge on a day of the year, with the player some blocks behind it, and no animals but a beaver
/// that's just come up in front of it.
fn lodge(day: f64, far: f32) -> (Sim, usize) {
    // All land where its beavers live is to be loaded.
    let mut sim = common::load(&with_lodge(day), if far > 30.0 { 8 } else { 7 }).unwrap();
    sim.animals.spawning = false;
    let l = &sim.animals.ecology.lodges.all[0];
    let (x, z) = (l.middle.x - l.out.x * far as i32, l.middle.z - l.out.z * far as i32);
    let at = (l.middle + l.out * 6).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    sim.player.pos = sim.world.prepare(x, z);
    // It lives there as the lodge is loaded.
    sim.animals.all = vec![Animal::at(Kind::Beaver, at)];
    while !sim.world.is_settled() {
        tick(&mut sim);
    }
    // They're looked at every half a second.
    (0..30).for_each(|_| tick(&mut sim));
    sim.time = day * DAY;
    sim.animals.all = vec![Animal::at(Kind::Beaver, at)];
    (sim, 0)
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
        // Until just now, they kept it open, so it may not have frozen yet.
        let is_frozen = |b: Block| b.is_ice() || b == Block::ThinIce;
        let way_in = at(l.middle + l.out - IVec3::Y);
        assert!(way_in == Block::Water || (day > 9.0 && is_frozen(way_in)), "{day}: {way_in:?}");
        assert!((1..=6).all(|i| at(l.middle + l.out * i - IVec3::Y * 2) == Block::Water));
        assert_eq!(!pile(&sim).is_empty(), day > 9.0);
        // It holds. Elsewhere, a branch may break under its snow.
        let near = |p: Point| p.distance(l.middle.as_vec3()) < 20.0;
        assert!(sim.falling_blocks.iter().all(|f| f.block.is_leaves() && !near(f.pos)), "{day}");
        assert!(!sim.creaks.iter().any(|c| near(c.at.as_vec3().into())), "{day}");

        let mut loaded = common::load(&sim.save(), 5).unwrap();
        common::settle(&mut loaded);
        let again = &loaded.animals.ecology.lodges.all[i];
        assert_eq!((again.middle, pile(&loaded)), (l.middle, pile(&sim)));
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
fn beavers_fell_trees_in_autumn() {
    let day = 7.5;
    let (mut sim, i) = lodge(day, 45.0);
    take_pile(&mut sim);
    let middle = sim.animals.ecology.lodges.all[i].middle;
    let stumps = |sim: &Sim| -> Vec<IVec3> {
        let columns = (-34..=34).flat_map(|x| (-34..=34).map(move |z| (x, z)));
        let cells = columns.flat_map(|(x, z)| (-4..12).map(move |y| middle + IVec3::new(x, y, z)));
        cells.filter(|p| sim.world.at(*p) == Some(Block::Stump)).collect()
    };
    let before = stumps(&sim);
    for _ in 0..600 * 60 {
        sim.time = day * DAY;
        sim.animals.all[0].food = 0.9;
        tick(&mut sim);
        if pile(&sim).len() > 1 {
            break;
        }
    }
    assert!(pile(&sim).len() > 1, "it took logs of it");
    let stump = stumps(&sim).into_iter().find(|p| !before.contains(p)).expect("it felled one");
    // It creaks first.
    (0..20 * 60).for_each(|_| tick(&mut sim));
    let log = |y: i32| sim.world.at(stump + IVec3::Y * y).is_some_and(Block::is_log);
    // Deep snow beside the lowest one may hold that.
    assert!(!(2..20).any(log), "the tree came down");
}

#[test]
fn beavers_get_around_their_lodge() {
    let (mut sim, i) = lodge(12.5, 30.0);
    let began = sim.time;
    for (back, aside) in [(-5, 0), (-3, 4), (-3, -4), (0, 5)] {
        sim.time = began;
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
fn beavers_gnaw_at_houses() {
    let day = 7.5;
    let (mut sim, i) = lodge(day, 45.0);
    take_pile(&mut sim);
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
        sim.animals.all[0].food = 0.9;
        tick(&mut sim);
        posts.iter().any(|&p| sim.world.at(p) == Some(Block::Stump))
    });
    assert!(gnawed, "{} posts", posts.len());
}

/// A lodge in autumn without a pile, with spruce logs lying on land some way from it, and nothing to fell.
fn lodge_with_logs(count: u32) -> (Sim, usize) {
    let (mut sim, i) = lodge(6.5, 45.0);
    take_pile(&mut sim);
    let l = &sim.animals.ecology.lodges.all[i];
    let (middle, out) = (l.middle, l.out);
    sim.clear_trees(middle.x, middle.z, 50);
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

/// Let time pass in autumn until something is so. Returns whether it is.
fn until(sim: &mut Sim, seconds: u32, is: impl Fn(&Sim) -> bool) -> bool {
    (0..seconds * 60).any(|_| {
        sim.time = 6.5 * DAY;
        sim.animals.all.iter_mut().for_each(|a| a.food = 0.9);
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
    for left in (0..2).rev() {
        let before = pile(&sim).len();
        assert!(until(&mut sim, 120, carries), "it never took one");
        assert_eq!((lying(&sim), pile(&sim).len()), (left, before));
        let from = sim.animals.all[0].pos;
        assert!(until(&mut sim, 120, |sim| !carries(sim)), "it never got there: {}", sim.animals.all[0].pos);
        assert_eq!(lying(&sim), left);
        // The pile is underwater, in front of the lodge.
        let (l, pos) = (&sim.animals.ecology.lodges.all[i], sim.animals.all[0].pos);
        let front = (l.middle + l.out * 6).as_vec3() + 0.5;
        assert!(pos.y < l.middle.y as f32 - 2.0 && (pos - front.into()).with_y(0.0).length() < 3.0, "{pos} {front}");
        assert!(pos.distance(from) > 8.0, "{from} {pos}");
        until(&mut sim, 1, |_| false);
        assert_eq!(pile(&sim).len(), before + 1);
    }
    // And it comes out again.
    let surface = sim.animals.ecology.lodges.all[i].middle.y as f32 - 1.5;
    assert!(until(&mut sim, 30, |sim| sim.animals.all[0].pos.y > surface));
}

#[test]
fn beavers_that_settle_somewhere_build_a_lodge_there() {
    let mut sim = common::new(10);
    sim.time = 6.5 * DAY;
    let shore = common::lake() + IVec3::X * (made::LAKE as i32 - 4);
    sim.player.pos = sim.world.prepare(shore.x + 3, shore.z);
    sim.animals.all.clear();
    common::settle(&mut sim);
    assert!(until(&mut sim, 60, |sim| sim.world.is_settled()));
    sim.animals.all.clear();
    until(&mut sim, 5, |_| false);
    // They come once the land is loaded.
    let around = (-2..=2).map(|z| shore + IVec3::new(0, 0, z * 24));
    sim.animals.all = around.map(|p| Animal::at(Kind::Beaver, p.as_vec3() + Vec3::new(0.5, 0.0, 0.5))).collect();
    let begun = |sim: &Sim| sim.animals.ecology.lodges.all.iter().any(|l| l.unfinished);
    assert!(until(&mut sim, 5, begun), "they never began");
    sim.animals.spawning = false;
    let i = sim.animals.ecology.lodges.all.iter().position(|l| l.unfinished).unwrap();
    let (middle, out) = (sim.animals.ecology.lodges.all[i].middle, sim.animals.ecology.lodges.all[i].out);
    sim.animals.all = vec![Animal::at(Kind::Beaver, (middle + out * 6).as_vec3() + Vec3::new(0.5, 0.0, 0.5))];
    let (x, z) = (middle.x - out.x * 45, middle.z - out.z * 45);
    sim.player.pos = sim.world.prepare(x, z);
    let land = sim.world.land.clone();
    let at = (12..30).map(|far| middle - out * far).find(|p| !land.is_wet(p.x, p.z)).expect("there's land behind it");
    sim.inventory.add(LOG, 1);
    sim.throw(true);
    let log = sim.drops.len() - 1;
    sim.drops[log].pos = sim.world.prepare(at.x, at.z) + Vec3::Y * 0.1;
    let is_built = |sim: &Sim| {
        let cells = (-4..=4).flat_map(|x| (-4..=4).flat_map(move |z| (-6..5).map(move |y| IVec3::new(x, y, z))));
        cells.filter(|d| sim.world.at(middle + *d) == Some(Block::Lodge)).count() >= 8
    };
    assert!(!is_built(&sim) && until(&mut sim, 240, is_built), "it brought no log");
}

#[test]
fn beavers_that_are_killed_drop_their_log() {
    let (mut sim, _) = lodge_with_logs(1);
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
    assert_eq!((lying(&sim), pile(&sim).len()), (1, 0));
}

#[test]
fn logs_that_beavers_carry_are_not_lost() {
    let (mut sim, _) = lodge_with_logs(1);
    assert!(until(&mut sim, 120, carries));
    let mut loaded = common::load(&sim.save(), 8).unwrap();
    assert!(carries(&loaded) && lying(&loaded) == 0);
    loaded.animals.spawning = false;
    assert!(until(&mut loaded, 120, |sim| !carries(sim)));
    until(&mut loaded, 1, |_| false);
    assert!(!pile(&loaded).is_empty() && lying(&loaded) == 0);
}
