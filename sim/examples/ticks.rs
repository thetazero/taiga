//! How long ticks take in a saved world, which isn't changed. See `docs/timing.md`.

use std::time::Instant;
use taiga_sim::overview::Progress;
use taiga_sim::{DAY, Input, LOAD_RADIUS, TICK_RATE, worlds};

/// Seconds of the world in each line.
const ROUND: f32 = 10.0;

fn main() -> Result<(), String> {
    const USAGE: &str = "ticks SAVE [ROUNDS] [HOUR]";
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = args.first().ok_or(USAGE)?;
    let rounds: u32 = args.get(1).map_or(Ok(10), |n| n.parse()).map_err(|_| USAGE)?;
    let hour: Option<f64> = args.get(2).map(|h| h.parse()).transpose().map_err(|_| USAGE)?;
    let mut sim = worlds::read(path.as_ref(), LOAD_RADIUS)?;
    if let Some(hour) = hour {
        sim.time = ((sim.time / DAY).ceil() + hour / 24.0) * DAY;
    }
    // As when it's played. That takes long the first time.
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    println!("round  hour  animals  milliseconds: average, median, 95%, slowest");
    for round in 1..=rounds {
        let ticks = 0..(ROUND * TICK_RATE) as usize;
        let mut took: Vec<_> = ticks
            .map(|_| {
                let start = Instant::now();
                sim.tick(&Input::default());
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        let average = took.iter().sum::<f64>() / took.len() as f64;
        took.sort_by(f64::total_cmp);
        let at = |share: f64| took[((took.len() - 1) as f64 * share) as usize];
        println!(
            "{round:5} {:5.1} {:8}  {average:26.1} {:7.1} {:5.1} {:8.1}",
            sim.hour(),
            sim.animals.all.len(),
            at(0.5),
            at(0.95),
            at(1.0)
        );
    }
    Ok(())
}
