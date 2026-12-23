//! How many berries a hard frost takes, as numbers. Near players, it takes them off the bushes: see `World::freeze_wild`.
//! Here, that's worked out for some places along each row of squares, by the same rules for how cold the soil gets. Like how
//! well things grow, it's the same each year.
//!
//! It takes tall grass and mushrooms near players too, but by then those are nearly all under snow, so here it doesn't.

use super::kinds::Food;
use super::{SIDE, STEPS, YEAR_DAYS, regrown};
use crate::background::spawn_in;
use crate::chunk::SIZE;
use crate::climate::YEAR;
use crate::generate::WATER_LEVEL;
use crate::plants::BERRIES;
use crate::snow::Past;
use crate::torus::AROUND;
use crate::{DAY, Flat};

const FOOD: usize = Food::Berries as usize;
/// How many places along a row are looked at.
const PLACES: i32 = 6;
/// In how many threads.
const THREADS: usize = 8;
const YEAR_STEPS: usize = YEAR_DAYS * STEPS;

/// For each row of squares, and each step of the year. Without any rows, there's no frost.
#[derive(Default)]
pub(super) struct Frost {
    /// How many of the berries before a step are left after it.
    keeps: Vec<Vec<f32>>,
    /// How many there are before it if nothing eats any, of as many as there could be.
    uneaten: Vec<Vec<f32>>,
}

impl Frost {
    /// That of a world with this seed, given how well things grow in each row on each day.
    pub fn of(seed: u32, grows: &[[f32; YEAR_DAYS]]) -> Self {
        let past = &Past::new(seed, YEAR);
        let rows: Vec<_> = (0..grows.len() as i32).collect();
        let keeps: Vec<_> = std::thread::scope(|scope| {
            let some = rows.chunks(rows.len().div_ceil(THREADS).max(1));
            let work = |rows: &[i32]| rows.iter().map(|row| in_row(past, *row)).collect::<Vec<_>>();
            let some = some.map(|rows| spawn_in(scope, move || work(rows)));
            some.collect::<Vec<_>>().into_iter().flat_map(|t| t.join().expect("it's only sums")).collect()
        });
        let uneaten = keeps.iter().zip(grows).map(|(keeps, grows)| uneaten(keeps, grows)).collect();
        Self { keeps, uneaten }
    }

    /// Some food freezes in a step that begins at a time.
    pub fn pass(&self, row: usize, time: f64, foods: &mut [f32]) {
        foods[FOOD] *= self.keeps.get(row).map_or(1.0, |row| row[step_of(time)]);
    }

    /// Of a food that there's so much of at a time, how much is left of what there'd be if nothing had eaten any, 0 to 1.
    pub fn left_by_animals(&self, row: usize, time: f64, food: Food, left: f32) -> f32 {
        if food != Food::Berries {
            return left;
        }
        let uneaten = self.uneaten.get(row).map_or(1.0, |row| row[step_of(time)]);
        if left < uneaten { left / uneaten } else { 1.0 }
    }
}

/// Which of the steps of a year a time is in.
fn step_of(time: f64) -> usize {
    // It may be a bit less than when it began.
    (time.rem_euclid(YEAR) / DAY * STEPS as f64 + 0.01) as usize % YEAR_STEPS
}

/// How many are left after each step of a year in a row, on average over some places.
fn in_row(past: &Past, row: i32) -> Vec<f32> {
    let z = ((row * SIDE + SIDE / 2) * SIZE) as f32;
    let first = |place: i32| first_frost(past, Flat::new((AROUND / PLACES * place) as f32, z));
    keeps(&(0..PLACES).map(first).collect::<Vec<_>>())
}

/// In which step of the year the first hard frost is in a place, if there's any.
fn first_frost(past: &Past, at: Flat) -> Option<usize> {
    let p = at.with_y(WATER_LEVEL as f32).raw();
    let (soils, needs) = (past.ground(p, false).soils(YEAR), BERRIES.at(p.as_ivec3()));
    let began = |step: usize| step as f64 * DAY / STEPS as f64;
    (0..YEAR_STEPS).find(|&step| soils.froze(began(step), began(step + 1), &needs))
}

/// How many are left after each step, given when it first froze in some places: none there. They're only back in spring.
fn keeps(first: &[Option<usize>]) -> Vec<f32> {
    let after = |steps: usize| first.iter().filter(|first| first.is_none_or(|first| first >= steps)).count() as f32;
    let left = |step: usize| if after(step) > 0.0 { after(step + 1) / after(step) } else { 1.0 };
    (0..YEAR_STEPS).map(left).collect()
}

/// How many there are before each step of a year if nothing eats any.
fn uneaten(keeps: &[f32], grows: &[f32; YEAR_DAYS]) -> Vec<f32> {
    let mut all = vec![1.0; YEAR_STEPS];
    let mut now = 1.0;
    // They aren't all back after a year, so it takes a few until each is like the last.
    for i in (0..YEAR_STEPS).cycle().take(5 * YEAR_STEPS) {
        all[i] = now;
        now = (now + regrown(FOOD, 1.0, now, grows[i / STEPS])) * keeps[i];
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::latitude_warmth;
    use crate::{Sim, chunk::ChunkPos};

    #[test]
    fn berries_are_gone_wherever_it_froze_once() {
        let left = |first: &[Option<usize>]| keeps(first).iter().product::<f32>();
        assert_eq!([left(&[None]), left(&[Some(80)]), left(&[Some(80), None])], [1.0, 0.0, 0.5]);
        let keeps = keeps(&[Some(80), Some(90)]);
        assert_eq!([79, 80, 81, 90, 91].map(|step| keeps[step]), [1.0, 0.5, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn what_froze_grows_back_and_only_what_is_missing_beyond_that_was_eaten() {
        let grows = std::array::from_fn(|day| if (8..19).contains(&day) { 0.0 } else { 1.0 });
        let keeps = keeps(&[Some(80)]);
        let frost = Frost { uneaten: vec![uneaten(&keeps, &grows)], keeps: vec![keeps] };
        let left = |day: f64, left: f32| frost.left_by_animals(0, day * DAY, Food::Berries, left);
        // They've had 10 days to grow back.
        assert!((left(5.0, 0.355) - 0.5).abs() < 0.02, "{}", left(5.0, 0.355));
        assert_eq!(left(15.0, 0.0), 1.0, "that was the frost");
        assert!((0.3..1.0).contains(&left(21.0, 0.1)), "{}", left(21.0, 0.1));
        assert_eq!(left(15.0, 0.7), 1.0, "as in an old world");
        assert_eq!(frost.left_by_animals(0, 15.0 * DAY, Food::Grass, 0.7), 0.7);
        let mut foods = [2.0; super::super::FOOD];
        frost.pass(0, 10.0 * DAY, &mut foods);
        assert_eq!((foods[FOOD], foods[Food::Grass as usize]), (0.0, 2.0));
    }

    #[test]
    fn berries_freeze_where_players_start_but_not_in_the_far_south() {
        let past = Past::new(1, YEAR);
        let left = [0, 60, 25].map(|row| in_row(&past, row).iter().product::<f32>());
        assert_eq!(left, [0.0, 0.0, 1.0]);
    }

    /// How much of its berries and grass land near players has over a year by latitude if nothing eats any, and how many
    /// berries as numbers, for `tools/plot-frost.py`:
    /// `ROWS=0,8 PLACES=5 cargo test --release report_frost -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_frost() {
        let env = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
        let grows: Vec<_> = (0..100).map(|row| super::super::growing(super::super::warmth(row))).collect();
        let far = Frost::of(1, &grows);
        println!("frost row warmer day berries berries_far grass");
        for row in env("ROWS", "0,8").split(',').map(|row| row.parse::<i32>().unwrap()) {
            let z = ((row * SIDE + SIDE / 2) * SIZE) as f32;
            let mut sums = vec![[[0.0; 2]; 2]; 2 * YEAR_DAYS];
            for place in 0..env("PLACES", "5").parse().unwrap() {
                let mut sim = Sim::new(1 + place, 4);
                sim.time = YEAR;
                (sim.player.pos.x, sim.player.pos.z) = ((place as f32 * 3000.0 + 100.0).into(), z.into());
                let middle = ChunkPos::containing(sim.player.pos);
                for _ in 0..2 {
                    sim.world.stream(&[middle]);
                    while !sim.world.is_settled() {
                        sim.world.stream(&[middle]);
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                let world = &mut sim.world;
                let land: Vec<_> = middle.within(3).into_iter().filter(|&pos| world.is_snowed(pos)).collect();
                for sums in &mut sums {
                    for &pos in &land {
                        let chunk = &world.chunks[&pos];
                        let (some, most) = (world.standing_in(pos, chunk), world.borne_in(pos, chunk));
                        for (sum, food) in sums.iter_mut().zip([FOOD, Food::Grass as usize]) {
                            // As in `Regions::read_chunk`.
                            sum[0] += some[food].min(most[food]);
                            sum[1] += most[food];
                        }
                    }
                    land.iter().for_each(|&pos| world.fall_behind(pos));
                    world.time += DAY / 2.0;
                    world.catch_up(&land);
                }
            }
            for (i, sums) in sums.iter().enumerate() {
                let near = sums.map(|[some, most]| some / f32::max(most, 1.0));
                let far = far.uneaten[row as usize][i * STEPS / 2];
                let (warmer, day) = (latitude_warmth(z), i as f32 / 2.0);
                println!("frost {row} {warmer:.0} {day} {:.3} {far:.3} {:.3}", near[0], near[1]);
            }
        }
    }
}
