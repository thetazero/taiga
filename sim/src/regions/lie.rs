//! What the land is like for those that live on it: how well each food source grows in each chunk of the world.

use super::kinds::{FOOD, Food};
use super::{beside, chunk, pieces};
use crate::chunk::SIZE;
use crate::overview::{overview, share};
use crate::ways::{CHUNKS, Ways};
use crate::{Land, caves, generate};
use std::sync::atomic::AtomicBool;

/// How big water is that's salty, in chunks, but for the rivers that flow into it.
const SEA: usize = 5000;
/// Only one in so many chunks is looked at, each way.
const EVERY: i32 = 4;

/// How well each of `FOODS` grows in each chunk, 0 to 1.
pub(super) fn fits(land: &Land, ways: &Ways) -> Vec<[f32; FOOD]> {
    let never = AtomicBool::new(false);
    let n = (CHUNKS / EVERY) as usize;
    let look = |p: glam::IVec2| generate::glimpse(land.seed, p.x, p.y);
    let lies = overview((n, n), &never, look).expect("nobody cancels it");
    let all = (CHUNKS * CHUNKS) as usize;
    let mut joined = vec![false; all];
    let seas = pieces(ways, true, |_, _| true).into_iter().filter(|p| p.len() >= SEA);
    seas.flatten().for_each(|i| joined[i] = true);
    let caves = caves_in(land.seed);
    let fits = |i: usize| {
        let pos = chunk(i);
        // That starts at the corner of the world, and this at its middle.
        let part = |v: i32| ((v / EVERY) as usize + n / 2) % n;
        let lie = &lies[part(pos.z) * n + part(pos.x)];
        let salty = joined[i] && lie.is_wet();
        let wet = beside(i).into_iter().chain([i]).any(|i| ways.can_swim(chunk(i)));
        let fresh = wet && !salty;
        let yes = |is: bool| if is { 1.0 } else { 0.0 };
        // There's hardly anything high up.
        let low = 1.0 - ((lie.height - generate::WATER_LEVEL as f32 - 60.0) / 60.0).clamp(0.0, 0.95);
        let bare = low * if lie.top.is_grassy() { 1.0 } else { 0.25 };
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
            Food::SeaLife => yes(salty),
        })
    };
    let rows = share(CHUNKS as usize, &never, |z| {
        (0..CHUNKS as usize).map(|x| fits(z * CHUNKS as usize + x)).collect::<Vec<_>>()
    });
    rows.expect("nobody cancels it").concat()
}

/// How many caves have their mouth in each chunk.
fn caves_in(seed: u32) -> Vec<f32> {
    const WIDE: i32 = caves::CELL / SIZE;
    let cells = CHUNKS / WIDE;
    let mouths = share(cells as usize, &AtomicBool::new(false), |z| {
        let mouth = |x: i32| caves::find(seed, x - cells / 2, z as i32 - cells / 2).map(|c| c.mouth);
        (0..cells).filter_map(mouth).collect::<Vec<_>>()
    });
    let mut caves = vec![0.0; (CHUNKS * CHUNKS) as usize];
    for mouth in mouths.expect("nobody cancels it").concat() {
        caves[super::index(mouth.x.div_euclid(SIZE), mouth.z.div_euclid(SIZE))] += 1.0;
    }
    caves
}
