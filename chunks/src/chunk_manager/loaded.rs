//! The loaded chunks. Blocks are looked up by chunk all the time, so it's quick to find one.

use crate::chunk::{Chunk, ChunkPos};
use crate::hash::HashMap;
use std::ops::Index;
use std::sync::Arc;

/// How wide the square of chunks is that's found without going by `places`, as long as no others are as far into another such
/// square. That's more than what's loaded around a player.
const WIDE: i32 = 64;
const NONE: u32 = u32::MAX;

pub(super) struct Loaded {
    /// In no order.
    chunks: Vec<(ChunkPos, Arc<Chunk>)>,
    /// Where each is in `chunks`.
    places: HashMap<ChunkPos, u32>,
    /// The same for the last one that was put in each spot of a square. It may be of another chunk by now, or of none.
    near: Box<[u32]>,
}

impl Default for Loaded {
    fn default() -> Self {
        Self { chunks: Vec::new(), places: HashMap::default(), near: vec![NONE; (WIDE * WIDE) as usize].into() }
    }
}

fn spot(pos: &ChunkPos) -> usize {
    ((pos.x & (WIDE - 1)) * WIDE + (pos.z & (WIDE - 1))) as usize
}

impl Loaded {
    #[inline]
    fn place(&self, pos: &ChunkPos) -> Option<usize> {
        let near = self.near[spot(pos)] as usize;
        if self.chunks.get(near).is_some_and(|c| c.0 == *pos) {
            return Some(near);
        }
        self.places.get(pos).map(|i| *i as usize)
    }

    #[inline]
    pub fn get(&self, pos: &ChunkPos) -> Option<&Arc<Chunk>> {
        self.place(pos).map(|i| &self.chunks[i].1)
    }

    pub fn get_mut(&mut self, pos: &ChunkPos) -> Option<&mut Arc<Chunk>> {
        self.place(pos).map(|i| &mut self.chunks[i].1)
    }

    pub fn has(&self, pos: &ChunkPos) -> bool {
        self.place(pos).is_some()
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn keys(&self) -> impl Iterator<Item = &ChunkPos> {
        self.places.keys()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ChunkPos, &Arc<Chunk>)> {
        self.places.iter().map(|(pos, i)| (pos, &self.chunks[*i as usize].1))
    }

    /// Returns what was there before.
    pub fn insert(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) -> Option<Arc<Chunk>> {
        if let Some(there) = self.get_mut(&pos) {
            return Some(std::mem::replace(there, chunk));
        }
        self.chunks.push((pos, chunk));
        self.put(pos, self.chunks.len() - 1);
        None
    }

    pub fn remove(&mut self, pos: &ChunkPos) -> Option<Arc<Chunk>> {
        let i = self.places.remove(pos)? as usize;
        let (_, chunk) = self.chunks.swap_remove(i);
        if let Some(&(moved, _)) = self.chunks.get(i) {
            self.put(moved, i);
        }
        Some(chunk)
    }

    fn put(&mut self, pos: ChunkPos, i: usize) {
        self.places.insert(pos, i as u32);
        self.near[spot(&pos)] = i as u32;
    }
}

impl Index<&ChunkPos> for Loaded {
    type Output = Arc<Chunk>;

    fn index(&self, pos: &ChunkPos) -> &Arc<Chunk> {
        self.get(pos).expect("it's loaded")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::SIZE;
    use crate::torus::AROUND;

    #[test]
    fn chunks_are_found_whatever_came_and_went_before() {
        let around = AROUND / SIZE;
        // Some are in the same spot, and some are the same place, once around the world.
        let some = [0, 1, WIDE, 2 * WIDE + 1, around, around + 1, -1, around - 1];
        let all: Vec<_> = some.iter().flat_map(|&x| some.map(|z| ChunkPos::new(x, z))).collect();
        let (mut loaded, mut known) = (Loaded::default(), HashMap::default());
        for step in 0..2000 {
            let pos = all[step * 37 % all.len()];
            let (was, before) = if step * 7 % 5 < 3 {
                let chunk = Arc::new(Chunk::default());
                (loaded.insert(pos, chunk.clone()), known.insert(pos, chunk))
            } else {
                (loaded.remove(&pos), known.remove(&pos))
            };
            let same = |a: Option<&Arc<Chunk>>, b: Option<&Arc<Chunk>>| a.map(Arc::as_ptr) == b.map(Arc::as_ptr);
            assert!(same(was.as_ref(), before.as_ref()), "{step}");
            assert!(all.iter().all(|p| same(loaded.get(p), known.get(p))), "{step}");
            assert!(loaded.len() == known.len() && loaded.iter().all(|(p, c)| same(Some(c), known.get(p))), "{step}");
        }
        assert!(loaded.len() > 0);
    }
}
