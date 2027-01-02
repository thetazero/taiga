//! The first world gen, which is frozen: the land it makes never changes, as worlds go on being made with it while `v2` is
//! worked on. These are all of its functions that say what's at a place, from the seed.
//!
//! Its code is in the rest of this crate. What `v2` is to do differently goes in a copy there, not here.

pub use crate::areas::at as area;
pub use crate::caves::{guess as guess_cave, near as caves};
pub use crate::chunks::generate;
pub use crate::depths::{guess as guess_depths, near as depths};
pub use crate::flowers::{flower, share as flower_share};
pub use crate::generate::{
    berries, clover, glimpse, ground, is_deep_lake, is_wet, level, lie_for_plants, plant, reed_share, rough_height,
    sedge_share, shrub_share, tree, under_bridge,
};
pub use crate::geothermal::strength as geothermal;
pub use crate::grass::{density as grass_density, sow};
pub use crate::lairs::pick as pick_lairs;
pub use crate::rivers::{all_deep, all_springs, places, runs_near};

use taiga_matter::Block;

/// The y and the block of the top of the ground in a column.
pub fn top(seed: u32, x: i32, z: i32) -> (i32, Block) {
    let (y, block) = crate::generate::top(seed, x, z);
    (y, crate::rock::instead(seed, (x, y, z), block))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caves::CELL;
    use crate::generate::TREE_CELL;
    use crate::lairs::{Lair, pick_along};
    use crate::overview::share;
    use glam::IVec3;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use taiga_matter::chunk::{Chunk, ChunkPos, all_columns};
    use taiga_matter::torus::{AROUND, laps, wrap_cell};

    /// What to do if one of these fails.
    const FROZEN: &str =
        "this is other land than v1 made, and v1 is frozen: change a copy of it in v2 instead, see v2.rs";

    /// Chunks that together have about all in them that there is in land: each kind of ground, rock, ore, tree and plant, and
    /// a hot spring, a lair, the middle of a crater, a hall deep down and a giant tree.
    const PLACES: [(i32, i32); 40] = [
        (14666, 2666),
        (-5334, 6666),
        (-16000, -14667),
        (-2667, -2667),
        (-14667, 8000),
        (-4000, 5333),
        (5333, 1333),
        (13333, -10667),
        (9333, -16000),
        (-13334, -2667),
        (4000, -13334),
        (-12000, -16000),
        (-1334, -13334),
        (1333, 6666),
        (0, -5334),
        (-1334, -16000),
        (6666, -4000),
        (10666, -5334),
        (9333, -12000),
        (0, 1333),
        (-4000, 2666),
        (0, 4000),
        (10666, -1334),
        (14666, -10667),
        (-6667, -9334),
        (5333, -1334),
        (-14667, -13334),
        (4000, -14667),
        (-5334, -2667),
        (10666, -16000),
        (0, 0),
        (-2667, 8000),
        (8000, -8000),
        (-4000, -16000),
        (0, -4000),
        (-870, 848),
        (-12764, -6284),
        (1568, 4551),
        (-579, -1981),
        (-1483, 861),
    ];

    /// A number that's another one if anything in this is. It's FNV-1a, as what `std` has may change.
    fn fingerprint<'a>(all: impl IntoIterator<Item = &'a str>) -> u64 {
        let bytes = all.into_iter().flat_map(str::bytes);
        bytes.fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
    }

    /// All that's in a chunk, by the names of its blocks, as their numbers change whenever there's a new one.
    fn told(chunk: &Chunk) -> String {
        let mut told = String::new();
        for (x, z) in all_columns() {
            told += &format!("{x} {z} {}", chunk.level(x, z));
            let mut last = None;
            for (y, block) in chunk.column(x, z).iter().enumerate().filter(|(_, b)| last.replace(**b) != Some(**b)) {
                told += &format!(" {y} {}", block.name());
            }
        }
        told
    }

    #[test]
    fn its_chunks_never_change() {
        let trees = |x: i32, z: i32| {
            let laps = laps(x * TREE_CELL, z * TREE_CELL);
            tree(1, wrap_cell(x, TREE_CELL), wrap_cell(z, TREE_CELL)).map(|t| t.moved(laps)).into_iter().collect()
        };
        // Picking them all takes seconds.
        let lairs = Arc::new(vec![Lair { at: IVec3::new(-12_764, 182, -6_284), age: 300.0 }]);
        let chunks = share(PLACES.len(), &AtomicBool::new(false), |i| {
            let pos = ChunkPos::of_block(PLACES[i].0, PLACES[i].1);
            let mut chunk = generate(1, pos, &trees, &|| lairs.clone());
            sow(1, pos, &mut chunk);
            told(&chunk)
        });
        let chunks = chunks.expect("nobody cancels it");
        assert_eq!(fingerprint(chunks.iter().map(String::as_str)), 11_553_895_090_690_825_822, "{FROZEN}");
    }

    /// What's told of places without making them, all over the world, and also with another seed.
    #[test]
    fn what_it_tells_of_land_never_changes() {
        let at = |i: i32, by: i32| (i * by).rem_euclid(AROUND) - AROUND / 2;
        let columns = share(1000, &AtomicBool::new(false), |i| {
            let (seed, x, z) = (1 + 6 * (i as u32 / 10 % 2), at(i as i32, 7919), at(i as i32, 6007));
            let (top, seen, lie) = (top(seed, x, z), glimpse(seed, x, z), lie_for_plants(seed, x, z));
            let ground = top.1;
            // Of 1000, as not every computer works out the last digits alike.
            let shares = [
                seen.height,
                seen.wooded,
                lie.trees,
                lie.living,
                lie.barked,
                lie.cones,
                berries(seed, x, z, ground),
                clover(seed, x, z, ground),
                sedge_share(seed, x, z, ground, true),
                reed_share(seed, x, z, (ground, top.0), 1),
                shrub_share(seed, x, z, ground, false),
                grass_density(seed, x, z),
                flower_share(seed, x, z),
                geothermal(seed, x, z),
            ];
            let shares = shares.map(|share| (share * 1000.0).round() as i32);
            let cell = (x / CELL, z / CELL);
            // These take the longest.
            let cave = (i % 10 == 0).then(|| guess_cave(seed, cell.0, cell.1)).flatten();
            let deep = cave.as_ref().and_then(|cave| guess_depths(seed, cell, cave));
            let wet = (level(seed, x, z), is_wet(seed, x, z), is_deep_lake(seed, x, z, 2));
            let names = [ground, seen.top, lie.ground.0].map(|b| b.name());
            format!(
                "{x} {z} {} {} {names:?} {wet:?} {shares:?} {:?} {:?} {deep:?} {:?}",
                top.0,
                super::ground(seed, x, z),
                lie.ground.1,
                cave.map(|cave| (cave.mouth, cave.dark.len())),
                flower(seed, 1, x, z).map(|b| b.name()),
            )
        });
        let mut told = columns.expect("nobody cancels it");
        told.extend(pick_along(1, -9_600..-8_000).iter().map(|lair| format!("{} {:.1}", lair.at, lair.age)));
        assert_eq!(fingerprint(told.iter().map(String::as_str)), 13_059_244_843_319_068_103, "{FROZEN}");
    }
}
