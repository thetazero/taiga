//! How far off heat is in a saved world, which isn't changed, from what it would be if all land around rooms and fires were
//! simulated. See `docs/timing.md`.

use taiga_sim::overview::Progress;
use taiga_sim::{Input, LOAD_RADIUS, TICK_RATE, worlds};

/// Seconds of the world in each line.
const ROUND: f32 = 30.0;

fn main() -> Result<(), String> {
    const USAGE: &str = "heat SAVE [ROUNDS]";
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = args.first().ok_or(USAGE)?;
    let rounds: u32 = args.get(1).map_or(Ok(6), |n| n.parse()).map_err(|_| USAGE)?;
    let mut sim = worlds::read(path.as_ref(), LOAD_RADIUS)?;
    sim.set_up_animals(&Progress::default()).expect("nobody cancels it");
    sim.check_heat();
    println!(
        "seconds  rooms, in only one  air off by: average, most  blocks off by: most, how many noticeably  cubes, of all"
    );
    for round in 1..=rounds {
        (0..(ROUND * TICK_RATE) as usize).for_each(|_| sim.tick(&Input::default()));
        let off = sim.heat_off().expect("it's checked");
        println!(
            "{:7} {:6} {:13} {:19.2} {:5.2} {:21.2} {:16} {:6} {:7}",
            round as f32 * ROUND,
            off.rooms,
            off.rooms_in_one,
            off.air,
            off.most_air,
            off.most_block,
            off.blocks_off,
            off.cubes,
            off.all_cubes
        );
        if let Some(p) = off.worst.filter(|_| off.most_air >= 0.5) {
            println!("        the room that's the most off is at {p}");
        }
    }
    Ok(())
}
