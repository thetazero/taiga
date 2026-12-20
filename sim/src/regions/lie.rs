//! What the land is like for those that live on it: how well each food source grows in each chunk of the world.

use super::kinds::{FOOD, Food};
use super::{beside, chunk, pieces};
use crate::chunk::SIZE;
use crate::overview::{overview, share};
use crate::ways::{CHUNKS, Ways};
use crate::{Land, caves, generate};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;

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
    pub ways: Ways,
    /// From the corner of the world, not its middle, as `overview` has them.
    spots: Vec<Spot>,
    /// The chunk of each cave's mouth.
    caves: Vec<u32>,
    /// To know if land is still generated in the same way.
    sample: String,
}

impl Survey {
    /// `done` is told what was found out.
    pub fn of(land: &Land, mut done: impl FnMut(&str)) -> Self {
        let ways = Ways::guess(land);
        done("water");
        let n = (CHUNKS / EVERY) as usize;
        let look = |p: glam::IVec2| {
            let lie = generate::glimpse(land.seed, p.x, p.y);
            Spot { height: lie.height, wooded: lie.wooded, grassy: lie.top.is_grassy(), wet: lie.is_wet() }
        };
        let spots = overview((n, n), &AtomicBool::new(false), look).expect("nobody cancels it");
        done("ground");
        let caves = caves_in(land.seed);
        done("caves");
        Self { ways, spots, caves, sample: sample(land) }
    }

    /// The same, kept in a file among those that aren't needed for long, as it takes a while to find out.
    pub fn kept(land: &Land, done: impl FnMut(&str)) -> Self {
        let file = std::env::temp_dir().join(format!("taiga-survey-2-{}", land.seed));
        if let Some(survey) = std::fs::read(&file).ok().and_then(|bytes| Self::from_bytes(&bytes, land)) {
            return survey;
        }
        let survey = Self::of(land, done);
        // Otherwise it takes as long the next time. Another game may be reading it.
        let new = file.with_extension(std::process::id().to_string());
        if std::fs::write(&new, survey.to_bytes()).is_ok() {
            let _ = std::fs::rename(new, file);
        }
        survey
    }

    /// One that was kept, if it's still right.
    fn from_bytes(bytes: &[u8], land: &Land) -> Option<Self> {
        postcard::from_bytes(bytes).ok().filter(|survey: &Self| survey.sample == sample(land))
    }

    fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("it has nothing that can't be written")
    }
}

/// What a few places are like.
fn sample(land: &Land) -> String {
    let columns = (0..200).map(|i| {
        let [x, z] = [i * 7919, i * 6007].map(|v| (v % (CHUNKS * SIZE)) - CHUNKS * SIZE / 2);
        (land.seems_deep(x, z), generate::glimpse(land.seed, x, z))
    });
    let caves = (0..100).map(|i| caves::find(land.seed, i % 10 * 9 - 45, i / 10 * 9 - 45).map(|c| c.mouth));
    format!("{:?} {:?}", columns.collect::<Vec<_>>(), caves.collect::<Vec<_>>())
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

/// The chunk of each cave's mouth.
fn caves_in(seed: u32) -> Vec<u32> {
    const WIDE: i32 = caves::CELL / SIZE;
    let cells = CHUNKS / WIDE;
    let mouths = share(cells as usize, &AtomicBool::new(false), |z| {
        let mouth = |x: i32| caves::find(seed, x - cells / 2, z as i32 - cells / 2).map(|c| c.mouth);
        (0..cells).filter_map(mouth).collect::<Vec<_>>()
    });
    let chunk = |mouth: glam::IVec3| super::index(mouth.x.div_euclid(SIZE), mouth.z.div_euclid(SIZE)) as u32;
    mouths.expect("nobody cancels it").into_iter().flatten().map(chunk).collect()
}
