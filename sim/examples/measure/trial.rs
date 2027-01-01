//! Throwaway, for #1835: `trial SAVE [SETTLE SECONDS] [ROUNDS] [HOUR] [DAYS LATER]`.
use taiga_sim::heat::trial::NAMES;
use taiga_sim::overview::Progress;
use taiga_sim::{DAY, Input, LOAD_RADIUS, worlds};
use std::time::Instant;

pub fn main() -> Result<(), String> {
    let args: Vec<_> = crate::args().collect();
    let n = |i: usize, usual: f64| args.get(i).map_or(usual, |a| a.parse().expect("a number"));
    let mut sim = worlds::read(args[0].as_ref(), LOAD_RADIUS)?;
    sim.time = ((sim.time / DAY).ceil() + n(4, 0.0) + n(3, 12.0) / 24.0) * DAY;
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    sim.start_trial();
    (0..(n(1, 180.0) * 60.0) as usize).for_each(|_| sim.tick(&Input::default()));
    println!("day {:.1}, {} animals, dead: {}", sim.time / DAY, sim.entities.animals.len(), sim.entities.me.death.is_some());
    for round in 1..=n(2, 4.0) as usize {
        sim.around.trial.as_mut().unwrap().clear();
        let before = taiga_sim::heat::trial::parts();
        let mut all = 0.0;
        for _ in 0..1800 {
            let start = Instant::now();
            sim.tick(&Input::default());
            all += start.elapsed().as_secs_f64() * 1000.0;
        }
        let t = sim.around.trial.as_ref().unwrap();
        let spent: f64 = t.ticks.iter().chain(&t.between).flatten().sum();
        println!("round {round}: hour {:.1}, {} burrowers in burrows, tick without the trial {:.2} ms", sim.hour(), t.in_burrow, (all - spent) / 1800.0);
        for (i, name) in NAMES.iter().enumerate() {
            let (a, b): (f64, f64) = (t.ticks[i].iter().sum(), t.between[i].iter().sum());
            let mut s = t.ticks[i].clone();
            s.sort_by(f64::total_cmp);
            let (rooms, cubes) = t.sizes()[i];
            println!("  {name:24} {:6.3} ms a tick: rooms {:6.3}, sweep {:6.3}; room tick median {:6.2} p95 {:6.2}; rooms {rooms:4} cubes {cubes:5}", (a + b) / 1800.0, a / 1800.0, b / 1800.0, s[s.len() / 2], s[s.len() * 95 / 100]);
        }
        let known: Vec<_> = t.burrows.iter().filter(|b| !b[2].is_nan()).collect();
        let k = known.len().max(1) as f32;
        let mean = |i: usize| known.iter().map(|b| b[i]).sum::<f32>() / k;
        let cold = |i: usize| known.iter().filter(|b| b[i] < b[4]).count();
        let least = |i: usize| known.iter().map(|b| b[i]).fold(f32::MAX, f32::min);
        println!("  {} burrowers: degrees on average, coldest, how many are too cold", known.len());
        for (i, name) in ["as it is", "not simulated", "as the ground", "outdoors"].iter().enumerate() {
            println!("    {name:14} {:6.1} {:6.1} {:3}", mean(i), least(i), cold(i));
        }
        let gap = known.iter().map(|b| b[0] - b[2]).fold((0.0f32, 0.0f32), |s, d| (s.0 + d / k, s.1.max(d.abs())));
        println!("    than the ground: {:.1} warmer on average, {:.1} off at most", gap.0, gap.1);
        let parts = taiga_sim::heat::trial::parts();
        println!("  parts since the start, ms a tick: {}", parts.iter().zip(&before).map(|(a, b)| format!("{} {:.3}", a.0, (a.1 - b.1) / 1800.0)).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}
