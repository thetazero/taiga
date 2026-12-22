//! What the land is like for those that live on it: how well each food source grows in each chunk of the world.

use super::kinds::{FOOD, Food};
use super::{beside, chunk, pieces};
use crate::chunk::SIZE;
use crate::hash::HashMap;
use crate::overview::{overview, share};
use crate::ways::{CHUNKS, Ways};
use crate::{Land, caves, generate, lakes, torus};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

/// What this version of the game is.
const VERSION: &str = env!("TAIGA_VERSION");
/// Goes up when a survey that's right by its `Sample` is still not what a new one would be.
const FORMAT: u32 = 5;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;
/// How many places are looked at for a cave, to know if they're still the same. Tests can't wait for as many.
const CAVES: usize = if cfg!(test) { 10 } else { 100 };

/// What the ground is like somewhere.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Spot {
    height: f32,
    wooded: f32,
    grassy: bool,
    wet: bool,
}

/// What takes long to find out about a new world.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Survey {
    /// Which version of the game found this out.
    version: String,
    sample: Sample,
    pub ways: Ways,
    /// From the corner of the world, not its middle, as `overview` has them.
    spots: Vec<Spot>,
    /// The chunk of each cave's mouth.
    caves: Vec<u32>,
}

impl Survey {
    /// `done` is told what was found out.
    pub fn of(land: &Land, mut done: impl FnMut(&str)) -> Self {
        // Those of a basin are looked for while its rivers are known, as finding those takes the longest.
        let caves = CavesByBasin::new(land.seed);
        let ways = Ways::guess_and(land, &|basin| caves.find(basin));
        let caves = caves.finish();
        done("water and the caves");
        let n = (CHUNKS / EVERY) as usize;
        let look = |p: glam::IVec2| {
            let lie = generate::glimpse(land.seed, p.x, p.y);
            Spot { height: lie.height, wooded: lie.wooded, grassy: lie.top.is_grassy(), wet: lie.is_wet() }
        };
        let spots = overview((n, n), &AtomicBool::new(false), look).expect("nobody cancels it");
        done("ground");
        Self { version: VERSION.into(), sample: Sample::of(land), ways, spots, caves }
    }

    /// The same, kept in a file, as it takes a while to find out.
    pub fn kept(land: &Land, file: &Path, done: impl FnMut(&str)) -> Self {
        let kept = std::fs::read(file).ok().and_then(|bytes| Self::from_bytes(&bytes, land));
        if let Some(survey) = kept.as_ref().filter(|survey| survey.version == VERSION) {
            return survey.clone();
        }
        // One of another version that's still right is written again, so that it needn't be looked at as closely.
        let survey = kept.map(|kept| Self { version: VERSION.into(), ..kept });
        let survey = survey.unwrap_or_else(|| Self::of(land, done));
        // If it can't be, it takes as long the next time. Another game may be reading it.
        let new = file.with_extension(std::process::id().to_string());
        if std::fs::write(&new, survey.to_bytes()).is_ok() {
            let _ = std::fs::rename(new, file);
        }
        survey
    }

    /// One that was kept, if it's still right.
    fn from_bytes(bytes: &[u8], land: &Land) -> Option<Self> {
        let is_right = |survey: &Self| {
            let Sample { format, columns, caves } = &survey.sample;
            // The same version finds the same caves. Looking for them takes a while.
            *format == FORMAT && *columns == columns_of(land) && (survey.version == VERSION || *caves == caves_of(land))
        };
        postcard::from_bytes(bytes).ok().filter(is_right)
    }

    fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("it has nothing that can't be written")
    }
}

/// What a few places are like, to know if land is still generated in the same way.
#[derive(Clone, Serialize, Deserialize)]
struct Sample {
    format: u32,
    columns: String,
    caves: String,
}

impl Sample {
    fn of(land: &Land) -> Self {
        Self { format: FORMAT, columns: columns_of(land), caves: caves_of(land) }
    }
}

fn columns_of(land: &Land) -> String {
    let columns = (0..200).map(|i| {
        let [x, z] = [i * 7919, i * 6007].map(|v| (v % (CHUNKS * SIZE)) - CHUNKS * SIZE / 2);
        (land.seems_deep(x, z), generate::glimpse(land.seed, x, z))
    });
    format!("{:?}", columns.collect::<Vec<_>>())
}

fn caves_of(land: &Land) -> String {
    let cave = |i: usize| caves::find(land.seed, i as i32 % 10 * 9 - 45, i as i32 / 10 * 9 - 45).map(|c| c.mouth);
    format!("{:?}", share(CAVES, &AtomicBool::new(false), cave).expect("nobody cancels it"))
}

/// How well each of `FOODS` grows in each chunk, 0 to 1.
pub(super) fn fits(survey: &Survey) -> Vec<[f32; FOOD]> {
    let never = AtomicBool::new(false);
    let ways = &survey.ways;
    let n = (CHUNKS / EVERY) as usize;
    let all = (CHUNKS * CHUNKS) as usize;
    let mut joined = vec![false; all];
    let seas = pieces(ways, true, |_, _| true).into_iter().filter(|p| p.len() >= SEA);
    seas.flatten().for_each(|(i, _)| joined[i] = true);
    let mut caves = vec![0.0; all];
    survey.caves.iter().for_each(|&i| caves[i as usize] += 1.0);
    let fits = |i: usize| {
        let pos = chunk(i);
        // That starts at the corner of the world, and this at its middle.
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        let lie = &survey.spots[part(pos.z) * n + part(pos.x)];
        let salty = joined[i] && lie.wet;
        let wet = beside(i).into_iter().chain([i]).any(|i| ways.can_swim(chunk(i)));
        let fresh = wet && !salty;
        let yes = |is: bool| if is { 1.0 } else { 0.0 };
        // There's hardly anything high up.
        let low = 1.0 - ((lie.height - generate::WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
        let bare = low * if lie.grassy { 1.0 } else { 0.25 };
        let woods = lie.wooded.clamp(0.0, 1.0);
        Food::ALL.map(|food| match food {
            Food::Grass | Food::SmallSeeds => bare * (1.0 - 0.6 * woods),
            Food::Twigs => low * (0.1 + 0.9 * woods),
            Food::Buds | Food::Nuts | Food::Acorns | Food::Caterpillars => low * woods,
            Food::Berries | Food::Honey => bare * (0.3 + 0.7 * woods),
            Food::Roots | Food::Worms => bare,
            Food::Flies => (0.5 * low + yes(fresh)).min(1.0),
            Food::Bark => yes(fresh) * low * (0.2 + 0.8 * woods),
            Food::ShorePlants => yes(fresh) * low,
            Food::Fungi | Food::Gnats => caves[i],
            Food::WaterLife => yes(!salty),
            Food::Shrimp => 1.0,
        })
    };
    let rows = share(CHUNKS as usize, &never, |z| {
        (0..CHUNKS as usize).map(|x| fits(z * CHUNKS as usize + x)).collect::<Vec<_>>()
    });
    rows.expect("nobody cancels it").concat()
}

/// Which chunks of water are part of the sea or a big lake, or joined to one: those are all at the lowest level.
pub(super) fn big_waters(survey: &Survey) -> Vec<bool> {
    let n = (CHUNKS / EVERY) as usize;
    joined_to(&survey.ways, |i| {
        let pos = chunk(i);
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        // It doesn't know of water that's higher up.
        survey.spots[part(pos.z) * n + part(pos.x)].wet
    })
}

/// Which chunks of water can be reached from some of them.
pub(super) fn joined_to(ways: &Ways, some: impl Fn(usize) -> bool) -> Vec<bool> {
    let mut joined = vec![false; (CHUNKS * CHUNKS) as usize];
    let pieces = pieces(ways, true, |_, _| true).into_iter().filter(|piece| piece.iter().any(|&(i, _)| some(i)));
    pieces.flatten().for_each(|(i, _)| joined[i] = true);
    joined
}

/// The cells that caves are in, by the basin that their corner is in, until those were looked at.
struct CavesByBasin {
    seed: u32,
    cells: Mutex<HashMap<(i32, i32), Vec<(i32, i32)>>>,
    /// The chunk of each cave's mouth.
    found: Mutex<Vec<u32>>,
}

impl CavesByBasin {
    fn new(seed: u32) -> Self {
        let around = CHUNKS * SIZE / caves::CELL;
        let mut cells: HashMap<_, Vec<_>> = HashMap::default();
        for (x, z) in (-around / 2..around / 2).flat_map(|z| (-around / 2..around / 2).map(move |x| (x, z))) {
            let id = lakes::basin(seed, (x * caves::CELL) as f32, (z * caves::CELL) as f32).id;
            let laps = torus::laps(id.0, id.1);
            cells.entry((id.0 - laps.x, id.1 - laps.y)).or_default().push((x, z));
        }
        Self { seed, cells: Mutex::new(cells), found: Mutex::default() }
    }

    fn find(&self, basin: (i32, i32)) {
        let cells = self.cells.lock().unwrap().remove(&basin).unwrap_or_default();
        let found: Vec<_> = cells.into_iter().filter_map(|cell| cave_in(self.seed, cell)).collect();
        self.found.lock().unwrap().extend(found);
    }

    /// Look for the others, and return all.
    fn finish(self) -> Vec<u32> {
        let mut found = self.found.into_inner().unwrap();
        let others = self.cells.into_inner().unwrap().into_values().flatten().collect::<Vec<_>>();
        let others = share(others.len(), &AtomicBool::new(false), |i| cave_in(self.seed, others[i]));
        found.extend(others.expect("nobody cancels it").into_iter().flatten());
        // Always in the same order.
        found.sort_unstable();
        found
    }
}

/// The chunk of the mouth of the cave in a cell.
fn cave_in(seed: u32, (x, z): (i32, i32)) -> Option<u32> {
    let mouth = caves::find(seed, x, z)?.mouth;
    Some(super::index(mouth.x.div_euclid(SIZE), mouth.z.div_euclid(SIZE)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_was_kept_is_only_right_for_the_same_land() {
        let land = crate::made::world(1, 1).land.clone();
        let (version, sample) = (VERSION.to_string(), Sample::of(&land));
        let survey = Survey { version, sample, ways: Ways::all_land(), spots: Vec::new(), caves: vec![7] };
        let is_right = |survey: &Survey, land: &Land| Survey::from_bytes(&survey.to_bytes(), land).is_some();
        assert!(is_right(&survey, &land));
        assert!(!is_right(&survey, &Land::new(2)));
        let other = |caves: &str| {
            let sample = Sample { caves: caves.into(), ..survey.sample.clone() };
            Survey { version: "another".into(), sample, ..survey.clone() }
        };
        assert!(is_right(&other(&survey.sample.caves), &land), "it finds the same");
        assert!(!is_right(&other("elsewhere"), &land));
    }
}
