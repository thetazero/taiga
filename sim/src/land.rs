//! Land as an older version of the game generated it, from a file that `tools/old-land.sh` wrote.

use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::hash::HashMap;
use crate::{Block, generate};
use std::collections::BTreeSet;

pub struct Land {
    pub seed: u32,
    chunks: HashMap<ChunkPos, Chunk>,
    /// Blocks that are no longer in the game. They're dirt now.
    pub unknown: BTreeSet<String>,
}

impl Land {
    /// The first line is the seed. Then for each chunk, there's a line with its position and one for each of its
    /// columns, as runs of the same block from the bottom up: `45*stone,3*dirt,1*grass`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let seed = lines.next()?.strip_prefix("land ")?.parse().ok()?;
        let mut land = Self { seed, chunks: HashMap::default(), unknown: BTreeSet::new() };
        while let Some(line) = lines.next() {
            let (x, z) = line.strip_prefix("chunk ")?.split_once(' ')?;
            let mut chunk = Chunk::default();
            for i in 0..SIZE * SIZE {
                let mut y = 0;
                for run in lines.next()?.split(',') {
                    let (count, name) = run.split_once('*')?;
                    let block = Block::named(name).unwrap_or_else(|| {
                        land.unknown.insert(name.into());
                        Block::Dirt
                    });
                    for _ in 0..count.parse::<u16>().ok()? {
                        chunk.set(i / SIZE, y, i % SIZE, block);
                        y += 1;
                    }
                }
            }
            land.chunks.insert(ChunkPos::new(x.parse().ok()?, z.parse().ok()?), chunk);
        }
        Some(land)
    }
}

/// A chunk of that land, or if it has none there, as it's generated now.
pub(crate) fn generate_on(land: Option<&Land>, seed: u32, pos: ChunkPos) -> Chunk {
    let mut chunk = land.and_then(|l| l.chunks.get(&pos)).cloned().unwrap_or_else(|| generate::generate(seed, pos));
    chunk.find_lakes();
    chunk
}
