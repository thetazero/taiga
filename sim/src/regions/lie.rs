//! What the land is like for those that live on it: how much of each food source there can be in each chunk of the world.
//!
//! Of the food whose plants are really there on loaded land, that's the plants that world generation puts on such land, times
//! what each is worth: see `forage::borne_on_new_land` and `feeding::plant_kcal`. The rest isn't made of anything that one
//! could count, so how much of it there is where it's best is up to `FOODS`.

use super::kinds::{FOOD, Food};
use super::{beside, chunk, most, pieces};
use crate::chunk::{ChunkPos, SIZE};
use crate::feeding::plant_kcal;
use crate::forage::{Plant, borne_on_new_land};
use crate::hash::{HashMap, HashSet};
use crate::overview::{overview, share};
use crate::ways::{CHUNKS, Ways};
use crate::{Land, caves, depths, generate, lakes, torus};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

/// What this version of the game is.
const VERSION: &str = env!("TAIGA_VERSION");
/// Goes up when a survey that's right by its `Sample` is still not what a new one would be.
const FORMAT: u32 = 9;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;
/// In how many columns, each way, it's looked at which plants grow there.
const LOOKS: i32 = 4;
/// The same where all of those are in water, though something can walk there: it's a small island, or a bit of shore.
const LOOKS_CLOSER: i32 = 16;
/// Those plants, which are all that are seen but for those in caves.
const GROW: [Food; 4] = [Food::Grass, Food::Twigs, Food::Bark, Food::Berries];
/// How many gnats there can be in each chunk of a cave, of `most`: in a usual one, which has 4 or 5 chunks, that's all of it.
pub(super) const GNATS: f32 = 0.22;
/// How many places are looked at for a cave, to know if they're still the same. Tests can't wait for as many.
const CAVES: usize = if cfg!(test) { 10 } else { 100 };

/// What the ground is like somewhere.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Spot {
    height: f32,
    wooded: f32,
    grassy: bool,
    wet: bool,
    /// How much of each of `GROW` there is in a chunk of the land here, on average, in what it feeds.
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
    pub caves: Vec<Cave>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Cave {
    /// The chunks that it reaches, its mouth's first, and how much the fungi in each feed.
    reaches: Vec<(u32, f32)>,
    /// The chunks of the nests of cave spiders in it, if it goes on far down, and how many each is for.
    pub nests: Vec<(u32, u32)>,
}

impl Cave {
    pub fn mouth(&self) -> usize {
        self.reaches[0].0 as usize
    }
}

/// The chunks of each cave. One with a nest is only part of the cave that the nest is in, or its spiders would be in another.
pub(super) fn chunks_of(caves: &[Cave]) -> Vec<Vec<usize>> {
    let nests: HashSet<u32> = caves.iter().flat_map(|cave| &cave.nests).map(|nest| nest.0).collect();
    let its = |cave: &Cave| {
        let is_its = |i: &u32| !nests.contains(i) || cave.nests.iter().any(|nest| nest.0 == *i);
        cave.reaches.iter().map(|reach| reach.0).filter(is_its).map(|i| i as usize).collect()
    };
    caves.iter().map(its).collect()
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
            let plants = plants_around(land.seed, p, &ways);
            Spot { height: lie.height, wooded: lie.wooded, grassy: lie.top.is_grassy(), wet: lie.is_wet(), plants }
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
    let some = columns.filter_map(|(x, z)| borne_on_new_land(seed, middle.x + x, middle.y + z));
    let (mut all, mut count) = ([0.0; GROW.len()], 0.0);
    for column in some {
        all.iter_mut().zip(GROW).for_each(|(sum, food)| *sum += column[food as usize]);
        count += 1.0;
    }
    (count > 0.0).then(|| all.map(|sum| sum * (SIZE * SIZE) as f32 / count))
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
        (land.seems_deep(x, z), generate::glimpse(land.seed, x, z), borne_on_new_land(land.seed, x, z))
    });
    format!("{:?}", columns.collect::<Vec<_>>())
}

fn caves_of(land: &Land) -> String {
    let cave = |i: usize| caves::find(land.seed, i as i32 % 10 * 9 - 45, i as i32 / 10 * 9 - 45).map(|c| c.mouth);
    format!("{:?}", share(CAVES, &AtomicBool::new(false), cave).expect("nobody cancels it"))
}

/// How much of each of `FOODS` there can be in each chunk, of what there is where it's best. Of plants that are counted, there
/// can be more than that.
pub(super) fn fits(survey: &Survey) -> Vec<[f32; FOOD]> {
    let never = AtomicBool::new(false);
    let ways = &survey.ways;
    let n = (CHUNKS / EVERY) as usize;
    let all = (CHUNKS * CHUNKS) as usize;
    let mut joined = vec![false; all];
    let seas = pieces(ways, true, |_, _| true).into_iter().filter(|p| p.len() >= SEA);
    seas.flatten().for_each(|(i, _)| joined[i] = true);
    let mut caves: Vec<Option<f32>> = vec![None; all];
    for &(i, fungi) in survey.caves.iter().flat_map(|cave| &cave.reaches) {
        *caves[i as usize].get_or_insert_default() += fungi;
    }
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
        let of_most = |food: Food, feeds: f32| plant_kcal(feeds) / most(food as usize);
        let grown = |food: Food| {
            let feeds = GROW.iter().position(|grows| *grows == food).map_or(0.0, |i| lie.plants[i]);
            of_most(food, feeds)
        };
        Food::ALL.map(|food| match food {
            Food::Grass | Food::Twigs | Food::Berries => grown(food),
            // Only by water that beavers live in.
            Food::Bark => yes(fresh) * grown(food),
            Food::Fungi => of_most(food, caves[i].unwrap_or(0.0)),
            Food::SmallSeeds => bare * (1.0 - 0.6 * woods),
            Food::Buds | Food::Nuts | Food::Acorns | Food::Caterpillars => low * woods,
            Food::Honey => bare * (0.3 + 0.7 * woods),
            Food::Roots | Food::Worms => bare,
            Food::Flies => (0.5 * low + yes(fresh)).min(1.0),
            Food::ShorePlants => yes(fresh) * low,
            Food::Gnats => GNATS * yes(caves[i].is_some()),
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
    found: Mutex<Vec<Cave>>,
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
    fn finish(self) -> Vec<Cave> {
        let mut found = self.found.into_inner().unwrap();
        let others = self.cells.into_inner().unwrap().into_values().flatten().collect::<Vec<_>>();
        let others = share(others.len(), &AtomicBool::new(false), |i| cave_in(self.seed, others[i]));
        found.extend(others.expect("nobody cancels it").into_iter().flatten());
        // Always in the same order.
        found.sort_by_key(Cave::mouth);
        found
    }
}

/// The cave in a cell.
fn cave_in(seed: u32, (x, z): (i32, i32)) -> Option<Cave> {
    let cave = caves::find(seed, x, z)?;
    let chunk = |x: i32, z: i32| super::index(x.div_euclid(SIZE), z.div_euclid(SIZE)) as u32;
    let deep = depths::in_cave(seed, (x, z));
    // How many fungi grow in each.
    let mut fungi: BTreeMap<u32, f32> = BTreeMap::new();
    cave.fungi(seed).for_each(|((x, z), share)| *fungi.entry(chunk(x, z)).or_default() += share);
    if let Some(system) = &deep {
        system.hollows.keys().for_each(|&(x, z)| _ = fungi.entry(chunk(x, z)).or_default());
        let grown = system.all_floors(seed).into_iter().filter(|floor| floor.fungi);
        grown.for_each(|floor| *fungi.entry(chunk(floor.at.x, floor.at.z)).or_default() += 1.0);
    }
    let mouth = chunk(cave.mouth.x, cave.mouth.z);
    let first = (mouth, fungi.remove(&mouth).unwrap_or(0.0));
    let reaches = std::iter::once(first).chain(fungi).map(|(i, count)| (i, count * Plant::Fungi.feeds())).collect();
    let nests = deep.iter().flat_map(|system| &system.nests);
    Some(Cave { reaches, nests: nests.map(|nest| (chunk(nest.at.x, nest.at.z), nest.spiders)).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_chunk(i: u32, fungi: f32) -> Cave {
        Cave { reaches: vec![(i, fungi)], nests: Vec::new() }
    }

    /// Good land for all, where these plants grow.
    fn fits_with(plants: [f32; GROW.len()], fungi: f32) -> Vec<[f32; FOOD]> {
        let land = crate::made::world(1, 1).land.clone();
        let spot = Spot { height: generate::WATER_LEVEL as f32 + 5.0, wooded: 0.5, grassy: true, wet: false, plants };
        let spots = vec![spot; ((CHUNKS / EVERY) * (CHUNKS / EVERY)) as usize];
        let ways = Ways::all_land();
        fits(&Survey {
            version: VERSION.into(),
            sample: Sample::of(&land),
            ways,
            spots,
            caves: vec![one_chunk(7, fungi)],
        })
    }

    #[test]
    fn food_far_away_is_its_plants_times_what_each_is_worth() {
        let fits = fits_with([300.0, 200.0, 100.0, 18.0], 90.0);
        let kcal = |chunk: usize, food: Food| fits[chunk][food as usize] * most(food as usize);
        for (food, feeds) in [(Food::Grass, 300.0), (Food::Twigs, 200.0), (Food::Berries, 18.0), (Food::Fungi, 90.0)] {
            assert!((kcal(7, food) / plant_kcal(feeds) - 1.0).abs() < 1e-3, "{food:?}");
        }
        assert!(kcal(7, Food::Bark) == 0.0 && kcal(8, Food::Fungi) == 0.0, "there's no water, nor another cave");
    }

    #[test]
    fn a_chunk_with_a_nest_is_part_of_the_cave_that_its_in() {
        let deep = Cave { reaches: vec![(1, 0.0), (2, 0.0), (3, 0.0)], nests: vec![(3, 4)] };
        let over_it = Cave { reaches: vec![(3, 0.0), (2, 0.0)], nests: Vec::new() };
        assert_eq!(chunks_of(&[over_it, deep]), [vec![2], vec![1, 2, 3]]);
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
        let survey =
            Survey { version, sample, ways: Ways::all_land(), spots: Vec::new(), caves: vec![one_chunk(7, 1.0)] };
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
