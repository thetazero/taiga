//! All chunks that are in memory. What loads, changes or evicts one does it through `ChunkManager`, and nothing gets at them
//! any other way.
//!
//! So it also knows all that happens to them, and those who need to know are told: see `ChunkEvent`. Nobody is told in the
//! middle of it, but once per tick, when what's loaded is as it should be again. To be told, be a `ChunkListener`, and be
//! among those in `Sim::tell_of_chunks`.
//!
//! What else is known by chunk, like its snow, is in `World`.

use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos};
use crate::hash::{HashMap, HashSet};
use crate::players::chunks_from;
use crate::{Land, Sim};
use std::ops::Index;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

const GENERATOR_THREADS: usize = 3;
/// Few enough that the nearest chunks still come first when the player moves.
const MAX_PENDING: usize = 24;
/// How much farther off chunks are kept than they're loaded, so that going back and forth doesn't load them again.
const MARGIN: i32 = 2;

#[derive(Clone)]
pub enum ChunkEvent {
    /// It was generated, for the first time ever. It may not be loaded. What it's like is in `Land`.
    Generated(ChunkPos),
    Loaded(ChunkPos),
    /// It isn't loaded any more, and this is what it was like. `Land` may not know all of that yet.
    Evicted {
        pos: ChunkPos,
        chunk: Arc<Chunk>,
        /// Whether it's saved, as it isn't as it was generated.
        changed: bool,
    },
}

pub trait ChunkListener {
    fn hear(&mut self, event: &ChunkEvent);
}

pub struct ChunkManager {
    land: Arc<Land>,
    load_radius: i32,
    loaded: HashMap<ChunkPos, Arc<Chunk>>,
    /// The chunks that are saved, loaded or not: the rest would be generated the same again.
    changed: ByChunk<()>,
    /// Those of them that aren't loaded.
    stored: HashMap<ChunkPos, Arc<Chunk>>,
    /// The chunks that the players are in. None of them are there until it's first streamed.
    centers: Vec<ChunkPos>,
    /// These stay loaded however far away the players are, and whether they're others since chunks were last asked for.
    kept: HashSet<ChunkPos>,
    keeps_others: bool,
    /// Still to be asked for, farthest first.
    wanted: Vec<ChunkPos>,
    /// Asked of the generator threads, but not back yet.
    pending: HashSet<ChunkPos>,
    requests: Sender<ChunkPos>,
    generated: Receiver<(ChunkPos, Chunk)>,
    /// What was loaded and evicted since that was last told, and how many that were generated were told of.
    events: Vec<ChunkEvent>,
    made_told: usize,
}

impl ChunkManager {
    pub fn new(land: Arc<Land>, load_radius: i32) -> Self {
        let (manager, requests, generated) = Self::idle(land, load_radius);
        let requests = Arc::new(Mutex::new(requests));
        for _ in 0..GENERATOR_THREADS {
            let (rx, tx, land) = (requests.clone(), generated.clone(), manager.land.clone());
            crate::background::spawn("generator", move || {
                loop {
                    let Ok(pos) = rx.lock().unwrap().recv() else { break };
                    if tx.send((pos, land.make(pos))).is_err() {
                        break;
                    }
                }
            });
        }
        manager
    }

    /// One that generates nothing, for a client. It's told what to `load`, and what to `evict`.
    pub fn told(land: Arc<Land>, load_radius: i32) -> Self {
        Self::idle(land, load_radius).0
    }

    /// Also returns what it asks of generators, and where those send it.
    fn idle(land: Arc<Land>, load_radius: i32) -> (Self, Receiver<ChunkPos>, Sender<(ChunkPos, Chunk)>) {
        let (requests, asked) = channel();
        let (made, generated) = channel();
        let manager = Self {
            made_told: land.made_since(0).len(),
            land,
            load_radius,
            loaded: HashMap::default(),
            changed: ByChunk::default(),
            stored: HashMap::default(),
            centers: Vec::new(),
            kept: HashSet::default(),
            keeps_others: false,
            wanted: Vec::new(),
            pending: HashSet::default(),
            requests,
            generated,
            events: Vec::new(),
        };
        (manager, asked, made)
    }

    pub fn load_radius(&self) -> i32 {
        self.load_radius
    }

    pub fn get(&self, pos: &ChunkPos) -> Option<&Arc<Chunk>> {
        self.loaded.get(pos)
    }

    pub fn is_loaded(&self, pos: &ChunkPos) -> bool {
        self.loaded.contains_key(pos)
    }

    /// Where those are that are loaded.
    pub fn loaded(&self) -> impl Iterator<Item = &ChunkPos> {
        self.loaded.keys()
    }

    pub fn count(&self) -> usize {
        self.loaded.len()
    }

    /// One that's loaded, or that's saved.
    pub fn known(&self, pos: &ChunkPos) -> Option<&Arc<Chunk>> {
        self.loaded.get(pos).or_else(|| self.stored.get(pos))
    }

    /// All those, as they are now, for another thread.
    pub fn all_known(&self) -> HashMap<ChunkPos, Arc<Chunk>> {
        self.loaded.iter().chain(&self.stored).map(|(pos, chunk)| (*pos, chunk.clone())).collect()
    }

    /// Whether it's saved, as it isn't as it was generated.
    pub fn is_changed(&self, pos: &ChunkPos) -> bool {
        self.changed.contains_key(pos)
    }

    pub fn changed(&self) -> impl Iterator<Item = &ChunkPos> {
        self.changed.keys()
    }

    /// Those that have to be saved again since this was last asked.
    pub fn take_unsaved(&mut self) -> HashSet<ChunkPos> {
        self.changed.take_dirty()
    }

    /// One that's loaded or saved, to change it. If it's saved, that's to be done again. See `mark_changed`.
    pub fn edit(&mut self, pos: &ChunkPos) -> Option<&mut Chunk> {
        let chunk = self.loaded.get_mut(pos).or_else(|| self.stored.get_mut(pos))?;
        self.changed.get_mut(pos);
        Some(Arc::make_mut(chunk))
    }

    /// One that's loaded, to change it in a way that needn't be saved.
    pub fn edit_unsaved(&mut self, pos: &ChunkPos) -> Option<&mut Chunk> {
        self.loaded.get_mut(pos).map(Arc::make_mut)
    }

    /// From now on, one that's loaded is saved.
    pub fn mark_changed(&mut self, pos: ChunkPos) {
        self.changed.insert(pos, ());
    }

    /// Have one that's saved, but isn't loaded.
    pub fn store(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) {
        self.stored.insert(pos, chunk);
        self.changed.insert(pos, ());
    }

    /// Take one that's saved, but isn't loaded, to `load` it.
    pub fn take_stored(&mut self, pos: &ChunkPos) -> Option<Arc<Chunk>> {
        self.stored.remove(pos)
    }

    /// If it's loaded already, this is what it's like now.
    pub fn load(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) {
        if self.loaded.insert(pos, chunk).is_none() {
            self.events.push(ChunkEvent::Loaded(pos));
        }
    }

    pub fn evict(&mut self, pos: &ChunkPos) {
        if let Some(chunk) = self.loaded.remove(pos) {
            self.let_go(*pos, chunk);
        }
    }

    /// What becomes of each one that was loaded.
    fn let_go(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) {
        let changed = self.is_changed(&pos);
        self.events.push(ChunkEvent::Evicted { pos, chunk: chunk.clone(), changed });
        if changed {
            self.stored.insert(pos, chunk);
        }
    }

    /// The chunks that the players were in when it was last streamed, or where a client was told that they are.
    pub fn centers(&self) -> &[ChunkPos] {
        &self.centers
    }

    pub fn tell_centers(&mut self, centers: Vec<ChunkPos>) {
        self.centers = centers;
    }

    /// Whether some player is so close to a chunk that it's loaded.
    pub fn is_near(&self, pos: ChunkPos) -> bool {
        chunks_from(&self.centers, pos) <= self.load_radius.pow(2)
    }

    /// These stay loaded, and no others, but for those near players.
    pub fn keep(&mut self, kept: HashSet<ChunkPos>) {
        if self.kept != kept {
            (self.kept, self.keeps_others) = (kept, true);
        }
    }

    pub fn is_kept(&self, pos: &ChunkPos) -> bool {
        self.kept.contains(pos)
    }

    /// Whether it stays loaded with the players in these chunks.
    fn stays(&self, centers: &[ChunkPos], pos: &ChunkPos) -> bool {
        chunks_from(centers, *pos) <= (self.load_radius + MARGIN).pow(2) || self.kept.contains(pos)
    }

    /// The first step of streaming: what was generated since the last time, the nearest first, to be `load`ed. It doesn't
    /// block, unless it `waits`.
    pub fn arrived(&mut self, centers: &[ChunkPos], waits: bool) -> Vec<(ChunkPos, Chunk)> {
        let mut generated: Vec<_> = if waits {
            self.generated.iter().take(self.pending.len()).collect()
        } else {
            self.generated.try_iter().collect()
        };
        generated.sort_by_key(|(pos, _)| (chunks_from(centers, *pos), pos.x, pos.z));
        for (pos, _) in &generated {
            self.pending.remove(pos);
        }
        generated.retain(|(pos, _)| self.stays(centers, pos) && !self.is_loaded(pos));
        generated
    }

    /// The second: evict what's too far from the players, who are in these chunks now, or whose. Returns whether anything
    /// about that changed.
    pub fn move_to(&mut self, centers: &[ChunkPos]) -> bool {
        // Tame animals also go somewhere while the players stay where they are.
        if self.centers == centers && !self.keeps_others {
            return false;
        }
        self.keeps_others = false;
        self.centers = centers.to_vec();
        let gone: Vec<_> = self.loaded.keys().copied().filter(|pos| !self.stays(centers, pos)).collect();
        gone.iter().for_each(|pos| self.evict(pos));
        self.wanted = centers.iter().flat_map(|center| center.within(self.load_radius)).collect();
        if centers.len() > 1 {
            self.wanted.sort_by_key(|pos| chunks_from(centers, *pos));
        }
        self.wanted.extend(&self.kept);
        self.wanted.reverse();
        true
    }

    /// The last: ask for some that are missing.
    pub fn ask(&mut self) {
        while self.pending.len() < MAX_PENDING {
            let Some(pos) = self.wanted.pop() else { break };
            if !self.is_loaded(&pos) && self.pending.insert(pos) {
                self.requests.send(pos).expect("the generator threads outlive the world");
            }
        }
    }

    /// Whether all that's near the players is loaded.
    pub fn has_all(&self) -> bool {
        // Until it's first streamed, nothing is wanted yet.
        !self.centers.is_empty() && self.wanted.is_empty() && self.pending.is_empty()
    }

    /// What happened since this was last asked. Those that were generated come first.
    pub fn take_events(&mut self) -> Vec<ChunkEvent> {
        let made = self.land.made_since(self.made_told);
        self.made_told += made.len();
        made.into_iter().map(ChunkEvent::Generated).chain(self.events.drain(..)).collect()
    }
}

impl Index<&ChunkPos> for ChunkManager {
    type Output = Arc<Chunk>;

    fn index(&self, pos: &ChunkPos) -> &Self::Output {
        &self.loaded[pos]
    }
}

impl Sim {
    /// Load and evict chunks around the players, and tell of it.
    pub(crate) fn stream(&mut self) {
        self.world.stream(&self.centers());
        self.tell_of_chunks();
    }

    /// Tell all who listen what happened to chunks.
    pub(crate) fn tell_of_chunks(&mut self) {
        let events = self.world.chunks.take_events();
        let listeners: [&mut dyn ChunkListener; 0] = [];
        for listener in listeners {
            events.iter().for_each(|event| listener.hear(event));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, World, made};
    use glam::IVec3;

    const HERE: ChunkPos = ChunkPos { x: 0, z: 0 };
    /// So far off that nothing around the other is loaded.
    const AWAY: ChunkPos = ChunkPos { x: 20, z: 0 };

    /// Go somewhere, and wait until it's loaded. What happened to `HERE` meanwhile, in short.
    fn go(world: &mut World, to: ChunkPos) -> Vec<&'static str> {
        world.stream(&[to]);
        while !world.is_settled() {
            world.stream(&[to]);
        }
        happened(world, HERE)
    }

    fn happened(world: &mut World, at: ChunkPos) -> Vec<&'static str> {
        let name = |event: ChunkEvent| match event {
            ChunkEvent::Generated(pos) if pos == at => Some("generated"),
            ChunkEvent::Loaded(pos) if pos == at => Some("loaded"),
            ChunkEvent::Evicted { pos, changed, .. } if pos == at => {
                Some(if changed { "evicted, changed" } else { "evicted" })
            }
            _ => None,
        };
        world.chunks.take_events().into_iter().filter_map(name).collect()
    }

    #[test]
    fn all_that_happens_to_a_chunk_is_told_once() {
        let mut world = made::world(1, 1);
        assert_eq!(go(&mut world, HERE), ["generated", "loaded"]);
        assert!(happened(&mut world, HERE).is_empty());
        assert_eq!(go(&mut world, AWAY), ["evicted"]);
        assert_eq!(go(&mut world, HERE), ["loaded"], "it was generated before");
        world.set(IVec3::new(8, made::GROUND + 30, 8), Block::Planks);
        assert_eq!(go(&mut world, AWAY), ["evicted, changed"]);
    }

    #[test]
    fn a_chunk_is_told_of_as_it_was_when_it_was_evicted() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let p = IVec3::new(8, made::GROUND + 30, 8);
        world.set(p, Block::Planks);
        world.stream(&[AWAY]);
        let here = |event: &ChunkEvent| match event {
            ChunkEvent::Evicted { pos, chunk, .. } if *pos == HERE => Some(chunk.at(p)),
            _ => None,
        };
        assert_eq!(world.chunks.take_events().iter().find_map(here), Some(Block::Planks));
        go(&mut world, HERE);
        assert_eq!(world.at(p), Some(Block::Planks), "it's still there");
    }

    #[test]
    fn those_that_are_generated_but_not_loaded_are_told_of() {
        let mut world = made::world(1, 1);
        world.land.make(AWAY);
        assert_eq!(happened(&mut world, AWAY), ["generated"]);
    }

    #[test]
    fn those_that_are_kept_stay_loaded() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        world.chunks.keep(HashSet::from_iter([HERE]));
        assert!(go(&mut world, AWAY).is_empty());
        world.chunks.keep(HashSet::default());
        assert_eq!(go(&mut world, AWAY), ["evicted"], "nobody moved");
    }
}
