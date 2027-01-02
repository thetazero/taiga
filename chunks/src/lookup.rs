//! Looks up blocks that are near each other.

use crate::chunk::{Chunk, ChunkPos};
use crate::{Block, chunk_manager::ChunkManager};
use glam::IVec3;
use std::cell::Cell;

/// Looks up blocks like `ChunkManager::at`. It's quicker for many that are near each other, as it goes by the last one's chunk.
pub struct Lookup<'a> {
    chunks: &'a ChunkManager,
    /// Nothing's there if it isn't loaded.
    last: Cell<Option<(ChunkPos, Option<&'a Chunk>)>>,
}

impl<'a> Lookup<'a> {
    pub fn new(chunks: &'a ChunkManager) -> Self {
        Self { chunks, last: Cell::default() }
    }

    #[inline]
    pub fn at(&self, p: IVec3) -> Option<Block> {
        let pos = ChunkPos::of_block(p.x, p.z);
        let chunk = match self.last.get() {
            Some((last, chunk)) if last == pos => chunk,
            _ => {
                let chunk = self.chunks.get(&pos).map(|c| &**c);
                self.last.set(Some((pos, chunk)));
                chunk
            }
        };
        chunk.map(|chunk| chunk.at(p))
    }
}
