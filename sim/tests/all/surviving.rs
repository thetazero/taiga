use crate::common::{self, BERRIES, clear_year, fetch, hold};
use glam::{IVec3, Vec2, Vec3};
use taiga_sim::food::{Batch, Stored};
use taiga_sim::litter::Litter;
use taiga_sim::torches::{Placed, TorchKind};
use taiga_sim::{Block, COALS, DAY, FADES, Input, Item, LIT_TORCH, Point, RECIPES, Sim, Weather};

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
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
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
        sim.entities.me.vitals.food = 100.0;
        sim.tick(&Input::default());
    }
}

/// In the open, in heavy rain.
fn in_rain() -> Sim {
    let mut sim = common::new(2);
    sim.animals.spawning = false;
    sim.collapses = false;
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    open_above(&mut sim, feet);
    let rain = |t: f64| Weather::new(sim.world.seed(), t).at(sim.entities.me.player.pos).rain;
    let hours = (0..).map(|h| f64::from(h) / 24.0 * DAY);
    sim.time = hours.into_iter().find(|&t| rain(t) > 0.9 && rain(t + 20.0) > 0.9).expect("it rains");
    sim
}

/// It also chills the player and puts out torches. A roof keeps all of it off.
#[test]
fn rain_ruins_food_that_hangs_in_the_open_but_does_not_put_out_fires() {
    let mut sim = in_rain();
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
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
    let torch = feet - IVec3::Z;
    open_above(&mut sim, torch);
    sim.entities.me.inventory.add(LIT_TORCH, 1);
    sim.world.set(torch, Block::LitTorch);
    sim.torches.insert(torch, Placed { kind: TorchKind::Torch, left: 200.0, lit: true });
    for (roof, wet) in [(Block::Planks, false), (Block::Air, true)] {
        [feet, torch].iter().for_each(|p| sim.world.set(p + IVec3::Y * 3, roof));
        wait(&mut sim, 0.02);
        let chill = sim.air() + sim.entities.me.here.radiation - sim.felt();
        assert!(if wet { chill > 5.0 } else { chill == 0.0 }, "{roof:?}: {chill}");
        let burn = (sim.held_flame() > 0.0, sim.world.at(torch) == Some(Block::LitTorch));
        assert_eq!(burn, (!wet, !wet), "{roof:?}");
    }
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
    assert_eq!(sim.died_of().as_deref(), Some("You froze to death."));
}

#[test]
fn an_open_fire_is_not_enough() {
    let mut sim = at_hour(EVENING);
    let feet = sim.entities.me.player.pos.floor().as_ivec3();
    light_fire(&mut sim, feet);
    wait(&mut sim, 16.0);
    assert!(sim.entities.me.death.is_some());
}

#[test]
fn a_fire_in_a_room_keeps_you_alive() {
    // Late in the night, with the walls that keep in the least.
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::SpruceLeaves, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    wait(&mut sim, 3.0);
    assert!(sim.entities.me.death.is_none() && sim.entities.me.vitals.warmth > 90.0, "{:?}", sim.entities.me.vitals);
}

/// With the player outside.
#[test]
fn a_fire_walled_in_with_clay_gets_hottest() {
    let inside = |wall: Block| {
        let mut sim = at_hour(EVENING);
        let fire = build(&mut sim, IVec3::ONE, wall, wall);
        sim.entities.me.player.pos.y += 2.0;
        light_fire(&mut sim, fire);
        wait(&mut sim, 1.0);
        sim.world.room_temperature(fire)
    };
    assert_eq!(inside(Block::Air), None, "an open fire is as cold as outdoors");
    let clay = inside(Block::Clay).expect("it's a room");
    assert!(clay > 400.0, "{clay}");
    // Of wood, mud, dirt and stone, wood lets the least through.
    let planks = inside(Block::Planks).expect("it's a room");
    assert!(clay > planks * 1.1, "planks: {planks}, clay: {clay}");
}

#[test]
fn a_room_without_a_fire_is_not_enough_in_winter() {
    for wall in [Block::Planks] {
        let mut sim = at_hour(EVENING);
        sim.time += 10.0 * DAY;
        build(&mut sim, CABIN, wall, Block::Dirt);
        wait(&mut sim, 20.0);
        assert!(sim.entities.me.death.is_some(), "{wall:?}: {:?}", sim.entities.me.vitals);
    }
}

/// Plank walls and a dirt floor, with 54 blocks of air, on a freezing first night.
#[test]
fn a_fire_warms_a_house_with_a_dirt_floor() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, IVec3::new(9, 2, 3), Block::Planks, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    wait(&mut sim, 3.0);
    assert!(sim.entities.me.here.outdoors < -9.0, "{}", sim.entities.me.here.outdoors);
    sim.entities.me.vitals.warmth = 50.0;
    wait(&mut sim, 1.0);
    assert!(sim.felt() > 7.0 && sim.entities.me.vitals.warmth > 52.0, "{}: {:?}", sim.felt(), sim.entities.me.vitals);
}

#[test]
fn a_fire_warms_a_hole() {
    for ground in [Block::Dirt] {
        let mut sim = at_hour(23.0);
        let top = sim.entities.me.player.pos;
        // It takes the ground a while to get as cold as at that hour.
        wait(&mut sim, 0.7);
        sim.entities.me.player.pos.y -= 12.0;
        let feet = build(&mut sim, IVec3::new(5, 2, 5), ground, ground);
        assert!(top.y > feet.y as f32);
        light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 1));
        wait(&mut sim, 4.0);
        assert!(sim.felt() > 4.5, "{ground:?}: {}", sim.felt());
    }
}

/// How warm what's in a cell looks in thermal vision.
fn seen(sim: &Sim, p: IVec3) -> Option<f32> {
    let (s, c) = (p.div_euclid(IVec3::splat(16)), p.rem_euclid(IVec3::splat(16)));
    sim.world.warmth_in(&sim.weather(), s).expect("it's simulated")[((c.z * 16 + c.y) * 16 + c.x) as usize]
}

#[test]
fn thermal_vision_sees_a_warm_house() {
    let mut sim = at_hour(23.0);
    let feet = build(&mut sim, CABIN, Block::SpruceLog, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    wait(&mut sim, 3.0);
    let (air, wall) = (seen(&sim, feet).unwrap(), seen(&sim, feet - IVec3::X).unwrap());
    assert_eq!(Some(air), sim.world.room_temperature(feet));
    assert!(wall < air && wall > sim.entities.me.here.outdoors, "{wall}");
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
        sim.room().expect("it's a room").temperature
    };
    let [wall, window] = [Block::SpruceLog, Block::Window].map(warmth);
    assert!(wall > window + 0.05, "{wall} {window}");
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
            sim.entities.me.player.health = 100.0;
            sim.tick(&Input::default());
        }
        sim.world.room_temperature(feet).expect("it's a room")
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
    assert!(sim.room().is_none() && sim.felt() < -8.0);
    for (x, y, z) in cells().filter(|&(x, y, z)| x >= -1 && opened(x, y, z)) {
        sim.world.set(feet + IVec3::new(x, y, z), Block::SpruceLog);
    }
    wait(&mut sim, 0.2);
    let aired = sim.felt();
    assert!(aired > sim.entities.me.here.outdoors + 5.0, "{aired}");
}

/// Or else that would warm it for free.
#[test]
fn digging_out_and_placing_blocks_does_not_warm_a_room() {
    for wall in [Block::SpruceLog] {
        // Ticks between digging a block out and placing it, if that's done at all.
        let warmth = |pause: Option<u32>| {
            let mut sim = at_hour(23.0);
            let feet = build(&mut sim, CABIN, wall, Block::Dirt);
            for p in (-2..5).flat_map(|x| (0..2).flat_map(move |y| (-2..5).map(move |z| IVec3::new(x, y, z)))) {
                if p.x == -2 || p.x == 4 || p.z == -2 || p.z == 4 {
                    sim.world.set(feet + p, wall);
                }
            }
            sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(1.5, 0.001, 1.5));
            let fire = feet + IVec3::new(2, 0, 2);
            light_vented_fire(&mut sim, fire);
            wait(&mut sim, 0.2);
            let placed = Item::Block(wall);
            sim.entities.me.inventory.add(placed, 1);
            hold(&mut sim, placed);
            for i in 0..40 {
                (sim.entities.me.player.yaw, sim.entities.me.player.pitch) =
                    (i as f32 * std::f32::consts::FRAC_PI_2, 0.0);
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
                    sim.entities.me.inventory.add(placed, 1);
                }
                for _ in 0..119 - pause.unwrap_or(0) {
                    sim.tick(&Input::default());
                }
            }
            // While it burns, such a small room is as warm as any gets.
            sim.world.set(fire, Block::Campfire);
            sim.fires.clear();
            wait(&mut sim, 0.1);
            sim.world.room_temperature(feet).expect("it's a room")
        };
        let alone = warmth(None);
        for pause in [5] {
            let dug = warmth(Some(pause));
            assert!(dug <= alone, "{wall:?} after {pause} ticks: {dug}, or {alone} if left alone");
        }
    }
}

#[test]
fn a_fire_in_a_closed_room_chokes() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, IVec3::new(6, 3, 6), Block::Planks, Block::Dirt);
    light_fire(&mut sim, feet + IVec3::X);
    wait(&mut sim, 6.0);
    assert_eq!(sim.died_of().as_deref(), Some("You choked on smoke."));
    assert_eq!(sim.entities.me.since_hurt, 0.0, "it's seen to hurt");
}

#[test]
fn smoke_rises_out_of_holes() {
    // Where the hole is, and whether that lets out the smoke.
    let holes = [("elsewhere in the roof", IVec3::new(0, 3, 2), true), ("at the floor", IVec3::new(-1, 0, 1), false)];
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
        assert_eq!(sim.entities.me.death.is_none(), lets_out, "{name}");
        let room = sim.room().expect(name);
        assert_eq!(room.holes.len(), 1, "{name}");
        assert!(sim.felt() > sim.entities.me.here.outdoors + 8.0, "{name}: {}", sim.felt());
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
        let room = sim.world.room_at(fire).unwrap();
        let (way, gets_out) = room.smoke_way(fire);
        assert_eq!(gets_out, has_hole);
        assert!(way.windows(2).all(|w| (w[1] - w[0]).abs().element_sum() == 1), "{way:?}");
        assert!(way[..way.len() - 1].iter().all(|p| room.cells.contains(p)), "{way:?}");
        assert_eq!(way.contains(&(feet + IVec3::new(6, 2, 1))), !has_hole, "{way:?}");
        let loft = feet + IVec3::new(5, 4, 1);
        assert_eq!(sim.world.smoke_at(loft) > 0.0, !has_hole);
    }
}

#[test]
fn smoke_stays_until_there_is_a_hole() {
    // The world stops once the player is dead.
    let an_hour = |sim: &mut Sim| {
        for _ in 0..40 {
            sim.entities.me.player.health = 100.0;
            (0..60).for_each(|_| sim.tick(&Input::default()));
        }
    };
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    let (fire, head) = (feet + IVec3::new(2, 0, 2), feet + IVec3::Y);
    light_fire(&mut sim, fire);
    an_hour(&mut sim);
    assert_eq!(sim.world.smoke_at(head), 1.0);
    // Not by itself once the fire is out, however cold it gets, nor when it's saved.
    sim.world.set(fire, Block::Campfire);
    sim.fires.clear();
    let mut sim = common::load(&sim.save(), 2).expect("it loads");
    an_hour(&mut sim);
    assert_eq!(sim.world.smoke_at(head), 1.0);
    open_above(&mut sim, fire);
    an_hour(&mut sim);
    assert_eq!(sim.world.smoke_at(head), 0.0);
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
            sim.heal();
            sim.tick(&Input::default());
        }
        assert_eq!(sim.room().unwrap().holes.len(), holes.len());
        sim.room().unwrap().temperature - sim.entities.me.here.outdoors
    };
    // With one more, it's no longer a room.
    let wall: Vec<_> = (0..4).map(|i| IVec3::new(-1, i % 2, i / 2)).collect();
    let [none, one, all] = [0, 1, 4].map(|n| warmer(&wall[..n]));
    println!("{none} {one} {all}");
    assert!(none > one && one > all, "{none} {one} {all}");
    assert!(one > 15.0 && all < 10.0, "{one} {all}");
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
    let size = |sim: &Sim| sim.room().map(|r| (r.cells.len(), r.holes.len()));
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
    assert_eq!(sim.room().unwrap().cells.len(), 18);
    // A hole in the wall is part of it. Out from under the roof.
    sim.world.set(feet + IVec3::new(-1, 1, 1), Block::Air);
    for x in 2..5 {
        for y in 0..60 {
            sim.world.set(feet + IVec3::new(-x, y, 1), Block::Air);
        }
    }
    wait(&mut sim, 0.1);
    let size = |sim: &Sim| sim.room().map(|r| (r.cells.len(), r.holes.len()));
    assert_eq!(size(&sim), Some((19, 1)));
    // A door closes it. If that's open, the room still ends there, with a hole.
    for (door, expected) in [(Block::Door, (18, 0)), (Block::OpenDoor, (18, 1))] {
        sim.world.set(feet + IVec3::new(-1, 1, 1), door);
        wait(&mut sim, 0.1);
        assert_eq!(size(&sim), Some(expected));
    }
    sim.entities.me.player.pos.x -= 4.0;
    wait(&mut sim, 0.1);
    assert!(sim.room().is_none());
}

#[test]
fn fires_burn_out() {
    let mut sim = at_hour(12.0);
    let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(3, 0, 0);
    light_fire(&mut sim, p);
    sim.fires.insert(p, FADES + 1.0);
    sim.entities.me.player.pos = Point::from(p.as_vec3() + glam::Vec3::new(2.5, 0.0, 0.5));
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
fn holding_the_button_eats_until_full_without_waste() {
    const USE: Input = Input {
        use_held: true,
        walk: Vec2::ZERO,
        jump: false,
        run: false,
        crouch: false,
        hop: false,
        dig: false,
        flies: 0.0,
    };
    let eat = |sim: &mut Sim, ticks: u32| {
        for _ in 0..ticks {
            sim.entities.me.vitals.warmth = 100.0;
            sim.tick(&USE);
        }
    };
    let mut sim = at_hour(12.0);
    sim.entities.me.player.pitch = 1.5;
    sim.entities.me.vitals.food = 83.0;
    sim.entities.me.inventory.add(BERRIES, 25);
    // First a whole bite, then one of what there is still room for.
    for (left, ticks) in [(25, 59), (15, 2), (15, 58), (8, 2), (8, 300)] {
        eat(&mut sim, ticks);
        assert_eq!(sim.entities.me.inventory.count(BERRIES), left, "they all take the same time");
    }
    // Letting go starts it over, as does something else in hand.
    sim.entities.me.vitals.food = 20.0;
    for _ in 0..10 {
        sim.tick(&Input::default());
        eat(&mut sim, 50);
    }
    sim.entities.me.inventory.select(1);
    eat(&mut sim, 1);
    sim.entities.me.inventory.select(0);
    eat(&mut sim, 200);
    assert_eq!(sim.entities.me.inventory.count(BERRIES), 8);
    // What comes to be in hand while the button is held for something else isn't eaten.
    let mut sim = at_hour(12.0);
    sim.entities.me.player.pitch = 1.5;
    sim.entities.me.vitals.food = 20.0;
    eat(&mut sim, 1);
    sim.entities.me.inventory.add(BERRIES, 25);
    eat(&mut sim, 200);
    assert_eq!(sim.entities.me.inventory.count(BERRIES), 25);
    // From the off-hand, too.
    sim.entities.me.inventory.swap_hands();
    sim.tick(&Input::default());
    eat(&mut sim, 65);
    assert!(sim.entities.me.inventory.count(BERRIES) == 15 && sim.entities.me.vitals.food > 21.0);
}

#[test]
fn digs_crafts_and_places() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, IVec3::new(3, 3, 3), Block::SpruceLog, Block::Gravel);
    wait(&mut sim, 0.1);
    let dig = Input { dig: true, ..Default::default() };
    sim.entities.me.player.pitch = -1.5;
    sim.tick(&dig);
    assert_eq!(sim.world.at(feet - IVec3::Y), Some(Block::Gravel), "takes time");
    let (digging, progress) = sim.entities.me.hands.digging().expect("it's being dug");
    assert!(digging == feet - IVec3::Y && progress > 0.0 && progress < 1.0);
    sim.tick(&Input::default());
    assert_eq!(sim.entities.me.hands.digging(), None, "stopping starts it over");
    for _ in 0..60 {
        sim.tick(&dig);
    }
    fetch(&mut sim);
    let gravel = Item::Block(Block::Gravel);
    assert_eq!((sim.world.at(feet - IVec3::Y), sim.entities.me.inventory.count(gravel)), (Some(Block::Air), 1));
    assert_eq!(
        sim.entities.me.inventory.count(Item::Rock),
        0,
        "or placing and digging it again would give endless rocks"
    );

    (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, 0.0);
    for _ in 0..60 * 4 {
        sim.tick(&dig);
    }
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::SpruceLog)), 0, "not by hand");
    assert_eq!(sim.entities.me.hands.needs, Some(Item::Hatchet));
    sim.entities.me.inventory.add(Item::Hatchet, 1);
    assert_ne!(sim.entities.me.inventory.held(), Some(Item::Hatchet));
    for _ in 0..60 * 4 {
        sim.tick(&dig);
    }
    assert_eq!(sim.entities.me.hands.needs, Some(Item::Hatchet), "it has to be in hand");
    assert_eq!(sim.entities.me.inventory.condition(Item::Hatchet), Some(1.0));
    hold(&mut sim, Item::Hatchet);
    for _ in 0..30 {
        sim.tick(&dig);
    }
    assert!(sim.entities.me.hands.progress > 0.5);
    sim.entities.me.inventory.select(5);
    sim.tick(&dig);
    assert!(sim.entities.me.hands.progress < 0.1, "or it could be finished with something that doesn't wear");
    hold(&mut sim, Item::Hatchet);
    for _ in 0..60 {
        sim.tick(&dig);
    }
    assert!(sim.entities.me.inventory.condition(Item::Hatchet).unwrap() < 1.0);
    fetch(&mut sim);
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::SpruceLog)), 1, "only the log, as it's no tree");
    sim.entities.me.inventory.add(Item::Block(Block::SpruceLog), 4);
    sim.entities.me.inventory.add(Item::Stick, 2);
    sim.entities.me.inventory.add(Item::Fiber, 20);
    sim.entities.me.inventory.add(Item::Rock, 20);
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
            sim.entities.me.inventory.craft(recipe);
        }
    }
    for item in made {
        assert!(sim.entities.me.inventory.count(item) > 0, "no {item:?}: {:?}", sim.entities.me.inventory);
    }

    hold(&mut sim, Item::Block(Block::Planks));
    let before = sim.entities.me.inventory.count(Item::Block(Block::Planks));
    sim.entities.me.player.yaw = std::f32::consts::FRAC_PI_2;
    let front = sim.target().unwrap().front;
    sim.tick(&Input { use_held: true, ..Default::default() });
    assert_eq!(sim.world.at(front), Some(Block::Planks));
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::Planks)), before - 1);
    assert!(!sim.entities.me.player.is_stuck(&sim.world));
}

#[test]
fn never_places_a_block_in_the_player() {
    let mut sim = at_hour(12.0);
    wait(&mut sim, 0.1);
    sim.entities.me.inventory.add(Item::Block(Block::Planks), 99);
    sim.entities.me.player.pitch = -1.5;
    for i in 0..300 {
        sim.tick(&Input { use_held: true, jump: i % 40 == 0, ..Default::default() });
        assert!(!sim.entities.me.player.is_stuck(&sim.world));
    }
}

#[test]
fn tends_fires_and_opens_doors() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    let use_held = Input { use_held: true, ..Default::default() };
    sim.entities.me.player.yaw = std::f32::consts::FRAC_PI_2;
    let wall = feet + IVec3::new(3, 1, 0);
    sim.world.set(wall, Block::Door);
    sim.world.set(wall - IVec3::Y, Block::Door);
    sim.tick(&use_held);
    sim.tick(&use_held);
    assert_eq!([0, 1].map(|y| sim.world.at(wall - IVec3::Y * y)), [Some(Block::OpenDoor); 2]);
    sim.tick(&Input::default());

    let fire = feet + IVec3::new(2, 0, 0);
    sim.world.set(fire, Block::Campfire);
    sim.entities.me.player.look_at(fire.as_vec3() + Vec3::new(0.5, 0.2, 0.5));
    sim.tick(&use_held);
    assert_eq!(sim.entities.me.hands.needs, Some(Item::Stick), "it shows what lights it");
    sim.tick(&Input::default());
    assert_eq!(sim.entities.me.hands.needs, None);
    sim.entities.me.inventory.add(Item::Stick, 1);
    sim.tick(&use_held);
    assert!(sim.entities.me.hands.needs.is_none() && sim.world.at(fire).unwrap().has_flames());
    assert!(sim.fires.contains_key(&fire) && sim.entities.me.inventory.count(Item::Stick) == 0);

    // Coals warm less, and what's put on them burns for as long as ever.
    light_fire(&mut sim, fire);
    wait(&mut sim, 0.1);
    let lit = sim.entities.me.here.radiation;
    sim.fires.insert(fire, -1.0);
    (0..60).for_each(|_| sim.tick(&Input::default()));
    assert_eq!((sim.world.at(fire), sim.room().unwrap().fires.len()), (Some(Block::Coals), 0));
    assert!(sim.entities.me.here.radiation > 0.0 && sim.entities.me.here.radiation < lit);
    sim.entities.me.inventory.add(Item::Block(Block::SpruceLog), 1);
    sim.tick(&use_held);
    assert!(sim.world.at(fire) == Some(Block::LitCampfire) && sim.fires[&fire] > 159.0);
}

#[test]
fn doors_are_two_blocks_high() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    wait(&mut sim, 0.1);
    let use_held = Input { use_held: true, ..Default::default() };
    sim.entities.me.player.yaw = std::f32::consts::FRAC_PI_2;
    let top = feet + IVec3::new(2, 1, 0);
    let bottom = top - IVec3::Y;
    let door = |sim: &Sim| [bottom, top].map(|p| sim.world.at(p).unwrap());
    // Against the wall, where the ceiling leaves no room over the block at the eyes, so it goes one lower.
    sim.world.set(top + IVec3::Y, Block::Planks);
    sim.entities.me.inventory.add(Item::Block(Block::Door), 1);
    sim.tick(&use_held);
    assert_eq!(door(&sim), [Block::Door, Block::DoorTop]);
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::Door)), 0);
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
    let lying: u32 =
        sim.entities.drops.iter().filter(|d| d.item == Item::Block(Block::Door)).map(|d| d.batch.count).sum();
    assert_eq!(sim.entities.me.inventory.count(Item::Block(Block::Door)) + lying, 1);
}

#[test]
fn saves_and_loads() {
    let mut sim = at_hour_in(3, EVENING);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Dirt);
    light_vented_fire(&mut sim, feet + IVec3::new(2, 0, 2));
    sim.entities.me.inventory.add(Item::Mushroom, 2);
    sim.entities.me.inventory.add(Item::Block(Block::SpruceLog), 7);
    sim.entities.me.inventory.select(1);
    sim.entities.me.player.look(1.0, 0.3);
    wait(&mut sim, 2.0);
    let save = sim.save();
    let mut loaded = common::load(&save, 3).unwrap();
    let (before, after) = (save.lines(), loaded.save().lines());
    let differs = before.iter().zip(&after).find(|(a, b)| a != b);
    assert!(differs.is_none() && before.len() == after.len(), "{differs:?}");
    // Gusts blow the same in both.
    wait(&mut sim, 0.1);
    wait(&mut loaded, 0.1);
    assert!((loaded.felt() - sim.felt()).abs() < 1.0);
    assert_eq!(loaded.entities.me.player.pos, sim.entities.me.player.pos);
    assert_eq!(loaded.room().unwrap().fires.len(), 1);
}

/// What the player changed is still there after they've been far away.
#[test]
fn changes_outlast_unloading() {
    let mut sim = at_hour(12.0);
    let home = sim.entities.me.player.pos;
    let p = home.floor().as_ivec3() + IVec3::new(2, 5, 0);
    sim.world.set(p, Block::Clay);
    sim.entities.me.player.pos = sim.world.prepare(1000, 1000);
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
        sim.entities.me.player.look_at(to);
        assert!(
            sim.entities.me.player.look_direction().dot((to - sim.entities.me.player.eye(1.0)).normalize()) > 0.999
        );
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
    assert_eq!((sim.world.at(rocks), sim.entities.me.inventory.count(Item::Rock)), (Some(Block::Air), 2));
}

#[test]
fn walks_through_rocks() {
    let mut sim = at_hour(12.0);
    let feet = build(&mut sim, CABIN, Block::Planks, Block::Planks);
    sim.world.set(feet + IVec3::X, Block::Pebbles);
    wait(&mut sim, 0.1);
    sim.entities.me.player.yaw = std::f32::consts::FRAC_PI_2;
    for _ in 0..60 {
        sim.tick(&Input { walk: glam::Vec2::Y, ..Default::default() });
        assert!((sim.entities.me.player.pos.y - feet.y as f32).abs() < 0.01);
    }
    assert!(sim.entities.me.player.pos.x - feet.x > 2.0);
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
        sim.entities.me.player.pos = Point::from(feet.as_vec3() + glam::Vec3::new(1.5, 0.0, 1.5));
        sim.entities.me.inventory.add(Item::Hatchet, 1);
        sim.entities.me.inventory.add(Item::Block(upright), 9);
        hold(&mut sim, Item::Block(upright));
        wait(&mut sim, 0.1);
        let (east, south) = (std::f32::consts::FRAC_PI_2, std::f32::consts::PI);
        let looks = [(east, 0.0, x), (south, 0.0, z), (-east, 0.0, x), (0.0, 0.0, z), (0.0, 1.5, upright)];
        let mut placed = Vec::new();
        for (yaw, pitch, expected) in looks {
            (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (yaw, pitch);
            let front = sim.target().unwrap().front;
            sim.tick(&Input { use_held: true, ..Default::default() });
            sim.tick(&Input::default());
            assert_eq!(sim.world.at(front), Some(expected));
            placed.push((front, expected));
        }
        // Grass makes way for a log, which stands on the ground, though it's the side of the grass that's seen.
        let p = feet + IVec3::new(3, 0, 3);
        sim.world.set(p, TallGrass3);
        sim.entities.me.player.look_at(p.as_vec3() + glam::Vec3::new(0.05, 0.5, 0.3));
        assert_eq!(sim.target().unwrap().pos, p);
        sim.tick(&Input { use_held: true, ..Default::default() });
        sim.tick(&Input::default());
        assert_eq!(sim.world.at(p), Some(upright));
        placed.push((p, upright));

        let loaded = common::load(&sim.save(), 2).unwrap();
        for &(p, block) in &placed {
            assert_eq!(loaded.world.at(p), Some(block), "after loading");
        }

        assert_eq!(sim.entities.me.inventory.count(Item::Block(upright)), 3);
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (east, 0.0);
        hold(&mut sim, Item::Hatchet);
        for _ in 0..60 {
            sim.tick(&Input { dig: true, ..Default::default() });
        }
        assert_eq!(sim.world.at(placed[0].0), Some(Air));
        fetch(&mut sim);
        assert_eq!(sim.entities.me.inventory.count(Item::Block(upright)), 4, "it's the same item again");
    }
}
