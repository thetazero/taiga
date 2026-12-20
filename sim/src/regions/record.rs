//! What becomes of all animals over the years without players, as tables, and what happens to a lake that's fished empty.

use super::kinds::{DEER, PERCH};
use super::{BAND, BANDS, FOOD, FOODS, GROWS_BACK, KINDS, Regions, SIDE, YEAR_DAYS, chunk, index};
use crate::Land;
use crate::chunk::ChunkPos;
use crate::ways::CHUNKS;
use std::collections::VecDeque;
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

type Table = BufWriter<std::fs::File>;

fn table(folder: &Path, name: &str, columns: &str) -> Result<Table> {
    let mut table = BufWriter::new(std::fs::File::create(folder.join(name))?);
    writeln!(table, "{columns}")?;
    Ok(table)
}

/// Run a new world for some years, and write to a folder:
/// - `populations.csv`: how many of each kind there are on each day, and in how many regions there are any.
/// - `eaten.csv`: how much each kind ate of what in each year, in kcal, for each band of 10 rows of squares. `row` is the
///   first of those.
/// - `grows.csv`: how much of each food source grows in a year in those, in kcal, if it's all eaten as it grows.
/// - `land.csv`: how much of each square is land.
/// - `places.csv`: how many are in each square, by the end. x and z are in squares.
/// - `herds.csv`: how big each herd is and where, by the end.
/// - `hunt.csv`: how big a herd is that all but 10 deer of are killed.
/// - `lake.csv`: how many perch a lake has that's fished empty, then gets a canal, then a dam in it and is fished again.
pub fn record(folder: &Path, seed: u32, years: usize) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let start = Instant::now();
    let mut world = Regions::new(&Land::new(seed));
    println!("{} regions, after {:.1} s", world.all.len(), start.elapsed().as_secs_f32());
    let start = Instant::now();
    let mut populations = table(folder, "populations.csv", "day,animal,count,regions")?;
    let mut eaten = table(folder, "eaten.csv", "year,row,eater,food,kcal")?;
    write_land(folder, &world)?;
    for day in 0..=years * YEAR_DAYS {
        for (k, kind) in KINDS.iter().enumerate() {
            let regions = world.all.iter().filter(|r| r.has_any(k)).count();
            writeln!(populations, "{day},{},{:.0},{regions}", kind.name, world.count(k))?;
        }
        if day < years * YEAR_DAYS {
            world.pass();
        }
        if day % YEAR_DAYS == YEAR_DAYS - 1 {
            for (band, eater, what, kcal) in world.take_ate() {
                let food = if what < FOOD { FOODS[what].0 } else { KINDS[what - FOOD].name };
                writeln!(eaten, "{},{},{},{food},{kcal:.0}", day / YEAR_DAYS, band * BAND, KINDS[eater].name)?;
            }
        }
    }
    println!("{years} years in {:.1} s", start.elapsed().as_secs_f32());
    let mut places = table(folder, "places.csv", "animal,x,z,count")?;
    let squares = (CHUNKS / SIDE) as usize;
    for (k, kind) in KINDS.iter().enumerate() {
        for region in world.all.iter().filter(|r| r.has_any(k)) {
            let (x, z) = (region.square % squares, region.square / squares);
            writeln!(places, "{},{x},{z},{:.0}", kind.name, region.count(k))?;
        }
    }
    let mut herds = table(folder, "herds.csv", "animal,herd,size,x,z")?;
    for herd in &world.herds {
        let square = world.all[herd.at()].square;
        writeln!(
            herds,
            "{},{},{:.0},{},{}",
            KINDS[herd.kind].name,
            herd.tag,
            herd.size,
            square % squares,
            square / squares
        )?;
    }
    try_hunt(folder, world.clone())?;
    try_lake(folder, world)
}

/// `grows.csv` and `land.csv`.
fn write_land(folder: &Path, world: &Regions) -> Result<()> {
    let mut grown = vec![[0.0f64; FOOD]; BANDS];
    let mut land = vec![0; (CHUNKS / SIDE * CHUNKS / SIDE) as usize];
    for region in &world.all {
        let summer = world.grows[region.row()].iter().sum::<f32>();
        for (all, full) in grown[region.row() / BAND].iter_mut().zip(region.full) {
            *all += f64::from(full / GROWS_BACK * summer);
        }
        if !region.swims {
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
    let mut lake = vec![from];
    let mut seen: std::collections::HashSet<_> = [from].into();
    let mut next = 0;
    while next < lake.len() && lake.len() < LAKE.end {
        for to in super::beside(lake[next]) {
            if world.ways.can_swim(chunk(to)) && seen.insert(to) {
                lake.push(to);
            }
        }
        next += 1;
    }
    lake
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
