//! What's stressed around the mine of the showcase.
use glam::IVec3;
use taiga_sim::{ChunkPos, Input, stress::Push, worlds};
fn main() {
    let mut s = worlds::read(std::path::Path::new(&std::env::args().nth(1).unwrap()), None, 6).unwrap();
    s.collapses = false;
    for _ in 0..100 {
        s.tick(&Input::default());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let o = IVec3::new(-103, 58, 558);
    let v = |x, y, z| o + IVec3::new(x - 34, y, z + 14);
    let c = ChunkPos::of_block(o.x - 20, o.z + 10);
    let mut row = |name: &str, f: &dyn Fn(i32) -> IVec3| {
        let at: Vec<_> = (-14..=14).map(f).collect();
        println!(
            "{name}: {}",
            Push::at(&s.world, c, &at).iter().map(|s| format!("{:3.0}", s * 100.0)).collect::<Vec<_>>().join(" ")
        );
    };
    row("surface across the middle", &|x| v(x, -1, 0));
    row("dirt, lowest", &|x| v(x, -4, 0));
    row("ceiling, middle", &|x| v(x, -8, 0));
    row("ceiling over the pillars", &|x| v(x, -8, 3));
    row("middle of pillars", &|x| v(x, -10, 3));
    println!("{:?}", Push::now(&s.world, c));
}
