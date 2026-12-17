//! What's left of things that fall.
use glam::IVec3;
use taiga_sim::{
    Block::{self, *},
    Input, Sim,
};
fn main() {
    let mut s = Sim::new(4, 2);
    s.animals.spawning = false;
    for _ in 0..100 {
        s.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let m = s.player.pos.floor().as_ivec3() + IVec3::new(6, 0, 6);
    s.clear_trees(m.x, m.z, 20);
    let all: Vec<Block> = vec![
        Dirt,
        LushGrass,
        Stone,
        Planks,
        SpruceLog,
        SpruceLogX,
        StoneBricks,
        Glass,
        Slab,
        StoneStairs,
        Chest,
        SpruceLeaves,
    ];
    for (i, _) in all.iter().enumerate() {
        for y in -2..12 {
            s.world.set(m + IVec3::new(i as i32 * 2 - 10, y, 0), if y < 0 { Stone } else { Air });
        }
    }
    for (i, b) in all.iter().enumerate() {
        s.world.set(m + IVec3::new(i as i32 * 2 - 10, 6, 0), *b);
    }
    for _ in 0..60 * 40 {
        s.vitals.warmth = 100.0;
        s.vitals.food = 100.0;
        s.vitals.health = 100.0;
        s.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for (i, b) in all.iter().enumerate() {
        let at = m + IVec3::new(i as i32 * 2 - 10, 0, 0);
        println!(
            "{b:?}: up there {:?}, on the ground {:?}",
            s.world.at(at + IVec3::Y * 6).unwrap(),
            s.world.at(at).unwrap()
        );
    }
}
