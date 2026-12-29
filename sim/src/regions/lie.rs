//! What the land is like for those that live on it: how much of each food source there can be in each chunk of the world.
//!
//! Of the food whose plants are really there on loaded land, that's the plants that world generation puts on such land, times
//! what each is worth: see `forage::new_land` and `feeding`. Honey is what fits in the bees' nests that are likely there: see
//! `bees::honey_on_new_land`. The rest isn't made of anything that one
//! could count, so how much of it there is where it's best is up to `FOODS`. Some of that goes by how wooded a place is. Once
//! someone was there, that's by the trees that really stand there: see `reading`.

use super::caves::Holes;
use super::frost::tall_share;
use super::kinds::{FOOD, Food, Layer};
use super::real::all_likes;
use super::{SIDE, chunk, each_piece, index, most};
use crate::bees::honey_on_new_land;
use crate::chunk::{ChunkPos, SIZE};
use crate::dark::Hole;
use crate::forage::{borne_on_new_land, new_land};
use crate::hash::HashMap;
use crate::overview::{Progress, share};
use crate::ways::{Bits, CHUNKS, Ways};
use crate::{Land, caves, depths, generate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// What this version of the game is.
const VERSION: &str = env!("TAIGA_VERSION");
/// Goes up when a survey that's right by its `Sample` is still not what a new one would be.
const FORMAT: u32 = 14;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;
/// In how many columns, each way, it's looked at which plants grow there.
const LOOKS: i32 = 4;
/// The same where all of those are in water, though something can walk there: it's a small island, or a bit of shore.
const LOOKS_CLOSER: i32 = 16;
/// Those plants and the honey in bees' nests, which are all that's seen but for what's in caves.
const GROW: [Food; 6] = [Food::Grass, Food::Twigs, Food::Trees, Food::Berries, Food::Honey, Food::Cones];
const GRASS: usize = 0;
const HONEY: usize = 4;
const _: () = assert!(matches!((GROW[GRASS], GROW[HONEY]), (Food::Grass, Food::Honey)));

/// How much of setting up a new world is done once each of these is found, about, by how long they take.
const WATER_FOUND: f32 = 0.2;
const GROUND_FOUND: f32 = 0.8;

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
    /// How much of the grass is tall, by row of squares: see `frost`.
    tall: Vec<f32>,
}

impl Survey {
    /// `done` is told what was found out. It's `None` if it was cancelled.
    pub fn of(land: &Land, progress: &Progress, mut done: impl FnMut(&str)) -> Option<Self> {
        let ways = Ways::guess(land, (progress, WATER_FOUND))?;
        done("water");
        let holes = caves_in_world(land.seed());
        done("caves");
        let n = (CHUNKS / EVERY) as usize;
        let look = |p: glam::IVec2| {
            let lie = generate::glimpse(land.seed(), p.x, p.y);
            let plants = plants_around(land.seed(), p, &ways);
            Spot { height: lie.height, wooded: lie.wooded, grassy: lie.top.is_grassy(), wet: lie.is_wet(), plants }
        };
        let spots = progress.overview(GROUND_FOUND, (n, n), look)?;
        done("ground");
        let rows = (CHUNKS / SIDE) as usize;
        let tall = share(rows, &AtomicBool::new(false), |row| tall_share(land.seed(), row)).expect("nobody cancels it");
        Some(Self { version: VERSION.into(), sample: Sample::of(land), ways, spots, holes, tall })
    }

    /// The same, kept in a file, as it takes a while to find out.
    pub fn kept(land: &Land, file: &Path, progress: &Progress, done: impl FnMut(&str)) -> Option<Self> {
        let kept = std::fs::read(file).ok().and_then(|bytes| Self::from_bytes(&bytes, land));
        if let Some(survey) = kept.as_ref().filter(|survey| survey.version == VERSION) {
            return Some(survey.clone());
        }
        // One of another version that's still right is written again, so that it needn't be looked at as closely.
        let survey = kept.map(|kept| Self { version: VERSION.into(), ..kept });
        let survey = survey.or_else(|| Self::of(land, progress, done))?;
        // If it can't be, it takes as long the next time. Another game may be reading it.
        let new = file.with_extension(std::process::id().to_string());
        if std::fs::write(&new, survey.to_bytes()).is_ok() {
            let _ = std::fs::rename(new, file);
        }
        Some(survey)
    }

    /// One that was kept, if it's still right.
    fn from_bytes(bytes: &[u8], land: &Land) -> Option<Self> {
        let is_right = |survey: &Self| {
            let Sample { format, columns, caves } = &survey.sample;
            *format == FORMAT && *columns == columns_of(land) && *caves == caves_of(land)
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
    let cave = |i: i32| caves::guess(land.seed(), i % 10 * 9 - 45, i / 10 * 9 - 45).map(|c| (c.mouth, c.dark.len()));
    format!("{:?}", (0..100).map(cave).collect::<Vec<_>>())
}

/// How much of each of `FOODS` there can be in a chunk, of what there is where it's best. Of plants that are counted, there
/// can be more than that.
///
/// It's worked out from the `Spot`s each time, as a table of it for the whole world would take hundreds of megabytes.
#[derive(Clone)]
pub(super) struct Fits {
    /// What it's guessed to be, by chunk, whether that's by water, and how wooded it is, if that's known.
    guess: Arc<Guess>,
    /// How good a mountain meadow each chunk is, 0 to 1: see `pasture`.
    pub meadow: Arc<dyn Fn(usize) -> f32 + Send + Sync>,
    /// What's known better, of chunks whose ground was looked at: see `is_learned`.
    known: HashMap<usize, [f32; FOOD]>,
    /// Another number if any of that was guessed in another way, or if animals like it less or more.
    pub rules: u64,
    /// As `Survey` has it.
    pub tall: Vec<f32>,
}

type Guess = dyn Fn(usize, bool, Option<f32>) -> [f32; FOOD] + Send + Sync;

/// Whether how much there can be of a food is known where someone looked at the ground and the trees.
fn is_learned(food: Food) -> bool {
    food.is_seen() || food.is_by_woods()
}

pub(super) fn learned() -> impl Iterator<Item = usize> {
    Food::ALL.into_iter().filter(|food| is_learned(*food)).map(|food| food as usize)
}

/// Some chunks from all over the world: one in each column of them.
fn some_chunks() -> impl Iterator<Item = usize> {
    (0..CHUNKS as usize).map(|n| n * (CHUNKS as usize - 1))
}

/// See `Fits::rules`. It goes by what some chunks are like, and by the survey's sample.
fn rules(sample: &Sample, guess: &Guess) -> u64 {
    let mut all: Vec<u8> = [&sample.columns, &sample.caves].into_iter().flat_map(|text| text.bytes()).collect();
    for (i, by_water) in some_chunks().flat_map(|i| [(i, false), (i, true)]) {
        let fits = guess(i, by_water, None);
        let full = (0..FOOD).map(|food| fits[food] * most(food));
        all.extend(full.chain(all_likes(&fits)).flat_map(f32::to_le_bytes));
    }
    // FNV-1a, as that's the same in all versions of the game.
    all.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3))
}

impl Fits {
    #[cfg(test)]
    pub fn by(guess: impl Fn(usize) -> [f32; FOOD] + Send + Sync + 'static) -> Self {
        Self::guessed(move |i, _| guess(i))
    }

    #[cfg(test)]
    pub fn guessed(guess: impl Fn(usize, bool) -> [f32; FOOD] + Send + Sync + 'static) -> Self {
        let meadow = Arc::new(|_| 1.0);
        // It's as wooded as can be.
        let guess = move |i: usize, by_water: bool, woods: Option<f32>| {
            let mut fits = guess(i, by_water);
            let on_trees = Food::ALL.into_iter().filter(|food| food.is_by_woods() && *food != Food::SmallSeeds);
            on_trees.for_each(|food| fits[food as usize] *= woods.unwrap_or(1.0));
            fits
        };
        Self { guess: Arc::new(guess), meadow, known: HashMap::default(), rules: 0, tall: Vec::new() }
    }

    pub fn at(&self, i: usize, by_water: bool) -> [f32; FOOD] {
        let mut fits = (self.guess)(i, by_water, None);
        if let Some(known) = self.known.get(&i) {
            learned().for_each(|food| fits[food] = known[food]);
        }
        fits
    }

    /// Put in how much there can be in a chunk of what goes by the woods, where it's this wooded.
    pub fn go_by_woods(&self, i: usize, woods: f32, fits: &mut [f32; FOOD]) {
        let known = (self.guess)(i, false, Some(woods));
        for food in Food::ALL.into_iter().filter(|food| food.is_by_woods()) {
            fits[food as usize] = known[food as usize];
        }
    }

    /// Returns whether that's new.
    pub fn learn(&mut self, i: usize, fits: [f32; FOOD]) -> bool {
        let before = self.known.insert(i, fits);
        before.is_none_or(|before| learned().any(|food| before[food] != fits[food]))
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
    let Survey { ways, spots, holes, sample, tall, .. } = survey;
    let n = (CHUNKS / EVERY) as usize;
    let mut joined = Bits::all(false);
    let all = |_: usize, _: usize| true;
    each_piece(&ways, Layer::Water, all, |water| {
        if water.len() >= SEA {
            water.iter().for_each(|&(i, _)| joined.set(i, true));
        }
    });
    let spots: Arc<[Spot]> = spots.into();
    let spot_of = move |i: usize| {
        let pos = chunk(i);
        // That starts at the corner of the world, and this at its middle.
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        part(pos.z) * n + part(pos.x)
    };
    let all = spots.clone();
    let meadow = move |i: usize| {
        let lie = &all[spot_of(i)];
        pasture(lie.height - generate::WATER_LEVEL as f32, lie.plants[GRASS] / most(Food::Grass as usize))
    };
    let guess = move |i: usize, by_water: bool, woods: Option<f32>| {
        let lie = &spots[spot_of(i)];
        let salty = joined.get(i) && lie.wet;
        let fresh = by_water && !salty;
        let yes = |is: bool| if is { 1.0 } else { 0.0 };
        // There's hardly anything high up.
        let low = 1.0 - ((lie.height - generate::WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
        let bare = low * if lie.grassy { 1.0 } else { 0.25 };
        let woods = woods.unwrap_or(lie.wooded.clamp(0.0, 1.0));
        let of_most = |food: Food, kcal: f32| kcal / most(food as usize);
        let grown = |food: Food| {
            let kcal = GROW.iter().position(|grows| *grows == food).map_or(0.0, |i| lie.plants[i]);
            of_most(food, kcal)
        };
        Food::ALL.map(|food| match food {
            Food::Grass | Food::Twigs | Food::Berries | Food::Honey | Food::Cones => grown(food),
            // Only by water that beavers live in.
            Food::Trees => yes(fresh) * grown(food),
            Food::SmallSeeds => bare * (1.0 - 0.6 * woods.min(1.0)),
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
    (ways, Fits { guess: Arc::new(guess), meadow: Arc::new(meadow), known: HashMap::default(), rules, tall }, holes)
}

/// How good the pasture is so far over the water, 0 to 1, where there's so much grass, moss and lichen, of the most that
/// there can be. It starts where the trees end. Up to bare rock less and less grows.
fn pasture(up: f32, grown: f32) -> f32 {
    ((up - 50.0) / 15.0).clamp(0.0, 1.0) * (grown / MEADOW).min(1.0)
}

/// How much grows on the best mountain meadows, of the most that there can be anywhere.
const MEADOW: f32 = 0.4;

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

/// How high up what goes on far down from a cave is said to be: as most of it is.
const DEEP: [i16; 2] = [10, 30];

/// About what's dark in the whole world. It's only guessed, so it takes a moment: once someone gets near, what's really there
/// replaces it, see `Regions::set_holes`.
fn caves_in_world(seed: u32) -> Holes {
    let around = CHUNKS * SIZE / caves::CELL;
    let row = |z: usize| {
        let cells = (0..around).map(|x| (x - around / 2, z as i32 - around / 2));
        cells.flat_map(|cell| cave_in(seed, cell)).collect::<Vec<_>>()
    };
    let rows = share(around as usize, &AtomicBool::new(false), row).expect("nobody cancels it");
    let mut chunks: BTreeMap<u32, Vec<Hole>> = BTreeMap::new();
    rows.into_iter().flatten().for_each(|(i, here)| chunks.entry(i).or_default().extend(here));
    let mut holes = Holes::default();
    chunks.into_iter().for_each(|(i, here)| holes.set(chunk(i as usize), &here));
    holes
}

/// The dark holes of the cave in a cell, by the `index` of their chunk, and those of what goes on from it far down.
pub(super) fn cave_in(seed: u32, cell: (i32, i32)) -> Vec<(u32, Vec<Hole>)> {
    let Some(cave) = caves::guess(seed, cell.0, cell.1) else { return Vec::new() };
    let mut chunks: BTreeMap<u32, Hole> = BTreeMap::new();
    for &(corner, dark) in &cave.dark {
        let pos = ChunkPos::of_block(corner.x, corner.y);
        chunks.entry(index(pos.x, pos.z) as u32).or_default().add(seed, corner, dark);
    }
    let mut all: Vec<_> = chunks.into_iter().map(|(i, hole)| (i, vec![hole])).collect();
    if let Some((chunks, floor)) = depths::guess(seed, cell, &cave) {
        all.iter_mut().flat_map(|(_, holes)| holes).for_each(|hole| hole.go_on(DEEP));
        all.extend(chunks.iter().map(|pos| (index(pos.x, pos.z) as u32, vec![Hole::guessed(floor, DEEP)])));
    }
    all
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
        fits(Survey {
            version: VERSION.into(),
            sample: Sample::of(&land),
            ways,
            spots,
            holes: Holes::default(),
            tall: Vec::new(),
        })
        .1
    }

    #[test]
    fn pasture_is_only_high_up_where_something_grows() {
        assert_eq!([0.0, 45.0, 90.0].map(|up| pasture(up, MEADOW)), [0.0, 0.0, 1.0]);
        assert_eq!([0.0, MEADOW / 4.0, 1.0].map(|grown| pasture(90.0, grown)), [0.0, 0.25, 1.0]);
    }

    #[test]
    fn food_far_away_is_its_plants_times_what_each_is_worth() {
        let fits = fits_with([18000.0, 12000.0, 6000.0, 1080.0, 900.0, 700.0]);
        let kcal = |chunk: usize, food: Food| fits.at(chunk, false)[food as usize] * most(food as usize);
        let grown = [
            (Food::Grass, 18000.0),
            (Food::Twigs, 12000.0),
            (Food::Berries, 1080.0),
            (Food::Honey, 900.0),
            (Food::Cones, 700.0),
        ];
        for (food, has) in grown {
            assert!((kcal(7, food) / has - 1.0).abs() < 1e-3, "{food:?}");
        }
        assert!(kcal(7, Food::Trees) == 0.0, "there's no water");
    }

    #[test]
    fn what_lives_on_trees_goes_by_those_that_stand_there_once_someone_looked() {
        let mut fits = fits_with([0.0; GROW.len()]);
        let guess = fits.at(7, false);
        let mut with = |woods: f32| {
            let mut now = guess;
            fits.go_by_woods(7, woods, &mut now);
            fits.learn(7, now);
            fits.at(7, false)
        };
        assert_eq!(with(0.5), guess, "it's as wooded as it seemed");
        let (felled, planted) = (with(0.0), with(1.0));
        for food in [Food::Buds, Food::Nuts, Food::Acorns, Food::Caterpillars].map(|food| food as usize) {
            assert!(felled[food] == 0.0 && (planted[food] / guess[food] - 2.0).abs() < 1e-3);
        }
        let seeds = Food::SmallSeeds as usize;
        assert!(felled[seeds] > guess[seeds] && guess[seeds] > planted[seeds], "more in clearings");
    }

    #[test]
    fn caves_far_away_are_where_real_ones_are_and_about_as_big() {
        let cells = || (0..100).map(|i| (i % 10 - 5, i / 10 - 5));
        let of = |cell: (i32, i32)| (caves::guess(1, cell.0, cell.1), caves::find(1, cell.0, cell.1));
        let (mut floor, mut mouths, mut both) = ([0, 0], [0, 0], 0);
        for (told, real) in cells().map(of) {
            let told = told.map(|cave| (cave.mouth, cave.dark.len() * (caves::GUESSED * caves::GUESSED) as usize));
            let real = real.map(|cave| (cave.mouth, cave.hollows.values().filter(|h| h.dark).count()));
            for (i, cave) in [told, real].into_iter().enumerate() {
                floor[i] += cave.map_or(0, |cave| cave.1);
                mouths[i] += usize::from(cave.is_some());
            }
            both += usize::from(told.zip(real).is_some_and(|(a, b)| (a.0 - b.0).with_y(0) == glam::IVec3::ZERO));
        }
        assert!(both > 5 && mouths.iter().all(|count| both * 10 >= count * 8), "{both} of {mouths:?}");
        assert!((0.75..1.33).contains(&(floor[0] as f32 / floor[1] as f32)), "{floor:?}");
    }

    #[test]
    fn caves_of_the_whole_world_are_joined_and_have_ways_out() {
        let holes = caves_in_world(1);
        let all = holes.all();
        let caves = holes.joined(all);
        let floor = |cave: &Vec<(usize, u8)>| cave.iter().map(|s| holes.of(s.0)[usize::from(s.1)].floor).sum::<u32>();
        let has_door = |cave: &&Vec<(usize, u8)>| cave.iter().any(|s| holes.of(s.0)[usize::from(s.1)].mouth.is_some());
        let (out, deep) = (caves.iter().filter(has_door).count(), caves.iter().filter(|c| floor(c) > 5000).count());
        assert!((5000..10_000).contains(&caves.len()), "{}", caves.len());
        assert!(out * 100 >= caves.len() * 99, "{out} of {}", caves.len());
        assert!((50..300).contains(&deep), "{deep}");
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
        let survey = Survey {
            version,
            sample,
            ways: Ways::all_land(),
            spots: Vec::new(),
            holes: Holes::default(),
            tall: Vec::new(),
        };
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
