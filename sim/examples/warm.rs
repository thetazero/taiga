//! How long changes take, going on from the last answer.
use glam::{IVec3, Vec3};
use taiga_sim::{Block::*, Input, Point, worlds};
fn main() {
    let mut s = worlds::read(std::path::Path::new(&std::env::args().nth(1).unwrap()), None, 6).unwrap();
    s.animals.spawning = false;
    let o = IVec3::new(-103, 58, 558);
    s.player.pos = Point::from((o + IVec3::new(-14, 0, 20)).as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    let mut live = |s: &mut taiga_sim::Sim, name: &str, secs: u32| {
        eprintln!("-- {name}");
        for _ in 0..secs * 60 {
            s.vitals.warmth = 100.0;
            s.vitals.food = 100.0;
            s.vitals.health = 100.0;
            s.tick(&Input::default());
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    live(&mut s, "loading in", 45);
    s.world.set(o + IVec3::new(-10, -1, 30), Air);
    live(&mut s, "dig one block of dirt", 12);
    s.world.set(o + IVec3::new(-34, -8, 14), Air);
    live(&mut s, "dig into the mine's ceiling", 12);
    s.world.set(o + IVec3::new(-20, 0, 30), StoneBricks);
    live(&mut s, "put one block down", 12);
    for x in [-38, -37] {
        for z in [10, 11] {
            for y in -12..-8 {
                s.world.set(o + IVec3::new(x, y, z), Air);
            }
        }
    }
    live(&mut s, "knock out a pillar of the mine", 20);
    s.player.pos = Point::from((o + IVec3::new(-46, 0, 20)).as_vec3() + Vec3::new(0.5, 0.01, 0.5));
    live(&mut s, "walk 2 chunks on", 20);
}
