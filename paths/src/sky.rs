//! Ground to test on: a floor of stone in the sky with nothing around it.

use crate::{Footing, Gait, Ground};
use glam::IVec3;
use std::sync::Arc;
use taiga_chunks::Land;
use taiga_chunks::chunk_manager::{ChunkListener, ChunkManager};
use taiga_matter::{Block, ChunkPos};

/// The y over the floor.
pub const Y: i32 = 60;

pub struct Sky {
    pub chunks: ChunkManager,
    pub footing: Footing,
}

impl Sky {
    /// With such a floor, so many blocks to each side of the origin, and loaded chunks up to so many around that.
    pub fn new(half: i32, chunks_around: i32) -> Self {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        ChunkPos::new(0, 0).within(chunks_around).into_iter().for_each(|pos| chunks.load(pos, Arc::default()));
        let mut footing = Footing::default();
        footing.hear(&chunks.events_for_world());
        let mut sky = Self { chunks, footing };
        let all = (-half..half).flat_map(|x| (-half..half).map(move |z| IVec3::new(x, Y - 1, z)));
        all.for_each(|p| sky.put(p, Block::Stone));
        sky
    }

    pub fn ground(&self) -> Ground<'_> {
        Ground { chunks: &self.chunks, footing: &self.footing }
    }

    pub fn put(&mut self, p: IVec3, block: Block) {
        let was = self.chunks.set(p, block).expect("it's loaded");
        self.footing.block_changed(&self.chunks, p, was, block);
    }

    /// Put something in all columns of a line along z, so many blocks high.
    pub fn wall(&mut self, foot: IVec3, zs: std::ops::Range<i32>, high: i32, block: Block) {
        zs.flat_map(|z| (0..high).map(move |y| foot + IVec3::new(0, y, z))).for_each(|p| self.put(p, block));
    }
}

/// Something as tall as a wolf that jumps up a block, and swims if it has to.
pub fn walker() -> Gait {
    Gait { tall: 0.9, leaps: 1.2, leaps_out: 1.2, leaps_from_shallows: 0.8, wet: Some(30), ..Gait::default() }
}
