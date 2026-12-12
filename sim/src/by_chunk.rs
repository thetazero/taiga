//! What's known of chunks, and is saved with them.

use crate::ChunkPos;
use crate::hash::{HashMap, HashSet};
use std::sync::Arc;

/// Something about each of some chunks. It knows which ones it changed for since the last save: anything that could
/// change one counts.
///
/// A save shares what's in here with the thread that writes it, so nothing is copied for that, unless it changes before
/// it's been written.
pub(crate) struct ByChunk<V> {
    all: HashMap<ChunkPos, Arc<V>>,
    dirty: HashSet<ChunkPos>,
}

impl<V> Default for ByChunk<V> {
    fn default() -> Self {
        Self { all: HashMap::default(), dirty: HashSet::default() }
    }
}

impl<V: Clone> ByChunk<V> {
    pub fn get(&self, pos: &ChunkPos) -> Option<&V> {
        self.all.get(pos).map(|v| &**v)
    }

    pub fn shared(&self, pos: &ChunkPos) -> Option<Arc<V>> {
        self.all.get(pos).cloned()
    }

    /// What a server told of a chunk. That's nothing to save.
    pub fn share(&mut self, pos: ChunkPos, v: Option<Arc<V>>) {
        match v {
            Some(v) => self.all.insert(pos, v),
            None => self.all.remove(&pos),
        };
    }

    pub fn contains_key(&self, pos: &ChunkPos) -> bool {
        self.all.contains_key(pos)
    }

    pub fn keys(&self) -> impl Iterator<Item = &ChunkPos> {
        self.all.keys()
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.all.values().map(|v| &**v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ChunkPos, &V)> {
        self.all.iter().map(|(pos, v)| (pos, &**v))
    }

    pub fn get_mut(&mut self, pos: &ChunkPos) -> Option<&mut V> {
        let v = self.all.get_mut(pos)?;
        self.dirty.insert(*pos);
        Some(Arc::make_mut(v))
    }

    pub fn or_default(&mut self, pos: ChunkPos) -> &mut V
    where
        V: Default,
    {
        self.dirty.insert(pos);
        Arc::make_mut(self.all.entry(pos).or_default())
    }

    /// Unless there's something already. Returns what there is.
    pub fn or_insert(&mut self, pos: ChunkPos, v: V) -> &V {
        let dirty = &mut self.dirty;
        self.all.entry(pos).or_insert_with(|| {
            dirty.insert(pos);
            Arc::new(v)
        })
    }

    pub fn insert(&mut self, pos: ChunkPos, v: V) {
        self.dirty.insert(pos);
        self.all.insert(pos, Arc::new(v));
    }

    pub fn remove(&mut self, pos: &ChunkPos) -> Option<V> {
        let v = self.all.remove(pos)?;
        self.dirty.insert(*pos);
        Some(Arc::unwrap_or_clone(v))
    }

    /// Forget the rest, which isn't saved anyway.
    pub fn retain(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.all.retain(|pos, _| keep(pos));
    }

    /// Move chunks, and what's in those that moved. They're still the same to a save.
    pub fn turn(&mut self, to: impl Fn(ChunkPos) -> ChunkPos, mut turn: impl FnMut(&mut V)) {
        if self.all.keys().any(|&pos| to(pos) != pos) {
            for (pos, v) in &mut self.all {
                if to(*pos) != *pos {
                    turn(Arc::make_mut(v));
                }
            }
            self.all = std::mem::take(&mut self.all).into_iter().map(|(pos, v)| (to(pos), v)).collect();
        }
        self.dirty = std::mem::take(&mut self.dirty).into_iter().map(to).collect();
    }

    /// Which chunks this changed for since this was last asked.
    pub fn take_dirty(&mut self) -> HashSet<ChunkPos> {
        std::mem::take(&mut self.dirty)
    }
}
