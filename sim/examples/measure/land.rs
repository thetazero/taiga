//! How fast new land is made: all of it as far as so many chunks around some places. Then, how long ticks take while someone
//! flies over new land. See `docs/timing.md`.

use std::time::{Duration, Instant};
use taiga_sim::chunk::SIZE;
use taiga_sim::{FAR_VIEW, Input, LOAD_RADIUS, Point, Sim, TICK_RATE};

/// How fast to fly, in blocks per second, and how long.
const SPEEDS: [f32; 2] = [25.0, 100.0];
const SECONDS: f32 = 15.0;

pub fn main() {
    let args: Vec<i32> = crate::args().map(|arg| arg.parse().expect("land [SEED] [RADIUS]")).collect();
    let (seed, radius) = (args.first().map_or(1, |&seed| seed as u32), args.get(1).map_or(32, |&radius| radius));
    // Taiga, the far north, the sea, and somewhere else.
    for (x, z) in [(0, 0), (4000, -9000), (-5000, 9000), (9000, 3000)] {
        let mut sim = Sim::new(seed, 1);
        sim.entities.me.player.pos = Point::from(glam::Vec3::new(x as f32, 200.0, z as f32));
        sim.entities.me.player.previous_pos = sim.entities.me.player.pos;
        let (start, before) = (Instant::now(), cpu());
        sim.world.see_far(radius);
        sim.finish_far_view();
        let (took, cpu) = (start.elapsed().as_secs_f64(), cpu() - before);
        let count = std::f64::consts::PI * f64::from(radius * radius);
        println!(
            "around {x}, {z}, {} blocks: {:.0} chunks a second, {:.2} ms of a core for each",
            radius * SIZE,
            count / took,
            cpu * 1000.0 / count
        );
    }
    SPEEDS.iter().for_each(|&speed| fly(seed, speed));
}

fn fly(seed: u32, speed: f32) {
    let mut sim = Sim::new(seed, LOAD_RADIUS);
    sim.world.see_far(FAR_VIEW / SIZE);
    let mut took = Vec::new();
    for tick in 0..(SECONDS * TICK_RATE) as i32 {
        let at = Instant::now();
        // High up, so that nothing is in the way.
        let on = tick as f32 * speed / TICK_RATE;
        sim.entities.me.player.pos = Point::from(glam::Vec3::new(on, 400.0, 0.0));
        sim.entities.me.player.previous_pos = sim.entities.me.player.pos;
        sim.entities.me.player.velocity = glam::Vec3::ZERO;
        sim.tick(&Input::default());
        took.push(at.elapsed());
        std::thread::sleep(Duration::from_secs_f32(1.0 / TICK_RATE).saturating_sub(at.elapsed()));
    }
    // The world starts in the first.
    took.remove(0);
    took.sort();
    let [median, late, most] =
        [0.5, 0.99, 1.0].map(|part| took[((took.len() - 1) as f32 * part) as usize].as_secs_f32());
    println!(
        "flying at {speed} blocks a second: ticks took {:.1} ms (median), {:.1} ms (99% are shorter), {:.1} ms (longest)",
        median * 1000.0,
        late * 1000.0,
        most * 1000.0
    );
}

/// How long this program has run for so far, over all threads, in seconds.
fn cpu() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let times = stat.rsplit_once(") ").map_or("", |(_, rest)| rest).split(' ').skip(11).take(2);
    times.filter_map(|ticks| ticks.parse::<f64>().ok()).sum::<f64>() / 100.0
}
