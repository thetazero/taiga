//! All chunks that are in memory. What loads, changes or evicts one does it through `ChunkManager`, and nothing gets at them
//! any other way.
//!
//! So it also knows all that happens to them, and those who need to know are told: see `ChunkEvent`. Nobody is told in the
//! middle of it, but once per tick, when what's loaded is as it should be again. To be told, be a `ChunkListener`, and be
//! among those in `Sim::tell_of_chunks`.
//!
//! What else is known by chunk, like its snow, is in `World`. That's told first, as soon as chunks were loaded or evicted, by
//! `World::tell_of_chunks`: what's among those there is let go of along with the chunks.

use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos};
use crate::hash::{HashMap, HashSet};
use crate::places::PlaceSet;
use crate::players::chunks_from;
use crate::{Land, Sim};
use glam::IVec3;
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
    /// It isn't loaded, but something about it was noted, as when it was changed from afar: see `ChunkManager::note`. It's
    /// told when others may be evicted.
    Noted {
        pos: ChunkPos,
        changed: bool,
    },
}

pub trait ChunkListener {
    /// What happened since the last time, in order.
    fn hear(&mut self, events: &[ChunkEvent]);
}

/// The chunks that what's only kept for loaded ones is let go of for, and whether they're saved.
pub(crate) fn gone(events: &[ChunkEvent]) -> impl Iterator<Item = (ChunkPos, bool)> {
    events.iter().filter_map(|event| match *event {
        ChunkEvent::Evicted { pos, changed, .. } | ChunkEvent::Noted { pos, changed } => Some((pos, changed)),
        ChunkEvent::Generated(_) | ChunkEvent::Loaded(_) => None,
    })
}

/// Kept for loaded chunks.
impl<V> ChunkListener for HashMap<ChunkPos, V> {
    fn hear(&mut self, events: &[ChunkEvent]) {
        gone(events).for_each(|(pos, _)| _ = self.remove(&pos));
    }
}

/// Kept for loaded chunks.
impl ChunkListener for HashSet<ChunkPos> {
    fn hear(&mut self, events: &[ChunkEvent]) {
        gone(events).for_each(|(pos, _)| _ = self.remove(&pos));
    }
}

/// Kept for loaded chunks.
impl ChunkListener for PlaceSet<IVec3> {
    fn hear(&mut self, events: &[ChunkEvent]) {
        let gone: HashSet<_> = gone(events).map(|(pos, _)| pos).collect();
        if !gone.is_empty() {
            self.retain(|p| !gone.contains(&ChunkPos::of_block(p.x, p.z)));
        }
    }
}

/// Kept for loaded chunks, and those that are saved.
impl<V: Clone> ChunkListener for ByChunk<V> {
    fn hear(&mut self, events: &[ChunkEvent]) {
        gone(events).filter(|(_, changed)| !changed).for_each(|(pos, _)| self.forget(&pos));
    }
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
    /// How many of those `World` was told of.
    told_world: usize,
    /// Chunks that weren't loaded when something about them was noted, since that was last told.
    noted: HashSet<ChunkPos>,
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
            told_world: 0,
            noted: HashSet::default(),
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

    /// From now on, one that's loaded is saved.
    pub fn mark_changed(&mut self, pos: ChunkPos) {
        self.changed.insert(pos, ());
    }

    /// Have one that's saved, but isn't loaded.
    pub fn store(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) {
        self.stored.insert(pos, chunk);
        self.changed.insert(pos, ());
        self.note(pos);
    }

    /// Something that's kept by chunk was noted of one that may not be loaded, so it won't be evicted. If it isn't by the
    /// time that others are, it's told of.
    pub fn note(&mut self, pos: ChunkPos) {
        if !self.is_loaded(&pos) {
            self.noted.insert(pos);
        }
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
        for pos in std::mem::take(&mut self.noted) {
            if self.is_loaded(&pos) {
                continue;
            }
            if self.stays(centers, &pos) {
                // It's about to be loaded, as around players of a game that was just loaded.
                self.noted.insert(pos);
            } else {
                self.events.push(ChunkEvent::Noted { pos, changed: self.is_changed(&pos) });
            }
        }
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

    /// What happened since this was last asked, for what `World` keeps. Everyone else is still to be told of it.
    pub(crate) fn events_for_world(&mut self) -> Vec<ChunkEvent> {
        let new = self.events[self.told_world..].to_vec();
        self.told_world = self.events.len();
        new
    }

    /// What happened since this was last asked. Those that were generated come first.
    pub fn take_events(&mut self) -> Vec<ChunkEvent> {
        self.told_world = 0;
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
        let listeners: [&mut dyn ChunkListener; 2] = [&mut self.ways, &mut self.populations];
        for listener in listeners {
            listener.hear(&events);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::Species;
    use crate::heat::Ground;
    use crate::saplings::Growing;
    use crate::{Block, Stage, World, made};
    use glam::IVec3;

    const HERE: ChunkPos = ChunkPos { x: 0, z: 0 };
    /// So far off that nothing around the other is loaded.
    const AWAY: ChunkPos = ChunkPos { x: 20, z: 0 };
    const NOTHING: [Vec<&str>; 2] = [Vec::new(), Vec::new()];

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

    /// What's known of a chunk, apart from its blocks. First what's only for loaded ones, then what's also for saved ones.
    fn known_of(world: &World, pos: ChunkPos) -> [Vec<&'static str>; 2] {
        let is_in = |p: &IVec3| ChunkPos::of_block(p.x, p.z) == pos;
        let forage = &world.forage;
        let of_loaded = [
            ("caught up", world.caught_up.contains(&pos)),
            ("unslid", world.unslid.contains(&pos)),
            ("windswept", world.windswept.contains_key(&pos)),
            ("ground", world.grounds.contains_key(&pos)),
            ("soils", world.soils.contains_key(&pos)),
            ("grown", world.grown.contains_key(&pos)),
            ("animal beds", world.animal_beds.iter().any(is_in)),
            ("turners", world.turners.places().any(is_in)),
            ("bitten", forage.bitten.keys().any(is_in)),
            ("forage", forage.grows_in(pos)),
            ("stripped", forage.stripped.contains_key(&pos)),
        ];
        let of_saved = [
            ("buried", world.buried.contains_key(&pos)),
            ("fills", world.fills.contains_key(&pos)),
            ("snowed", world.snowed.contains_key(&pos)),
            ("waters", world.waters.contains_key(&pos)),
            ("cut grass", world.cut_grass.contains_key(&pos)),
            ("taken", forage.taken.contains_key(&pos)),
            ("tended", world.tended.contains_key(&pos)),
        ];
        let known = |all: &[(&'static str, bool)]| all.iter().filter(|(_, is)| *is).map(|(name, _)| *name).collect();
        [known(&of_loaded), known(&of_saved)]
    }

    /// Have something of everything known of a loaded chunk.
    fn know_all(world: &mut World, pos: ChunkPos) {
        let p = IVec3::new(pos.x * 16 + 8, made::GROUND + 30, pos.z * 16 + 8);
        for (y, block) in [(0, Block::Axle), (2, Block::SmallBed)] {
            world.put(p + IVec3::Y * y, block);
        }
        for set in [&mut world.caught_up, &mut world.unslid] {
            set.insert(pos);
        }
        world.windswept.insert(pos, PlaceSet::default());
        world.grounds.insert(pos, Ground::default());
        world.soils.insert(pos, Default::default());
        world.forage.bitten.insert(p, (true, 0.0));
        world.buried.or_default(pos);
        world.fills.or_default(pos);
        world.snowed.insert(pos, 0.0);
        world.waters.or_default(pos);
        world.cut_grass.or_default(pos);
        world.tended.insert(pos, 0);
    }

    #[test]
    fn what_is_known_of_chunks_is_let_go_of_with_them() {
        let mut world = made::world(1, 1);
        // One of them is saved.
        let saved = ChunkPos::new(1, 0);
        go(&mut world, HERE);
        for pos in [HERE, saved] {
            know_all(&mut world, pos);
            let [of_loaded, of_saved] = known_of(&world, pos);
            assert_eq!((of_loaded.len(), of_saved.len()), (11, 7), "{of_loaded:?} {of_saved:?}");
        }
        world.keep_changes(saved);
        let all = known_of(&world, saved)[1].clone();
        go(&mut world, AWAY);
        assert_eq!(known_of(&world, HERE), NOTHING);
        assert_eq!(known_of(&world, saved), [vec![], all]);
        // What's in it is found again.
        go(&mut world, HERE);
        let found = known_of(&world, saved)[0].clone();
        assert!(["turners", "animal beds", "forage"].iter().all(|name| found.contains(name)), "{found:?}");
        assert!(!known_of(&world, HERE)[0].contains(&"turners"));
    }

    #[test]
    fn trees_that_grew_are_tended_wherever_they_are() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let ground = IVec3::new(8, made::GROUND, 8);
        world.add_growing(Growing { ground, species: Species::Spruce, stage: Stage::Young, age: 0.0, height: 5 });
        world.tended.insert(HERE, 0);
        go(&mut world, AWAY);
        assert_eq!(known_of(&world, HERE), [vec![], vec!["tended"]]);
        // Until they're gone.
        world.forget_tree(8, 8);
        go(&mut world, ChunkPos::new(21, 0));
        assert_eq!(known_of(&world, HERE), NOTHING);
    }

    #[test]
    fn what_is_known_of_chunks_that_never_loaded_is_let_go_of_too() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let (saved, other) = (AWAY, ChunkPos::new(-20, 0));
        world.set(IVec3::new(saved.x * 16, made::GROUND + 30, 0), Block::Planks);
        world.set_fill(IVec3::new(other.x * 16, made::GROUND, 0), Some(3));
        assert!(known_of(&world, saved)[0].contains(&"forage") && known_of(&world, other)[1] == ["fills"]);
        go(&mut world, ChunkPos::new(1, 0));
        assert_eq!(known_of(&world, saved), [vec![], vec!["taken"]]);
        assert_eq!(known_of(&world, other), NOTHING);
    }

    #[test]
    fn what_a_save_knows_of_chunks_that_are_not_loaded_is_let_go_of() {
        let mut sim = made::sim(1, 1);
        sim.world.forage.bitten.insert(IVec3::new(AWAY.x * 16, made::GROUND, 0), (true, 0.0));
        let mut world = made::load(&sim.save(), 1).unwrap().world;
        assert_eq!(known_of(&world, AWAY)[0], ["bitten"]);
        world.stream(&[HERE]);
        assert_eq!(known_of(&world, AWAY), NOTHING);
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
