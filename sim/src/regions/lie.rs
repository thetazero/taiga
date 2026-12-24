//! What the land is like for those that live on it: how much of each food source there can be in each chunk of the world.
//!
//! Of the food whose plants are really there on loaded land, that's the plants that world generation puts on such land, times
//! what each is worth: see `forage::new_land` and `feeding`. Honey is what fits in the bees' nests that are likely there: see
//! `bees::honey_on_new_land`. The rest isn't made of anything that one
//! could count, so how much of it there is where it's best is up to `FOODS`.

use super::caves::Holes;
use super::kinds::{FOOD, Food, Layer};
use super::reading::seen;
use super::real::all_likes;
use super::{chunk, each_piece, most};
use crate::bees::honey_on_new_land;
use crate::chunk::{ChunkPos, SIZE};
use crate::dark::{self, Span};
use crate::forage::{borne_on_new_land, new_land};
use crate::hash::HashMap;
use crate::overview::{overview, share};
use crate::ways::{Bits, CHUNKS, Ways};
use crate::{Land, caves, depths, generate, lakes, torus};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// What this version of the game is.
const VERSION: &str = env!("TAIGA_VERSION");
/// Goes up when a survey that's right by its `Sample` is still not what a new one would be.
const FORMAT: u32 = 11;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;
/// In how many columns, each way, it's looked at which plants grow there.
const LOOKS: i32 = 4;
/// The same where all of those are in water, though something can walk there: it's a small island, or a bit of shore.
const LOOKS_CLOSER: i32 = 16;
/// Those plants and the honey in bees' nests, which are all that's seen but for what's in caves.
const GROW: [Food; 5] = [Food::Grass, Food::Twigs, Food::Bark, Food::Berries, Food::Honey];
const HONEY: usize = 4;
const _: () = assert!(matches!(GROW[HONEY], Food::Honey));
/// How many places are looked at for a cave, to know if they're still the same. Tests can't wait for as many.
const CAVES: usize = if cfg!(test) { 10 } else { 100 };

/// What the ground is like somewhere.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Spot {
    height: f32,
    wooded: f32,
    grassy: bool,
    wet: bool,
    /// How many kcal of each of `GROW` there are in a chunk of the land here, on average.
    plants: [f32; GROW.len()],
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
    pub holes: Holes,
}

/// What's dark in the chunk with this number, of one cave.
type Dark = (u32, Vec<Span>);

impl Survey {
    /// `done` is told what was found out.
    pub fn of(land: &Land, mut done: impl FnMut(&str)) -> Self {
        // Those of a basin are looked for while its rivers are known, as finding those takes the longest.
        let caves = CavesByBasin::new(land.seed());
        let ways = Ways::guess_and(land, &|basin| caves.find(basin));
        let holes = caves.finish();
        done("water and the caves");
        let n = (CHUNKS / EVERY) as usize;
        let look = |p: glam::IVec2| {
            let lie = generate::glimpse(land.seed(), p.x, p.y);
            let plants = plants_around(land.seed(), p, &ways);
            Spot { height: lie.height, wooded: lie.wooded, grassy: lie.top.is_grassy(), wet: lie.is_wet(), plants }
        };
        let spots = overview((n, n), &AtomicBool::new(false), look).expect("nobody cancels it");
        done("ground");
        Self { version: VERSION.into(), sample: Sample::of(land), ways, spots, holes }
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

/// How much of each of `GROW` there is per chunk on the land in the square around a place that stands for it. Where some of that
/// is water, the rest is like the land.
fn plants_around(seed: u32, middle: glam::IVec2, ways: &Ways) -> [f32; GROW.len()] {
    let has_land = || {
        let at = |i: i32| (2 * i + 1 - EVERY) * SIZE / 2;
        let mut chunks = (0..EVERY).flat_map(|x| (0..EVERY).map(move |z| (at(x), at(z))));
        chunks.any(|(x, z)| ways.can_walk(ChunkPos::of_block(middle.x + x, middle.y + z)))
    };
    let look = |looks| plants_seen(seed, middle, looks);
    look(LOOKS).or_else(|| has_land().then(|| look(LOOKS_CLOSER)).flatten()).unwrap_or_default()
}

/// The same from so many columns each way. It's `None` if all of them are in water.
fn plants_seen(seed: u32, middle: glam::IVec2, looks: i32) -> Option<[f32; GROW.len()]> {
    let wide = EVERY * SIZE;
    let at = |i: i32| (2 * i + 1 - looks) * wide / looks / 2;
    let columns = (0..looks).flat_map(|x| (0..looks).map(move |z| (at(x), at(z))));
    let some = columns.filter_map(|(x, z)| new_land(seed, middle.x + x, middle.y + z));
    let (mut all, mut flowers, mut trees, mut count) = ([0.0; GROW.len()], 0.0, 0.0, 0.0);
    for column in some {
        all.iter_mut().zip(GROW).for_each(|(sum, food)| *sum += column.borne[food as usize]);
        (flowers, trees, count) = (flowers + column.flowers, trees + column.trees, count + 1.0);
    }
    (count > 0.0).then(|| {
        let mut plants = all.map(|sum| sum * (SIZE * SIZE) as f32 / count);
        plants[HONEY] = honey_on_new_land(flowers / count, trees / count);
        plants
    })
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
        (land.seems_deep(x, z), generate::glimpse(land.seed(), x, z), borne_on_new_land(land.seed(), x, z))
    });
    format!("{:?}", columns.collect::<Vec<_>>())
}

fn caves_of(land: &Land) -> String {
    let cave = |i: usize| caves::find(land.seed(), i as i32 % 10 * 9 - 45, i as i32 / 10 * 9 - 45).map(|c| c.mouth);
    format!("{:?}", share(CAVES, &AtomicBool::new(false), cave).expect("nobody cancels it"))
}

/// How much of each of `FOODS` there can be in a chunk, of what there is where it's best. Of plants that are counted, there
/// can be more than that.
///
/// It's worked out from the `Spot`s each time, as a table of it for the whole world would take hundreds of megabytes.
#[derive(Clone)]
pub(super) struct Fits {
    /// What it's guessed to be, by chunk, and whether that's by water.
    guess: Arc<dyn Fn(usize, bool) -> [f32; FOOD] + Send + Sync>,
    /// What's known better, of chunks whose ground was looked at: of the food whose plants are really there.
    known: HashMap<usize, [f32; FOOD]>,
    /// Another number if any of that was guessed in another way, or if animals like it less or more.
    pub rules: u64,
}

/// Some chunks from all over the world: one in each column of them.
fn some_chunks() -> impl Iterator<Item = usize> {
    (0..CHUNKS as usize).map(|n| n * (CHUNKS as usize - 1))
}

/// See `Fits::rules`. It goes by what some chunks are like, and by the survey's sample.
fn rules(sample: &Sample, guess: &dyn Fn(usize, bool) -> [f32; FOOD]) -> u64 {
    let mut all: Vec<u8> = [&sample.columns, &sample.caves].into_iter().flat_map(|text| text.bytes()).collect();
    for (i, by_water) in some_chunks().flat_map(|i| [(i, false), (i, true)]) {
        let fits = guess(i, by_water);
        let full = (0..FOOD).map(|food| fits[food] * most(food));
        all.extend(full.chain(all_likes(&fits)).flat_map(f32::to_le_bytes));
    }
    // FNV-1a, as that's the same in all versions of the game.
    all.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3))
}

impl Fits {
    #[cfg(test)]
    pub fn by(guess: impl Fn(usize) -> [f32; FOOD] + Send + Sync + 'static) -> Self {
        Self { guess: Arc::new(move |i, _| guess(i)), known: HashMap::default(), rules: 0 }
    }

    #[cfg(test)]
    pub fn guessed(guess: impl Fn(usize, bool) -> [f32; FOOD] + Send + Sync + 'static) -> Self {
        Self { guess: Arc::new(guess), known: HashMap::default(), rules: 0 }
    }

    pub fn at(&self, i: usize, by_water: bool) -> [f32; FOOD] {
        let mut fits = (self.guess)(i, by_water);
        if let Some(known) = self.known.get(&i) {
            seen().for_each(|food| fits[food] = known[food]);
        }
        fits
    }

    /// Returns whether that's new.
    pub fn learn(&mut self, i: usize, fits: [f32; FOOD]) -> bool {
        let before = self.known.insert(i, fits);
        before.is_none_or(|before| seen().any(|food| before[food] != fits[food]))
    }

    pub fn forget(&mut self) {
        self.known.clear();
    }

    /// What was learned of a chunk.
    pub fn known(&self, i: usize) -> Option<&[f32; FOOD]> {
        self.known.get(&i)
    }
}

/// What the numbers have before anybody was there, where animals can go, and the caves. If water is dug or dries up later, that
/// only changes what grows by water.
pub(super) fn fits(survey: Survey) -> (Ways, Fits, Holes) {
    let Survey { ways, spots, holes, sample, .. } = survey;
    let n = (CHUNKS / EVERY) as usize;
    let mut joined = Bits::all(false);
    let all = |_: usize, _: usize| true;
    each_piece(&ways, Layer::Water, all, |water| {
        if water.len() >= SEA {
            water.iter().for_each(|&(i, _)| joined.set(i, true));
        }
    });
    let guess = move |i: usize, by_water: bool| {
        let pos = chunk(i);
        // That starts at the corner of the world, and this at its middle.
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        let lie = &spots[part(pos.z) * n + part(pos.x)];
        let salty = joined.get(i) && lie.wet;
        let fresh = by_water && !salty;
        let yes = |is: bool| if is { 1.0 } else { 0.0 };
        // There's hardly anything high up.
        let low = 1.0 - ((lie.height - generate::WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
        let bare = low * if lie.grassy { 1.0 } else { 0.25 };
        let woods = lie.wooded.clamp(0.0, 1.0);
        let of_most = |food: Food, kcal: f32| kcal / most(food as usize);
        let grown = |food: Food| {
            let kcal = GROW.iter().position(|grows| *grows == food).map_or(0.0, |i| lie.plants[i]);
            of_most(food, kcal)
        };
        Food::ALL.map(|food| match food {
            Food::Grass | Food::Twigs | Food::Berries | Food::Honey => grown(food),
            // Only by water that beavers live in.
            Food::Bark => yes(fresh) * grown(food),
            Food::SmallSeeds => bare * (1.0 - 0.6 * woods),
            Food::Buds | Food::Nuts | Food::Acorns | Food::Caterpillars => low * woods,
            Food::Roots | Food::Worms => bare,
            Food::Flies => (0.5 * low + yes(fresh)).min(1.0),
            Food::ShorePlants => yes(fresh) * low,
            // See `super::caves`.
            Food::Fungi | Food::Gnats => 0.0,
            Food::WaterLife => yes(!salty),
            Food::Shrimp => 1.0,
        })
    };
    let rules = rules(&sample, &guess);
    (ways, Fits { guess: Arc::new(guess), known: HashMap::default(), rules }, holes)
}

/// Which chunks are in the sea or a big lake: those are all at the lowest level. It doesn't know of water that's higher up.
pub(super) fn wet(survey: &Survey) -> Bits {
    let n = (CHUNKS / EVERY) as usize;
    let mut wet = Bits::all(false);
    for i in 0..(CHUNKS * CHUNKS) as usize {
        let pos = chunk(i);
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        wet.set(i, survey.spots[part(pos.z) * n + part(pos.x)].wet);
    }
    wet
}

/// Which chunks of water can be reached from some of them.
pub(super) fn joined_to(ways: &Ways, some: impl Fn(usize) -> bool) -> Vec<bool> {
    let mut joined = vec![false; (CHUNKS * CHUNKS) as usize];
    let all = |_: usize, _: usize| true;
    each_piece(ways, Layer::Water, all, |water| {
        if water.iter().any(|&(i, _)| some(i)) {
            water.iter().for_each(|&(i, _)| joined[i] = true);
        }
    });
    joined
}

/// The cells that caves are in, by the basin that their corner is in, until those were looked at.
struct CavesByBasin {
    seed: u32,
    cells: Mutex<HashMap<(i32, i32), Vec<(i32, i32)>>>,
    found: Mutex<Vec<Dark>>,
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
        let found: Vec<_> = cells.into_iter().flat_map(|cell| cave_in(self.seed, cell)).collect();
        self.found.lock().unwrap().extend(found);
    }

    /// Look for the others, and return the holes that all of them are.
    fn finish(self) -> Holes {
        let mut found = self.found.into_inner().unwrap();
        let others = self.cells.into_inner().unwrap().into_values().flatten().collect::<Vec<_>>();
        let others = share(others.len(), &AtomicBool::new(false), |i| cave_in(self.seed, others[i]));
        found.extend(others.expect("nobody cancels it").into_iter().flatten());
        let mut chunks: BTreeMap<u32, Vec<Span>> = BTreeMap::new();
        found.into_iter().for_each(|(i, spans)| chunks.entry(i).or_default().extend(spans));
        let mut holes = Holes::default();
        for (i, spans) in chunks {
            let pos = torus::wrap_chunk(chunk(i as usize));
            holes.set(pos, &dark::holes(self.seed, pos, &dark::merged(spans)));
        }
        holes
    }
}

/// What's dark of the cave in a cell, and of what goes on from it far down.
fn cave_in(seed: u32, (x, z): (i32, i32)) -> Vec<Dark> {
    let Some(cave) = caves::find(seed, x, z) else { return Vec::new() };
    let deep = depths::starting_in(seed, x, z);
    let mut chunks: BTreeMap<u32, Vec<Span>> = BTreeMap::new();
    for ((x, z), span) in cave.dark().chain(deep.iter().flat_map(|system| system.dark())) {
        let i = super::index(x.div_euclid(SIZE), z.div_euclid(SIZE)) as u32;
        chunks.entry(i).or_default().push(span);
    }
    chunks.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Good land for all, where these plants grow.
    fn fits_with(plants: [f32; GROW.len()]) -> Fits {
        let land = crate::made::world(1, 1).land.clone();
        let spot = Spot { height: generate::WATER_LEVEL as f32 + 5.0, wooded: 0.5, grassy: true, wet: false, plants };
        let spots = vec![spot; ((CHUNKS / EVERY) * (CHUNKS / EVERY)) as usize];
        let ways = Ways::all_land();
        fits(Survey { version: VERSION.into(), sample: Sample::of(&land), ways, spots, holes: Holes::default() }).1
    }

    #[test]
    fn food_far_away_is_its_plants_times_what_each_is_worth() {
        let fits = fits_with([18000.0, 12000.0, 6000.0, 1080.0, 900.0]);
        let kcal = |chunk: usize, food: Food| fits.at(chunk, false)[food as usize] * most(food as usize);
        let grown = [(Food::Grass, 18000.0), (Food::Twigs, 12000.0), (Food::Berries, 1080.0), (Food::Honey, 900.0)];
        for (food, has) in grown {
            assert!((kcal(7, food) / has - 1.0).abs() < 1e-3, "{food:?}");
        }
        assert!(kcal(7, Food::Bark) == 0.0, "there's no water");
    }

    #[test]
    fn caves_far_away_have_about_the_floor_and_ways_out_of_real_ones() {
        let mut sim = crate::Sim::new(1, 1);
        let cells = (0..400).map(|i| (i % 20 - 10, i / 20 - 10));
        let small = |cave: &Vec<Dark>| (2..5).contains(&cave.len());
        let caves: Vec<_> = cells.map(|cell| cave_in(1, cell)).filter(small).take(2).collect();
        let (mut told, mut real) = ([0, 0], [0, 0]);
        for (i, spans) in caves.into_iter().flatten() {
            let pos = torus::wrap_chunk(chunk(i as usize));
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                sim.world.prepare((pos.x + x) * SIZE, (pos.z + z) * SIZE);
            }
            let add = |all: &mut [u32; 2], holes: &[dark::Hole]| {
                all[0] += holes.iter().map(|hole| hole.floor).sum::<u32>();
                all[1] += holes.iter().filter(|hole| hole.mouth.is_some()).count() as u32;
            };
            add(&mut told, &dark::holes(1, pos, &dark::merged(spans)));
            add(&mut real, &sim.world.holes_now(pos));
        }
        assert!(told[0] > 100 && (0.8..1.25).contains(&(real[0] as f32 / told[0] as f32)), "{told:?} {real:?}");
        assert!(told[1] > 0 && real[1] > 0, "{told:?} {real:?}");
    }

    #[test]
    fn plants_on_small_islands_are_found_where_something_can_walk() {
        let wide = EVERY * SIZE;
        let mut squares = (0..3000).map(|i| glam::IVec2::new(i % 60 - 30, i / 60 - 25) * wide);
        let island = squares.find_map(|at| {
            let some = plants_seen(1, at, LOOKS).is_none().then(|| plants_seen(1, at, LOOKS_CLOSER)).flatten()?;
            (some[0] > 0.0).then_some((at, some))
        });
        let (at, plants) = island.expect("there's one");
        let mut ways = Ways::all_land();
        assert_eq!(plants_around(1, at, &ways), plants);
        for (x, z) in (-EVERY..EVERY).flat_map(|x| (-EVERY..EVERY).map(move |z| (x, z))) {
            ways.set(ChunkPos::of_block(at.x + x * SIZE, at.y + z * SIZE), false, true);
        }
        assert_eq!(plants_around(1, at, &ways), [0.0; GROW.len()]);
    }

    #[test]
    fn one_that_was_kept_is_only_right_for_the_same_land() {
        let land = crate::made::world(1, 1).land.clone();
        let (version, sample) = (VERSION.to_string(), Sample::of(&land));
        let survey = Survey { version, sample, ways: Ways::all_land(), spots: Vec::new(), holes: Holes::default() };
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
