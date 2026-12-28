//! What becomes of all animals over the years without players, as tables, and what happens to a lake that's fished empty.

use super::kinds::{BEAVER, DEER, Layer, PERCH};
use super::lie::Survey;
use super::{BAND, BANDS, FOOD, FOODS, KINDS, Regions, SIDE, Tally, YEAR_DAYS, chunk, grows_back, index};
use crate::Land;
use crate::chunk::ChunkPos;
use crate::dragons::Colony;
use crate::overview::Progress;
use crate::ways::CHUNKS;
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufWriter, Result, Write};
use std::path::Path;
use std::time::Instant;

/// How big a lake is that's fished empty to try it, in chunks, and how many perch it has at least.
const LAKE: std::ops::Range<usize> = 40..400;
const FISH: f32 = 60.0;
/// How many are left of a herd that's hunted.
const LEFT: f32 = 10.0;
/// How many years are watched after each change to a lake, and to a herd.
const WATCHED: usize = 8;

/// The squares near the start that are hunted empty, each way.
const HUNTED: std::ops::Range<usize> = 1..4;
/// A day of the year when all herds are at home.
const HOME: usize = 4;

const DRAGON: &str = "ice dragon";

type Table = BufWriter<std::fs::File>;

fn table(folder: &Path, name: &str, columns: &str) -> Result<Table> {
    let mut table = BufWriter::new(std::fs::File::create(folder.join(name))?);
    writeln!(table, "{columns}")?;
    Ok(table)
}

/// Run a new world for some years, and write to a folder:
/// - `changes.csv`: for each day and band of 10 rows of squares, how many of each kind there were, and until the next day how
///   many more there were where they had enough to eat, how many fewer where they hadn't, and how many were eaten. `row` is
///   the first of those. What's missing went to other bands.
/// - `populations.csv`: how many of each kind there are on each day, and in how many regions there are any.
/// - `food.csv`: how much there is of each food source on each day, in kcal, and how much there could be, for each band.
/// - `eaten.csv`: how much each kind ate of what in each year, in kcal, for each band.
/// - `burns.csv`: how many times as much food as where it's warm each kind used in each year, on average over all of them,
///   not counting that those that hibernate use less. `tools/region-numbers.py` needs those.
/// - `bank.csv`: how many beavers there are in each band on each day, how much they have banked, in kcal, how much that is
///   when it's full, and how many of them are where it's too cold to cut trees.
/// - `grows.csv`: how much of each food source grows in a year in each band, in kcal, if it's all eaten as it grows.
/// - `land.csv`: how much of each square is land.
/// - `places.csv`: how many are in each square, by the end. x and z are in squares.
/// - `year.csv`: the same on each day of the last year.
/// - `herds.csv`: how big each herd is and where, in summer of each year. `chunks` is how big the region is. For each animal, `feeds` is how much more of them there'd be in a day there,
///   `could` is the same if nothing had been eaten there, and `hunted` is how many are eaten.
/// - `dragons.csv`: how many ice dragons there are at the start of each year, how many have a nest, and what became of them
///   since the last row. They're also in `populations.csv`, `changes.csv` (only how many there are) and `places.csv`.
///
/// And if there are `trials`, which take some minutes:
/// - `refill.csv`: how many live where nearly a square kilometer near the start is hunted empty after a year.
/// - `hunt.csv`: how big a herd is that all but 10 deer of are killed.
/// - `lake.csv`: how many perch a lake has that's fished empty, then gets a canal, then a dam in it and is fished again.
pub fn record(folder: &Path, seed: u32, years: usize, trials: bool) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let start = Instant::now();
    let mut world = Regions::settled(
        seed,
        Survey::kept(&Land::new(seed), &Regions::unsaved(seed), &Progress::default(), |what| {
            println!("found the {what}, after {:.2} s", start.elapsed().as_secs_f32());
        })
        .expect("nobody cancels it"),
        |_, _| (),
    );
    println!("{} regions, after {:.1} s", world.all.len(), start.elapsed().as_secs_f32());
    let start = Instant::now();
    let mut populations = table(folder, "populations.csv", "day,animal,count,regions")?;
    let mut changes = table(folder, "changes.csv", "day,row,animal,count,grew,starved,eaten,froze")?;
    let mut herds = table(folder, "herds.csv", "day,animal,herd,size,x,z,chunks,feeds,could,hunted")?;
    let mut year = vec![Tally::none(); BANDS];
    let mut eaten = table(folder, "eaten.csv", "year,row,eater,food,kcal")?;
    let mut food = table(folder, "food.csv", "day,row,food,kcal,full")?;
    let mut burns = table(folder, "burns.csv", "year,animal,burns")?;
    let mut bank = table(folder, "bank.csv", "day,row,beavers,has,full,holed_up")?;
    write_land(folder, &world)?;
    let mut by_dragons = vec![[0.0f64; KINDS.len()]; BANDS];
    let mut colony = Colony::new(seed);
    let mut dragons = table(folder, "dragons.csv", &format!("year,{}", Colony::COLUMNS))?;
    let mut last_year = table(folder, "year.csv", "day,animal,x,z,count")?;
    for day in 0..=years * YEAR_DAYS {
        for (k, kind) in KINDS.iter().enumerate() {
            let regions = world.all.iter().filter(|r| r.has_any(k)).count();
            writeln!(populations, "{day},{},{:.0},{regions}", kind.name, world.count(k))?;
        }
        let homes = dragons_in(&colony, |square| square);
        writeln!(populations, "{day},{DRAGON},{},{}", colony.all().len(), homes.len())?;
        if day % YEAR_DAYS == 0 {
            writeln!(dragons, "{},{}", day / YEAR_DAYS, colony.row())?;
        }
        write_food(&mut food, day, &world)?;
        if day % YEAR_DAYS == HOME {
            write_herds(&mut herds, day, &world)?;
        }
        if day == years * YEAR_DAYS {
            break;
        }
        if day / YEAR_DAYS + 1 == years {
            write_places(&mut last_year, &format!("{},", day % YEAR_DAYS), &world)?;
        }
        write_bank(&mut bank, day, &world)?;
        let counts = by_band(&world);
        for (row, count) in dragons_in(&colony, |(_, z)| z / BAND * BAND) {
            writeln!(changes, "{day},{row},{DRAGON},{count},0,0,0,0")?;
        }
        colony.pass(&mut world, seed, day);
        // They're what's missing now, as nobody else ate anything meanwhile.
        let mut hunted = by_band(&world);
        hunted
            .iter_mut()
            .zip(&counts)
            .for_each(|(left, had)| (0..KINDS.len()).for_each(|k| left[k] = had[k] - left[k]));
        world.pass();
        for (band, counts) in counts.iter().enumerate() {
            let today = std::mem::replace(&mut world.tallies[band], Tally::none());
            for (k, kind) in KINDS.iter().enumerate().filter(|(k, _)| counts[*k] > 0.0) {
                let (grew, starved, eaten, froze) =
                    (today.grew[k], today.starved[k], today.eaten(k) + hunted[band][k], today.froze[k]);
                let row = band * BAND;
                writeln!(
                    changes,
                    "{day},{row},{},{:.0},{grew:.1},{starved:.1},{eaten:.1},{froze:.1}",
                    kind.name, counts[k]
                )?;
            }
            year[band].add(&today);
            (0..KINDS.len()).for_each(|k| by_dragons[band][k] += hunted[band][k] * f64::from(KINDS[k].kcal));
        }
        if day % YEAR_DAYS == YEAR_DAYS - 1 {
            for (k, kind) in KINDS.iter().enumerate() {
                let (lived, burnt) = year.iter().fold((0.0, 0.0), |(l, b), t| (l + t.lived[k], b + t.burnt[k]));
                writeln!(burns, "{},{},{:.3}", day / YEAR_DAYS, kind.name, burnt / lived.max(1e-9))?;
            }
            for (band, tally) in year.iter_mut().enumerate() {
                write_eaten(&mut eaten, day / YEAR_DAYS, band * BAND, tally)?;
                *tally = Tally::none();
                for (kind, kcal) in KINDS.iter().zip(&mut by_dragons[band]).filter(|(_, kcal)| **kcal > 0.0) {
                    let row = band * BAND;
                    writeln!(eaten, "{},{row},{DRAGON},{},{:.0}", day / YEAR_DAYS, kind.name, std::mem::take(kcal))?;
                }
            }
        }
    }
    println!("{years} years in {:.1} s", start.elapsed().as_secs_f32());
    let mut places = table(folder, "places.csv", "animal,x,z,count")?;
    write_places(&mut places, "", &world)?;
    for ((x, z), count) in dragons_in(&colony, |square| square) {
        writeln!(places, "{DRAGON},{x},{z},{count}")?;
    }
    if !trials {
        return Ok(());
    }
    try_hunt(folder, world.clone())?;
    try_refill(folder, world.clone())?;
    try_lake(folder, world)
}

/// How many of each kind there are in each band.
fn by_band(world: &Regions) -> Vec<[f64; KINDS.len()]> {
    let mut counts = vec![[0.0; KINDS.len()]; BANDS];
    for region in &world.all {
        let here = (0..KINDS.len()).filter(|k| region.has_any(*k));
        here.for_each(|k| counts[region.row() / BAND][k] += f64::from(region.count(k)));
    }
    counts
}

/// How many dragons there are in each square, or what those are part of, by where they are. x and z are in squares.
fn dragons_in<T: Ord>(colony: &Colony, part: impl Fn((usize, usize)) -> T) -> BTreeMap<T, usize> {
    let mut all = BTreeMap::new();
    for dragon in colony.all() {
        let at = ChunkPos::of_block(dragon.pos.x.floor() as i32, dragon.pos.z.floor() as i32);
        let i = index(at.x, at.z);
        let (x, z) = (i % CHUNKS as usize, i / CHUNKS as usize);
        *all.entry(part((x / SIDE as usize, z / SIDE as usize))).or_default() += 1;
    }
    all
}

/// How many there are in each square, with this in front of each row.
fn write_places(table: &mut Table, first: &str, world: &Regions) -> Result<()> {
    let squares = (CHUNKS / SIDE) as usize;
    for (k, kind) in KINDS.iter().enumerate() {
        for region in world.all.iter().filter(|r| r.has_any(k)) {
            let (x, z) = (region.square % squares, region.square / squares);
            writeln!(table, "{first}{},{x},{z},{:.2}", kind.name, region.count(k))?;
        }
    }
    Ok(())
}

fn write_food(table: &mut Table, day: usize, world: &Regions) -> Result<()> {
    let mut bands = vec![[[0.0f64; 2]; FOOD]; BANDS];
    for region in &world.all {
        for (food, sum) in bands[region.row() / BAND].iter_mut().enumerate() {
            sum[0] += f64::from(region.has[food]);
            sum[1] += f64::from(region.full[food]);
        }
    }
    for (band, foods) in bands.iter().enumerate() {
        for ((name, ..), [has, full]) in FOODS.iter().zip(foods) {
            writeln!(table, "{day},{},{name},{has:.0},{full:.0}", band * BAND)?;
        }
    }
    Ok(())
}

fn write_bank(table: &mut Table, day: usize, world: &Regions) -> Result<()> {
    let mut bands = [[0.0f64; 4]; BANDS];
    for region in &world.all {
        let holed_up = if region.holed_up { region.count(BEAVER) } else { 0.0 };
        let sums = bands[region.row() / BAND].iter_mut().zip([
            region.count(BEAVER),
            region.bank,
            region.full_bank(),
            holed_up,
        ]);
        sums.for_each(|(sum, some)| *sum += f64::from(some));
    }
    for (band, [beavers, has, full, holed_up]) in bands.into_iter().enumerate() {
        writeln!(table, "{day},{},{beavers:.0},{has:.0},{full:.0},{holed_up:.0}", band * BAND)?;
    }
    Ok(())
}

fn write_eaten(table: &mut Table, year: usize, row: usize, tally: &Tally) -> Result<()> {
    for (eater, ate) in KINDS.iter().zip(&tally.ate) {
        for (what, kcal) in ate.iter().enumerate().filter(|(_, kcal)| **kcal > 0.0) {
            let food = if what < FOOD { FOODS[what].0 } else { KINDS[what - FOOD].name };
            writeln!(table, "{year},{row},{},{food},{kcal:.0}", eater.name)?;
        }
    }
    Ok(())
}

fn write_herds(table: &mut Table, day: usize, world: &Regions) -> Result<()> {
    let squares = (CHUNKS / SIDE) as usize;
    for herd in &world.herds {
        let region = &world.all[herd.at()];
        let (square, chunks) = (region.square, region.size);
        let (feeds, good) = (region.feeds(herd.kind, world.winter), region.good(herd.kind, world.winter));
        let mut full = region.clone();
        full.has[..FOOD].copy_from_slice(&region.full);
        let (could, hunted) = (full.feeds(herd.kind, world.winter), feeds - good);
        let (name, tag, size) = (KINDS[herd.kind].name, herd.tag, herd.size);
        let (x, z) = (square % squares, square / squares);
        let rates = format!("{feeds:.4},{could:.4},{hunted:.4}");
        writeln!(table, "{day},{name},{tag},{size:.0},{x},{z},{chunks},{rates}")?;
    }
    Ok(())
}

/// Hunt all that live near the start except those in herds, and watch how many come back.
fn try_refill(folder: &Path, mut world: Regions) -> Result<()> {
    let squares = (CHUNKS / SIDE) as usize;
    let is_near = |square: usize| HUNTED.contains(&(square % squares)) && HUNTED.contains(&(square / squares));
    let near: Vec<_> = (0..world.all.len()).filter(|&i| is_near(world.all[i].square)).collect();
    let hunted: Vec<_> = (0..KINDS.len()).filter(|k| !super::herds::is_in_herds(*k)).collect();
    let mut table = table(folder, "refill.csv", "day,animal,count")?;
    for day in 0..=(WATCHED * YEAR_DAYS) {
        if day == YEAR_DAYS {
            near.iter().for_each(|&i| hunted.iter().for_each(|&k| world.all[i].set_count(k, 0.0)));
        }
        for &k in &hunted {
            let count: f32 = near.iter().map(|&i| &world.all[i]).filter(|r| r.has_any(k)).map(|r| r.count(k)).sum();
            writeln!(table, "{day},{},{count:.1}", KINDS[k].name)?;
        }
        world.pass();
    }
    Ok(())
}

/// `grows.csv` and `land.csv`.
fn write_land(folder: &Path, world: &Regions) -> Result<()> {
    let mut grown = vec![[0.0f64; FOOD]; BANDS];
    let mut land = vec![0; (CHUNKS / SIDE * CHUNKS / SIDE) as usize];
    for region in &world.all {
        let summer = world.grows[region.row()].iter().map(|grows| region.grows(*grows)).sum::<f32>();
        for (food, all) in grown[region.row() / BAND].iter_mut().enumerate() {
            *all += f64::from(region.full[food] / grows_back(food) * summer);
        }
        if region.layer == Layer::Land {
            land[region.square] += region.size;
        }
    }
    let mut grows = table(folder, "grows.csv", "row,food,kcal")?;
    for (band, foods) in grown.iter().enumerate() {
        for ((name, ..), kcal) in FOODS.iter().zip(foods) {
            writeln!(grows, "{},{name},{kcal:.0}", band * BAND)?;
        }
    }
    let mut table = table(folder, "land.csv", "x,z,land")?;
    let squares = (CHUNKS / SIDE) as usize;
    for (i, chunks) in land.into_iter().enumerate() {
        writeln!(table, "{},{},{:.3}", i % squares, i / squares, chunks as f32 / (SIDE * SIDE) as f32)?;
    }
    Ok(())
}

/// Kill most of the biggest herd of deer, and watch how many are left of it.
fn try_hunt(folder: &Path, mut world: Regions) -> Result<()> {
    let of_deer = world.herds.iter().filter(|h| h.kind == DEER);
    let Some(tag) = of_deer.max_by(|a, b| a.size.total_cmp(&b.size)).map(|h| h.tag) else { return Ok(()) };
    let mut table = table(folder, "hunt.csv", "day,deer")?;
    let size = |world: &Regions| world.herds.iter().find(|h| h.tag == tag).map_or(0.0, |h| h.size);
    for day in 0..=WATCHED * YEAR_DAYS {
        if day == YEAR_DAYS {
            let herd = world.herds.iter_mut().find(|h| h.tag == tag);
            herd.into_iter().for_each(|h| h.size = h.size.min(LEFT));
            world.count_herds();
        }
        writeln!(table, "{day},{:.1}", size(&world))?;
        world.pass();
    }
    Ok(())
}

/// Every chunk of water that can be reached from one.
fn lake_of(world: &Regions, from: usize) -> Vec<usize> {
    let mut lake = vec![(from, 0)];
    let mut seen: std::collections::HashSet<_> = [(from, 0)].into();
    let mut next = 0;
    while next < lake.len() && lake.len() < LAKE.end {
        for to in super::spots_beside(&world.ways, Layer::Water, lake[next]) {
            if seen.insert(to) {
                lake.push(to);
            }
        }
        next += 1;
    }
    let mut chunks: Vec<_> = lake.into_iter().map(|spot| spot.0).collect();
    chunks.sort_unstable();
    chunks.dedup();
    chunks
}

fn fish_in(world: &mut Regions, lake: &[usize]) -> f32 {
    let mut regions: Vec<_> = lake.iter().map(|&i| world.of_chunk[1][i]).collect();
    regions.sort_unstable();
    regions.dedup();
    regions.iter().map(|&r| world.all[r as usize].count(PERCH)).sum()
}

fn empty(world: &mut Regions, lake: &[usize]) {
    for &i in lake {
        if let Some(region) = world.at(chunk(i), true) {
            (0..KINDS.len()).for_each(|k| region.set_count(k, 0.0));
        }
    }
}

/// The land between a lake and the nearest other water that has fish.
fn way_out(world: &Regions, lake: &[usize]) -> Option<Vec<usize>> {
    let mut from: std::collections::HashMap<usize, usize> = lake.iter().map(|&i| (i, i)).collect();
    let mut next: VecDeque<usize> = lake.iter().copied().collect();
    while let Some(i) = next.pop_front() {
        for to in super::beside(i).into_iter().filter(|to| !from.contains_key(to)).collect::<Vec<_>>() {
            let region = world.all.get(world.of_chunk[1][to] as usize);
            if region.is_some_and(|r| r.count(PERCH) >= 20.0) {
                let (mut way, mut at) = (Vec::new(), i);
                while from[&at] != at {
                    way.push(at);
                    at = from[&at];
                }
                return Some(way);
            }
            from.insert(to, i);
            next.push_back(to);
        }
        if from.len() > 200_000 {
            return None;
        }
    }
    None
}

fn try_lake(folder: &Path, mut world: Regions) -> Result<()> {
    let mut found = None;
    for z in (0..CHUNKS).step_by(7) {
        for x in (0..CHUNKS).step_by(7) {
            if found.is_some() || !world.ways.can_swim(ChunkPos { x, z }) {
                continue;
            }
            let lake = lake_of(&world, index(x, z));
            if LAKE.contains(&lake.len()) && fish_in(&mut world, &lake) >= FISH {
                found = way_out(&world, &lake).filter(|way| way.len() >= 3).map(|way| (lake, way));
            }
        }
    }
    let Some((lake, way)) = found else {
        println!("there's no such lake");
        return Ok(());
    };
    let at = chunk(lake[0]);
    println!(
        "a lake of {} chunks at chunk {}, {}, and {} chunks to dig to the next",
        lake.len(),
        at.x,
        at.z,
        way.len()
    );
    let mut table = table(folder, "lake.csv", "day,what,perch")?;
    let mut day = 0;
    let mut watch = |world: &mut Regions, what: &str, years: usize| -> Result<()> {
        for _ in 0..years * YEAR_DAYS {
            writeln!(table, "{day},{what},{:.1}", fish_in(world, &lake))?;
            world.pass();
            day += 1;
        }
        Ok(())
    };
    watch(&mut world, "as it was", 3)?;
    empty(&mut world, &lake);
    watch(&mut world, "fished empty", WATCHED)?;
    let mut ways = world.ways.clone();
    way.iter().for_each(|&i| ways.set(chunk(i), true, true));
    let start = Instant::now();
    world.change(ways.clone());
    println!("a change takes {:.2} s", start.elapsed().as_secs_f32());
    watch(&mut world, "a canal is dug", WATCHED)?;
    way.iter().for_each(|&i| ways.set(chunk(i), true, false));
    world.change(ways);
    empty(&mut world, &lake);
    watch(&mut world, "dammed and fished empty", WATCHED)
}
