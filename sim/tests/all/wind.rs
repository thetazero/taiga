use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::Point;
use taiga_sim::{Block, Input, PlayerId, Sim, Sound, Vitals, Weather, climate};

/// On a wide floor in wind about as hard as this, with nothing else around.
fn windy(wind: std::ops::Range<f32>) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    let pos = sim.player.pos;
    let blows = |t: f64| wind.contains(&Weather::new(common::seed(), t).at(pos).wind);
    let mut times = (0..).map(|i| climate::WINTER + f64::from(i) * 20.0).take_while(|&t| t < climate::SPRING + 1e5);
    sim.time = times.find(|&t| [0.0, 30.0, 60.0].iter().all(|s| blows(t + s))).expect("it blows like that");
    let feet = pos.floor().as_ivec3();
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        for y in -2..20 {
            sim.world.set(feet + IVec3::new(x, y, z), if y < 0 { Block::Planks } else { Block::Air });
        }
    }
    sim.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    (sim, feet)
}

/// How often a sound is heard.
fn count(sim: &mut Sim, sound: Sound, seconds: u32) -> usize {
    let mut heard = 0;
    for _ in 0..seconds * 60 {
        sim.vitals = Vitals::default();
        sim.tick(&Input::default());
        heard += sim.noises.iter().filter(|n| n.sound == sound).count();
    }
    heard
}

const STORM: std::ops::Range<f32> = 0.95..2.1;

#[test]
fn doors_swing_and_knock() {
    let knocks = |wind, halves: [Block; 2], along_x: bool| {
        let (mut sim, feet) = windy(wind);
        let door = feet + IVec3::new(4, 0, 0);
        for i in 0..2 {
            let up = door + IVec3::Y * i;
            let side = if along_x { IVec3::X } else { IVec3::Z };
            sim.world.set(up, halves[i as usize]);
            sim.world.set(up + side, Block::Planks);
            sim.world.set(up - side, Block::Planks);
        }
        let heard = count(&mut sim, Sound::Knock, 30);
        assert_eq!(sim.world.at(door), Some(halves[0]));
        heard
    };
    let (open, closed) = ([Block::OpenDoor, Block::OpenDoorTop], [Block::Door, Block::DoorTop]);
    for along_x in [false, true] {
        for halves in [open, closed] {
            let (storm, calm) = (knocks(STORM, halves, along_x), knocks(0.0..0.02, halves, along_x));
            println!("{along_x} {halves:?}: {storm} {calm}");
            assert!((3..400).contains(&storm), "{storm}");
            assert_eq!(calm, 0);
        }
    }
}

#[test]
fn trees_creak() {
    let creaks = |wind| {
        let (mut sim, feet) = windy(wind);
        for (x, z) in (-6..6).flat_map(|x| (-6..6).map(move |z| (2 * x + 1, 2 * z + 1))) {
            for y in 0..10 {
                let block = if y < 9 { Block::SpruceLog } else { Block::SpruceLeaves };
                sim.world.set(feet + IVec3::new(x, y, z), block);
            }
        }
        count(&mut sim, Sound::Groan, 30)
    };
    let (storm, calm) = (creaks(STORM), creaks(0.0..0.02));
    println!("{storm} {calm}");
    assert!(storm > 0 && storm < 200, "{storm}");
    assert_eq!(calm, 0);
}

/// A room with a hole loses more heat the harder it blows, and one without doesn't.
#[test]
fn wind_blows_in_through_holes() {
    let warmer = |wind, hole: bool| {
        let (mut sim, feet) = windy(wind);
        for (x, y, z) in (0..5 * 4 * 5).map(|i| (i / 20, i / 5 % 4, i % 5)) {
            let inside = (1..4).contains(&x) && y < 3 && (1..4).contains(&z);
            sim.world.set(feet + IVec3::new(x - 2, y, z - 2), if inside { Block::Air } else { Block::Planks });
        }
        if hole {
            sim.world.set(feet + IVec3::new(-2, 1, 0), Block::Air);
        }
        let fire = feet + IVec3::new(1, 0, 1);
        sim.world.set(fire, Block::LitCampfire);
        sim.fires.insert(fire, 960.0);
        count(&mut sim, Sound::Knock, 60);
        sim.heat.room().expect("it's a room").temperature - sim.heat.here.outdoors
    };
    let part = |hole: bool| warmer(STORM, hole) / warmer(0.0..0.02, hole);
    let (hole, closed) = (part(true), part(false));
    println!("{hole} {closed}");
    assert!(hole < 0.85 && hole < 0.9 * closed, "{hole} {closed}");
}

#[test]
fn wind_blows_around_everyone() {
    let (mut sim, feet) = windy(STORM);
    for i in 0..2 {
        let up = feet + IVec3::new(4, i, 0);
        sim.world.set(up, [Block::OpenDoor, Block::OpenDoorTop][i as usize]);
        sim.world.set(up + IVec3::Z, Block::Planks);
        sim.world.set(up - IVec3::Z, Block::Planks);
    }
    // A friend stays by the door, and the one whose world it is goes far away.
    let friend = PlayerId(5);
    sim.join(friend);
    let at = sim.player.pos;
    sim.as_player(friend, |sim| sim.player.pos = at);
    sim.player.pos = sim.world.prepare(feet.x + 300, feet.z);
    assert!(count(&mut sim, Sound::Knock, 30) >= 3);
}
