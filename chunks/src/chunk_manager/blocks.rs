//! The blocks of chunks: what's where, changing one, and the list of what changed. What a change sets off, like water that
//! flows or what falls, isn't known here.

use super::ChunkManager;
use crate::Block;
use crate::changes::{Change, LogReader};
use crate::chunk::{ChunkPos, SIZE, in_chunk};
use crate::generate::WATER_LEVEL;
use crate::lookup::Lookup;
use glam::IVec3;

/// How much ground there is around some, at least, of a square this far out: else it's a wall, or a spire.
const WIDE: usize = 15;
const WIDE_REACH: i32 = 3;

impl ChunkManager {
    /// The block at a position; `None` where the world isn't loaded.
    #[inline]
    pub fn at(&self, p: IVec3) -> Option<Block> {
        Some(self.get(&ChunkPos::of_block(p.x, p.z))?.at(p))
    }

    /// The same, if there's a chunk, loaded or not.
    pub fn known_block(&self, p: IVec3) -> Option<Block> {
        self.at(p).or_else(|| Some(self.blocks(&ChunkPos::of_block(p.x, p.z))?.at(p)))
    }

    /// Change a block and nothing else, if its chunk is in memory, loaded or not. Returns what it was.
    pub fn set(&mut self, p: IVec3, block: Block) -> Option<Block> {
        let pos = ChunkPos::of_block(p.x, p.z);
        let chunk = self.edit(&pos)?;
        let (x, z) = in_chunk(p.x, p.z);
        let was = chunk.get(x, p.y, z);
        chunk.set(x, p.y, z, block);
        self.note_change(pos, was, block);
        Some(was)
    }

    /// The highest y that water ever had in a column, or water close by, as `Chunk::level`.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.get(&ChunkPos::of_block(x, z)).map_or(WATER_LEVEL, |c| c.level(x, z))
    }

    /// The y of the highest solid block in a column, as `Chunk::top`, if it's loaded.
    pub fn top(&self, x: i32, z: i32) -> Option<i32> {
        Some(self.get(&ChunkPos::of_block(x, z))?.top(x, z))
    }

    /// Whether this is part of the ground, rather than of a wall or a roof: there's more of it below and around.
    pub fn is_ground(&self, p: IVec3) -> bool {
        let blocks = Lookup::new(self);
        let ground = |p: IVec3| blocks.at(p).is_none_or(Block::is_ground);
        let deep = || (1..=2).all(|y| blocks.at(p - IVec3::Y * y).is_none_or(Block::is_solid));
        let range = || -WIDE_REACH..=WIDE_REACH;
        let around = || range().flat_map(|x| range().map(move |z| IVec3::new(x, 0, z)));
        let wide = || around().filter(|d| ground(p + *d)).take(WIDE).count() == WIDE;
        blocks.at(p).is_some_and(Block::is_ground) && deep() && wide()
    }

    /// The y of the highest ground in a column, if it's loaded.
    pub fn ground(&self, x: i32, z: i32) -> Option<i32> {
        let column = self.get(&ChunkPos::of_block(x, z))?.under_sky(x, z);
        (0..column.len() as i32).rev().find(|&y| column[y as usize].is_ground() && self.is_ground(IVec3::new(x, y, z)))
    }

    /// Whether that's in a cell or anywhere above it.
    pub fn has_ground_from(&self, p: IVec3) -> bool {
        let Some(chunk) = self.get(&ChunkPos::of_block(p.x, p.z)) else { return false };
        let column = chunk.under_sky(p.x, p.z);
        (p.y.max(0)..column.len() as i32).any(|y| column[y as usize].is_ground() && self.is_ground(p.with_y(y)))
    }

    /// Whether there's nothing above a cell.
    pub fn sees_sky(&self, p: IVec3) -> bool {
        let Some(chunk) = self.get(&ChunkPos::of_block(p.x, p.z)) else { return true };
        // It's asked for each animal in every frame, so only what's stored is looked at.
        let column = chunk.under_sky(p.x.rem_euclid(SIZE), p.z.rem_euclid(SIZE));
        let above = column.get((p.y + 1).max(0) as usize..).unwrap_or_default();
        !above.iter().any(|b| b.is_solid() || b.is_open_door())
    }

    /// Whether something over a cell keeps rain out of it.
    pub fn is_covered(&self, p: IVec3) -> bool {
        self.get(&ChunkPos::of_block(p.x, p.z)).is_some_and(|chunk| chunk.rained_on(p.x, p.z) > p.y)
    }

    /// Everywhere that a loaded block was changed, oldest first. What all have seen who read it is let go of when the next
    /// tick starts: see `trim_log`.
    pub fn log(&self) -> &[Change] {
        self.log.all()
    }

    /// What's new in the log since they last asked, from the first time on.
    pub fn changes_for(&self, reader: &mut LogReader) -> &[Change] {
        self.log.read(reader)
    }

    pub fn trim_log(&mut self) {
        self.log.trim();
    }

    /// Take back what was logged since it was this long, before anyone saw that.
    pub fn unlog(&mut self, from: usize) -> Vec<Change> {
        self.log.take_back(from)
    }

    /// `set` doesn't do this: some changes are logged later, and many at once.
    pub fn log_change(&mut self, at: IVec3, relit: bool) {
        self.log.push(Change { at, relit });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;
    use crate::{Land, chunk_manager::Stored};
    use std::sync::Arc;

    #[test]
    fn blocks_can_be_set_whether_they_are_loaded_or_not_but_not_where_there_is_no_chunk() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        chunks.load(ChunkPos::new(0, 0), Arc::default());
        chunks.restore(ChunkPos::new(1, 0), Stored::packed(&Chunk::default()));
        let [loaded, stored, nowhere] = [3, SIZE + 3, 2 * SIZE + 3].map(|x| IVec3::new(x, 70, 5));
        for p in [loaded, stored] {
            assert_eq!(chunks.set(p, Block::Stone), Some(Block::Air));
            assert_eq!(chunks.set(p, Block::Planks), Some(Block::Stone));
            assert_eq!(chunks.known_block(p), Some(Block::Planks));
        }
        assert_eq!(chunks.set(nowhere, Block::Stone), None);
        assert_eq!([loaded, stored, nowhere].map(|p| chunks.at(p)), [Some(Block::Planks), None, None]);
        assert!(!chunks.sees_sky(loaded - IVec3::Y) && chunks.sees_sky(loaded));
        assert!(chunks.log().is_empty(), "that's for who changes it");
    }
}
