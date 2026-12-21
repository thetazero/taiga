//! Land as it was generated, which the game doesn't keep: a chunk is generated once, and then it's what it is. See
//! `chunk_manager::generator`.
//!
//! There are two uses for it. Saves from before that had it, and only how chunks differed: that's put together once, when
//! they're loaded. And `house` finds what players built by it, to move that to another world.

use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::hash::HashMap;
use crate::land::{Reader, pack, unpack};
use crate::torus::wrap_chunk;
use crate::{Block, Land, chunk_manager};
use glam::IVec3;
use std::collections::BTreeSet;

/// What a file of land started with, before the seed, when that had its own.
const VERSION: &[u8] = b"taiga land 1\n";

pub struct Originals {
    pub seed: u32,
    /// Blocks that are no longer in the game, in land that was parsed. They're dirt now.
    pub unknown: BTreeSet<String>,
    /// Those that are known, packed. The rest are taken to be as they'd be generated now.
    chunks: HashMap<ChunkPos, Vec<u8>>,
}

impl Originals {
    /// None are known.
    pub fn new(seed: u32) -> Self {
        Self { seed, unknown: BTreeSet::new(), chunks: HashMap::default() }
    }

    /// Land as an older version of the game generated it, from a file that `tools/old-land.sh` wrote.
    ///
    /// The first line is the seed. Then for each chunk, there's a line with its position and one for each of its
    /// columns, as runs of the same block from the bottom up: `45*stone,3*dirt,1*grass`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let seed = lines.next()?.strip_prefix("land ")?.parse().ok()?;
        let mut land = Self::new(seed);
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
            let pos = ChunkPos::new(x.parse().ok()?, z.parse().ok()?);
            land.chunks.insert(wrap_chunk(pos), pack(&chunk));
        }
        Some(land)
    }

    /// Those in a save, as `pack` packed them, with the ways into caves.
    pub(crate) fn saved(seed: u32, chunks: impl IntoIterator<Item = (ChunkPos, Vec<u8>)>) -> Self {
        // Those of older worlds may be anywhere.
        let chunks = chunks.into_iter().map(|(pos, packed)| (wrap_chunk(pos), packed)).collect();
        Self { chunks, ..Self::new(seed) }
    }

    /// Land from a file of its own, as it was saved before.
    pub fn load_old(file: &[u8]) -> Result<Self, String> {
        let mut read = Reader(file.strip_prefix(VERSION).ok_or("it isn't land of this version")?);
        let seed = read.u32().ok_or("it has no seed")?;
        let mut chunks = Vec::new();
        loop {
            // What's cut short at the end is from a save that wasn't finished.
            let mut header = || Some((read.i32()?, read.i32()?, read.u32()?));
            let Some((x, z, len)) = header() else { break };
            let Some(packed) = read.bytes(len as usize) else { break };
            chunks.push((ChunkPos::new(x, z), packed.to_vec()));
        }
        Ok(Self::saved(seed, chunks))
    }

    pub(crate) fn places(&self) -> impl Iterator<Item = ChunkPos> {
        self.chunks.keys().copied()
    }

    /// One that's known, and the ways into caves in it.
    pub(crate) fn known(&self, pos: ChunkPos) -> Option<(Chunk, Vec<Vec<IVec3>>)> {
        let packed = self.chunks.get(&wrap_chunk(pos))?;
        let mut chunk = unpack(packed)?;
        chunk.find_lakes();
        Some((chunk, Reader(packed).dens()?))
    }

    /// One that's known, or else as it'd be generated now, to find what was built there.
    pub(crate) fn before_building(&self, land: &Land, pos: ChunkPos) -> Chunk {
        let known = self.known(pos).map(|(chunk, _)| chunk);
        known.unwrap_or_else(|| chunk_manager::generate_again_to_move_a_house(land, pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk_manager::generated_for_a_test;

    #[test]
    fn land_from_older_versions_loads() {
        // From a version that made other land.
        let column = "30*stone,30*clay\n";
        let odd = format!("land 1\nchunk 0 0\n{}", column.repeat((SIZE * SIZE) as usize));
        let land = Originals::parse(&odd).unwrap();
        let (here, there) = (ChunkPos::new(0, 0), ChunkPos::new(5, -3));
        assert_eq!(land.known(here).unwrap().0.top(3, 4), 59);
        assert!(land.known(there).is_none());

        // As it was before worlds had one file. One that was cut short loses only what was being added.
        let new = generated_for_a_test(1, there);
        let mut file = [VERSION, &1u32.to_le_bytes()].concat();
        for (pos, packed) in [(here, land.chunks[&here].clone()), (there, pack(&new))] {
            file.extend([pos.x as u32, pos.z as u32, packed.len() as u32].into_iter().flat_map(u32::to_le_bytes));
            file.extend(packed);
        }
        let old = Originals::load_old(&file).unwrap();
        assert!(old.known(there).unwrap().0.runs() == new.runs());
        let short = Originals::load_old(&file[..file.len() - 9]).unwrap();
        assert!(short.known(here).is_some() && short.known(there).is_none());
    }
}
