//! How much of what grows a hard frost and snow take, as numbers. Near players, frost takes berries off the bushes, and tall
//! grass that isn't under snow: see `World::freeze_wild`. Snow takes tall grass once it's a block deep, or melts: see
//! `World::pile`. Here, that's worked out for some places along each row of squares, by the same rules for how cold the soil
//! gets and how much snow lies. Like how well things grow, it's the same each year.
//!
//! What else counts as grass, like moss, stays under the snow. How much of it is tall is the same for a whole row.

use super::kinds::{FOOD, Food};
use super::{SIDE, STEPS, YEAR_DAYS, regrown};
use crate::background::spawn_in;
use crate::chunk::SIZE;
use crate::climate::{YEAR, under_clouds};
use crate::forage::grass_on_new_land;
use crate::generate::WATER_LEVEL;
use crate::grass::goes_in_snow;
use crate::plants::{BERRIES, GRASS, Needs};
use crate::snow::Past;
use crate::soils::Soils;
use crate::torus::AROUND;
use crate::{DAY, Flat, Origin};

/// How many places along a row are looked at.
const PLACES: i32 = 6;
/// How many columns of each, which get their next layer of snow one after the other.
const COLUMNS: usize = 8;
/// In how many places along a row, and across it, it's looked at how much of the grass is tall.
const LOOKS: (i32, i32) = (100, 4);
/// In how many threads.
const THREADS: usize = 8;
const YEAR_STEPS: usize = YEAR_DAYS * STEPS;

/// What becomes of a food in each step of a year.
struct Fate {
    /// How much of what there is before a step is left after it.
    keeps: Vec<f32>,
    /// How much there is before it if nothing eats any, of as much as there could be.
    uneaten: Vec<f32>,
}

/// For each row of squares, by food. Without any rows, there's neither frost nor snow.
#[derive(Default)]
pub(super) struct Frost(Vec<[Option<Fate>; FOOD]>);

impl Frost {
    /// That of a world with this seed, given how well things grow in each row on each day, and the `tall_share` of each.
    pub fn of(seed: u32, grows: &[[f32; YEAR_DAYS]], tall: &[f32]) -> Self {
        let past = &Past::new(seed, YEAR);
        let rows: Vec<_> = grows.iter().enumerate().collect();
        Self(std::thread::scope(|scope| {
            let some = rows.chunks(rows.len().div_ceil(THREADS).max(1));
            let work = |rows: &[(usize, _)]| {
                rows.iter().map(|row| in_row(past, row.0, row.1, tall[row.0])).collect::<Vec<_>>()
            };
            let some = some.map(|rows| spawn_in(scope, move || work(rows)));
            some.collect::<Vec<_>>().into_iter().flat_map(|t| t.join().expect("it's only sums")).collect()
        }))
    }

    fn fate(&self, row: usize, food: usize) -> Option<&Fate> {
        self.0.get(row)?[food].as_ref()
    }

    /// Some food goes in a step that begins at a time.
    pub fn pass(&self, row: usize, time: f64, foods: &mut [f32]) {
        for (food, has) in foods.iter_mut().enumerate() {
            *has *= self.fate(row, food).map_or(1.0, |fate| fate.keeps[step_of(time)]);
        }
    }

    /// Of a food that there's so much of at a time, how much is left of what there'd be if nothing had eaten any, 0 to 1.
    pub fn left_by_animals(&self, row: usize, time: f64, food: Food, left: f32) -> f32 {
        let Some(fate) = self.fate(row, food as usize) else { return left };
        let uneaten = fate.uneaten[step_of(time)];
        if left < uneaten { left / uneaten } else { 1.0 }
    }
}

/// Which of the steps of a year a time is in.
fn step_of(time: f64) -> usize {
    // It may be a bit less than when it began.
    (time.rem_euclid(YEAR) / DAY * STEPS as f64 + 0.01) as usize % YEAR_STEPS
}

/// What becomes of each food in a row, on average over some places.
fn in_row(past: &Past, row: usize, grows: &[f32; YEAR_DAYS], share: f32) -> [Option<Fate>; FOOD] {
    let north = row as i32 * SIDE * SIZE;
    let (mut berries, mut tall) = (Vec::new(), Vec::new());
    for place in 0..PLACES {
        let p =
            Flat::new((AROUND / PLACES * place) as f32, (north + SIDE * SIZE / 2) as f32).with_y(WATER_LEVEL as f32);
        let p = p.raw();
        let soils = past.ground(p, false).soils(YEAR);
        berries.push(freezes(&soils, &BERRIES.at(p.as_ivec3())));
        let (freezes, covers) = (freezes(&soils, &GRASS.at(p.as_ivec3())), covers(past, under_clouds(p)));
        tall.extend((0..COLUMNS).map(|i| snow_takes(&freezes, &covers, (i as f32 + 0.5) / COLUMNS as f32)));
    }
    let mut fates = [const { None }; FOOD];
    fates[Food::Berries as usize] = Some(fate(Food::Berries, &berries, 1.0, grows));
    fates[Food::Grass as usize] = Some(fate(Food::Grass, &tall, share, grows));
    fates
}

/// How much of the grass in a row is tall. It takes a while to find out, so a survey keeps it.
pub(super) fn tall_share(origin: Origin, row: usize) -> f32 {
    let north = row as i32 * SIDE * SIZE;
    let at = |i: i32, looks: i32, wide: i32| (2 * i + 1) * (wide / looks) / 2;
    let columns = (0..LOOKS.0).flat_map(|x| (0..LOOKS.1).map(move |z| (x, z)));
    let grass = columns
        .filter_map(|(x, z)| grass_on_new_land(origin, at(x, LOOKS.0, AROUND), north + at(z, LOOKS.1, SIDE * SIZE)));
    let (tall, all) = grass.fold((0.0, 0.0), |sum, some| (sum.0 + some.0, sum.1 + some.1));
    if all > 0.0 { tall / all } else { 0.0 }
}

/// In which steps of the year there's a hard frost.
fn freezes(soils: &Soils, needs: &Needs) -> Vec<bool> {
    let began = |step: usize| step as f64 * DAY / STEPS as f64;
    (0..YEAR_STEPS).map(|step| soils.froze(began(step), began(step + 1), needs)).collect()
}

/// How many layers of snow lie in the open, several times in each step of a year, with what's left of the last one.
fn covers(past: &Past, p: glam::Vec3) -> Vec<Vec<f32>> {
    let mut covers = vec![Vec::new(); YEAR_STEPS];
    let count = past.weather.len();
    let all = past.covers(p, past.cover(p));
    all.enumerate().for_each(|(i, cover)| covers[i * YEAR_STEPS / count].push(cover));
    covers
}

/// In which steps tall grass goes in a column that gets its next layer once there's `short` of one missing.
fn snow_takes(freezes: &[bool], covers: &[Vec<f32>], short: f32) -> Vec<bool> {
    let layers = |cover: &f32| (cover + short) as u8;
    let mut before = covers.iter().flatten().last().map_or(0, layers);
    let steps = freezes.iter().zip(covers).map(|(froze, covers)| {
        let mut goes = *froze && before == 0;
        for now in covers.iter().map(layers) {
            goes |= goes_in_snow(before, now);
            before = now;
        }
        goes
    });
    steps.collect()
}

/// What becomes of a food that a `share` of goes in some steps, given in which it does in each of some spots.
fn fate(food: Food, goes: &[Vec<bool>], share: f32, grows: &[f32; YEAR_DAYS]) -> Fate {
    let mut fate = Fate { keeps: vec![1.0; YEAR_STEPS], uneaten: vec![1.0; YEAR_STEPS] };
    let mut spots = vec![1.0; goes.len()];
    let all = |spots: &[f32]| 1.0 - share + share * spots.iter().sum::<f32>() / spots.len() as f32;
    // It isn't all back after a year, so it takes a few until each is like the last.
    for i in (0..YEAR_STEPS).cycle().take(5 * YEAR_STEPS) {
        fate.uneaten[i] = all(&spots);
        spots.iter_mut().for_each(|has| *has += regrown(food as usize, 1.0, *has, grows[i / STEPS]));
        let grown = all(&spots);
        spots.iter_mut().zip(goes).filter(|(_, goes)| goes[i]).for_each(|(has, _)| *has = 0.0);
        fate.keeps[i] = if grown > 0.0 { all(&spots) / grown } else { 1.0 };
    }
    fate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latitude::latitude_warmth;
    use crate::{Sim, chunk::ChunkPos};

    /// A year in which something only goes in one step.
    fn once(step: usize) -> Vec<bool> {
        (0..YEAR_STEPS).map(|i| i == step).collect()
    }

    /// It's too cold to grow from day 8 to 19.
    fn grows() -> [f32; YEAR_DAYS] {
        std::array::from_fn(|day| if (8..19).contains(&day) { 0.0 } else { 1.0 })
    }

    #[test]
    fn berries_are_gone_wherever_it_froze() {
        let keeps = fate(Food::Berries, &[once(80), once(90)], 1.0, &grows()).keeps;
        assert_eq!([79, 80, 81, 91].map(|step| keeps[step]), [1.0, 0.5, 1.0, 1.0]);
        assert!(keeps[90] < 0.01, "{}", keeps[90]);
        assert!(fate(Food::Berries, &[once(YEAR_STEPS)], 1.0, &grows()).keeps.iter().all(|keeps| *keeps == 1.0));
    }

    #[test]
    fn only_the_tall_part_of_grass_goes() {
        let fate = fate(Food::Grass, &[once(80)], 0.3, &grows());
        assert!((fate.uneaten[81] - 0.7).abs() < 1e-4, "{}", fate.uneaten[81]);
        assert!(fate.uneaten[79] > 0.9);
        let mut fates = [const { None }; FOOD];
        fates[Food::Grass as usize] = Some(fate);
        let frost = Frost(vec![fates]);
        let left = |left: f32| frost.left_by_animals(0, 15.0 * DAY, Food::Grass, left);
        assert_eq!(left(0.701), 1.0, "snow took the rest");
        assert!((left(0.35) - 0.5).abs() < 1e-3, "animals ate half of what it left");
    }

    #[test]
    fn snow_takes_tall_grass_once_it_melts_or_is_a_block_deep_and_keeps_it_from_frost() {
        let goes = |covers: &[f32], froze: usize| {
            let covers: Vec<_> = covers.iter().map(|cover| vec![*cover]).collect();
            let freezes: Vec<_> = (0..covers.len()).map(|i| i == froze).collect();
            snow_takes(&freezes, &covers, 0.5).iter().position(|goes| *goes)
        };
        assert_eq!(goes(&[0.0, 3.0, 5.0, 3.0, 0.0], 3), Some(4));
        assert_eq!(goes(&[0.0, 3.0, 8.0, 3.0, 0.0], 3), Some(2));
        assert_eq!(goes(&[0.0, 0.4, 0.0, 0.0, 0.0], 3), Some(3), "too little to cover it");
    }

    #[test]
    fn what_froze_grows_back_and_only_what_is_missing_beyond_that_was_eaten() {
        let mut fates = [const { None }; FOOD];
        fates[Food::Berries as usize] = Some(fate(Food::Berries, &[once(80)], 1.0, &grows()));
        let frost = Frost(vec![fates]);
        let left = |day: f64, left: f32| frost.left_by_animals(0, day * DAY, Food::Berries, left);
        // They've had 10 days to grow back.
        assert!((left(5.0, 0.355) - 0.5).abs() < 0.02, "{}", left(5.0, 0.355));
        assert_eq!(left(15.0, 0.0), 1.0, "that was the frost");
        assert!((0.3..1.0).contains(&left(21.0, 0.1)), "{}", left(21.0, 0.1));
        assert_eq!(left(15.0, 0.7), 1.0, "as in an old world");
        assert_eq!(frost.left_by_animals(0, 15.0 * DAY, Food::Twigs, 0.7), 0.7);
        let mut foods = [2.0; FOOD];
        frost.pass(0, 10.0 * DAY, &mut foods);
        assert_eq!((foods[Food::Berries as usize], foods[Food::Twigs as usize]), (0.0, 2.0));
    }

    #[test]
    fn berries_and_tall_grass_go_where_players_start_but_no_berries_in_the_far_south() {
        let past = Past::new(1, YEAR);
        let left = |row: usize, food: Food| {
            let fates =
                in_row(&past, row, &super::super::growing(super::super::warmth(row)), tall_share(1.into(), row));
            fates[food as usize].as_ref().unwrap().keeps.iter().product::<f32>()
        };
        assert_eq!([0, 60, 25].map(|row| left(row, Food::Berries)), [0.0, 0.0, 1.0]);
        let grass = left(0, Food::Grass);
        assert!((0.4..0.95).contains(&grass), "moss stays: {grass}");
    }

    /// How much of its berries and grass land has over two years by latitude if nothing eats any, near players and as numbers,
    /// for `tools/plot-frost.py`:
    /// `ROWS=0,8 PLACES=5 cargo test --release report_frost -- --ignored --nocapture`.
    #[test]
    #[ignore = "it's a report"]
    fn report_frost() {
        let env = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
        let grows: Vec<_> = (0..100).map(|row| super::super::growing(super::super::warmth(row))).collect();
        let tall: Vec<_> = (0..100).map(|row| tall_share(1.into(), row)).collect();
        let far = Frost::of(1, &grows, &tall);
        println!("frost row warmer day berries berries_far grass grass_far");
        for row in env("ROWS", "0,8").split(',').map(|row| row.parse::<i32>().unwrap()) {
            let z = ((row * SIDE + SIDE / 2) * SIZE) as f32;
            let mut sums = vec![[[0.0; 2]; 2]; 4 * YEAR_DAYS];
            for place in 0..env("PLACES", "5").parse().unwrap() {
                let mut sim = Sim::new(1 + place, 4);
                sim.time = YEAR;
                (sim.entities.me.player.pos.x, sim.entities.me.player.pos.z) =
                    ((place as f32 * 3000.0 + 100.0).into(), z.into());
                let middle = ChunkPos::containing(sim.entities.me.player.pos);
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
                        for (sum, food) in sums.iter_mut().zip([Food::Berries, Food::Grass].map(|food| food as usize)) {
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
                let far = [Food::Berries, Food::Grass].map(|food| {
                    far.fate(row as usize, food as usize).expect("both go").uneaten[i * STEPS / 2 % YEAR_STEPS]
                });
                let (warmer, day) = (latitude_warmth(z), i as f32 / 2.0);
                println!("frost {row} {warmer:.0} {day} {:.3} {:.3} {:.3} {:.3}", near[0], far[0], near[1], far[1]);
            }
        }
    }
}
