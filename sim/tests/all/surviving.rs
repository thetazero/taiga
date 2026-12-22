use crate::common::{self, BERRIES, clear_year, fetch, hold};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::animals::Kind;
use taiga_sim::food::{Batch, Stored};
use taiga_sim::litter::Litter;
use taiga_sim::torches::{Placed, TorchKind};
use taiga_sim::{Animal, Block, COALS, DAY, FADES, Input, Item, LIT_TORCH, Point, RECIPES, Sim, Weather};

const EVENING: f32 = 18.0;

fn at_hour(hour: f32) -> Sim {
    at_hour_in(2, hour)
}

fn at_hour_in(load_radius: i32, hour: f32) -> Sim {
    let mut sim = common::new(load_radius);
    // Wolves have their own tests.
    sim.animals.spawning = false;
    sim.collapses = false;
    sim.time = clear_year(&sim) + f64::from(hour) / 24.0 * DAY;
    sim
}

/// A room with this much air inside, and the player in a corner of it. Returns that corner.
fn build(sim: &mut Sim, size: IVec3, wall: Block, floor: Block) -> IVec3 {
    let feet = sim.player.pos.floor().as_ivec3();
    for x in -1..=size.x {
        for y in -1..=size.y {
            for z in -1..=size.z {
                let p = IVec3::new(x, y, z);
                let inside = p.cmpge(IVec3::ZERO).all() && p.cmplt(size).all();
                let block = if inside {
                    Block::Air
                } else if y < 0 {
                    floor
                } else {
                    wall
                };
                sim.world.set(feet + p, block);
            }
        }
    }
    feet
}

const CABIN: IVec3 = IVec3::new(3, 2, 3);

fn light_fire(sim: &mut Sim, p: IVec3) {
    sim.world.set(p, Block::LitCampfire);
    sim.fires.insert(p, 960.0);
}

/// Make a hole straight up to the sky, from above a cell.
fn open_above(sim: &mut Sim, p: IVec3) {
    for y in 1..60 {
        sim.world.set(p + IVec3::Y * y, Block::Air);
    }
}

/// A fire with a hole in the roof over it.
fn light_vented_fire(sim: &mut Sim, p: IVec3) {
    light_fire(sim, p);
    open_above(sim, p);
}

/// Wait for hours, or until death.
fn wait(sim: &mut Sim, hours: f32) {
    for _ in 0..(f64::from(hours) / 24.0 * DAY * 60.0) as u32 {
        // This is about the cold.
        sim.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// In the open, in heavy rain.
fn in_rain() -> Sim {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.player.pos.floor().as_ivec3();
    open_above(&mut sim, feet);
    let rain = |t: f64| Weather::new(sim.world.seed(), t).at(sim.player.pos).rain;
    let hours = (0..).map(|h| f64::from(h) / 24.0 * DAY);
    sim.time = hours.into_iter().find(|&t| rain(t) > 0.9 && rain(t + 20.0) > 0.9).expect("it rains");
    sim
}

#[test]
fn rain_makes_you_colder_unless_there_is_a_roof() {
    let mut sim = in_rain();
    wait(&mut sim, 0.1);
    assert!(sim.heat.here.rained_on > 0.9 && sim.heat.felt() < sim.heat.air() - 5.0);
    let roof = sim.player.pos.floor().as_ivec3() + IVec3::Y * 3;
    sim.world.set(roof, Block::Planks);
    wait(&mut sim, 0.1);
    assert_eq!((sim.rain() > 0.9, sim.heat.felt()), (true, sim.heat.air()));
}

#[test]
fn rain_ruins_food_that_hangs_in_the_open_but_does_not_put_out_fires() {
    let mut sim = in_rain();
    let feet = sim.player.pos.floor().as_ivec3();
    let fire = feet + IVec3::X;
    let racks = [feet - IVec3::X * 2, feet + IVec3::Z * 2];
    for p in racks {
        open_above(&mut sim, p);
        sim.world.set(p, Block::Rack);
        let mut grain = Stored::new(Item::Grain);
        grain.pile.add(Batch { rot: 0.0, count: 5 });
        sim.crates.insert(p, grain);
    }
    sim.world.set(racks[1] + IVec3::Y * 2, Block::Planks);
    light_fire(&mut sim, fire);
    open_above(&mut sim, fire);
    wait(&mut sim, 0.4);
    assert!(sim.rain() > 0.9 && sim.fires.contains_key(&fire));
    assert_eq!(sim.world.at(fire), Some(Block::LitCampfire));
    let [open, roofed] = racks.map(|p| &sim.crates[&p]);
    assert!(open.pile.rot() > 0.2 && open.dried == 0.0, "{open:?}");
    assert!(roofed.pile.rot() < 0.1 && roofed.dried > 0.0, "{roofed:?}");
}

#[test]
fn a_night_outdoors_kills() {
    let mut sim = at_hour(EVENING);
    wait(&mut sim, 16.0);
    assert_eq!(sim.death, Some("You froze to death."));
}

#[test]
fn an_open_fire_is_not_enough() {
    let mut sim = at_hour(EVENING);
    let feet = sim.player.pos.floor().as_ivec3();
    light_fire(&mut sim, feet);
    wait(&mut sim, 16.0);
    assert!(sim.death.is_some());
}

#[test]
fn a_fire_in_a_room_keeps_you_alive() {
    // All night where the walls keep in the least, and until it's as warm as it gets in the others.
    for (wall, hours) in [
        (Block::SpruceLeaves, 10.0),
        (Block::Planks, 2.0),
        (Block::SpruceLog, 2.0),
        (Block::Mud, 2.0),
        (Block::Clay, 2.0),
    ] {
        let mut sim = at_hour(EVENING);
        let feet = build(&mut sim, CABIN, wall, Block::Dirt);
        light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
        wait(&mut sim, hours);
        assert!(sim.death.is_none() && sim.vitals.warmth > 90.0, "{wall:?}: {:?}", sim.vitals);
    }
}

/// With the player outside.
#[test]
fn a_fire_walled_in_with_clay_gets_hottest() {
    let inside = |wall: Block| {
        let mut sim = at_hour(EVENING);
        let fire = build(&mut sim, IVec3::ONE, wall, wall);
        sim.player.pos.y += 2.0;
        light_fire(&mut sim, fire);
        wait(&mut sim, 1.0);
        sim.heat.room_temperature(fire)
    };
    assert_eq!(inside(Block::Air), None, "an open fire is as cold as outdoors");
    let clay = inside(Block::Clay).expect("it's a room");
    assert!(clay > 500.0, "{clay}");
    for wall in [Block::Planks, Block::SpruceLog, Block::Mud, Block::Dirt, Block::Stone] {
        let other = inside(wall).expect("it's a room");
        assert!(clay > other * 1.1, "{wall:?}: {other}, clay: {clay}");
    }
}

#[test]
fn a_room_without_a_fire_is_not_enough_in_winter() {
    for wall in [Block::Planks, Block::Dirt] {
        let mut sim = at_hour(EVENING);
        sim.time += 10.0 * DAY;
        build(&mut sim, CABIN, wall, Block::Dirt);
        wait(&mut sim, 20.0);
        assert!(sim.death.is_some(), "{wall:?}: {:?}", sim.vitals);
    }
}

/// Plank walls and a dirt floor, with 54 blocks of air, on a freezing first night.
#[test]
fn a_fire_warms_a_house_with_a_dirt_floor() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, IVec3::new(9, 2, 3), Block::Planks, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    wait(&mut sim, 3.0);
    assert!(sim.heat.here.outdoors < -9.0, "{}", sim.heat.here.outdoors);
    sim.vitals.warmth = 50.0;
    wait(&mut sim, 1.0);
    assert!(sim.heat.felt() > 7.0 && sim.vitals.warmth > 52.0, "{}: {:?}", sim.heat.felt(), sim.vitals);
}

#[test]
fn a_fire_warms_a_hole() {
    for ground in [Block::Dirt, Block::Stone] {
        let mut sim = at_hour(23.0);
        let top = sim.player.pos;
        sim.player.pos.y -= 12.0;
        let feet = build(&mut sim, IVec3::new(5, 2, 5), ground, ground);
        assert!(top.y > feet.y as f32);
        light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 1));
        wait(&mut sim, 4.0);
        assert!(sim.heat.felt() > 6.5, "{ground:?}: {}", sim.heat.felt());
    }
}

/// How warm what's in a cell looks in thermal vision.
fn seen(sim: &Sim, p: IVec3) -> Option<f32> {
    let (s, c) = (p.div_euclid(IVec3::splat(16)), p.rem_euclid(IVec3::splat(16)));
    sim.heat.seen(&sim.world, &sim.weather(), s).expect("it's simulated")[((c.z * 16 + c.y) * 16 + c.x) as usize]
}

#[test]
fn thermal_vision_sees_a_warm_house() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::SpruceLog, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    wait(&mut sim, 3.0);
    let (air, wall) = (seen(&sim, feet).unwrap(), seen(&sim, feet - IVec3::X).unwrap());
    assert_eq!(Some(air), sim.heat.room_temperature(feet));
    assert!(wall < air && wall > sim.heat.here.outdoors, "{wall}");
    assert_eq!(seen(&sim, feet + IVec3::Y * 8), None);
    for p in [feet, feet - IVec3::X, feet - IVec3::Y, feet - IVec3::Y * 20] {
        assert_eq!(Some(sim.temperature(p)), seen(&sim, p), "{p}");
    }
}

#[test]
fn walls_do_not_look_cold_as_soon_as_a_door_opens() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::SpruceLog, Block::Dirt);
    let door = feet + IVec3::new(1, 0, -1);
    for (y, block) in [Block::Door, Block::DoorTop].into_iter().enumerate() {
        sim.world.set(door + IVec3::Y * y as i32, block);
    }
    for (x, y) in [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)] {
        for z in -12..-1 {
            sim.world.set(feet + IVec3::new(x, y, z), Block::Air);
        }
    }
    let fire = feet + IVec3::new(2, 0, 2);
    light_vented_fire(&mut sim, fire);
    wait(&mut sim, 3.0);
    sim.world.set(fire, Block::Campfire);
    let look = |sim: &Sim| (seen(sim, feet).unwrap(), seen(sim, feet - IVec3::X).unwrap());
    let before = look(&sim);
    for (y, block) in [Block::OpenDoor, Block::OpenDoorTop].into_iter().enumerate() {
        sim.world.set(door + IVec3::Y * y as i32, block);
    }
    for _ in 0..5 * 60 {
        sim.tick(&Input::default());
    }
    let after = look(&sim);
    assert!(before.0 - after.0 > 5.0 && before.1 - after.1 < 1.0, "{before:?} {after:?}");
}

#[test]
fn windows_let_heat_out() {
    let warmth = |block: Block| {
        let mut sim = at_hour(23.0);
        sim.forced_weather = taiga_sim::Forced::named("clear");
        let feet = build(&mut sim, CABIN, Block::SpruceLog, Block::Dirt);
        sim.world.set(feet + IVec3::new(-1, 1, 1), block);
        let fire = feet + IVec3::new(2, 0, 2);
        light_vented_fire(&mut sim, fire);
        wait(&mut sim, 3.0);
        // While it burns, such a small room is as warm as any gets.
        sim.world.set(fire, Block::Campfire);
        sim.fires.clear();
        wait(&mut sim, 0.5);
        sim.heat.room().expect("it's a room").temperature
    };
    let [wall, window, hole] = [Block::SpruceLog, Block::Window, Block::Air].map(warmth);
    assert!(wall > window + 0.05 && window > hole + 1.0, "{wall} {window} {hole}");
}

#[test]
fn gaps_in_walls_keep_heat_in() {
    let warmth = |wall: &[Block]| {
        let mut sim = at_hour(23.0);
        let thick = wall.len() as i32;
        let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
        for (x, y, z) in (-8..12).flat_map(|x| (-1..10).flat_map(move |y| (-8..12).map(move |z| (x, y, z)))) {
            let p = IVec3::new(x, y, z);
            let out = (-x).max(x - CABIN.x + 1).max(-z).max(z - CABIN.z + 1);
            let block = match out {
                _ if out > thick || y > CABIN.y => Block::Air,
                _ if y < 0 || y == CABIN.y => Block::Planks,
                _ if out > 0 => wall[out as usize - 1],
                _ => Block::Air,
            };
            sim.world.set(feet + p, block);
        }
        light_fire(&mut sim, feet + IVec3::new(2, 0, 2));
        // So that smoke doesn't matter.
        for _ in 0..120 * 60 {
            sim.vitals.health = 100.0;
            sim.tick(&Input::default());
        }
        sim.heat.room_temperature(feet).expect("it's a room")
    };
    let (thin, gap) = (warmth(&[Block::Planks]), warmth(&[Block::Planks, Block::Air, Block::Planks]));
    assert!(gap > thin + 0.5, "{thin} {gap}");
}

/// What walls hold keeps a room warm for a while, even after airing it.
#[test]
fn walls_hold_heat() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::SpruceLog, Block::Dirt);
    let fire = feet + IVec3::new(2, 0, 2);
    light_vented_fire(&mut sim, fire);
    wait(&mut sim, 3.0);
    sim.world.set(fire, Block::Campfire);
    // Off with a wall and the roof.
    let opened = |x: i32, y: i32, z: i32| y == 2 || (x == -1 && y < 2 && (0..3).contains(&z));
    let cells = || (-3..4).flat_map(|x| (0..3).flat_map(move |y| (-1..4).map(move |z| (x, y, z))));
    for (x, y, z) in cells().filter(|&(x, y, z)| x < -1 || opened(x, y, z)) {
        let p = feet + IVec3::new(x, y, z);
        sim.world.set(p, Block::Air);
        open_above(&mut sim, p);
    }
    wait(&mut sim, 0.1);
    assert!(sim.heat.room().is_none() && sim.heat.felt() < -8.0);
    for (x, y, z) in cells().filter(|&(x, y, z)| x >= -1 && opened(x, y, z)) {
        sim.world.set(feet + IVec3::new(x, y, z), Block::SpruceLog);
    }
    wait(&mut sim, 0.2);
    let aired = sim.heat.felt();
    assert!(aired > sim.heat.here.outdoors + 5.0, "{aired}");
}

/// Or else that would warm it for free.
#[test]
fn digging_out_and_placing_blocks_does_not_warm_a_room() {
    for wall in [Block::SpruceLog, Block::Stone] {
        // Ticks between digging a block out and placing it, if that's done at all.
        let warmth = |pause: Option<u32>| {
            let mut sim = at_hour(23.0);
            let feet = build(&mut sim, CABIN, wall, Block::Dirt);
            for p in (-2..5).flat_map(|x| (0..2).flat_map(move |y| (-2..5).map(move |z| IVec3::new(x, y, z)))) {
                if p.x == -2 || p.x == 4 || p.z == -2 || p.z == 4 {
                    sim.world.set(feet + p, wall);
                }
            }
            sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(1.5, 0.001, 1.5));
            let fire = feet + IVec3::new(2, 0, 2);
            light_vented_fire(&mut sim, fire);
            wait(&mut sim, 0.2);
            let placed = Item::Block(wall);
            sim.inventory.add(placed, 1);
            hold(&mut sim, placed);
            for i in 0..40 {
                (sim.player.yaw, sim.player.pitch) = (i as f32 * std::f32::consts::FRAC_PI_2, 0.0);
                let p = sim.target().expect("it's a wall").pos;
                if pause.is_some() {
                    sim.world.set(p, Block::Air);
                }
                for _ in 0..pause.unwrap_or(0) {
                    sim.tick(&Input::default());
                }
                sim.tick(&Input { use_held: pause.is_some(), ..Default::default() });
                if pause.is_some() {
                    assert_eq!(sim.world.at(p).map(|b| b.is_solid()), Some(true));
                    sim.inventory.add(placed, 1);
                }
                for _ in 0..119 - pause.unwrap_or(0) {
                    sim.tick(&Input::default());
                }
            }
            // While it burns, such a small room is as warm as any gets.
            sim.world.set(fire, Block::Campfire);
            sim.fires.clear();
            wait(&mut sim, 0.1);
            sim.heat.room_temperature(feet).expect("it's a room")
        };
        let alone = warmth(None);
        for pause in [0, 5, 70] {
            let dug = warmth(Some(pause));
            assert!(dug <= alone, "{wall:?} after {pause} ticks: {dug}, or {alone} if left alone");
        }
    }
}

#[test]
fn a_fire_in_a_closed_room_chokes() {
    for size in [IVec3::new(2, 2, 1), CABIN, IVec3::new(6, 3, 6)] {
        let mut sim = at_hour(12.0);
        let feet = build(&mut sim, size, Block::Planks, Block::Dirt);
        light_fire(&mut sim, feet + IVec3::X);
        wait(&mut sim, 6.0);
        assert_eq!(sim.death, Some("You choked on smoke."), "{size}");
        assert_eq!(sim.since_hurt, 0.0, "it's seen to hurt");
    }
}

#[test]
fn a_campfire_that_is_out_shows_what_lights_it() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    sim.world.set(feet + IVec3::X, Block::Campfire);
    sim.player.look_at((feet + IVec3::X).as_vec3() + Vec3::new(0.5, 0.1, 0.5));
    let click = Input { use_held: true, ..Default::default() };
    sim.tick(&click);
    assert_eq!(sim.hands.needs, Some(Item::Stick));
    sim.tick(&Input::default());
    assert_eq!(sim.hands.needs, None);
    sim.inventory.add(Item::Stick, 1);
    hold(&mut sim, Item::Stick);
    sim.tick(&click);
    assert!(sim.hands.needs.is_none() && sim.fires.contains_key(&(feet + IVec3::X)));
}

#[test]
fn smoke_rises_out_of_holes() {
    // Where the hole is, and whether that lets out the smoke.
    let holes = [
        ("over the fire", IVec3::new(2, 3, 2), true),
        ("elsewhere in the roof", IVec3::new(0, 3, 2), true),
        ("high in a wall", IVec3::new(-1, 2, 1), true),
        ("at the floor", IVec3::new(-1, 0, 1), false),
    ];
    for (name, hole, lets_out) in holes {
        let mut sim = at_hour(22.0);
        let feet = build(&mut sim, IVec3::new(3, 3, 3), Block::Planks, Block::Planks);
        light_fire(&mut sim, feet + IVec3::new(2, 0, 2));
        // Open ground around.
        for (x, z) in (-8..12).flat_map(|x| (-8..12).map(move |z| (x, z))) {
            let outside = !(-1..4).contains(&x) || !(-1..4).contains(&z);
            open_above(&mut sim, feet + IVec3::new(x, if outside { -1 } else { 3 }, z));
        }
        sim.world.set(feet + hole, Block::Air);
        wait(&mut sim, 5.0);
        assert_eq!(sim.death.is_none(), lets_out, "{name}");
        let room = sim.heat.room().expect(name);
        assert_eq!(room.holes.len(), 1, "{name}");
        assert!(sim.heat.felt() > sim.heat.here.outdoors + 8.0, "{name}: {}", sim.heat.felt());
    }
}

/// A room with a loft over its other end. Smoke goes up there only if it can't get out sooner.
#[test]
fn smoke_goes_out_over_a_fire_and_not_up_into_a_loft() {
    for has_hole in [true, false] {
        let mut sim = at_hour(12.0);
        let feet = build(&mut sim, IVec3::new(7, 5, 3), Block::Planks, Block::Planks);
        for (x, y, z) in (0..7).flat_map(|x| (2..5).flat_map(move |y| (0..3).map(move |z| (x, y, z)))) {
            let is_loft = x >= 4 && (y > 2 || (x, z) == (6, 1));
            if !is_loft {
                sim.world.set(feet + IVec3::new(x, y, z), Block::Planks);
            }
        }
        let fire = feet + IVec3::new(0, 0, 1);
        light_fire(&mut sim, fire);
        if has_hole {
            open_above(&mut sim, fire + IVec3::Y);
        }
        for _ in 0..60 {
            sim.tick(&Input::default());
        }
        let room = sim.heat.room_at(fire).unwrap();
        let (way, gets_out) = room.smoke_way(fire);
        assert_eq!(gets_out, has_hole);
        assert!(way.windows(2).all(|w| (w[1] - w[0]).abs().element_sum() == 1), "{way:?}");
        assert!(way[..way.len() - 1].iter().all(|p| room.cells.contains(p)), "{way:?}");
        assert_eq!(way.contains(&(feet + IVec3::new(6, 2, 1))), !has_hole, "{way:?}");
        let loft = feet + IVec3::new(5, 4, 1);
        assert_eq!(sim.heat.smoke_at(loft) > 0.0, !has_hole);
    }
}

#[test]
fn smoke_stays_until_there_is_a_hole() {
    // The world stops once the player is dead.
    let an_hour = |sim: &mut Sim| {
        for _ in 0..40 {
            sim.vitals.health = 100.0;
            (0..60).for_each(|_| sim.tick(&Input::default()));
        }
    };
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    let (fire, head) = (feet + IVec3::new(2, 0, 2), feet + IVec3::Y);
    light_fire(&mut sim, fire);
    an_hour(&mut sim);
    assert_eq!(sim.heat.smoke_at(head), 1.0);
    // Not by itself once the fire is out, however cold it gets, nor when it's saved.
    sim.world.set(fire, Block::Campfire);
    sim.fires.clear();
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    an_hour(&mut sim);
    assert_eq!(sim.heat.smoke_at(head), 1.0);
    open_above(&mut sim, fire);
    an_hour(&mut sim);
    assert_eq!(sim.heat.smoke_at(head), 0.0);
}

/// The more holes, the colder it is.
#[test]
fn holes_let_out_heat() {
    let warmer = |holes: &[IVec3]| {
        let mut sim = at_hour(23.0);
        let feet = build(&mut sim, CABIN, Block::SpruceLeaves, Block::Dirt);
        for (x, z) in (-8..12).flat_map(|x| (-8..12).map(move |z| (x, z))) {
            let outside = !(-1..4).contains(&x) || !(-1..4).contains(&z);
            open_above(&mut sim, feet + IVec3::new(x, if outside { -1 } else { 2 }, z));
        }
        light_fire(&mut sim, feet + IVec3::new(2, 0, 2));
        for &hole in holes {
            sim.world.set(feet + hole, Block::Air);
        }
        for _ in 0..60 * 120 {
            sim.vitals = Default::default();
            sim.tick(&Input::default());
        }
        assert_eq!(sim.heat.room().unwrap().holes.len(), holes.len());
        sim.heat.room().unwrap().temperature - sim.heat.here.outdoors
    };
    let wall: Vec<_> = (0..6).map(|i| IVec3::new(-1, i % 2, i / 2)).collect();
    let [none, one, two, all] = [0, 1, 2, 6].map(|n| warmer(&wall[6 - n..]));
    println!("{none} {one} {two} {all}");
    assert!(none > one && one > two && two > all, "{none} {one} {two} {all}");
    assert!(one > 15.0 && all < 7.0, "{one} {all}");
}

/// They close a floor or a roof, but there's a gap over or under one in a wall.
#[test]
fn slabs_hold_heat_in_from_above() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    for (x, z) in (-8..12).flat_map(|x| (-8..12).map(move |z| (x, z))) {
        let outside = !(-1..4).contains(&x) || !(-1..4).contains(&z);
        open_above(&mut sim, feet + IVec3::new(x, if outside { -1 } else { 2 }, z));
    }
    for (x, z) in (0..3).flat_map(|x| (0..3).map(move |z| (x, z))) {
        sim.world.set(feet + IVec3::new(x, 2, z), if x == 1 { Block::Slab } else { Block::TopSlab });
    }
    wait(&mut sim, 0.1);
    let size = |sim: &Sim| sim.heat.room().map(|r| (r.cells.len(), r.holes.len()));
    assert_eq!(size(&sim), Some((18, 0)));
    for slab in [Block::Slab, Block::TopSlab] {
        sim.world.set(feet + IVec3::new(-1, 1, 1), slab);
        wait(&mut sim, 0.1);
        assert_eq!(size(&sim), Some((18, 1)), "{slab:?}");
    }
}

#[test]
fn rooms_are_found() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    assert_eq!(sim.heat.room().unwrap().cells.len(), 18);
    // A hole in the wall is part of it. Out from under the roof.
    sim.world.set(feet + IVec3::new(-1, 1, 1), Block::Air);
    for x in 2..5 {
        for y in 0..60 {
            sim.world.set(feet + IVec3::new(-x, y, 1), Block::Air);
        }
    }
    wait(&mut sim, 0.1);
    let size = |sim: &Sim| sim.heat.room().map(|r| (r.cells.len(), r.holes.len()));
    assert_eq!(size(&sim), Some((19, 1)));
    // A door closes it, unless it's open.
    for (door, expected) in [(Block::Door, (18, 0)), (Block::OpenDoor, (19, 1))] {
        sim.world.set(feet + IVec3::new(-1, 1, 1), door);
        wait(&mut sim, 0.1);
        assert_eq!(size(&sim), Some(expected));
    }
    sim.player.pos.x -= 4.0;
    wait(&mut sim, 0.1);
    assert!(sim.heat.room().is_none());
}

#[test]
fn fires_burn_out() {
    let mut sim = at_hour(12.0);
    let p = sim.player.pos.floor().as_ivec3() + IVec3::new(3, 0, 0);
    light_fire(&mut sim, p);
    sim.fires.insert(p, FADES + 1.0);
    sim.player.pos = Point::from(p.as_vec3() + glam::Vec3::new(2.5, 0.0, 0.5));
    let (mut seen, mut warmth, mut flames) = (vec![], vec![], 1.0);
    for _ in 0..((FADES + COALS + 2.0) * 60.0) as u32 {
        sim.tick(&Input::default());
        assert!(sim.flames(p) <= flames);
        flames = sim.flames(p);
        let block = sim.world.at(p).unwrap();
        if seen.last() != Some(&block) {
            seen.push(block);
            warmth.push(block.fire());
            // Fading fires are saved.
            assert_eq!(common::load(&sim.save(), 2).unwrap().fires, sim.fires);
        }
        assert_eq!(flames > 0.0, block.has_flames());
    }
    let fades = [Block::LitCampfire, Block::LowCampfire, Block::DyingCampfire, Block::Coals, Block::DyingCoals];
    assert_eq!(seen[..5], fades);
    assert_eq!(seen[5..], [Block::Campfire]);
    assert!(warmth.is_sorted_by(|a, b| a > b));
    assert!(sim.fires.is_empty());
}

#[test]
fn coals_warm_less_than_flames_and_catch_fire_again() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    let p = feet + IVec3::new(2, 0, 2);
    light_fire(&mut sim, p);
    wait(&mut sim, 0.1);
    let lit = sim.heat.here.radiation;
    sim.fires.insert(p, -1.0);
    for _ in 0..60 {
        sim.tick(&Input::default());
    }
    let room = sim.heat.room().unwrap();
    assert_eq!((sim.world.at(p), room.fires.len()), (Some(Block::Coals), 0));
    assert!(sim.heat.here.radiation > 0.0 && sim.heat.here.radiation < lit);

    // What's put on them burns for as long as ever.
    sim.inventory.add(Item::Block(Block::SpruceLog), 1);
    sim.player.look_at(p.as_vec3() + glam::Vec3::new(0.5, 0.2, 0.5));
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.world.at(p), Some(Block::LitCampfire));
    assert!(sim.fires[&p] > 159.0);
}

#[test]
fn hunger_kills_and_food_helps() {
    let mut sim = at_hour(12.0);
    sim.vitals.food = 1.0;
    sim.inventory.add(BERRIES, 2);
    for _ in 0..70 {
        sim.tick(&Input { use_held: true, ..Default::default() });
    }
    assert!(sim.vitals.food > 6.0 && sim.inventory.count(BERRIES) == 1);
    sim.vitals.food = 0.0;
    for _ in 0..60 * 300 {
        sim.vitals.warmth = 100.0;
        sim.tick(&Input::default());
    }
    assert_eq!(sim.death, Some("You starved."));
}

#[test]
fn holding_the_button_eats_until_full_without_waste() {
    const USE: Input =
        Input { use_held: true, walk: Vec2::ZERO, jump: false, run: false, crouch: false, dig: false, flies: 0.0 };
    let eat = |sim: &mut Sim, ticks: u32| {
        for _ in 0..ticks {
            sim.vitals.warmth = 100.0;
            sim.tick(&USE);
        }
    };
    let mut sim = at_hour(12.0);
    sim.player.pitch = 1.5;
    sim.vitals.food = 80.0;
    sim.inventory.add(BERRIES, 10);
    for (left, ticks) in [(10, 59), (9, 2), (9, 58), (8, 2), (7, 300)] {
        eat(&mut sim, ticks);
        assert_eq!(sim.inventory.count(BERRIES), left, "they all take the same time");
    }
    // Letting go starts it over, as does something else in hand.
    sim.vitals.food = 20.0;
    for _ in 0..10 {
        sim.tick(&Input::default());
        eat(&mut sim, 50);
    }
    sim.inventory.select(1);
    eat(&mut sim, 1);
    sim.inventory.select(0);
    eat(&mut sim, 200);
    assert_eq!(sim.inventory.count(BERRIES), 7);
    // What comes to be in hand while the button is held for something else isn't eaten.
    let mut sim = at_hour(12.0);
    sim.player.pitch = 1.5;
    sim.vitals.food = 20.0;
    eat(&mut sim, 1);
    sim.inventory.add(BERRIES, 10);
    eat(&mut sim, 200);
    assert_eq!(sim.inventory.count(BERRIES), 10);
}

/// Or else the last moment of digging could be done with something that doesn't wear.
#[test]
fn changing_tools_starts_digging_over() {
    let mut sim = at_hour(12.0);
    build(&mut sim, IVec3::new(3, 3, 3), Block::Planks, Block::Stone);
    sim.inventory.add(Item::Pick, 1);
    wait(&mut sim, 0.1);
    sim.player.pitch = -1.5;
    let dig = Input { dig: true, ..Default::default() };
    for _ in 0..60 * 4 {
        sim.tick(&dig);
    }
    assert!(sim.hands.progress > 0.5);
    sim.inventory.select(1);
    sim.tick(&dig);
    assert!(sim.hands.progress < 0.1);
}

#[test]
fn shoveling_snow_spares_the_shovel() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, IVec3::new(3, 3, 3), Block::SpruceLog, Block::Gravel);
    sim.world.set(feet - IVec3::Y, Block::Snow);
    sim.inventory.add(Item::Shovel, 1);
    hold(&mut sim, Item::Shovel);
    wait(&mut sim, 0.1);
    sim.player.pitch = -1.5;
    let dig = Input { dig: true, ..Default::default() };
    let ground = feet - IVec3::Y * 2;
    sim.world.set(ground, Block::Gravel);
    for _ in 0..60 * 4 {
        if sim.world.at(feet - IVec3::Y) == Some(Block::Air) {
            break;
        }
        sim.tick(&dig);
    }
    assert_eq!(sim.world.at(feet - IVec3::Y), Some(Block::Air), "all of its layers are dug");
    assert_eq!(sim.inventory.condition(Item::Shovel), Some(1.0));
    for _ in 0..60 * 4 {
        if sim.world.at(ground) != Some(Block::Gravel) {
            break;
        }
        sim.tick(&dig);
    }
    assert!(sim.inventory.condition(Item::Shovel).unwrap() < 1.0, "gravel wears it");
}

#[test]
fn digs_crafts_and_places() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, IVec3::new(3, 3, 3), Block::SpruceLog, Block::Gravel);
    wait(&mut sim, 0.1);
    let dig = Input { dig: true, ..Default::default() };
    sim.player.pitch = -1.5;
    sim.tick(&dig);
    assert_eq!(sim.world.at(feet - IVec3::Y), Some(Block::Gravel), "takes time");
    let (digging, progress) = sim.hands.digging().expect("it's being dug");
    assert!(digging == feet - IVec3::Y && progress > 0.0 && progress < 1.0);
    sim.tick(&Input::default());
    assert_eq!(sim.hands.digging(), None, "stopping starts it over");
    for _ in 0..60 {
        sim.tick(&dig);
    }
    fetch(&mut sim);
    let gravel = Item::Block(Block::Gravel);
    assert_eq!((sim.world.at(feet - IVec3::Y), sim.inventory.count(gravel)), (Some(Block::Air), 1));
    assert_eq!(sim.inventory.count(Item::Rock), 0, "or placing and digging it again would give endless rocks");

    (sim.player.yaw, sim.player.pitch) = (0.0, 0.0);
    for _ in 0..60 * 4 {
        sim.tick(&dig);
    }
    assert_eq!(sim.inventory.count(Item::Block(Block::SpruceLog)), 0, "not by hand");
    assert_eq!(sim.hands.needs, Some(Item::Hatchet));
    sim.inventory.add(Item::Hatchet, 1);
    assert_ne!(sim.inventory.held(), Some(Item::Hatchet));
    for _ in 0..60 * 4 {
        sim.tick(&dig);
    }
    assert_eq!(sim.hands.needs, Some(Item::Hatchet), "it has to be in hand");
    assert_eq!(sim.inventory.condition(Item::Hatchet), Some(1.0));
    hold(&mut sim, Item::Hatchet);
    for _ in 0..60 {
        sim.tick(&dig);
    }
    assert!(sim.inventory.condition(Item::Hatchet).unwrap() < 1.0);
    fetch(&mut sim);
    assert_eq!(sim.inventory.count(Item::Block(Block::SpruceLog)), 1, "only the log, as it's no tree");
    sim.inventory.add(Item::Block(Block::SpruceLog), 4);
    sim.inventory.add(Item::Stick, 2);
    sim.inventory.add(Item::Fiber, 20);
    sim.inventory.add(Item::Rock, 20);
    let made = [
        Item::Hatchet,
        Item::Pick,
        Item::Shovel,
        Item::Block(Block::Campfire),
        Item::Block(Block::Planks),
        Item::Stick,
    ];
    for recipe in RECIPES.iter().filter(|r| made.contains(&r.makes.0)) {
        // Planks and sticks several times, the rest once.
        let several = [Item::Block(Block::Planks), Item::Stick].contains(&recipe.makes.0);
        for _ in 0..if several { 5 } else { 1 } {
            sim.inventory.craft(recipe);
        }
    }
    for item in made {
        assert!(sim.inventory.count(item) > 0, "no {item:?}: {:?}", sim.inventory);
    }

    hold(&mut sim, Item::Block(Block::Planks));
    let before = sim.inventory.count(Item::Block(Block::Planks));
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    let front = sim.target().unwrap().front;
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.world.at(front), Some(Block::Planks));
    assert_eq!(sim.inventory.count(Item::Block(Block::Planks)), before - 1);
    assert!(!sim.player.is_stuck(&sim.world));
}

#[test]
fn never_places_a_block_in_the_player() {
    let mut sim = at_hour(12.0);
    wait(&mut sim, 0.1);
    sim.inventory.add(Item::Block(Block::Planks), 99);
    sim.player.pitch = -1.5;
    for i in 0..300 {
        sim.tick(&Input { use_held: true, jump: i % 40 == 0, ..Default::default() });
        assert!(!sim.player.is_stuck(&sim.world));
    }
}

#[test]
fn tends_fires_and_opens_doors() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    let use_held = Input { use_held: true, ..Default::default() };
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    let wall = feet + IVec3::new(3, 1, 0);
    sim.world.set(wall, Block::Door);
    sim.world.set(wall - IVec3::Y, Block::Door);
    sim.tick(&use_held);
    sim.tick(&use_held);
    assert_eq!([0, 1].map(|y| sim.world.at(wall - IVec3::Y * y)), [Some(Block::OpenDoor); 2]);
    sim.tick(&Input::default());

    let fire = feet + IVec3::new(2, 1, 0);
    sim.world.set(fire, Block::Campfire);
    sim.inventory.add(Item::Stick, 1);
    // It's lower than the eyes.
    sim.player.pitch = -0.2;
    sim.tick(&use_held);
    assert!(sim.world.at(fire).unwrap().has_flames());
    assert!(sim.fires.contains_key(&fire) && sim.inventory.count(Item::Stick) == 0);
}

/// Whatever's made of wood burns as long as that wood would, and coal a lot longer.
#[test]
fn coal_and_anything_made_of_wood_burn() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    sim.player.pitch = -0.2;
    let fire = feet + IVec3::new(2, 1, 0);
    let [plank, stick] = [Item::Block(Block::Planks), Item::Stick].map(|i| i.fuel().unwrap());
    let blocks = [
        (Block::Door, 3.0 * plank),
        (Block::Trapdoor, 2.0 * plank),
        (Block::Bed, 3.0 * plank),
        (Block::Stairs, 0.75 * plank),
        (Block::Slab, 0.5 * plank),
        (Block::Fence, 0.5 * plank + stick),
        (Block::Gate, 2.0 * plank + 2.0 * stick),
        (Block::Crate, 4.0 * plank + 2.0 * stick),
        (Block::Rack, 2.0 * plank),
        (Block::Window, 2.0 * plank),
        (Block::Rails, 0.5 * plank + stick),
        (Block::Ladder, plank),
    ];
    let things = blocks.map(|(block, fuel)| (Item::Block(block), fuel)).into_iter();
    for (item, fuel) in things.chain([(Item::Sled, 4.0 * plank + 6.0 * stick), (Item::Coal, 12.0 * plank)]) {
        sim.world.set(fire, Block::Campfire);
        sim.fires.clear();
        sim.inventory.add(item, 1);
        sim.tick(&Input { use_held: true, ..Default::default() });
        let burns = sim.fires.get(&fire).copied().unwrap_or(0.0);
        assert!((burns - fuel).abs() < 0.1, "{item:?} burns for {burns}, not {fuel}");
        assert_eq!(sim.inventory.count(item), 0);
        sim.tick(&Input::default());
    }
    let stony = [Block::PackedSnow, Block::Campfire, Block::Mill, Block::Bellows, Block::ClayStairs, Block::StoneWall]
        .map(Item::Block);
    let metal = [Block::CopperRails, Block::SteelRails, Block::WaterWheel, Block::Windmill, Block::SmallEngine];
    let others = [Item::Hatchet, Item::Spear, LIT_TORCH, Item::Cart];
    for item in others.into_iter().chain(stony).chain(metal.map(Item::Block)) {
        assert_eq!(item.fuel(), None, "{item:?}");
    }
}

#[test]
fn doors_are_two_blocks_high() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    let use_held = Input { use_held: true, ..Default::default() };
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    let top = feet + IVec3::new(2, 1, 0);
    let bottom = top - IVec3::Y;
    let door = |sim: &Sim| [bottom, top].map(|p| sim.world.at(p).unwrap());
    // Against the wall, where the ceiling leaves no room over the block at the eyes, so it goes one lower.
    sim.world.set(top + IVec3::Y, Block::Planks);
    sim.inventory.add(Item::Block(Block::Door), 1);
    sim.tick(&use_held);
    assert_eq!(door(&sim), [Block::Door, Block::DoorTop]);
    assert_eq!(sim.inventory.count(Item::Block(Block::Door)), 0);
    sim.tick(&Input::default());
    sim.tick(&use_held);
    assert_eq!(door(&sim), [Block::OpenDoor, Block::OpenDoorTop]);
    for _ in 0..200 {
        if door(&sim)[1] == Block::Air {
            break;
        }
        sim.tick(&Input { dig: true, ..Default::default() });
    }
    assert_eq!(door(&sim), [Block::Air; 2]);
    wait(&mut sim, 2.0);
    let lying: u32 = sim.drops.iter().filter(|d| d.item == Item::Block(Block::Door)).map(|d| d.batch.count).sum();
    assert_eq!(sim.inventory.count(Item::Block(Block::Door)) + lying, 1);
}

#[test]
fn saves_and_loads() {
    let mut sim = at_hour_in(3, EVENING);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    sim.inventory.add(Item::Mushroom, 2);
    sim.inventory.add(Item::Block(Block::SpruceLog), 7);
    sim.inventory.select(1);
    sim.player.look(1.0, 0.3);
    wait(&mut sim, 2.0);
    let save = sim.save();
    let mut loaded = common::load(&save, 3).unwrap();
    let (before, after) = (save.lines(), loaded.save().lines());
    let differs = before.iter().zip(&after).find(|(a, b)| a != b);
    assert!(differs.is_none() && before.len() == after.len(), "{differs:?}");
    // Gusts blow the same in both.
    wait(&mut sim, 0.1);
    wait(&mut loaded, 0.1);
    assert!((loaded.heat.felt() - sim.heat.felt()).abs() < 1.0);
    assert_eq!(loaded.player.pos, sim.player.pos);
    assert_eq!(loaded.heat.room().unwrap().fires.len(), 1);
}

/// What the player changed is still there after they've been far away.
#[test]
fn changes_outlast_unloading() {
    let mut sim = at_hour(12.0);
    let home = sim.player.pos;
    let p = home.floor().as_ivec3() + IVec3::new(2, 5, 0);
    sim.world.set(p, Block::Clay);
    sim.player.pos = sim.world.prepare(1000, 1000);
    wait(&mut sim, 0.1);
    assert_eq!(sim.world.at(p), None);
    sim.world.prepare(home.x.floor() as i32, home.z.floor() as i32);
    assert_eq!(sim.world.at(p), Some(Block::Clay));
}

#[test]
fn points_at_rocks_only_where_they_are() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, IVec3::new(3, 3, 3), Block::Planks, Block::Planks);
    let rocks = feet + IVec3::X;
    sim.world.set(rocks, Block::Pebbles);
    wait(&mut sim, 0.1);
    let mut look_at = |x: f32, y: f32, z: f32| {
        let to = rocks.as_vec3() + glam::Vec3::new(x, y, z);
        sim.player.look_at(to);
        assert!(sim.player.look_direction().dot((to - sim.player.eye(1.0)).normalize()) > 0.999);
        sim.target().unwrap().pos
    };
    // Right onto the top of a stone.
    let cell = (0..16 * 16)
        .map(|i| IVec3::new(i / 16, 2, i % 16))
        .find(|&c| Litter::of(Block::Pebbles, Block::Planks, rocks).unwrap().piece_in(c).is_some())
        .unwrap();
    let stone = (cell.as_vec3() + 0.5) / 16.0;
    assert_eq!(look_at(0.5, 0.0, 0.5), rocks - IVec3::Y, "between the stones");
    assert_eq!(look_at(stone.x, stone.y, stone.z), rocks);
    for corner in [0.03, 0.97] {
        assert_eq!(look_at(0.97, 0.0, corner), rocks - IVec3::Y, "the floor next to the stones");
    }
    assert_eq!(look_at(0.97, 0.9, 0.5), rocks + IVec3::X * 2, "the wall behind it");

    look_at(stone.x, stone.y, stone.z);
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!((sim.world.at(rocks), sim.inventory.count(Item::Rock)), (Some(Block::Air), 2));
}

#[test]
fn walks_through_rocks() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    sim.world.set(feet + IVec3::X, Block::Pebbles);
    wait(&mut sim, 0.1);
    sim.player.yaw = std::f32::consts::FRAC_PI_2;
    for _ in 0..60 {
        sim.tick(&Input { walk: glam::Vec2::Y, ..Default::default() });
        assert!((sim.player.pos.y - feet.y as f32).abs() < 0.01);
    }
    assert!(sim.player.pos.x - feet.x > 2.0);
}

#[test]
fn logs_point_away_from_what_they_are_placed_against() {
    use Block::*;
    for [upright, x, z] in [
        [SpruceLog, SpruceLogX, SpruceLogZ],
        [BirchLog, BirchLogX, BirchLogZ],
        [PineLog, PineLogX, PineLogZ],
        [LarchLog, LarchLogX, LarchLogZ],
        [DeadLog, DeadLogX, DeadLogZ],
        [ThinBirchLog, ThinBirchLogX, ThinBirchLogZ],
        [ThinSpruceLog, ThinSpruceLogX, ThinSpruceLogZ],
    ] {
        let mut sim = at_hour(12.0);
        let feet = build(&mut sim, IVec3::new(4, 4, 4), Planks, Planks);
        sim.player.pos = Point::from(feet.as_vec3() + glam::Vec3::new(1.5, 0.0, 1.5));
        sim.inventory.add(Item::Hatchet, 1);
        sim.inventory.add(Item::Block(upright), 9);
        hold(&mut sim, Item::Block(upright));
        wait(&mut sim, 0.1);
        let (east, south) = (std::f32::consts::FRAC_PI_2, std::f32::consts::PI);
        let looks = [(east, 0.0, x), (south, 0.0, z), (-east, 0.0, x), (0.0, 0.0, z), (0.0, 1.5, upright)];
        let mut placed = Vec::new();
        for (yaw, pitch, expected) in looks {
            (sim.player.yaw, sim.player.pitch) = (yaw, pitch);
            let front = sim.target().unwrap().front;
            sim.tick(&Input { use_held: true, ..Default::default() });
            sim.tick(&Input::default());
            assert_eq!(sim.world.at(front), Some(expected));
            placed.push((front, expected));
        }
        // Grass makes way for a log, which stands on the ground, though it's the side of the grass that's seen.
        let p = feet + IVec3::new(3, 0, 3);
        sim.world.set(p, TallGrass3);
        sim.player.look_at(p.as_vec3() + glam::Vec3::new(0.05, 0.5, 0.3));
        assert_eq!(sim.target().unwrap().pos, p);
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
        assert_eq!(sim.world.at(p), Some(upright));
        placed.push((p, upright));

        let loaded = common::load(&sim.save(), 2).unwrap();
        for &(p, block) in &placed {
            assert_eq!(loaded.world.at(p), Some(block), "after loading");
        }

        assert_eq!(sim.inventory.count(Item::Block(upright)), 3);
        (sim.player.yaw, sim.player.pitch) = (east, 0.0);
        hold(&mut sim, Item::Hatchet);
        for _ in 0..60 {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(placed[0].0), Some(Air));
        fetch(&mut sim);
        assert_eq!(sim.inventory.count(Item::Block(upright)), 4, "it's the same item again");
    }
}

/// How warm a small closed cabin of planks is after two hours of a freezing night, once `fill` put something in its
/// corner, with the player in it or not.
fn cabin_with(inside: bool, fill: impl Fn(&mut Sim, IVec3)) -> f32 {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    if inside {
        sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(1.5, 0.001, 1.5));
    } else {
        // On a block up in the air.
        let top = feet + IVec3::new(12, 12, 0);
        sim.world.set(top - IVec3::Y, Block::Stone);
        open_above(&mut sim, top - IVec3::Y);
        sim.player.pos = Point::from(top.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    }
    fill(&mut sim, feet);
    for _ in 0..(2.0 / 24.0 * DAY * 60.0) as u32 {
        sim.vitals = Default::default();
        sim.tick(&Input::default());
    }
    assert!(sim.heat.here.outdoors < -8.0, "{}", sim.heat.here.outdoors);
    sim.heat.room_temperature(feet).expect("something warm is in there")
}

fn animals(kind: Kind, count: usize) -> impl Fn(&mut Sim, IVec3) {
    move |sim, feet| {
        for _ in 0..count {
            sim.animals.all.push(Animal::at(kind, feet.as_vec3() + Vec3::new(1.5, 0.0, 1.5)));
        }
    }
}

fn torch(sim: &mut Sim, feet: IVec3) {
    sim.world.set(feet, Block::LitTorch);
    sim.torches.insert(feet, Placed { kind: TorchKind::Torch, left: 240.0, lit: true });
}

#[test]
fn torches_the_player_and_animals_give_heat() {
    // Next to nothing, but the cabin is simulated.
    let empty = cabin_with(false, animals(Kind::Rat, 1));
    let [hare, deer, deers] = [(Kind::Hare, 1), (Kind::Deer, 1), (Kind::Deer, 4)]
        .map(|(kind, count)| cabin_with(false, animals(kind, count)) - empty);
    let player = cabin_with(true, |_, _| ()) - empty;
    let torch = cabin_with(false, torch) - empty;
    let held = cabin_with(true, |sim, _| {
        sim.inventory.add(LIT_TORCH, 1);
    }) - empty;
    let fire = cabin_with(false, light_fire) - empty;
    let numbers = format!(
        "empty {empty}, hare +{hare}, player +{player}, deer +{deer}, 4 deer +{deers}, torch +{torch}, \
         player with torch +{held}, fire +{fire}"
    );
    // Shown by `--nocapture`.
    println!("{numbers}");
    assert!(0.0 < hare && hare < player && 1.0 < player && player < deer && deer < deers, "{numbers}");
    assert!(torch > player && held > torch && fire > 3.0 * torch, "{numbers}");
    // A pen keeps them warmer, but it's no match for a fire.
    assert!(deers > 3.0 && deers < fire, "{numbers}");
}

#[test]
fn unlit_torches_and_fish_give_no_heat() {
    let rat = || animals(Kind::Rat, 1);
    let empty = cabin_with(false, rat());
    let unlit = cabin_with(false, |sim, feet| {
        rat()(sim, feet);
        sim.world.set(feet, Block::Torch);
        sim.torches.insert(feet, Placed { kind: TorchKind::Torch, left: 240.0, lit: false });
    });
    let fish = cabin_with(false, |sim, feet| {
        rat()(sim, feet);
        animals(Kind::Perch, 1)(sim, feet);
    });
    assert!((unlit - empty).abs() < 0.2 && (fish - empty).abs() < 0.2, "{empty} {unlit} {fish}");
}
