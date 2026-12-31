//! What a world takes that's saved, and how fast land that's known already is there: `known FILE`. The file is made if there's
//! none, with all the land that someone sees. See `docs/timing.md`.

use std::path::Path;
use std::time::{Duration, Instant};
use taiga_sim::chunk::SIZE;
use taiga_sim::{FAR_VIEW, Input, LOAD_RADIUS, Point, Sim, TICK_RATE, worlds};

/// How fast to fly, in blocks per second, and how long. How far they see then, in chunks, so that all of that is known.
const SPEED: f32 = 100.0;
const SECONDS: f32 = 10.0;
const SEES: i32 = FAR_VIEW / SIZE / 2;

pub fn main() {
    let path = crate::args().next().expect("known FILE");
    let path = Path::new(&path);
    if !path.exists() {
        make(path);
    }
    see(path);
    fly(path, 0, "known land");
    // From where they start to see what isn't there yet.
    fly(path, FAR_VIEW - SEES * SIZE, "the edge of it");
}

fn make(path: &Path) {
    let mut sim = Sim::new(1, LOAD_RADIUS);
    sim.world.see_far(FAR_VIEW / SIZE);
    sim.finish_far_view();
    println!("made it: {} in memory", memory());
    let start = Instant::now();
    let mut saver = worlds::Saver::new(path.into(), None);
    saver.finish(&mut sim).unwrap();
    let size = std::fs::metadata(path).unwrap().len() >> 20;
    println!("saved it in {:.1} s: {size} MB", start.elapsed().as_secs_f32());
}

fn see(path: &Path) {
    let (mut sim, mut saver) = worlds::open(path, LOAD_RADIUS).unwrap();
    let (start, before) = (Instant::now(), cpu());
    sim.world.see_far(FAR_VIEW / SIZE);
    sim.finish_far_view();
    let (took, cpu) = (start.elapsed().as_secs_f32(), cpu() - before);
    println!("saw all of it after {took:.1} s, and {cpu:.1} s of a core: {} in memory", memory());
    let start = Instant::now();
    saver.finish(&mut sim).unwrap();
    println!("saved it again in {:.1} s", start.elapsed().as_secs_f32());
}

fn fly(path: &Path, from: i32, over: &str) {
    let (mut sim, _saver) = worlds::open(path, LOAD_RADIUS).unwrap();
    sim.world.see_far(SEES);
    let mut took = Vec::new();
    for tick in 0..(SECONDS * TICK_RATE) as i32 {
        let at = Instant::now();
        // High up, so that nothing is in the way.
        let x = from as f32 + tick as f32 * SPEED / TICK_RATE;
        sim.entities.me.player.pos = Point::from(glam::Vec3::new(x, 400.0, 0.0));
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
        [0.5, 0.99, 1.0].map(|part| took[((took.len() - 1) as f32 * part) as usize].as_secs_f32() * 1000.0);
    println!(
        "flying over {over} at {SPEED} blocks a second: ticks took {median:.1} ms (median), {late:.1} ms (99% are shorter), {most:.1} ms (longest)"
    );
}

/// How much memory this program has now.
fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = status.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap_or_default();
    let kb: u64 = rss.trim().trim_end_matches(" kB").parse().unwrap_or(0);
    format!("{} MB", kb >> 10)
}

/// How long this program has run for so far, over all threads, in seconds.
fn cpu() -> f32 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let times = stat.rsplit_once(") ").map_or("", |(_, rest)| rest).split(' ').skip(11).take(2);
    times.filter_map(|ticks| ticks.parse::<f32>().ok()).sum::<f32>() / 100.0
}
