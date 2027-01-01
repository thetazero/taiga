use crate::common;
use glam::{IVec3, Vec3};
use taiga_sim::{Block, Forced, Input, PlayerId, Point, Sim, Sound};

/// On a wide floor in some weather, as in `Forced::named`, with nothing else around.
fn windy(weather: &str) -> (Sim, IVec3) {
    let mut sim = common::new(3);
    sim.animals.spawning = false;
    sim.collapses = false;
    let pos = sim.entities.me.player.pos;
    sim.forced_weather = Forced::named(weather);
    let feet = pos.floor().as_ivec3();
    common::level(&mut sim, feet, 14, -2..20, Block::Planks);
    sim.entities.me.player.pos = Point::from(feet.as_vec3() + Vec3::new(0.5, 0.001, 0.5));
    (sim, feet)
}

/// How often doors knock and trees creak.
fn count(sim: &mut Sim, seconds: u32) -> [usize; 2] {
    let mut heard = [0; 2];
    for _ in 0..seconds * 60 {
        sim.heal();
        sim.tick(&Input::default());
        for (heard, sound) in heard.iter_mut().zip([Sound::Knock, Sound::Groan]) {
            *heard += sim.noises.iter().filter(|n| n.sound == sound).count();
        }
    }
    heard
}

/// Doors also swing by a friend, when the one whose world it is goes far away.
#[test]
fn doors_swing_and_knock_and_trees_creak() {
    let by_door = |wind, halves: [Block; 2], side: IVec3| {
        let (mut sim, feet) = windy(wind);
        for (i, half) in (0..).zip(halves) {
            let up = feet + IVec3::new(4, i, 0);
            sim.world.set(up, half);
            sim.world.set(up + side, Block::Planks);
            sim.world.set(up - side, Block::Planks);
        }
        // Not where they'd count as walls around the door.
        for (x, z) in (-6..0).flat_map(|x| [-11, -9, -7, -5, 5, 7, 9, 11].map(|z| (2 * x + 1, z))) {
            for y in 0..10 {
                let block = if y < 9 { Block::SpruceLog } else { Block::SpruceLeaves };
                sim.world.set(feet + IVec3::new(x, y, z), block);
            }
        }
        let heard = count(&mut sim, 30);
        assert_eq!(sim.world.at(feet + IVec3::X * 4), Some(halves[0]));
        (sim, heard)
    };
    let (open, closed) = ([Block::OpenDoor, Block::OpenDoorTop], [Block::Door, Block::DoorTop]);
    for side in [IVec3::Z] {
        for halves in [open, closed] {
            let ((mut sim, [knocks, creaks]), (_, calm)) =
                (by_door("storm", halves, side), by_door("clear", halves, side));
            println!("{side} {halves:?}: {knocks} {creaks} {calm:?}");
            assert!((3..400).contains(&knocks) && (1..200).contains(&creaks), "{knocks} {creaks}");
            assert_eq!(calm, [0, 0]);
            if (halves, side) == (open, IVec3::Z) {
                let (friend, at) = (PlayerId(5), sim.entities.me.player.pos);
                sim.join(friend);
                sim.as_player(friend, |sim| sim.entities.me.player.pos = at);
                let feet = at.floor().as_ivec3();
                sim.entities.me.player.pos = sim.world.prepare(feet.x + 300, feet.z);
                assert!(count(&mut sim, 30)[0] >= 3);
            }
        }
    }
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
        count(&mut sim, 60);
        sim.room().expect("it's a room").temperature - sim.entities.me.here.outdoors
    };
    let part = |hole: bool| warmer("storm", hole) / warmer("clear", hole);
    let (hole, closed) = (part(true), part(false));
    println!("{hole} {closed}");
    assert!(hole < 0.9 * closed, "{hole} {closed}");
}
