//! Worlds from before chunks were saved whole. They had land as it was generated, and what was different: some of the blocks
//! or all of them, trees that grew, and what beavers did. That's put together once, and the original is dropped.

use crate::chunk::Chunk;
use crate::forage::{self, Taken};
use crate::land::Made;
use crate::originals::Originals;
use crate::saplings::Growing;
use crate::{Block, ChunkPos, World};
use glam::IVec3;
use std::sync::Arc;

impl World {
    /// Put a chunk in as it was generated, to be changed to what it became.
    pub(super) fn add_original(&mut self, originals: &Originals, pos: ChunkPos) {
        if self.chunks.exists(&pos) {
            return;
        }
        if let Some((chunk, dens)) = originals.known(pos) {
            let mut made = Made::new(pos, chunk, dens);
            self.land.add_made(pos, &mut made);
            self.add_trees(pos, &made);
            self.chunks.restore(pos, Arc::new(made.chunk));
        } else {
            // Not even that was saved.
            self.make_chunk(pos);
        }
        self.chunks.pack(usize::MAX);
    }

    /// What of these grows back is what grew there before anything happened.
    pub(super) fn add_taken(&mut self, pos: ChunkPos, taken: impl IntoIterator<Item = IVec3>) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for p in taken {
            if let Some(block) = forage::grew_at(&chunk, p) {
                self.forage.taken.or_default(pos).insert(p, Taken::new(block, None));
            }
        }
    }

    /// What was picked before it grew back is as if it had been eaten.
    pub(super) fn find_picked(&mut self, pos: ChunkPos, now: &Chunk) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for (p, block) in forage::picked(self.seed(), pos, &chunk, now) {
            self.forage.taken.or_default(pos).insert(p, Taken::new(block, None));
        }
    }

    /// Have there be a tree that grew, instead of the one that was generated in its place.
    pub(super) fn regrow(&mut self, growing: Growing) {
        let seed = self.seed();
        let (x, z) = (growing.ground.x, growing.ground.z);
        let before = self.growing_in(x, z).copied();
        // Those that were generated didn't say how high they are.
        let as_generated = before.filter(|b| b.stage == growing.stage && growing.height == 0);
        let growing = as_generated.map_or(growing, |b| Growing { height: b.height, ..growing }).measured(seed);
        if let Some(before) = before {
            let others = self.trees_blocks_around(x, z);
            for (p, block) in before.blocks(seed) {
                if self.known_block(p) == Some(block) && !others.contains(&p) {
                    self.change_unseen(p, Block::Air);
                }
            }
        }
        for (p, block) in growing.blocks(seed) {
            if self.known_block(p).is_some_and(|b| b == Block::Air || b.is_leaves() && !block.is_leaves()) {
                self.change_unseen(p, block);
            }
        }
        self.add_growing(growing);
    }

    /// Change a block that nobody could have seen before.
    fn change_unseen(&mut self, p: IVec3, block: Block) {
        if let Some(chunk) = self.chunk_mut(ChunkPos::of_block(p.x, p.z)) {
            let (x, z) = crate::chunk::in_chunk(p.x, p.z);
            chunk.set(x, p.y, z, block);
        }
    }

    /// The trees that were generated are only left where they still stand.
    pub(super) fn forget_felled(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for tree in self.trees_in_chunk(pos) {
            if !tree.trunk().all(|p| chunk.at(p).is_log()) {
                self.forget_tree(tree.x, tree.z);
            }
        }
    }
}
