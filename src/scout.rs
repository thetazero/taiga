//! Finding where and when to take a screenshot, without playing: what the weather will be, and where there are rivers,
//! waterfalls, lakes and bridges of rock.

use crate::sky::Sky;
use glam::{IVec2, Vec3};
use taiga_sim::climate::Weather;
use taiga_sim::generate::{ground, is_wet, level, under_bridge};
use taiga_sim::rivers::{self, Run};
use taiga_sim::{DAY, Sim};

pub const USAGE: &str = "taiga forecast SEED FROM_HOUR TO_HOUR [X,Y,Z]
       taiga scout SEED X Z BLOCKS
       (prints the weather at every hour, and how the land is, 0 to 1, with rivers, lakes and bridges of rock within so many blocks)";

/// How far from the middle of a river to look at its banks, and for how wide it is.
const BANK: i32 = 14;
/// Bridges are wider than this, in blocks.
const STEP: usize = 3;

/// Returns whether the arguments make sense.
pub fn run(args: &[String]) -> bool {
    run_if_valid(args).is_some()
}

fn run_if_valid(args: &[String]) -> Option<()> {
    match args {
        [command, seed, from, to, at @ ..] if command == "forecast" && at.len() <= 1 => {
            let at = at.first().map_or(Some(Vec3::Y * 60.0), |at| parse_place(at))?;
            let (seed, hours) = (seed.parse().ok()?, from.parse::<u32>().ok()?..to.parse().ok()?);
            hours.for_each(|hour| println!("{}", forecast(seed, hour, at)));
        }
        [command, seed, x, z, far] if command == "scout" => {
            scout(seed.parse().ok()?, IVec2::new(x.parse().ok()?, z.parse().ok()?), far.parse().ok()?);
        }
        _ => return None,
    }
    Some(())
}

fn parse_place(s: &str) -> Option<Vec3> {
    let numbers: Vec<f32> = s.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    Some(<[f32; 3]>::try_from(numbers).ok()?.into())
}

fn forecast(seed: u32, hour: u32, at: Vec3) -> String {
    let time = f64::from(hour) / 24.0 * DAY;
    let here = Weather::new(seed, time).at(at);
    let aurora = Sky::at(taiga_sim::climate::aurora(seed, time), time, here.clouds).aurora;
    format!(
        "hour {hour} ({:02}:00) {:.0}°C clouds {:.2} rain {:.2} snow {:.2} storm {:.2} severity {:.2} northern lights {aurora:.2}",
        hour % 24,
        here.temperature,
        here.clouds,
        here.rain,
        here.snowfall,
        here.storm,
        here.severity,
    )
}

/// A river at some place. Its banks are how high over the water the land on either side is.
#[derive(Debug, PartialEq)]
struct Reach {
    at: IVec2,
    level: i32,
    falls: i32,
    width: usize,
    banks: [i32; 2],
}

impl Reach {
    /// `ground` and `level` are of any column, as in `generate`.
    fn new(
        run: &Run,
        ground: impl Fn(IVec2) -> i32,
        level: impl Fn(IVec2) -> i32,
        wet: impl Fn(IVec2) -> bool,
    ) -> Self {
        let [from, to] = [run.from, run.to].map(|p| level(p.as_ivec2()));
        let across = (run.to - run.from).perp().normalize_or_zero();
        let beside = |off: i32| ((run.from + run.to) / 2.0 + across * off as f32).floor().as_ivec2();
        Self {
            at: run.from.as_ivec2(),
            level: from,
            falls: from - to,
            width: (-BANK..=BANK).filter(|&off| wet(beside(off))).count(),
            banks: [-BANK, BANK].map(|off| ground(beside(off)) - from),
        }
    }
}

fn scout(seed: u32, middle: IVec2, far: i32) {
    let land = taiga_sim::variety::all(seed, middle.x, middle.y).map(|(name, much)| format!("{name} {much:.2}"));
    println!("{}", land.join(", "));
    for run in rivers::runs_near(seed, middle.x, middle.y, far) {
        let Reach { at, level: y, falls, width, banks: [left, right] } =
            Reach::new(&run, |p| ground(seed, p.x, p.y), |p| level(seed, p.x, p.y), |p| is_wet(seed, p.x, p.y));
        println!(
            "river {},{} level {y} falls {falls} width {width} banks {left},{right} flow {}",
            at.x, at.y, run.flow
        );
    }
    for (x, z) in rivers::places(seed, middle.x, middle.y).lakes {
        println!("lake {x},{z}");
    }
    for x in (middle.x - far..=middle.x + far).step_by(STEP) {
        for z in (middle.y - far..=middle.y + far).step_by(STEP) {
            if let Some([low, high]) = under_bridge(seed, x, z) {
                println!("bridge {x},{z} open from {low} to {high}");
            }
        }
    }
}

/// Print how high the ground is in every column between two corners, a row for each z, with how deep the water on it is.
pub fn print_ground(sim: &mut Sim, [x0, z0, x1, z1]: [i32; 4]) {
    for z in z0.min(z1)..=z0.max(z1) {
        let row = (x0.min(x1)..=x0.max(x1)).map(|x| {
            sim.world.prepare(x, z);
            let ground = sim.world.land.ground(x, z);
            let is_water = |y: &i32| {
                let block = sim.world.at(glam::IVec3::new(x, *y, z));
                block.is_some_and(|b| b == taiga_sim::Block::Water || b.ice_layers().is_some())
            };
            match (ground + 1..).take_while(is_water).count() {
                0 => ground.to_string(),
                deep => format!("{ground}+{deep}"),
            }
        });
        println!("z {z}: {}", row.collect::<Vec<_>>().join(" "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn a_waterfall_in_a_gorge_is_told_as_one() {
        // It runs along x, 5 wide, and drops by 7 halfway.
        let [from, to] = [Vec2::new(0.5, 0.5), Vec2::new(8.5, 0.5)];
        let run = Run { from, to, flow: 4, half: [2.5; 2] };
        let wet = |p: IVec2| p.y.abs() <= 2;
        let reach = Reach::new(&run, |p| if wet(p) { 40 } else { 80 }, |p| if p.x < 4 { 60 } else { 53 }, wet);
        assert_eq!(reach, Reach { at: IVec2::ZERO, level: 60, falls: 7, width: 5, banks: [20, 20] });
    }

    #[test]
    fn arguments_that_make_no_sense_are_refused() {
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(run(&args("forecast 1 0 1")) && run(&args("forecast 1 0 1 5,60,7")));
        assert!(!run(&args("forecast 1 0")) && !run(&args("forecast 1 0 1 5,60")) && !run(&args("scout 1 a 0 5")));
    }
}
