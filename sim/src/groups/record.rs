//! What becomes of all animals over the years without players, as tables. `tools/plot-animals.py` draws them.

use super::country::{Country, SQUARE, SQUARES};
use super::{Groups, STEP, Tally};
use crate::chunk::ChunkPos;
use crate::generate::glimpse;
use crate::groups::kinds::{Food, KINDS};
use crate::overview::overview;
use crate::ways::{CHUNKS, Ways};
use std::collections::BTreeMap;
use std::io::{BufWriter, Result, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// How wide the parts of the world are that animals are counted in, in chunks.
const PART: i32 = 40;
/// The days of the year that it's written on where they are.
const SEASONS: [(&str, f32); 2] = [("summer", 2.0), ("winter", 14.0)];

/// Run a new world for some years, and write to a folder:
/// - `populations.csv`: for each day and kind, how many there are, and what became of them since the day before.
/// - `eaten.csv`: for each year, what each kind ate, in kcal and in animals.
/// - `grows.csv`: how much of each food grows in a year, in kcal.
/// - `places.csv`: how many of each kind are in each part of the world, in summer and winter. x and z are in chunks.
/// - `land.csv`: how much of each part of the world is land.
/// - `country`: what the world is like, so that it's quick the next time. Delete it when land is generated in another way.
pub fn record(folder: &Path, seed: u32, years: u32) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut country = country(&folder.join(format!("country-{seed}")), seed)?;
    let table = |name: &str, columns: &str| -> Result<_> {
        let mut table = BufWriter::new(std::fs::File::create(folder.join(name))?);
        writeln!(table, "{columns}")?;
        Ok(table)
    };
    let mut land = table("land.csv", "x,z,land")?;
    for (x, z) in parts() {
        let chunks = (0..PART).flat_map(|dx| (0..PART).map(move |dz| ChunkPos { x: x + dx, z: z + dz }));
        let is_land = chunks.filter(|&c| country.ways.can_walk(c)).count();
        writeln!(land, "{x},{z},{:.3}", is_land as f32 / (PART * PART) as f32)?;
    }
    land.flush()?;
    let mut grows = table("grows.csv", "food,kcal")?;
    for (food, name, _) in Food::ALL {
        writeln!(grows, "{name},{:.0}", country.grows(food))?;
    }
    grows.flush()?;
    let mut populations = table("populations.csv", "day,animal,count,groups,fat,born,starved,hunted,old,fought")?;
    let mut eaten = table("eaten.csv", "year,eater,food,kcal,animals")?;
    let mut places = table("places.csv", "year,season,animal,x,z,count")?;
    let mut groups = Groups::new(seed, &country);
    let steps = (1.0 / STEP) as u32;
    for day in 0..=years * 24 {
        let mut now = vec![(0u32, 0u32, 0.0f32); KINDS.len()];
        for g in &groups.all {
            let now = &mut now[g.kind];
            *now = (now.0 + g.count, now.1 + 1, now.2 + g.fat * g.count as f32);
        }
        for ((life, (count, many, fat)), t) in KINDS.iter().zip(now).zip(&mut groups.tally) {
            let fat = fat / count.max(1) as f32;
            let Tally { born, starved, hunted, old, fought } = std::mem::take(t);
            writeln!(
                populations,
                "{day},{},{count},{many},{fat:.3},{born},{starved},{hunted},{old},{fought}",
                life.name
            )?;
        }
        let year = day / 24;
        if let Some((season, _)) = SEASONS.iter().find(|s| s.1 == (day % 24) as f32) {
            let mut there: BTreeMap<_, u32> = BTreeMap::new();
            for g in &groups.all {
                let (x, z) = g.spot();
                *there.entry((g.kind, x.div_euclid(PART) * PART, z.div_euclid(PART) * PART)).or_default() += g.count;
            }
            for ((kind, x, z), count) in there {
                writeln!(places, "{year},{season},{},{x},{z},{count}", KINDS[kind].name)?;
            }
        }
        if day % 24 == 0 && day > 0 {
            for ((kind, food), (kcal, animals)) in std::mem::take(&mut groups.eaten) {
                writeln!(eaten, "{},{},{food},{kcal:.0},{animals}", year - 1, KINDS[kind].name)?;
            }
        }
        if day % 24 == 0 {
            // So that they're whole when it's stopped.
            populations.flush()?;
            eaten.flush()?;
            places.flush()?;
        }
        (0..steps).for_each(|_| groups.step(&mut country));
    }
    Ok(())
}

fn parts() -> impl Iterator<Item = (i32, i32)> {
    (0..CHUNKS / PART).flat_map(|z| (0..CHUNKS / PART).map(move |x| (x * PART, z * PART)))
}

/// What a world is like, kept in a file, as it takes most of a minute to find out.
fn country(file: &Path, seed: u32) -> Result<Country> {
    if let Ok(kept) = std::fs::read(file) {
        return Ok(Country::from_bytes(&kept));
    }
    let n = SQUARES as usize;
    let ways = Ways::guess(&crate::Land::new(seed));
    let lies = overview((n, n), &AtomicBool::new(false), |p| glimpse(seed, p.x, p.y)).expect("nobody cancels it");
    // From the middle of the world on, rather than its corner.
    let half = n / 2;
    let lies: Vec<_> = (0..n * n).map(|i| lies[(i / n + half) % n * n + (i % n + half) % n]).collect();
    let country = Country::new(ways, &lies);
    std::fs::write(file, country.to_bytes())?;
    Ok(country)
}

const _: () = assert!(PART % SQUARE == 0 && CHUNKS % PART == 0);
