//! The chunks of a world. What makes, loads, changes or evicts one does it through `ChunkManager`, and nothing gets at them any
//! other way.
//!
//! A chunk is generated once, the first time it's needed. From then on there's one copy of it, here, as it is now: digging,
//! trees, beavers, rivers and snow all change that. Those that aren't loaded are packed. Nothing keeps how one was generated,
//! or asks how it differs from that.
//!
//! So it also knows all that happens to them, and those who need to know are told: see `ChunkEvent`. Nobody is told in the
//! middle of it, but once per tick, when what's loaded is as it should be again. To be told, be a `ChunkListener`, and be
//! told in `Sim::tell_of_chunks`.
//!
//! Those that are only seen from afar are generated too, once there's nothing nearer to do: see `see_far`. They aren't loaded.
//!
//! What's in memory is a cache of the world's file. A chunk that's there as it is now can be let go of at any time, and is read
//! again when it's needed. One that has changed since, or that's still being written, can't: see `World::is_only_here`. Each
//! tick, a few of those that nobody can see at all go: see `Unseen`. So how much memory a world takes goes by where its
//! players are, not by how much of it there is.
//!
//! What else is known by chunk, like its snow, is in `World`. That's told first, as soon as chunks were loaded or evicted, by
//! `World::tell_of_chunks`: what's among those there is let go of along with the chunks.

use crate::by_chunk::ByChunk;
use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::currents::{beside, goes_on};
use crate::hash::{HashMap, HashSet};
use crate::land::{Made, Surveyed, blocks_in, is_whole, names_in, pack, unpack};
use crate::places::PlaceSet;
use crate::players::chunks_from;
use crate::store::Shelf;
use crate::torus::wrap_chunk;
use crate::world::Restored;
use crate::{Block, Land, Sim, metrics};
use glam::IVec3;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};
use std::ops::{Bound, Index};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

mod filed;
// Private, and it has to stay that way.
mod generator;

pub(crate) use filed::Filed;
pub(crate) use generator::Trees;

const GENERATOR_THREADS: usize = 3;
/// Few enough that the nearest chunks still come first when the player moves.
const MAX_PENDING: usize = 24;
/// The same for those that are only seen from afar. What's near is done first, so it doesn't wait for these.
const MAX_FAR_PENDING: usize = 512;
/// Those are made in squares this wide, in chunks, each by one thread: it doesn't work out what's by their edges for each.
const GROUP: i32 = 4;
/// How many places to look at in a tick for whether there's a chunk yet, for the far view.
const FAR_LOOKS: usize = 4096;
/// How much farther off chunks are kept than they're loaded, so that going back and forth doesn't load them again.
const MARGIN: i32 = 2;
/// How many that aren't loaded any more are packed at a time, and in how many ticks if there are a lot.
const PACKS: usize = 4;
const PACK_WITHIN: usize = 60;

#[derive(Clone)]
pub enum ChunkEvent {
    /// It was generated. That happens once. It may not be loaded.
    Generated(ChunkPos),
    Loaded(ChunkPos),
    /// It isn't loaded any more, and this is what it was like. `Land` may not know all of that yet.
    Evicted {
        pos: ChunkPos,
        chunk: Arc<Chunk>,
        /// Whether it's still in memory here.
        kept: bool,
    },
    /// It isn't loaded, but something about it was noted, as when it was changed from afar: see `ChunkManager::note`. It's
    /// told when others may be evicted.
    Noted {
        pos: ChunkPos,
        /// Whether it's in memory.
        kept: bool,
    },
    /// A block in it became another in a way that may matter to where animals can go: see `ways::matters`. It may not be
    /// loaded.
    Changed(ChunkPos),
}

impl ChunkEvent {
    /// The chunk that's to be looked at again after this, for where animals can go.
    pub(crate) fn looks_new(&self) -> Option<ChunkPos> {
        match self {
            Self::Loaded(pos) | Self::Changed(pos) | Self::Generated(pos) | Self::Evicted { pos, .. } => Some(*pos),
            Self::Noted { .. } => None,
        }
    }
}

pub trait ChunkListener {
    /// What happened since the last time, in order.
    fn hear(&mut self, events: &[ChunkEvent]);
}

/// The chunks that what's only kept for loaded ones is let go of for, and whether they're still in memory.
pub(crate) fn gone(events: &[ChunkEvent]) -> impl Iterator<Item = (ChunkPos, bool)> {
    events.iter().filter_map(|event| match *event {
        ChunkEvent::Evicted { pos, kept, .. } | ChunkEvent::Noted { pos, kept } => Some((pos, kept)),
        ChunkEvent::Generated(_) | ChunkEvent::Loaded(_) | ChunkEvent::Changed(_) => None,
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

/// Kept for all chunks in memory.
impl<V: Clone> ChunkListener for ByChunk<V> {
    fn hear(&mut self, events: &[ChunkEvent]) {
        gone(events).filter(|(_, kept)| !kept).for_each(|(pos, _)| self.forget(&pos));
    }
}

/// A chunk that isn't loaded.
#[derive(Clone)]
pub(crate) enum Stored {
    /// Until it's packed.
    Whole(Arc<Chunk>),
    Packed(Arc<Packed>),
}

pub(crate) struct Packed {
    /// As by `pack`, compressed: there are a lot of them.
    blocks: Box<[u8]>,
    lakes: [u16; SIZE as usize],
}

impl Packed {
    fn new(chunk: &Chunk) -> Self {
        let lakes = chunk.lakes().try_into().expect("there's one for each x");
        let blocks = zstd::encode_all(&pack(chunk)[..], 1).expect("it's in memory");
        Self { blocks: blocks.into(), lakes }
    }

    fn bytes(&self) -> Vec<u8> {
        zstd::decode_all(&self.blocks[..]).expect("it was packed here")
    }

    fn unpack(&self) -> Chunk {
        let mut chunk = unpack(&self.bytes()).expect("it was packed here");
        chunk.set_lakes(self.lakes);
        chunk
    }

    /// What was saved, if it's whole. The names of what's in it that's no longer in the game go to `unclear`: that's air now.
    pub fn of_saved(blocks: &[u8], lakes: &[u16], mut unclear: impl FnMut(&str)) -> Option<Self> {
        let packed = Self { blocks: blocks.into(), lakes: lakes.try_into().unwrap_or_default() };
        let bytes = zstd::decode_all(blocks).ok()?;
        names_in(&bytes)?.into_iter().filter(|name| Block::named(name).is_none()).for_each(&mut unclear);
        is_whole(&bytes).then_some(packed)
    }
}

impl Stored {
    pub fn packed(chunk: &Chunk) -> Self {
        Self::Packed(Arc::new(Packed::new(chunk)))
    }

    pub fn chunk(&self) -> Arc<Chunk> {
        match self {
            Self::Whole(chunk) => chunk.clone(),
            Self::Packed(packed) => Arc::new(packed.unpack()),
        }
    }

    /// Its blocks, compressed, and as `Chunk::lakes`: for a save.
    pub fn to_saved(&self) -> (Vec<u8>, Vec<u16>) {
        let packed = match self {
            Self::Whole(chunk) => &Packed::new(chunk),
            Self::Packed(packed) => &**packed,
        };
        (packed.blocks.to_vec(), packed.lakes.to_vec())
    }

    /// Whether it may have such a block, which is quicker to tell than where.
    pub fn may_have(&self, is: impl Fn(Block) -> bool) -> bool {
        match self {
            Self::Whole(_) => true,
            Self::Packed(packed) => blocks_in(&packed.bytes()).is_none_or(|blocks| blocks.into_iter().any(is)),
        }
    }

    /// The same, to change it.
    fn unpack(&mut self) -> &mut Arc<Chunk> {
        if let Self::Packed(packed) = self {
            *self = Self::Whole(Arc::new(packed.unpack()));
        }
        let Self::Whole(chunk) = self else { unreachable!("it was just unpacked") };
        chunk
    }
}

fn read_blocks(shelf: &Shelf, pos: ChunkPos) -> Option<Arc<Chunk>> {
    shelf.blocks(pos).unwrap_or_else(|error| panic!("{error}"))
}

/// All chunks that there were in a world at some time, wherever they're kept: see `ChunkManager::all`.
pub(crate) struct AllChunks {
    here: HashMap<ChunkPos, Stored>,
    /// What has the rest.
    shelf: Option<Arc<Shelf>>,
}

impl AllChunks {
    pub fn places(&self) -> HashSet<ChunkPos> {
        let saved = self.shelf.as_ref().map(|shelf| shelf.places().unwrap_or_else(|error| panic!("{error}")));
        self.here.keys().copied().chain(saved.unwrap_or_default()).collect()
    }

    pub fn blocks(&self, pos: ChunkPos) -> Option<Arc<Chunk>> {
        self.here.get(&pos).map(Stored::chunk).or_else(|| read_blocks(self.shelf.as_ref()?, pos))
    }

    /// Those that were in memory. They're unpacked one at a time.
    pub fn in_memory(&self) -> impl Iterator<Item = (ChunkPos, Arc<Chunk>)> {
        self.here.iter().map(|(pos, stored)| (*pos, stored.chunk()))
    }

    /// Look at all the others, several at once, though only a few are ever in memory. Then `take` what was seen of some of
    /// them, in order by x and then by z.
    pub fn look_at_rest<T: Send>(&self, look: impl Fn(ChunkPos, Arc<Chunk>) -> T + Sync, take: impl FnMut(Vec<T>)) {
        let Some(shelf) = &self.shelf else { return };
        let looked = shelf.look_at_all(|pos| self.here.contains_key(&pos), look, take);
        looked.unwrap_or_else(|error| panic!("{error}"));
    }

    /// Everywhere that there's such a block.
    pub fn find(&self, is: impl Fn(Block) -> bool + Sync) -> Vec<(IVec3, Block)> {
        let of = |pos: ChunkPos, chunk: &Chunk| {
            let there = chunk.filled().filter(|(_, b)| is(*b));
            there.map(|(i, b)| (Chunk::cell(pos, i), b)).collect::<Vec<_>>()
        };
        let here = self.here.iter().filter(|(_, stored)| stored.may_have(&is));
        let mut found: Vec<_> = here.flat_map(|(pos, stored)| of(*pos, &stored.chunk())).collect();
        self.look_at_rest(|pos, chunk| of(pos, &chunk), |some| found.extend(some.into_iter().flatten()));
        found
    }
}

/// What the generator threads are asked for.
struct Asked {
    pos: ChunkPos,
    what: Wanted,
    /// When it was first needed.
    since: Instant,
}

enum Wanted {
    /// To unpack a chunk.
    Unpacked(Stored),
    /// One that isn't in memory: to read it, or generate it if there's none yet. It's packed if it's not to be loaded.
    There { packs: bool },
    /// The same, but only if there is one.
    Kept,
    /// What it looks like from afar. It's generated if there's none yet, but otherwise its blocks aren't read.
    Seen,
}

/// Put places in squares that are next to each other, those with the nearest first.
fn in_groups(all: Vec<ChunkPos>, center: ChunkPos) -> Vec<ChunkPos> {
    let group = |pos: &ChunkPos| ((pos.x - center.x).div_euclid(GROUP), (pos.z - center.z).div_euclid(GROUP));
    let mut nearest = HashMap::default();
    for (i, pos) in all.iter().enumerate() {
        nearest.entry(group(pos)).or_insert(i);
    }
    let mut all = all;
    all.sort_by_cached_key(|pos| (nearest[&group(pos)], pos.x, pos.z));
    all
}

/// What's yet to be done by the generator threads. Each is told of more by a message, and takes what's first by then.
#[derive(Default)]
struct Todo {
    near: VecDeque<Asked>,
    /// Only seen from afar. These are done when there's nothing near. Those in a group are by each other, and for the same
    /// thread.
    far: VecDeque<Vec<Asked>>,
    /// What's left of the group that each thread is on.
    begun: [VecDeque<Asked>; GENERATOR_THREADS],
}

impl Todo {
    /// What this thread is to do next, if anything's left.
    fn next(&mut self, thread: usize) -> Option<Asked> {
        if let Some(near) = self.near.pop_front() {
            return Some(near);
        }
        let begun = &mut self.begun[thread];
        // All of a group may be near by now.
        while begun.is_empty() {
            *begun = self.far.pop_front()?.into();
        }
        begun.pop_front()
    }

    /// One that was only seen from afar is now near, unless it's being done already.
    /// Returns whether it was still to be done.
    fn hurry(&mut self, pos: ChunkPos) -> bool {
        let begun = self.begun.iter_mut().find_map(|group| {
            let i = group.iter().position(|asked| asked.pos == pos)?;
            group.remove(i)
        });
        let found = begun.or_else(|| {
            self.far.iter_mut().find_map(|group| {
                let i = group.iter().position(|asked| asked.pos == pos)?;
                Some(group.remove(i))
            })
        });
        let is_left = found.is_some();
        if let Some(asked) = found {
            self.near.push_back(Asked { what: Wanted::There { packs: false }, ..asked });
        }
        is_left
    }
}

/// What they give back.
enum Done {
    Made(Box<Made>),
    Restored(Box<Restored>),
    Seen(Surveyed),
    Failed(String),
    /// There's no such chunk yet.
    Absent,
    Unpacked(Arc<Packed>, Chunk),
    /// There was nothing to do.
    Whole,
}

/// Generate a chunk, and count how long that takes. Rivers go on as they do in those beside it that are in the file: to read all of those would take a tick
/// too long.
fn make(land: &Land, pos: ChunkPos, packs: bool) -> Result<Made, String> {
    let start = Instant::now();
    let mut made = generator::make(land, pos, packs);
    metrics::CHUNK_MAKING.add(start.elapsed());
    if let Some(shelf) = land.filed.shelf() {
        for (side, border) in made.borders.iter_mut().enumerate() {
            if let Some(known) = shelf.borders(wrap_chunk(beside(pos, side)))? {
                *border = goes_on(side, &known);
            }
        }
    }
    Ok(made)
}

/// What a generator thread does.
fn do_it(land: &Land, Asked { pos, what, since }: Asked) -> Done {
    let shelf = land.filed.shelf();
    // While it's asked for, `Land` doesn't let go of it.
    let read = |packs: bool| shelf.map(|shelf| shelf.restored(pos, packs, !land.has(pos)));
    let new = |packs: bool| {
        metrics::CHUNK_WAIT.add(since.elapsed());
        make(land, pos, packs).map_or_else(Done::Failed, |made| Done::Made(Box::new(made)))
    };
    let (read, absent): (_, &dyn Fn() -> Done) = match &what {
        Wanted::Unpacked(Stored::Packed(packed)) => return Done::Unpacked(packed.clone(), packed.unpack()),
        Wanted::Unpacked(Stored::Whole(_)) => return Done::Whole,
        Wanted::Kept => (read(true), &|| Done::Absent),
        Wanted::There { packs } => (read(*packs), &|| new(*packs)),
        Wanted::Seen => {
            return match shelf.map(|shelf| shelf.far(pos)) {
                Some(Ok(Some(surveyed))) => Done::Seen(surveyed),
                Some(Err(error)) => Done::Failed(error),
                Some(Ok(None)) | None => new(true),
            };
        }
    };
    match read {
        Some(Ok(Some(restored))) => Done::Restored(Box::new(restored)),
        Some(Err(error)) => Done::Failed(error),
        Some(Ok(None)) | None => absent(),
    }
}

/// What came of a round of asking.
#[derive(Default)]
pub(crate) struct Arrived {
    /// Chunks that were in the world's file, to be put in their places first.
    pub restored: Vec<(ChunkPos, Restored)>,
    /// Chunks that were just generated. There are none in their places yet, so they're all to be `add`ed.
    pub new: Vec<(ChunkPos, Made)>,
    /// Those that are to be loaded, the nearest first, once the former are there.
    pub wanted: Vec<ChunkPos>,
}

/// The chunks that there should be because someone can see them from afar.
#[derive(Default)]
struct FarAsked {
    /// How far that is, in chunks.
    radius: i32,
    /// Where those are from a player, nearest first. None if there needn't be any.
    around: Vec<ChunkPos>,
    /// Up to where in that they're all there, or asked for.
    next: usize,
    /// Asked of the generator threads, but not back yet.
    pending: HashSet<ChunkPos>,
}

/// How many areas of chunks are looked at in a tick for whether someone can still see those, and how big one is, in chunks.
/// Then, how many chunks can be let go of. So a whole far view is gone within a few seconds, and no tick has much to do for it.
const UNSEEN_LOOKS: usize = 2;
const AREA: i32 = 16;
const LEAVES: usize = 256;
/// How many that nobody sees are kept, so that going back and forth doesn't read them again.
const SPARE: usize = 4096;
/// The same for the blocks of chunks that nobody is near. That's some 10 MB.
const SPARE_BLOCKS: usize = 1024;

/// Chunks to let go of, the first that came first.
#[derive(Default)]
struct Queue {
    all: VecDeque<ChunkPos>,
    has: HashSet<ChunkPos>,
}

impl Queue {
    /// It stays where it is if it's there already.
    fn add(&mut self, pos: ChunkPos) {
        if self.has.insert(pos) {
            self.all.push_back(pos);
        }
    }

    /// The next few, if there are more than are kept.
    fn next(&mut self, spare: usize) -> Vec<ChunkPos> {
        let count = self.all.len().saturating_sub(spare).min(LEAVES);
        let next: Vec<_> = self.all.drain(..count).collect();
        next.iter().for_each(|pos| _ = self.has.remove(pos));
        next
    }
}

/// The chunks that are known of though nobody can see them. They're let go of in about the order in which they went out of sight.
#[derive(Default)]
struct Unseen {
    /// How many chunks there are in each area that has any. They're looked at one after the other, so that what goes and what's
    /// kept is whole areas: else the map would have holes all over.
    areas: BTreeMap<(i32, i32), usize>,
    /// The last that was looked at.
    looked: (i32, i32),
    /// Those that were out of sight, the longest ago first. They may have come back into sight since.
    queue: Queue,
}

impl Unseen {
    fn area(pos: ChunkPos) -> (i32, i32) {
        let pos = wrap_chunk(pos);
        (pos.x.div_euclid(AREA), pos.z.div_euclid(AREA))
    }

    /// A chunk is known of now that wasn't.
    fn came(&mut self, pos: ChunkPos) {
        *self.areas.entry(Self::area(pos)).or_default() += 1;
    }

    /// It no longer is.
    fn went(&mut self, pos: ChunkPos) {
        if let Entry::Occupied(mut count) = self.areas.entry(Self::area(pos)) {
            *count.get_mut() -= 1;
            if *count.get() == 0 {
                count.remove();
            }
        }
    }

    /// Where there may be chunks in some areas.
    fn within(areas: Vec<(i32, i32)>) -> impl Iterator<Item = ChunkPos> {
        let along = |v: i32| v * AREA..(v + 1) * AREA;
        let areas = areas.into_iter();
        areas.flat_map(move |(x, z)| along(x).flat_map(move |x| along(z).map(move |z| ChunkPos::new(x, z))))
    }

    /// The same in all of them.
    fn everywhere(&self) -> impl Iterator<Item = ChunkPos> {
        Self::within(self.areas.keys().copied().collect())
    }

    /// The same in the next one.
    fn look(&mut self) -> impl Iterator<Item = ChunkPos> + use<> {
        let after = (Bound::Excluded(self.looked), Bound::Unbounded);
        let next = self.areas.range(after).next().or_else(|| self.areas.first_key_value()).map(|(area, _)| *area);
        self.looked = next.unwrap_or_default();
        Self::within(next.into_iter().collect())
    }
}

/// The threads that make and read chunks.
struct Generators {
    todo: Arc<Mutex<Todo>>,
    /// A message for each that's to be done. Until it's dropped.
    requests: Option<Sender<()>>,
    threads: Vec<JoinHandle<()>>,
}

impl Generators {
    fn ask(&self) {
        let requests = self.requests.as_ref().expect("it's only gone once this is dropped");
        requests.send(()).expect("the generator threads outlive the world");
    }
}

impl Drop for Generators {
    /// Lets them finish the chunks they're at, but no others. They have the land, and with it the world's file, which nobody
    /// could open again until then.
    fn drop(&mut self) {
        self.requests = None;
        // If one of them crashed, that was told already.
        *self.todo.lock().unwrap_or_else(PoisonError::into_inner) = Todo::default();
        self.threads.drain(..).for_each(|thread| drop(thread.join()));
    }
}

pub struct ChunkManager {
    land: Arc<Land>,
    load_radius: i32,
    loaded: HashMap<ChunkPos, Arc<Chunk>>,
    /// The others in memory. Of those that are only seen from afar, `Land` has what they look like, and that's all.
    stored: HashMap<ChunkPos, Stored>,
    /// Those of them whose blocks may be let go of, if they still can be by then.
    idle: Queue,
    /// Those of them that are needed where the players are, as by `is_by_loaded`, so they aren't in `idle`: there can be more of
    /// them than are kept there. Some may be gone since.
    needed: HashSet<ChunkPos>,
    /// Those of them that are yet to be packed.
    unpacked: Vec<ChunkPos>,
    /// Whether it only has what a server told of. Then there are no others than those that are loaded.
    is_told: bool,
    /// Those that are yet to be saved as they are now.
    dirty: HashSet<ChunkPos>,
    /// The chunks that the players are in. None of them are there until it's first streamed.
    centers: Vec<ChunkPos>,
    /// These stay loaded however far away the players are, and whether they're others since chunks were last asked for.
    kept: HashSet<ChunkPos>,
    keeps_others: bool,
    /// Those, and all within `MARGIN` of them. It's looked up for much of the far view in a tick.
    by_kept: HashSet<ChunkPos>,
    /// Still to be asked for, farthest first.
    wanted: Vec<ChunkPos>,
    /// Since when those of them are needed that aren't in memory or asked for.
    since: HashMap<ChunkPos, Instant>,
    /// Asked of the generator threads, but not back yet.
    pending: HashSet<ChunkPos>,
    /// What's only for the far view.
    far: FarAsked,
    unseen: Unseen,
    /// Those that someone asked to have in memory, but that aren't there yet.
    absent: HashSet<ChunkPos>,
    todo: Arc<Mutex<Todo>>,
    generators: Generators,
    done: Receiver<(ChunkPos, Done)>,
    /// What happened since that was last told.
    events: Vec<ChunkEvent>,
    /// How many of those `World` was told of.
    told_world: usize,
    /// Chunks that weren't loaded when something about them was noted, since that was last told.
    noted: HashSet<ChunkPos>,
    /// Chunks that `ChunkEvent::Changed` is yet to be told of.
    changed: HashSet<ChunkPos>,
}

impl ChunkManager {
    pub fn new(land: Arc<Land>, load_radius: i32) -> Self {
        let (mut manager, requests, done) = Self::idle(land, load_radius);
        let requests = Arc::new(Mutex::new(requests));
        for thread in 0..GENERATOR_THREADS {
            let (rx, tx, land, todo) = (requests.clone(), done.clone(), manager.land.clone(), manager.todo.clone());
            let generator = crate::background::spawn("generator", move || {
                // This doesn't hold on to it: a tick may wait for it.
                let next = || todo.lock().unwrap().next(thread);
                // Until nobody's there for it.
                while rx.lock().unwrap().recv().is_ok() {
                    while let Some(asked) = next() {
                        if tx.send((asked.pos, do_it(&land, asked))).is_err() {
                            return;
                        }
                    }
                }
            });
            manager.generators.threads.push(generator);
        }
        manager
    }

    /// One that generates nothing, for a client. It's told what to `load`, and what to `evict`.
    pub fn told(land: Arc<Land>, load_radius: i32) -> Self {
        Self { is_told: true, ..Self::idle(land, load_radius).0 }
    }

    /// Also returns what says that there's more for generators to do, and where those send what they did.
    fn idle(land: Arc<Land>, load_radius: i32) -> (Self, Receiver<()>, Sender<(ChunkPos, Done)>) {
        let (requests, asked) = channel();
        let (does, done) = channel();
        let todo = Arc::<Mutex<Todo>>::default();
        let manager = Self {
            land,
            load_radius,
            loaded: HashMap::default(),
            stored: HashMap::default(),
            idle: Queue::default(),
            needed: HashSet::default(),
            unpacked: Vec::new(),
            is_told: false,
            dirty: HashSet::default(),
            centers: Vec::new(),
            kept: HashSet::default(),
            by_kept: HashSet::default(),
            keeps_others: false,
            wanted: Vec::new(),
            since: HashMap::default(),
            pending: HashSet::default(),
            far: FarAsked::default(),
            unseen: Unseen::default(),
            absent: HashSet::default(),
            todo: todo.clone(),
            generators: Generators { todo, requests: Some(requests), threads: Vec::new() },
            done,
            events: Vec::new(),
            told_world: 0,
            noted: HashSet::default(),
            changed: HashSet::default(),
        };
        (manager, asked, does)
    }

    /// The file that has the chunks that aren't in memory, if there's one.
    pub(crate) fn shelf(&self) -> Option<&Arc<Shelf>> {
        self.land.filed.shelf()
    }

    /// From now on, what isn't in memory is in this file.
    pub(crate) fn keep_on(&self, shelf: Arc<Shelf>) {
        self.land.filed.keep_on(shelf);
    }

    /// What a chunk looks like from afar, now that someone sees it or it's in memory. That may be known already.
    /// `as_guessed` is whether it was just generated.
    pub(crate) fn know(&mut self, pos: ChunkPos, surveyed: Surveyed, as_guessed: bool) {
        if !self.land.has(pos) {
            self.unseen.came(pos);
        }
        self.land.add(pos, surveyed, as_guessed);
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

    /// Whether it only has what a server told of.
    pub fn is_told(&self) -> bool {
        self.is_told
    }

    /// Whether it's in memory, loaded or not. There may still be one: see `World::exists`.
    pub fn has(&self, pos: &ChunkPos) -> bool {
        self.loaded.contains_key(pos) || self.stored.contains_key(pos)
    }

    /// Where those in memory are.
    pub fn in_memory(&self) -> impl Iterator<Item = &ChunkPos> {
        self.loaded.keys().chain(self.stored.keys())
    }

    /// One in memory as it is now, loaded or not.
    pub fn known(&self, pos: &ChunkPos) -> Option<Arc<Chunk>> {
        self.loaded.get(pos).cloned().or_else(|| Some(self.stored.get(pos)?.chunk()))
    }

    /// One in memory as it is now, loaded or not. It may still have to be unpacked, for another thread.
    pub(crate) fn share(&self, pos: &ChunkPos) -> Option<Stored> {
        self.loaded.get(pos).cloned().map(Stored::Whole).or_else(|| self.stored.get(pos).cloned())
    }

    /// All chunks there are, as they are now, for another thread too.
    pub(crate) fn all(&self) -> AllChunks {
        let loaded = self.loaded.iter().map(|(pos, chunk)| (*pos, Stored::Whole(chunk.clone())));
        let here = loaded.chain(self.stored.iter().map(|(pos, stored)| (*pos, stored.clone()))).collect();
        AllChunks { here, shelf: self.shelf().cloned() }
    }

    /// Whether there's a chunk, wherever it's kept.
    pub(crate) fn exists(&self, pos: &ChunkPos) -> bool {
        let is_kept = |shelf: &Arc<Shelf>| shelf.has(*pos).unwrap_or_else(|error| panic!("{error}"));
        self.has(pos) || self.land.has(*pos) || self.shelf().is_some_and(is_kept)
    }

    /// The blocks of a chunk as they are now, wherever it's kept. It takes a moment if it isn't loaded.
    pub(crate) fn blocks(&self, pos: &ChunkPos) -> Option<Arc<Chunk>> {
        self.known(pos).or_else(|| read_blocks(self.shelf()?, *pos))
    }

    /// One that isn't in memory, to be put there with all that's kept by chunk, if there is one.
    pub(crate) fn read(&self, pos: &ChunkPos) -> Option<Restored> {
        if self.has(pos) || self.is_absent(pos) {
            return None;
        }
        self.shelf()?.restored(*pos, true, !self.land.has(*pos)).unwrap_or_else(|error| panic!("{error}"))
    }

    /// Those that have to be saved again.
    pub fn unsaved(&mut self) -> &mut HashSet<ChunkPos> {
        &mut self.dirty
    }

    /// One that's loaded or not, to change it.
    pub fn edit(&mut self, pos: &ChunkPos) -> Option<&mut Chunk> {
        let chunk = match self.loaded.get_mut(pos) {
            Some(chunk) => chunk,
            None => {
                let stored = self.stored.get_mut(pos)?;
                if matches!(stored, Stored::Packed(_)) {
                    self.unpacked.push(*pos);
                }
                stored.unpack()
            }
        };
        if !self.is_told {
            self.dirty.insert(*pos);
        }
        Some(Arc::make_mut(chunk))
    }

    /// One of its blocks was changed.
    pub(crate) fn note_change(&mut self, pos: ChunkPos, before: Block, now: Block) {
        if !self.is_told && crate::ways::matters(before, now) {
            self.changed.insert(pos);
        }
    }

    /// Whether a chunk is in memory, or known not to be there yet. If neither, it's read in the background, and soon is one of
    /// those: for what can wait. It may be let go of again, so keep asking.
    pub(crate) fn bring(&mut self, pos: ChunkPos) -> bool {
        if self.has(&pos) || self.absent.contains(&pos) || self.shelf().is_none() {
            return true;
        }
        if !self.pending.contains(&pos) && self.far.pending.insert(pos) {
            self.todo.lock().unwrap().far.push_back(vec![Asked { pos, what: Wanted::Kept, since: Instant::now() }]);
            self.generators.ask();
        }
        false
    }

    /// Whether it's known that there's no such chunk yet.
    pub(crate) fn is_absent(&self, pos: &ChunkPos) -> bool {
        self.absent.contains(pos)
    }

    /// Make a chunk where there's none, right now, to be `add`ed.
    pub(crate) fn make(&self, pos: ChunkPos) -> Option<Made> {
        (!self.has(&pos)).then(|| make(&self.land, pos, false).unwrap_or_else(|error| panic!("{error}")))
    }

    /// There's a chunk now that was just generated. It isn't loaded.
    pub(crate) fn add(&mut self, pos: ChunkPos, chunk: Stored) {
        self.events.push(ChunkEvent::Generated(pos));
        self.dirty.insert(pos);
        self.absent.remove(&pos);
        self.restore(pos, chunk);
    }

    /// The same, for one from a save.
    pub(crate) fn restore(&mut self, pos: ChunkPos, chunk: Stored) {
        if matches!(chunk, Stored::Whole(_)) {
            self.unpacked.push(pos);
        }
        self.store(pos, chunk);
        self.note(pos);
    }

    fn store(&mut self, pos: ChunkPos, chunk: Stored) {
        self.stored.insert(pos, chunk);
        if self.is_by_loaded(&self.centers, pos) {
            self.needed.insert(pos);
        } else {
            self.idle.add(pos);
        }
    }

    /// Those that were needed may be idle, now that the players or what's kept are elsewhere.
    fn sort_needed(&mut self) {
        let needed = std::mem::take(&mut self.needed);
        let there = needed.into_iter().filter(|pos| self.stored.contains_key(pos));
        let (needed, idle): (_, HashSet<_>) = there.partition(|pos| self.is_by_loaded(&self.centers, *pos));
        self.needed = needed;
        self.stay_idle(idle);
    }

    /// Whether what's kept by chunk may be needed of one, as it's so close to those that are loaded: rivers and trees go on
    /// over borders.
    fn is_by_loaded(&self, centers: &[ChunkPos], pos: ChunkPos) -> bool {
        chunks_from(centers, pos) <= (self.load_radius + 2 * MARGIN).pow(2) || self.by_kept.contains(&pos)
    }

    /// Whether someone in these chunks sees one, if only from afar, or it's by one that's loaded for what's in it.
    fn is_seen(&self, centers: &[ChunkPos], pos: ChunkPos) -> bool {
        let radius = self.far.radius.max(self.load_radius) + MARGIN;
        chunks_from(centers, pos) <= radius.pow(2) || self.by_kept.contains(&pos)
    }

    /// Look at a few chunks for whether someone in these can still see them. Returns some that nobody could for the longest,
    /// to be `let_go` of.
    pub(crate) fn find_unseen(&mut self, centers: &[ChunkPos]) -> Vec<ChunkPos> {
        for pos in (0..UNSEEN_LOOKS).flat_map(|_| self.unseen.look()).collect::<Vec<_>>() {
            if self.land.has(pos) && !self.is_loaded(&pos) && !self.is_seen(centers, pos) {
                self.unseen.queue.add(pos);
            }
        }
        self.unseen.queue.next(SPARE)
    }

    /// All that are known of, but aren't loaded.
    pub(crate) fn not_loaded(&self) -> Vec<ChunkPos> {
        self.unseen.everywhere().filter(|pos| self.land.has(*pos) && !self.is_loaded(pos)).collect()
    }

    /// Some whose blocks have been in memory for the longest without being loaded, for `let_go_of_blocks`, unless there are
    /// only a few.
    pub(crate) fn find_idle(&mut self) -> Vec<ChunkPos> {
        self.idle.next(SPARE_BLOCKS)
    }

    /// These may still be, later.
    pub(crate) fn stay_idle(&mut self, some: impl IntoIterator<Item = ChunkPos>) {
        some.into_iter().for_each(|pos| self.idle.add(pos));
    }

    /// One that's on its way may be from before what was saved.
    fn is_on_way(&self, pos: &ChunkPos) -> bool {
        self.pending.contains(pos) || self.far.pending.contains(pos)
    }

    /// Don't have the blocks of these in memory, or anything else that's kept by chunk, but for what they look like from afar.
    /// Those that are needed stay. All of them have to be in the world's file as they are now. Returns how many it let go of.
    pub(crate) fn let_go_of_blocks(&mut self, centers: &[ChunkPos], some: Vec<ChunkPos>) -> usize {
        let some = some.into_iter().filter(|pos| self.stored.contains_key(pos));
        let (needed, rest): (Vec<_>, Vec<_>) = some.partition(|pos| self.is_by_loaded(centers, *pos));
        self.needed.extend(needed);
        let (stay, go): (Vec<_>, Vec<_>) = rest.into_iter().partition(|pos| self.is_on_way(pos));
        self.stay_idle(stay);
        go.iter().for_each(|pos| self.drop_blocks(pos));
        go.len()
    }

    fn drop_blocks(&mut self, pos: &ChunkPos) {
        if self.stored.remove(pos).is_some() {
            self.noted.remove(pos);
            self.events.push(ChunkEvent::Noted { pos: *pos, kept: false });
        }
    }

    /// Know nothing of these any more that nobody in `centers` sees, but for those that are loaded. All of them have to be in the
    /// world's file as they are now. Returns how many it let go of.
    pub(crate) fn let_go(&mut self, centers: &[ChunkPos], some: &[ChunkPos]) -> usize {
        let is_there = |pos: &ChunkPos| self.land.has(*pos) && !self.is_loaded(pos);
        let goes = |pos: &ChunkPos| is_there(pos) && !self.is_on_way(pos) && !self.is_seen(centers, *pos);
        let gone: Vec<_> = some.iter().copied().filter(goes).collect();
        for pos in &gone {
            self.drop_blocks(pos);
            self.unseen.went(*pos);
        }
        self.land.let_go(&gone);
        gone.len()
    }

    /// Look for what's missing in the far view again, as chunks may be gone though nobody moved.
    pub(crate) fn look_far_again(&mut self) {
        self.far.next = 0;
    }

    /// Pack this many of those that aren't loaded.
    pub(crate) fn pack(&mut self, most: usize) {
        for _ in 0..most {
            let Some(pos) = self.unpacked.pop() else { break };
            if let Some(stored) = self.stored.get_mut(&pos)
                && let Stored::Whole(chunk) = stored
            {
                *stored = Stored::packed(chunk);
            }
        }
    }

    /// Something that's kept by chunk was noted of one that may not be loaded, so it won't be evicted. If it isn't by the
    /// time that others are, it's told of.
    pub fn note(&mut self, pos: ChunkPos) {
        if !self.is_loaded(&pos) {
            self.noted.insert(pos);
        }
    }

    /// Take one that isn't loaded, to `load` it.
    pub fn take_stored(&mut self, pos: &ChunkPos) -> Option<Arc<Chunk>> {
        Some(self.stored.remove(pos)?.chunk())
    }

    /// If it's loaded already, this is what it's like now.
    pub fn load(&mut self, pos: ChunkPos, chunk: Arc<Chunk>) {
        if self.loaded.insert(pos, chunk).is_none() {
            self.events.push(ChunkEvent::Loaded(pos));
        }
    }

    pub fn evict(&mut self, pos: &ChunkPos) {
        if let Some(chunk) = self.loaded.remove(pos) {
            self.events.push(ChunkEvent::Evicted { pos: *pos, chunk: chunk.clone(), kept: !self.is_told });
            if !self.is_told {
                self.store(*pos, Stored::Whole(chunk));
                self.unpacked.push(*pos);
            }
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
            self.by_kept = kept.iter().flat_map(|pos| pos.within(MARGIN)).collect();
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

    /// The first step of streaming: what was generated since the last time, and what's to be `load`ed. It doesn't block,
    /// unless it `waits`.
    pub(crate) fn arrived(&mut self, centers: &[ChunkPos], waits: bool) -> Arrived {
        let done: Vec<_> =
            if waits { self.done.iter().take(self.asked()).collect() } else { self.done.try_iter().collect() };
        let mut arrived = Arrived::default();
        for (pos, done) in done {
            self.far.pending.remove(&pos);
            if matches!(done, Done::Absent | Done::Seen(_)) {
                match done {
                    // It may have been needed at once meanwhile. That's the one that counts.
                    Done::Seen(surveyed) if !self.land.has(pos) => self.know(pos, surveyed, false),
                    Done::Seen(_) => {}
                    _ => _ = self.absent.insert(pos),
                }
                // Its blocks may be needed after all by now, and nobody else asked for them.
                if self.pending.remove(&pos) {
                    self.wanted.push(pos);
                }
                if self.absent.contains(&pos) || self.is_by_loaded(centers, pos) {
                    self.far.next = 0;
                }
                continue;
            }
            if self.pending.remove(&pos) {
                arrived.wanted.push(pos);
            }
            match done {
                // It may have been needed at once meanwhile. That's the one that counts.
                Done::Made(made) if !self.has(&pos) => arrived.new.push((pos, *made)),
                Done::Restored(restored) if !self.has(&pos) => arrived.restored.push((pos, *restored)),
                Done::Made(_) | Done::Restored(_) | Done::Whole | Done::Absent | Done::Seen(_) => {}
                // To go on without it would be to lose what's there.
                Done::Failed(error) => panic!("{error}"),
                Done::Unpacked(packed, chunk) => {
                    // Unless it was changed meanwhile.
                    if let Some(stored) = self.stored.get_mut(&pos)
                        && matches!(stored, Stored::Packed(now) if Arc::ptr_eq(now, &packed))
                    {
                        *stored = Stored::Whole(Arc::new(chunk));
                        // It may not be wanted any more.
                        self.unpacked.push(pos);
                    }
                }
            }
        }
        let from = |pos: &ChunkPos| (chunks_from(centers, *pos), pos.x, pos.z);
        arrived.new.sort_by_key(|(pos, _)| from(pos));
        arrived.wanted.sort_by_key(from);
        arrived.wanted.retain(|pos| self.stays(centers, pos) && !self.is_loaded(pos));
        arrived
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
        self.sort_needed();
        for pos in std::mem::take(&mut self.noted) {
            if !self.is_loaded(&pos) {
                self.events.push(ChunkEvent::Noted { pos, kept: self.has(&pos) });
            }
        }
        self.wanted = centers.iter().flat_map(|center| center.within(self.load_radius)).collect();
        if centers.len() > 1 {
            self.wanted.sort_by_key(|pos| chunks_from(centers, *pos));
        }
        self.wanted.extend(&self.kept);
        self.wanted.reverse();
        let (now, before) = (Instant::now(), std::mem::take(&mut self.since));
        let is_asked = |pos: &ChunkPos| self.pending.contains(pos) || self.far.pending.contains(pos);
        let missing = self.wanted.iter().filter(|pos| !self.has(pos) && !is_asked(pos));
        self.since = missing.map(|pos| (*pos, before.get(pos).copied().unwrap_or(now))).collect();
        self.far.next = 0;
        true
    }

    /// Count what's waiting from now on: until now, nobody was there to wait for it.
    pub(crate) fn wait_from_now(&mut self) {
        let now = Instant::now();
        self.since.values_mut().for_each(|since| *since = now);
    }

    /// Have there be chunks this far around the players, in chunks, though they aren't loaded.
    pub fn see_far(&mut self, radius: i32) {
        let around =
            if radius > 0 { in_groups(ChunkPos::new(0, 0).within(radius), ChunkPos::new(0, 0)) } else { Vec::new() };
        self.far = FarAsked { radius, around, next: 0, ..std::mem::take(&mut self.far) };
    }

    /// How many the generator threads are yet to give back.
    fn asked(&self) -> usize {
        self.pending.len() + self.far.pending.len()
    }

    /// Whether there are chunks as far around the players as they can see.
    pub fn has_far(&self) -> bool {
        self.far.next == self.far.around.len() && self.far.pending.is_empty()
    }

    /// Ask for some that are missing in the far view.
    fn ask_far(&mut self) {
        let mut groups: HashMap<(usize, i32, i32), Vec<Asked>> = HashMap::default();
        let mut order = Vec::new();
        for _ in 0..FAR_LOOKS {
            if self.far.pending.len() >= MAX_FAR_PENDING {
                break;
            }
            let Some(&off) = self.far.around.get(self.far.next) else { break };
            self.far.next += 1;
            for i in 0..self.centers.len() {
                let center = self.centers[i];
                let pos = ChunkPos::new(center.x + off.x, center.z + off.z);
                let is_near = self.is_by_loaded(&self.centers, pos);
                let is_there = if is_near { self.has(&pos) } else { self.land.has(pos) };
                if !is_there && !self.pending.contains(&pos) && self.far.pending.insert(pos) {
                    let group = (i, off.x.div_euclid(GROUP), off.z.div_euclid(GROUP));
                    let all = groups.entry(group).or_insert_with(|| {
                        order.push(group);
                        Vec::new()
                    });
                    let what = if is_near { Wanted::There { packs: true } } else { Wanted::Seen };
                    all.push(Asked { pos, what, since: Instant::now() });
                }
            }
        }
        for group in order.iter().filter_map(|group| groups.remove(group)) {
            self.todo.lock().unwrap().far.push_back(group);
            self.generators.ask();
        }
    }

    /// The last: ask for some that are missing.
    pub fn ask(&mut self) {
        self.pack(PACKS.max(self.unpacked.len() / PACK_WITHIN));
        while self.pending.len() < MAX_PENDING {
            let Some(pos) = self.wanted.pop() else { break };
            let since = self.since.remove(&pos).unwrap_or_else(Instant::now);
            if self.is_loaded(&pos) || !self.pending.insert(pos) {
                continue;
            }
            if self.far.pending.contains(&pos) {
                if self.todo.lock().unwrap().hurry(pos) {
                    self.generators.ask();
                }
            } else {
                let what = self.stored.get(&pos).cloned().map_or(Wanted::There { packs: false }, Wanted::Unpacked);
                self.todo.lock().unwrap().near.push_back(Asked { pos, what, since });
                self.generators.ask();
            }
        }
        if self.wanted.is_empty() {
            self.ask_far();
        }
        let todo = self.todo.lock().unwrap();
        let far: usize = todo.far.iter().map(Vec::len).sum();
        let begun: usize = todo.begun.iter().map(VecDeque::len).sum();
        metrics::CHUNKS_WAITING.set((self.since.len() + todo.near.len() + far + begun) as u64);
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

    /// The chunks that `take_events` is yet to tell something about that may matter to where animals can go.
    pub(crate) fn untold(&self) -> impl Iterator<Item = ChunkPos> {
        self.events.iter().filter_map(ChunkEvent::looks_new).chain(self.changed.iter().copied())
    }

    /// What happened since this was last asked.
    pub fn take_events(&mut self) -> Vec<ChunkEvent> {
        self.told_world = 0;
        let mut events = std::mem::take(&mut self.events);
        let mut changed: Vec<_> = self.changed.drain().collect();
        // Always in the same order.
        changed.sort_unstable_by_key(|pos| (pos.x, pos.z));
        events.extend(changed.into_iter().map(ChunkEvent::Changed));
        events
    }
}

/// What's generated in new land, for tests of that.
#[cfg(test)]
pub(crate) fn generated_for_a_test(seed: u32, pos: ChunkPos) -> Chunk {
    generator::make(&Land::new(seed), pos, false).chunk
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

    /// Have nothing in memory that nobody sees, right now: for when nobody plays on, as otherwise it goes bit by bit. If
    /// nobody's there, that's all that isn't loaded.
    pub(crate) fn let_go_of_chunks(&mut self) {
        let centers = if self.is_empty { Vec::new() } else { self.centers() };
        self.world.let_go_of_all(&centers);
    }

    /// Tell all who listen what happened to chunks.
    pub(crate) fn tell_of_chunks(&mut self) {
        let events = self.world.chunks.take_events();
        self.correct_lairs(events.iter().filter_map(|event| match event {
            ChunkEvent::Loaded(pos) => Some(*pos),
            _ => None,
        }));
        self.populations.hear(&events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heat::Ground;
    use crate::torus::AROUND;
    use crate::{Block, Sim, World, made};
    use glam::IVec3;

    const HERE: ChunkPos = ChunkPos { x: 0, z: 0 };
    /// So far off that nothing around the other is loaded.
    const AWAY: ChunkPos = ChunkPos { x: 20, z: 0 };
    const NOTHING: [Vec<&str>; 2] = [Vec::new(), Vec::new()];

    #[test]
    fn what_is_by_those_that_stay_loaded_is_needed_too() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let by = |chunks: &ChunkManager, x| chunks.is_by_loaded(&[HERE], ChunkPos::new(AWAY.x + x, AWAY.z));
        assert!(!by(&chunks, 0));
        chunks.keep(HashSet::from_iter([AWAY]));
        assert!(by(&chunks, 0) && by(&chunks, MARGIN) && by(&chunks, -MARGIN) && !by(&chunks, MARGIN + 1));
        chunks.keep(HashSet::default());
        assert!(!by(&chunks, 0));
    }

    #[test]
    fn nobody_has_the_land_any_more_once_the_world_is_gone() {
        let land = Arc::new(Land::new(1));
        let mut world = World::on_land(land.clone(), 2);
        world.stream(&[HERE]);
        assert!(!world.is_settled(), "chunks are still being made");
        drop(world);
        assert_eq!(Arc::strong_count(&land), 1);
    }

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
            ChunkEvent::Evicted { pos, .. } if pos == at => Some("evicted"),
            _ => None,
        };
        world.chunks.take_events().into_iter().filter_map(name).collect()
    }

    #[test]
    fn what_was_out_of_sight_the_longest_goes_first_and_only_a_few_at_a_time() {
        let mut queue = Queue::default();
        let at = |i: usize| ChunkPos::new(i as i32 % 100, i as i32 / 100);
        (0..SPARE).for_each(|i| queue.add(at(i)));
        assert!(queue.next(SPARE).is_empty(), "so many are kept");
        // Those that it has already stay where they are.
        (0..SPARE + LEAVES + 2).for_each(|i| queue.add(at(i)));
        assert_eq!(queue.next(SPARE), (0..LEAVES).map(at).collect::<Vec<_>>());
        assert_eq!(queue.next(SPARE), [at(LEAVES), at(LEAVES + 1)]);
        assert!(queue.next(SPARE).is_empty());
    }

    #[test]
    fn those_by_what_is_loaded_do_not_push_out_what_someone_brought() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 20);
        chunks.move_to(&[HERE]);
        let blocks = Stored::Whole(Arc::new(Chunk::default()));
        let needed = HERE.within(20 + 2 * MARGIN);
        assert!(needed.len() > SPARE_BLOCKS);
        let brought = ChunkPos::new(100, 0);
        chunks.store(brought, blocks.clone());
        needed.iter().for_each(|pos| chunks.store(*pos, blocks.clone()));
        let let_go = |chunks: &mut ChunkManager, centers: &[ChunkPos]| {
            (0..20).for_each(|_| {
                let some = chunks.find_idle();
                chunks.let_go_of_blocks(centers, some);
            });
        };
        let_go(&mut chunks, &[HERE]);
        assert!(chunks.has(&brought) && needed.iter().all(|pos| chunks.has(pos)));
        // Once nobody is near those, they go like all others.
        let away = [ChunkPos::new(200, 0)];
        chunks.move_to(&away);
        let_go(&mut chunks, &away);
        assert_eq!((chunks.in_memory().count(), chunks.needed.len()), (SPARE_BLOCKS, 0));
    }

    #[test]
    fn chunks_are_looked_at_by_area_around_the_world() {
        let mut unseen = Unseen::default();
        let far = AROUND / SIZE;
        // Two in one area, though one of them is a lap away, and two in others.
        let all = [(3, 3), (5 + far, 4), (20, 3), (-1, 3)].map(|(x, z)| ChunkPos::new(x, z));
        all.into_iter().for_each(|pos| unseen.came(pos));
        let looks = |unseen: &mut Unseen| -> Vec<_> {
            let there: Vec<_> = unseen.look().collect();
            (0..4).filter(|i| there.contains(&all[*i])).collect()
        };
        let mut round = [(); 3].map(|()| looks(&mut unseen));
        round.sort();
        assert_eq!(round, [vec![0, 1], vec![2], vec![3]]);
        [0, 2, 3].into_iter().for_each(|i| unseen.went(all[i]));
        assert_eq!([(); 2].map(|()| looks(&mut unseen)), [[0, 1], [0, 1]], "one is still there");
        unseen.went(all[1]);
        assert_eq!((unseen.look().count(), unseen.areas.len()), (0, 0));
    }

    #[test]
    fn what_is_near_is_done_before_what_is_far() {
        let mut todo = Todo::default();
        let since = Instant::now();
        let ask = |x: i32| Asked { pos: ChunkPos::new(x, 0), what: Wanted::There { packs: true }, since };
        todo.far.push_back([7, 8].map(ask).into());
        todo.far.push_back(vec![ask(9)]);
        todo.near.push_back(ask(1));
        // It came near meanwhile. The other one was already done.
        todo.hurry(ChunkPos::new(9, 0));
        todo.hurry(ChunkPos::new(6, 0));
        let mut next = |thread| todo.next(thread).map(|asked| asked.pos.x);
        assert_eq!([0, 0, 0, 0, 0].map(&mut next), [Some(1), Some(9), Some(7), Some(8), None]);
    }

    #[test]
    fn what_comes_near_is_done_first_though_a_thread_began_with_what_is_by_it() {
        let mut todo = Todo::default();
        let ask =
            |x: i32| Asked { pos: ChunkPos::new(x, 0), what: Wanted::There { packs: true }, since: Instant::now() };
        todo.far.push_back([1, 2, 3].map(ask).into());
        todo.far.push_back([4, 5].map(ask).into());
        assert_eq!(todo.next(0).unwrap().pos.x, 1);
        assert!(todo.hurry(ChunkPos::new(3, 0)));
        assert!(!todo.hurry(ChunkPos::new(1, 0)), "it's being done");
        // Any thread can do that. What isn't near is left to the one that began with it.
        let mut next = |thread| todo.next(thread).map(|asked| asked.pos.x);
        assert_eq!([1, 1, 0, 1, 0].map(&mut next), [Some(3), Some(4), Some(2), Some(5), None]);
    }

    #[test]
    fn chunks_do_not_wait_while_nobody_is_there() {
        let mut world = made::world(1, 3);
        world.chunks.move_to(&[HERE]);
        assert!(!world.chunks.since.is_empty(), "there's nothing here yet");
        let (count, joined) = (world.chunks.since.len(), Instant::now());
        world.chunks.wait_from_now();
        assert_eq!(world.chunks.since.len(), count);
        assert!(world.chunks.since.values().all(|since| *since >= joined));
    }

    #[test]
    fn all_that_happens_to_a_chunk_is_told_once() {
        let mut world = made::world(1, 1);
        assert_eq!(go(&mut world, HERE), ["generated", "loaded"]);
        assert!(happened(&mut world, HERE).is_empty());
        assert_eq!(go(&mut world, AWAY), ["evicted"]);
        assert_eq!(go(&mut world, HERE), ["loaded"], "it was generated before");
    }

    #[test]
    fn land_is_made_as_far_as_players_see_but_only_loaded_near_them() {
        const FAR: i32 = 5;
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let loaded = world.chunks.count();
        world.see_far(FAR);
        while !world.chunks.has_far() {
            world.stream(&[HERE]);
            // The nearest first.
            let there: Vec<_> = HERE.within(FAR).iter().map(|pos| world.chunks.has(pos)).collect();
            let after = there.iter().skip_while(|&&is| is).filter(|&&is| is).count();
            assert!(after < MAX_FAR_PENDING, "{after}");
        }
        assert!(HERE.within(FAR).iter().all(|pos| world.chunks.has(pos) && world.land.has(*pos)));
        assert_eq!(world.chunks.count(), loaded);
        // Those that are needed after all are loaded as they are.
        let generated =
            |events: Vec<ChunkEvent>| events.iter().filter(|e| matches!(e, ChunkEvent::Generated(_))).count();
        world.chunks.take_events();
        world.see_far(0);
        go(&mut world, ChunkPos::new(HERE.x + 2, HERE.z));
        assert_eq!(generated(world.chunks.take_events()), 0);
    }

    #[test]
    fn chunks_stay_as_they_are_however_land_is_generated_later() {
        let mut sim = made::sim(1, 1);
        let p = IVec3::new(8, made::GROUND + 30, 8);
        sim.world.set(p, Block::Planks);
        sim.world.survey(usize::MAX);
        let before: Vec<_> =
            sim.world.chunks.in_memory().map(|&pos| (pos, sim.world.known_chunk(pos).unwrap())).collect();
        // A version of the game that makes other land.
        let other = Arc::new(Land::new(1));
        assert_ne!(other.top(8, 8), sim.world.land.top(8, 8));
        let save = sim.save().reread().unwrap();
        let mut world = Sim::load_on(&save, 1, Some(other)).unwrap().world;
        for to in [HERE, AWAY, HERE] {
            go(&mut world, to);
            for (pos, chunk) in &before {
                let now = world.known_chunk(*pos).unwrap();
                // Grass may grow meanwhile.
                let is_grass = |b: Block| b == Block::Air || b.is_tall_grass() || b.is_grass_top();
                assert!(now.unlike(chunk).iter().all(|c| is_grass(c.1) && is_grass(c.2)), "{pos:?}");
                assert_eq!(now.levels(), chunk.levels());
            }
            assert_eq!(world.land.ground(8, 8), sim.world.land.ground(8, 8));
        }
        // Only what's new is like that.
        assert!(!before.iter().any(|(pos, _)| *pos == AWAY));
        let there = generated_for_a_test(1, AWAY);
        assert!(world.known_chunk(AWAY).unwrap().unlike(&there).len() < 200);
    }

    #[test]
    fn chunks_that_are_not_loaded_are_packed_and_can_be_changed() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let (p, before) = (IVec3::new(8, made::GROUND + 30, 8), world.known_chunk(HERE).unwrap());
        go(&mut world, AWAY);
        let is_packed = |world: &World| matches!(world.chunks.stored[&HERE], Stored::Packed(_));
        world.chunks.pack(usize::MAX);
        assert!(is_packed(&world) && world.known_chunk(HERE).unwrap().runs() == before.runs());
        std::mem::take(world.chunks.unsaved());
        world.set(p, Block::Planks);
        assert_eq!(std::mem::take(world.chunks.unsaved()), HashSet::from_iter([HERE]));
        assert!(!is_packed(&world));
        world.chunks.pack(usize::MAX);
        assert!(is_packed(&world) && world.known_block(p) == Some(Block::Planks));
        go(&mut world, HERE);
        assert_eq!(world.at(p), Some(Block::Planks));
        assert!(world.chunks.make(HERE).is_none(), "there's only ever one");
    }

    #[test]
    fn chunks_that_were_unpacked_but_are_not_wanted_any_more_are_packed_again() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        go(&mut world, AWAY);
        world.chunks.pack(usize::MAX);
        // They turn back before it's there.
        world.stream(&[HERE]);
        go(&mut world, AWAY);
        world.chunks.pack(usize::MAX);
        let whole = world.chunks.stored.values().filter(|stored| matches!(stored, Stored::Whole(_)));
        assert_eq!(whole.count(), 0);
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
        world.make_chunk(AWAY);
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
            ("forage", forage.grows_in(pos)),
        ];
        let of_saved = [
            ("buried", world.buried.contains_key(&pos)),
            ("fills", world.fills.contains_key(&pos)),
            ("snowed", world.snowed.contains_key(&pos)),
            ("waters", world.waters.contains_key(&pos)),
            ("stripped", forage.stripped.contains_key(&pos)),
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
        world.grown.insert(pos, 0.0);
        world.grounds.insert(pos, Ground::default());
        world.soils.insert(pos, Default::default());
        world.forage.stripped.or_default(pos).insert(p);
        world.buried.or_default(pos);
        world.fills.or_default(pos);
        world.snowed.insert(pos, 0.0);
        world.waters.or_default(pos);
        world.tended.insert(pos, 0);
    }

    #[test]
    fn what_is_known_of_loaded_chunks_is_let_go_of_with_them() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        know_all(&mut world, HERE);
        let [of_loaded, of_saved] = known_of(&world, HERE);
        assert_eq!((of_loaded.len(), of_saved.len()), (9, 6), "{of_loaded:?} {of_saved:?}");
        go(&mut world, AWAY);
        assert_eq!(known_of(&world, HERE), [vec![], of_saved]);
        // What's in it is found again.
        go(&mut world, HERE);
        let found = known_of(&world, HERE)[0].clone();
        assert!(["turners", "animal beds", "forage"].iter().all(|name| found.contains(name)), "{found:?}");
    }

    #[test]
    fn what_is_known_where_there_is_no_chunk_is_let_go_of() {
        let mut world = made::world(1, 1);
        go(&mut world, HERE);
        let other = ChunkPos::new(-20, 0);
        world.buried.or_default(other);
        world.chunks.note(other);
        assert_eq!(known_of(&world, other), [vec![], vec!["buried"]]);
        go(&mut world, ChunkPos::new(1, 0));
        assert_eq!(known_of(&world, other), NOTHING);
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
