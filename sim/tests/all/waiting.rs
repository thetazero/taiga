use crate::common;
use taiga_sim::{Block, DAY, Input};

/// The same happens however fast other threads are, or tests would fail at random when the computer is busy.
#[test]
fn what_happens_does_not_depend_on_how_fast_the_computer_is() {
    let play = |slow: bool| {
        let mut sim = common::new(2);
        sim.time = DAY * 12.0;
        // That's enough to tell: without `World::waits`, it differs every time.
        for i in 0..150 {
            if i == 30 {
                let at = sim.world.prepare(taiga_sim::made::river_x(-52) + 6, -52);
                sim.entities.me.player.pos = at;
                for (from, to) in common::canal() {
                    for (x, z) in (from.x.min(to.x)..=from.x.max(to.x))
                        .flat_map(|x| (from.z.min(to.z)..=from.z.max(to.z)).map(move |z| (x, z)))
                    {
                        (from.y..=to.y).for_each(|y| sim.world.set(glam::IVec3::new(x, y, z), Block::Air));
                    }
                }
            }
            sim.tick(&Input { walk: glam::Vec2::Y, run: true, ..Default::default() });
            if slow && i % 10 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
        }
        sim.save()
    };
    let (fast, slow) = (play(false), play(true));
    let (fast, slow) = (fast.lines(), slow.lines());
    let differs = fast.iter().zip(&slow).find(|(a, b)| a != b);
    assert!(differs.is_none() && fast.len() == slow.len(), "{differs:?}");
}
