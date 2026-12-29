//! Makes the land of a chunk, from the seed and where it is. Only `ChunkManager` can call it, and does once for each.

use super::Stored;
use crate::chunk::{ChunkPos, SIZE};
use crate::land::Made;
use crate::torus::wrap_chunk;
use crate::{Land, grass};
use std::sync::Arc;
use taiga_worldgen::chunks::generate;

/// A chunk that there isn't yet. It's packed if it's not to be loaded.
pub(super) fn make(land: &Land, pos: ChunkPos, packs: bool) -> Made {
    let pos = wrap_chunk(pos);
    let trees = |x: i32, z: i32| land.trees_in_cell(x, z);
    let mut chunk =
        land.terrain.made_up(pos, &trees).unwrap_or_else(|| generate(land.seed(), pos, &trees, &|| land.lairs()));
    chunk.find_lakes();
    let caves = land.terrain.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
    let here = caves.iter().filter(|c| ChunkPos::of_block(c.mouth.x, c.mouth.z) == pos);
    let rivers = land.planned_rivers(pos, &chunk);
    let mut sown = chunk.copy();
    grass::sow(land.seed(), pos, &mut sown);
    let sown = if packs { Stored::packed(&sown) } else { Stored::Whole(Arc::new(sown)) };
    Made::new(pos, chunk, sown, here.filter_map(|c| c.den()).collect(), rivers)
}
