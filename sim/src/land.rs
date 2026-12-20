//! The land of a world. The seed only makes it the first time: every chunk that was generated is kept as it was then,
//! whatever later versions of the game would generate there. `World` has what happened to it since.
//!
//! This also knows what the land is like now where it isn't loaded, for what looks at it from afar: the map, the far
//! view, and animals.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, in_chunk, nth_column};
use crate::depths::SpiderNest;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::{HashMap, HashSet};
use crate::lairs::Lair;
use crate::places::PlaceSet;
use crate::rivers::{Deep, Meanwhile, Spring};
use crate::rock;
use crate::terrain::{Generated, Terrain};
use crate::torus::{laps, wrap_cell, wrap_chunk};
use crate::wire::{self, In, Out};
use crate::{Block, Flat, Point};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::{Arc, RwLock, TryLockError, TryLockResult};

/// What a file of land started with, before the seed, when that had its own.
const VERSION: &[u8] = b"taiga land 1\n";
/// How far leaves are from the trunk, at most, and how far over the end of it.
const REACH: i32 = 3;
const OVER: i32 = 2;

pub struct Land {
    pub seed: u32,
    /// Blocks that are no longer in the game, in land that was parsed. They're dirt now.
    pub unknown: BTreeSet<String>,
    /// What it's like where it hasn't been made yet.
    pub(crate) terrain: Box<dyn Terrain>,
    kept: RwLock<Kept>,
}

/// All of it by where it is in the middle of the world: see `torus`.
#[derive(Default)]
struct Kept {
    /// As they were generated, packed.
    chunks: HashMap<ChunkPos, Arc<[u8]>>,
    /// All of those, oldest first, and those that are yet to be saved.
    made: Vec<ChunkPos>,
    unsaved: Vec<ChunkPos>,
    /// The ways into caves.
    dens: Vec<Vec<IVec3>>,
    surveys: HashMap<ChunkPos, Arc<Survey>>,
    /// Chunks that no longer look like they did from afar, oldest first. These are where they were said to be.
    edits: Vec<ChunkPos>,
}

/// A chunk that was just generated, with all that's kept of it.
#[derive(Clone)]
pub(crate) struct Made {
    pub chunk: Chunk,
    packed: Arc<[u8]>,
    survey: Arc<Survey>,
    dens: Vec<Vec<IVec3>>,
}

impl Made {
    pub fn new(pos: ChunkPos, chunk: Chunk, dens: Vec<Vec<IVec3>>) -> Self {
        let packed = pack(&chunk, &dens).into();
        let survey = Arc::new(Survey::new(wrap_chunk(pos), &chunk));
        Self { chunk, packed, survey, dens }
    }
}

/// How much of its land a client was told of.
#[derive(Default)]
pub(crate) struct LandTold {
    /// How far it got in `Kept::made`, and all chunks that it was told of.
    made: usize,
    all: HashSet<ChunkPos>,
    edits: usize,
}

/// Chunks as they were generated, packed, with what they look like from afar if that's known. And what others look like now.
#[derive(Default)]
pub(crate) struct LandNews {
    made: Vec<(ChunkPos, Arc<[u8]>, Option<Arc<Survey>>)>,
    edited: Vec<(ChunkPos, Arc<Survey>)>,
}

/// What both a server and a client elsewhere know of the land: see `Message`.
#[derive(Default)]
pub(crate) struct LandKnown(HashMap<ChunkPos, Arc<[u8]>>);

impl LandKnown {
    /// A chunk as it was generated, if they know that.
    pub fn chunk(&self, pos: ChunkPos) -> Option<Chunk> {
        unpack(self.0.get(&wrap_chunk(pos))?)
    }

    /// What it looked like then, in bytes. Nothing if they don't know it.
    fn survey(&self, pos: ChunkPos) -> [Vec<u8>; 2] {
        self.chunk(pos).map_or_else(Default::default, |chunk| Survey::new(wrap_chunk(pos), &chunk).to_bytes())
    }
}

impl LandNews {
    pub fn write(&self, out: &mut Out, known: &mut LandKnown) {
        out.uint(self.made.len() as u64);
        for (pos, packed, _) in &self.made {
            out.int(pos.x.into());
            out.int(pos.z.into());
            out.bytes(packed);
            known.0.insert(*pos, packed.clone());
        }
        out.uint(self.edited.len() as u64);
        for (pos, survey) in &self.edited {
            out.int(pos.x.into());
            out.int(pos.z.into());
            let (was, now) = (known.survey(*pos), survey.to_bytes());
            (0..2).for_each(|i| out.patch(&was[i], &now[i]));
        }
    }

    pub fn read(from: &mut In, known: &mut LandKnown) -> Option<Self> {
        let mut news = Self::default();
        for _ in 0..from.count()? {
            let pos = ChunkPos::new(from.int()? as i32, from.int()? as i32);
            let packed: Arc<[u8]> = from.bytes()?.into();
            // It's quicker here than where it's needed.
            let survey = Arc::new(Survey::new(pos, &unpack(&packed)?));
            known.0.insert(pos, packed.clone());
            news.made.push((pos, packed, Some(survey)));
        }
        for _ in 0..from.count()? {
            let pos = ChunkPos::new(from.int()? as i32, from.int()? as i32);
            let [columns, rest] = known.survey(pos);
            let survey = Survey::of_bytes(&from.patch(&columns)?, &from.patch(&rest)?)?;
            news.edited.push((pos, Arc::new(survey)));
        }
        Some(news)
    }
}

/// A column of land, as seen from above, without trees, snow and ice.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Column {
    /// The y of the highest block, and what that is.
    y: u16,
    top: Block,
    /// The lowest that has been.
    lowest: u16,
    /// As `Chunk::level`.
    level: u16,
}

/// What a chunk is like now.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Survey {
    columns: Vec<Column>,
    /// The trees that grew there, and whether they still stand.
    trees: Vec<(Tree, bool)>,
    /// Those that have grown since.
    grown: Vec<Tree>,
    /// Where springs were.
    springs: Vec<(IVec3, Block)>,
}

/// Whether a block shows from afar as land, or as something that stands on it.
fn shows(chunk: &Chunk, x: i32, y: i32, z: i32, is_tree: bool) -> bool {
    let block = chunk.get(x, y, z);
    let passing = |b: Block| b.is_snow() || b.is_ice() || b.is_dug_out() || b.is_leaves();
    let beavers = |b: Block| matches!(b, Block::Lodge | Block::Branches | Block::Stump);
    let stays = |b: Block| b.is_solid() && !passing(b) && !beavers(b);
    if !block.is_log() {
        return stays(block);
    }
    // Trunks stand alone, and so do logs that lie in the forest. Trees are known separately.
    let lies = block.axis() != IVec3::Y && y > 0 && chunk.get(x, y - 1, z).is_ground();
    !lies
        && !is_tree
        && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| {
            let (x, z) = (x + dx, z + dz);
            let inside = (0..SIZE).contains(&x) && (0..SIZE).contains(&z);
            inside && stays(chunk.get(x, y, z)) && !chunk.get(x, y, z).is_ground()
        })
}

impl Survey {
    /// The columns, each as many bytes as the others, and the rest.
    fn to_bytes(&self) -> [Vec<u8>; 2] {
        let column = |c: &Column| {
            let ([a, b], [c_, d], [e, f]) = (c.y.to_le_bytes(), c.lowest.to_le_bytes(), c.level.to_le_bytes());
            let [g, h] = (c.top as u16).to_le_bytes();
            [a, b, c_, d, e, f, g, h]
        };
        let rest = wire::to_bytes(&(&self.trees, &self.grown, &self.springs));
        [self.columns.iter().flat_map(column).collect(), rest]
    }

    fn of_bytes(columns: &[u8], rest: &[u8]) -> Option<Self> {
        let (columns, more) = columns.as_chunks();
        let column = |&[a, b, c, d, e, f, g, h]: &[u8; 8]| {
            let [y, lowest, level, top] = [[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes);
            Some(Column { y, top: *Block::ALL.get(usize::from(top))?, lowest, level })
        };
        let columns = columns.iter().map(column).collect::<Option<Vec<_>>>()?;
        let (trees, grown, springs) = In(rest).get()?;
        let whole = more.is_empty() && columns.len() == (SIZE * SIZE) as usize;
        whole.then_some(Self { columns, trees, grown, springs })
    }

    fn columns(chunk: &Chunk, is_tree: impl Fn(i32, i32) -> bool) -> Vec<Column> {
        let all = (0..SIZE * SIZE).map(|i| (i / SIZE, i % SIZE));
        all.map(|(x, z)| {
            let column = chunk.column(x, z);
            let under_sky = chunk.under_sky(x, z);
            let shown = |y: &i32| under_sky[*y as usize] != Block::Air && shows(chunk, x, *y, z, is_tree(x, z));
            let y = (0..under_sky.len() as i32).rev().find(shown).unwrap_or(0);
            // A bed that ran dry isn't wet, whatever it was.
            let dry = !under_sky.iter().skip(y as usize + 1).any(|b| b.is_wet());
            let level = if dry { chunk.level(x, z).min(y) } else { chunk.level(x, z) };
            Column { y: y as u16, top: column[y as usize], lowest: y as u16, level: level as u16 }
        })
        .collect()
    }

    /// Of a chunk as it was generated.
    fn new(pos: ChunkPos, chunk: &Chunk) -> Self {
        let columns = Self::columns(chunk, |_, _| true);
        let (mut trees, mut springs) = (Vec::new(), Vec::new());
        let corner = IVec3::new(pos.x * SIZE, 0, pos.z * SIZE);
        for (i, column) in (0..).zip(&columns) {
            let (x, z) = (i / SIZE, i % SIZE);
            let p = corner + IVec3::new(x, column.y.into(), z);
            if column.top.is_spring() {
                springs.push((p, column.top));
            }
            let above = &chunk.column(x, z)[column.y as usize + 1..];
            let Some(species) = above.first().and_then(|&log| species(log, column.top)) else { continue };
            let height = above.iter().take_while(|&&b| b == species.log()).count() as i32 + species.tip();
            trees.push((Tree { x: p.x, y: p.y, z: p.z, height, species }, true));
        }
        Self { columns, trees, grown: Vec::new(), springs }
    }

    /// Of the same chunk after it changed.
    fn changed(&self, chunk: &Chunk, grown: Vec<Tree>) -> Self {
        let stands = |t: &Tree| {
            let column = chunk.column(t.x, t.z);
            t.trunk().all(|p| column.get(p.y as usize) == Some(&t.species.log()))
        };
        let trees: Vec<_> = self.trees.iter().map(|(t, _)| (*t, stands(t))).collect();
        let is_tree = |x: i32, z: i32| {
            let here = |t: &Tree| in_chunk(t.x, t.z) == (x, z);
            trees.iter().any(|(t, stands)| *stands && here(t)) || grown.iter().any(here)
        };
        let mut columns = Self::columns(chunk, is_tree);
        for (now, was) in columns.iter_mut().zip(&self.columns) {
            now.lowest = now.lowest.min(was.lowest);
        }
        Self { columns, trees, grown, springs: self.springs.clone() }
    }

    fn column(&self, x: i32, z: i32) -> Column {
        self.columns[nth_column(x, z)]
    }
}

/// The species of a tree whose trunk starts with this block, on this ground.
fn species(log: Block, ground: Block) -> Option<Species> {
    Some(match log {
        Block::SpruceLog => Species::Spruce,
        Block::ThinBirchLog => Species::Birch,
        Block::PineLog => Species::Pine,
        Block::LarchLog => Species::Larch,
        Block::ThinSpruceLog if ground == Block::BogMoss => Species::BogSpruce,
        Block::ThinSpruceLog => Species::YoungSpruce,
        Block::DeadLog => Species::Dead,
        _ => return None,
    })
}

/// Reads what `pack` wrote.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.bytes(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(self.u32()? as i32)
    }

    fn dens(&mut self) -> Option<Vec<Vec<IVec3>>> {
        (0..self.u8()?)
            .map(|_| (0..self.u16()?).map(|_| Some(IVec3::new(self.i32()?, self.i32()?, self.i32()?))).collect())
            .collect()
    }
}

/// How high the world used to be.
const OLD_HEIGHT: usize = 256;

/// So many of the same thing, by its number.
fn pack_run(number: u8, count: usize, out: &mut Vec<u8>) {
    for left in (1..=count).rev().step_by(256) {
        out.extend([number, (left.min(256) - 1) as u8]);
    }
}

fn pack_bytes(all: &[u8], out: &mut Vec<u8>) {
    all.chunk_by(|a, b| a == b).for_each(|run| pack_run(run[0], run.len(), out));
}

/// The ways into caves with their mouth in it, the names of the blocks that are in it, the levels of water, and then
/// runs of the same block. Last, if any of the levels doesn't fit a byte, how often that overflows.
pub(crate) fn pack(chunk: &Chunk, dens: &[Vec<IVec3>]) -> Vec<u8> {
    let mut out = vec![dens.len() as u8];
    for way in dens {
        out.extend((way.len() as u16).to_le_bytes());
        out.extend(way.iter().flat_map(|p| p.to_array()).flat_map(i32::to_le_bytes));
    }
    let mut numbers: HashMap<Block, u8> = HashMap::default();
    let mut names = Vec::new();
    let mut runs = Vec::new();
    for (block, count) in chunk.runs() {
        let number = *numbers.entry(block).or_insert_with(|| {
            names.push(block.name());
            names.len() as u8 - 1
        });
        pack_run(number, count, &mut runs);
    }
    out.push(names.len() as u8);
    for name in names {
        out.push(name.len() as u8);
        out.extend(name.as_bytes());
    }
    let [low, high] = [0, 1].map(|i| chunk.levels().iter().map(|l| l.to_le_bytes()[i]).collect::<Vec<_>>());
    pack_bytes(&low, &mut out);
    out.extend(runs);
    if high.iter().any(|&l| l > 0) {
        pack_bytes(&high, &mut out);
    }
    out
}

pub(crate) fn unpack(packed: &[u8]) -> Option<Chunk> {
    fn runs<T: Copy>(read: &mut Reader, len: usize, of: impl Fn(u8) -> Option<T>) -> Option<Vec<T>> {
        let mut all = Vec::with_capacity(len);
        // Land from before the world was higher ends early.
        while all.len() < len && !read.0.is_empty() {
            let (what, count) = (of(read.u8()?)?, usize::from(read.u8()?) + 1);
            all.extend(std::iter::repeat_n(what, count));
        }
        (all.len() <= len).then_some(all)
    }
    let mut read = Reader(packed);
    read.dens()?;
    let names = (0..read.u8()?).map(|_| {
        let len = read.u8()?;
        let name = std::str::from_utf8(read.bytes(len.into())?).ok()?;
        Some(Block::named(name).unwrap_or(Block::Dirt))
    });
    let names = names.collect::<Option<Vec<_>>>()?;
    let columns = (SIZE * SIZE) as usize;
    let low = runs(&mut read, columns, Some)?;
    let mut blocks = runs(&mut read, columns * HEIGHT as usize, |i| names.get(usize::from(i)).copied())?;
    let mut high = runs(&mut read, columns, Some)?;
    if blocks.len() == columns * OLD_HEIGHT {
        let sky = [Block::Air; HEIGHT as usize - OLD_HEIGHT];
        blocks = blocks.chunks(OLD_HEIGHT).flat_map(|column| [column, &sky]).flatten().copied().collect();
    }
    if high.is_empty() {
        high = vec![0; columns];
    }
    let whole = low.len() == columns && high.len() == columns && blocks.len() == columns * HEIGHT as usize;
    let levels = low.into_iter().zip(high).map(|(low, high)| u16::from_le_bytes([low, high])).collect();
    whole.then(|| Chunk::new(&blocks, levels))
}

/// What a lock guards, if it's free.
fn unless_busy<T>(lock: TryLockResult<T>) -> Option<T> {
    match lock {
        Ok(guard) => Some(guard),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Poisoned(_)) => panic!("a thread that used the land crashed"),
    }
}

/// How far to move a column by whole laps around the world, to get it the closest to a point.
fn laps_to(p: IVec2, to: Vec2) -> IVec2 {
    let off = to.floor().as_ivec2() - p;
    laps(off.x, off.y)
}

impl LandNews {
    pub(crate) fn add(&mut self, later: Self) {
        self.made.extend(later.made);
        self.edited.extend(later.edited);
    }
}

impl Land {
    pub fn new(seed: u32) -> Self {
        Self::on(seed, Box::new(Generated(seed)))
    }

    pub(crate) fn on(seed: u32, terrain: Box<dyn Terrain>) -> Self {
        Self { seed, unknown: BTreeSet::new(), terrain, kept: RwLock::default() }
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
            land.store(pos, Made::new(pos, chunk, Vec::new()));
        }
        Some(land)
    }

    /// Land that was saved: chunks, and what `take_unsaved` gave for them.
    pub(crate) fn saved(seed: u32, chunks: impl IntoIterator<Item = (ChunkPos, Vec<u8>)>) -> Result<Self, String> {
        let mut kept = Kept::default();
        for (pos, packed) in chunks {
            kept.dens.extend(Reader(&packed).dens().ok_or("the land is damaged")?);
            if kept.chunks.insert(pos, packed.into()).is_none() {
                kept.made.push(pos);
            }
        }
        Ok(Self { kept: RwLock::new(kept), ..Self::new(seed) })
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
            // Those of older worlds may be anywhere.
            chunks.push((wrap_chunk(ChunkPos::new(x, z)), packed.to_vec()));
        }
        Self::saved(seed, chunks)
    }

    /// The chunks that were generated since this was last asked, or all of them, packed.
    pub(crate) fn take_unsaved(&self, everything: bool) -> Vec<(ChunkPos, Arc<[u8]>)> {
        let kept = &mut *self.kept.write().unwrap();
        let unsaved = std::mem::take(&mut kept.unsaved);
        let all = if everything { kept.chunks.keys().copied().collect() } else { unsaved };
        all.into_iter().map(|pos| (pos, kept.chunks[&pos].clone())).collect()
    }

    fn store(&self, pos: ChunkPos, made: Made) {
        let pos = wrap_chunk(pos);
        let Made { packed, survey, dens, .. } = made;
        let kept = &mut *self.kept.write().unwrap();
        if kept.chunks.contains_key(&pos) {
            return;
        }
        kept.chunks.insert(pos, packed);
        kept.made.push(pos);
        kept.unsaved.push(pos);
        kept.dens.extend(dens);
        kept.surveys.insert(pos, survey);
    }

    fn kept_chunk(&self, pos: ChunkPos) -> Option<Chunk> {
        let pos = wrap_chunk(pos);
        let packed = self.kept.read().unwrap().chunks.get(&pos).cloned()?;
        // If it can't be read, it's as good as gone.
        unpack(&packed)
    }

    /// Whether a chunk has been generated.
    pub fn has(&self, pos: ChunkPos) -> bool {
        let pos = wrap_chunk(pos);
        self.kept.read().unwrap().chunks.contains_key(&pos)
    }

    /// A chunk as it was generated, or as it would be.
    pub fn chunk(&self, pos: ChunkPos) -> Chunk {
        self.kept_chunk(pos).unwrap_or_else(|| self.terrain.chunk(pos))
    }

    /// A chunk as it was generated. If it wasn't yet, it is now, and stays like that.
    pub(crate) fn make(&self, pos: ChunkPos) -> Chunk {
        let mut chunk = self.make_blocks(pos);
        chunk.find_lakes();
        chunk
    }

    fn make_blocks(&self, pos: ChunkPos) -> Chunk {
        let pos = wrap_chunk(pos);
        if let Some(chunk) = self.kept_chunk(pos) {
            // It's quicker here than where it's needed.
            if !self.kept.read().unwrap().surveys.contains_key(&pos) {
                self.add_survey(pos, &chunk);
            }
            return chunk;
        }
        let made = self.terrain.make(pos);
        let chunk = made.chunk.copy();
        self.store(pos, made);
        chunk
    }

    fn add_survey(&self, pos: ChunkPos, chunk: &Chunk) -> Arc<Survey> {
        let pos = wrap_chunk(pos);
        let survey = Arc::new(Survey::new(pos, chunk));
        // Not instead of one of what it's like now.
        self.kept.write().unwrap().surveys.entry(pos).or_insert(survey).clone()
    }

    /// What a chunk is like now, if it's been generated. What's in it is in the middle of the world.
    fn survey(&self, pos: ChunkPos) -> Option<Arc<Survey>> {
        let pos = wrap_chunk(pos);
        {
            let kept = self.kept.read().unwrap();
            if let Some(survey) = kept.surveys.get(&pos) {
                return Some(survey.clone());
            }
            kept.chunks.get(&pos)?;
        }
        Some(self.add_survey(pos, &self.kept_chunk(pos)?))
    }

    /// A chunk has changed, and is like this now, with these trees that grew.
    pub(crate) fn resurvey(&self, pos: ChunkPos, chunk: &Chunk, grown: Vec<Tree>) {
        let Some(before) = self.survey(pos) else { return };
        // Not all have to be as far around the world as the chunk is said to be.
        let grown = grown.into_iter().map(|t| t.moved(-laps(t.x, t.z))).collect();
        let now = before.changed(chunk, grown);
        if now != *before {
            let kept = &mut *self.kept.write().unwrap();
            kept.surveys.insert(wrap_chunk(pos), Arc::new(now));
            kept.edits.push(pos);
        }
    }

    /// What a client doesn't know yet, if this is how much it was told before: these chunks as they were made, as it's told
    /// of them now, and no more than `most` others. And as many of those that changed, as they look from afar.
    pub(crate) fn news(&self, told: &mut LandTold, now: impl Iterator<Item = ChunkPos>, most: usize) -> LandNews {
        let kept = self.kept.read().unwrap();
        let known = |pos: &ChunkPos| kept.chunks.contains_key(pos);
        let mut made: Vec<_> = now.map(wrap_chunk).filter(known).filter(|pos| told.all.insert(*pos)).collect();
        let first = made.len();
        while made.len() - first < most
            && let Some(&pos) = kept.made.get(told.made)
        {
            told.made += 1;
            if told.all.insert(pos) {
                made.push(pos);
            }
        }
        let made = made.into_iter().map(|pos| (pos, kept.chunks[&pos].clone(), kept.surveys.get(&pos).cloned()));
        let edited = kept.edits[told.edits..].iter().take(most);
        let edited: Vec<_> = edited.map(|pos| (*pos, kept.surveys[&wrap_chunk(*pos)].clone())).collect();
        told.edits += edited.len();
        LandNews { made: made.collect(), edited }
    }

    /// What a server told, unless another thread is using the land. Then it stays in `news`, to be tried again: a frame
    /// can't wait for threads that only run when there's time left.
    pub(crate) fn learn(&self, news: &mut LandNews) {
        if news.made.is_empty() && news.edited.is_empty() {
            return;
        }
        let Some(mut kept) = unless_busy(self.kept.try_write()) else { return };
        for (pos, packed, survey) in news.made.drain(..) {
            kept.chunks.insert(pos, packed);
            if let Some(survey) = survey {
                // What changed there may have been told first.
                kept.surveys.entry(pos).or_insert(survey);
            }
        }
        for (pos, survey) in news.edited.drain(..) {
            kept.surveys.insert(wrap_chunk(pos), survey);
            kept.edits.push(pos);
        }
    }

    /// All chunks that were ever generated here, oldest first, without the first so many.
    pub(crate) fn made_since(&self, known: usize) -> Vec<ChunkPos> {
        self.kept.read().unwrap().made[known..].to_vec()
    }

    /// Chunks that look different from afar now, without the first so many, which were known already.
    pub fn edits(&self, known: usize) -> Vec<ChunkPos> {
        self.kept.read().unwrap().edits[known..].to_vec()
    }

    /// The same, but none if another thread is changing the land, so that a frame doesn't wait for it.
    pub fn edits_unless_busy(&self, known: usize) -> Vec<ChunkPos> {
        unless_busy(self.kept.try_read()).map_or_else(Vec::new, |kept| kept.edits[known..].to_vec())
    }

    fn column(&self, x: i32, z: i32) -> Option<Column> {
        Some(self.survey(ChunkPos::of_block(x, z))?.column(x, z))
    }

    /// The y and the block of the top of the land in a column, or of what's built on it.
    pub fn top(&self, x: i32, z: i32) -> (i32, Block) {
        self.column(x, z).map_or_else(|| self.terrain.top(x, z), |c| (c.y.into(), c.top))
    }

    pub fn ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.y.into())
    }

    /// The same, but not of what's been built or raised.
    pub(crate) fn lowest_ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.lowest.into())
    }

    /// The rock that's in a column, and the y of the ground there, without what's been built or raised.
    pub fn rock(&self, x: i32, z: i32) -> (i32, rock::Column) {
        (self.lowest_ground(x, z), rock::Column::new(self.seed, x, z))
    }

    /// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.level(x, z), |c| c.level.into())
    }

    /// Whether there's water in a column.
    pub fn is_wet(&self, x: i32, z: i32) -> bool {
        self.column(x, z).map_or_else(|| self.terrain.is_wet(x, z), |c| c.y < c.level)
    }

    /// Whether there's deep water in a column as it's generated, as far as can be told quickly.
    pub(crate) fn seems_deep(&self, x: i32, z: i32) -> bool {
        self.terrain.seems_deep(x, z)
    }

    /// Where that leaves out deep water, in the whole world. It takes several seconds. `meanwhile` is as for
    /// `Terrain::also_deep`.
    pub(crate) fn also_deep(&self, meanwhile: &Meanwhile) -> Vec<Deep> {
        self.terrain.also_deep(meanwhile)
    }

    fn tree_if(&self, cell_x: i32, cell_z: i32, stands: bool) -> Option<Tree> {
        let laps = laps(cell_x * TREE_CELL, cell_z * TREE_CELL);
        let (cell_x, cell_z) = (wrap_cell(cell_x, TREE_CELL), wrap_cell(cell_z, TREE_CELL));
        let cell = |v: i32| v.div_euclid(TREE_CELL);
        match self.survey(ChunkPos::of_block(cell_x * TREE_CELL, cell_z * TREE_CELL)) {
            Some(survey) => {
                let grown = survey.grown.iter().filter(|_| stands).copied();
                let mut trees = grown.chain(survey.trees.iter().filter(|t| t.1 || !stands).map(|t| t.0));
                trees.find(|t| (cell(t.x), cell(t.z)) == (cell_x, cell_z))
            }
            None => self.terrain.tree(cell_x, cell_z),
        }
        .map(|tree| tree.moved(laps))
    }

    /// The tree that stands in a tree cell, if there is one.
    pub fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.tree_if(cell_x, cell_z, true)
    }

    /// The one that was generated there, also if it was felled.
    pub(crate) fn grown_tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.tree_if(cell_x, cell_z, false)
    }

    /// All the trees that were generated in a chunk, if it's been made.
    pub(crate) fn generated_trees(&self, pos: ChunkPos) -> Vec<Tree> {
        let laps = laps(pos.x * SIZE, pos.z * SIZE);
        self.survey(pos).map_or_else(Vec::new, |s| s.trees.iter().map(|t| t.0.moved(laps)).collect())
    }

    /// Where springs were generated in a chunk, if it's been made.
    pub(crate) fn springs(&self, pos: ChunkPos) -> Vec<(IVec3, Block)> {
        let laps = laps(pos.x * SIZE, pos.z * SIZE);
        let moved = |&(p, block): &(IVec3, Block)| (p + IVec3::new(laps.x, 0, laps.y), block);
        self.survey(pos).map_or_else(Vec::new, |s| s.springs.iter().map(moved).collect())
    }

    /// How much warmer the water in each column of a square usually is than other water, as in `Terrain::warm_in`.
    pub(crate) fn warm_in(&self, corner: (i32, i32), width: i32) -> Vec<f32> {
        let (warm, springs) = self.terrain.warm_in(corner, width);
        // Land from before there were hot springs has others instead.
        let is_cold = |s: &Spring| {
            let known = self.springs(ChunkPos::of_block(s.x, s.z));
            known.iter().any(|(p, block)| (p.x, p.z) == (s.x, s.z) && *block != s.tier.block())
        };
        if springs.iter().all(is_cold) { Vec::new() } else { warm }
    }

    /// Where a tree had leaves when it was generated, but for those that are more likely another tree's that stands.
    pub(crate) fn leaves(&self, tree: &Tree, stands: impl Fn(&Tree) -> bool) -> PlaceSet<IVec3> {
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        let around = (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))).filter(|&d| d != (0, 0));
        let others = around.filter_map(|(dx, dz)| self.grown_tree(cell.0 + dx, cell.1 + dz));
        let others: Vec<_> = others.filter(stands).collect();
        let Some(block) = tree.species.leaves() else { return PlaceSet::default() };
        let mut leaves = PlaceSet::default();
        if !self.has(ChunkPos::of_block(tree.x, tree.z)) {
            tree.put(self.seed, &mut |x, y, z, b| {
                if b.is_leaves() {
                    leaves.insert(IVec3::new(x, y, z));
                }
            });
            for other in others {
                other.put(self.seed, &mut |x, y, z, _| {
                    leaves.remove(&IVec3::new(x, y, z));
                });
            }
            return leaves;
        }
        // An older version may have made it, so it's only known from its blocks.
        let mut chunks: HashMap<ChunkPos, Option<Chunk>> = HashMap::default();
        let away = |t: &Tree, x: i32, z: i32| (t.x - x).pow(2) + (t.z - z).pow(2);
        let range = |v: i32| v - REACH..=v + REACH;
        for (x, z) in range(tree.x).flat_map(|x| range(tree.z).map(move |z| (x, z))) {
            let pos = ChunkPos::of_block(x, z);
            let Some(chunk) = chunks.entry(pos).or_insert_with(|| self.kept_chunk(pos)) else { continue };
            let nearer = |t: &&Tree| t.species.leaves() == Some(block) && away(t, x, z) < away(tree, x, z);
            let nearer: Vec<_> = others.iter().filter(nearer).collect();
            for y in tree.y + 1..=(tree.y + tree.height + OVER).min(HEIGHT - 1) {
                let is_others = |t: &&Tree| (t.y + 1..=t.y + t.height + OVER).contains(&y);
                if chunk.at(IVec3::new(x, y, z)) == block && !nearer.iter().any(is_others) {
                    leaves.insert(IVec3::new(x, y, z));
                }
            }
        }
        leaves
    }

    /// All places where dragons live. Finding out takes a while the first time.
    pub(crate) fn lairs(&self) -> Arc<Vec<Lair>> {
        self.terrain.lairs(0, crate::torus::AROUND)
    }

    /// The closest place to a point where a dragon lives, if there's one within so many blocks.
    pub(crate) fn lair_near(&self, at: Flat, far: f32) -> Option<Lair> {
        let lairs = self.terrain.lairs(at.z.floor() as i32, far.ceil() as i32);
        let away = |l: &Lair| l.middle().xz().distance(at);
        lairs.iter().copied().filter(|l| away(l) < far).min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// The closest place where cave spiders live, as seen from above, if there's one within so many blocks along x and z.
    pub(crate) fn nest_near(&self, at: Flat, far: i32) -> Option<SpiderNest> {
        let corner = at.floor().as_ivec2() - far;
        let nests = self.terrain.nests(corner.x, corner.y, 2 * far + 1).into_iter();
        let away = |n: &SpiderNest| at.distance(Point::from(n.at.as_vec3() + 0.5).xz());
        nests.min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// The ways into the caves where a bear could sleep, if that's within so far of a point, the nearest first.
    pub(crate) fn dens_near(&self, at: impl Into<Vec2>, distance: f32) -> Vec<Vec<IVec3>> {
        let at = at.into();
        let corner = (at - distance).floor().as_ivec2();
        let caves = self.terrain.caves(corner.x, corner.y, (distance * 2.0).ceil() as i32);
        let far = |way: &Vec<IVec3>| way.last().map_or(f32::MAX, |p| p.as_vec3().xz().distance(at));
        let mut dens: Vec<_> = caves.iter().filter_map(|c| c.den()).filter(|way| far(way) < distance).collect();
        let kept = self.kept.read().unwrap();
        dens.retain(|way| !kept.chunks.contains_key(&wrap_chunk(ChunkPos::of_block(way[0].x, way[0].z))));
        let nearest = |way: &Vec<IVec3>| {
            let first = way.first()?;
            let by = laps_to(IVec2::new(first.x, first.z), at);
            Some(way.iter().map(|p| p + IVec3::new(by.x, 0, by.y)).collect::<Vec<_>>())
        };
        dens.extend(kept.dens.iter().filter_map(nearest).filter(|way| far(way) < distance));
        dens.sort_by(|a, b| far(a).total_cmp(&far(b)));
        dens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Random;
    use crate::chunk::all_columns;
    use crate::fish;
    use crate::generate::{self, WATER_LEVEL};
    use crate::torus::AROUND;
    use crate::{Point, Sim, made};

    impl Land {
        fn saved_and_loaded(&self) -> Arc<Land> {
            let all = self.take_unsaved(true).into_iter().map(|(pos, packed)| (pos, packed.to_vec()));
            Arc::new(Land::saved(self.seed, all).unwrap())
        }
    }

    fn start() -> (Sim, IVec3) {
        let sim = made::sim(1, 2);
        let feet = sim.player.pos.floor().as_ivec3();
        let ground = sim.world.ground(feet.x, feet.z).unwrap();
        (sim, feet.with_y(ground))
    }

    fn square(middle: IVec3, by: i32) -> impl Iterator<Item = IVec3> {
        (-by..=by).flat_map(move |x| (-by..=by).map(move |z| middle + IVec3::new(x, 0, z)))
    }

    #[test]
    fn what_was_generated_is_known_from_its_blocks() {
        for seed in 1..4 {
            let land = Land::new(seed);
            let generated = Land::new(seed);
            for pos in ChunkPos::new(seed as i32 * 40, 0).within(6) {
                land.make(pos);
                let cells = SIZE / TREE_CELL;
                for (x, z) in (0..cells).flat_map(|x| (0..cells).map(move |z| (x, z))) {
                    let cell = (pos.x * cells + x, pos.z * cells + z);
                    assert_eq!(land.tree(cell.0, cell.1), generated.tree(cell.0, cell.1));
                }
                for (x, z) in pos.columns() {
                    assert_eq!(land.is_wet(x, z), generated.is_wet(x, z));
                    if land.is_wet(x, z) {
                        assert_eq!(land.level(x, z), generated.level(x, z));
                    }
                }
            }
        }
    }

    #[test]
    fn clients_learn_of_land_once_it_is_not_in_use() {
        let (server, client) = (Land::new(1), Land::new(1));
        let pos = ChunkPos::new(3, 4);
        server.make(pos);
        let mut news = server.news(&mut LandTold::default(), std::iter::empty(), usize::MAX);
        let used = client.kept.read().unwrap();
        client.learn(&mut news);
        assert!(!used.chunks.contains_key(&pos) && news.made.len() == 1);
        // What comes meanwhile isn't lost either.
        news.add(LandNews::default());
        drop(used);
        client.learn(&mut news);
        assert!(client.has(pos) && news.made.is_empty());
    }

    #[test]
    fn land_stays_as_it_was_generated() {
        // As a version that made other land would have.
        let column = "30*stone,30*clay\n";
        let odd = format!("land 1\nchunk 0 0\n{}", column.repeat((SIZE * SIZE) as usize));
        let land = Land::parse(&odd).unwrap();
        land.make(ChunkPos::new(1, 0));
        let packed = |all: Vec<(ChunkPos, Arc<[u8]>)>| all.into_iter().map(|(pos, packed)| (pos, packed.to_vec()));
        let mut saved: Vec<_> = packed(land.take_unsaved(false)).collect();
        assert_eq!(saved.len(), 2);
        // Only what's new is added.
        assert!(land.take_unsaved(false).is_empty());
        land.make(ChunkPos::new(5, -3));
        saved.extend(packed(land.take_unsaved(false)));
        assert!(saved.len() == 3 && land.take_unsaved(true).len() == 3);

        let loaded = Land::saved(1, saved.clone()).unwrap();
        for pos in [ChunkPos::new(0, 0), ChunkPos::new(1, 0), ChunkPos::new(5, -3)] {
            assert!(loaded.has(pos) && loaded.chunk(pos).runs() == land.chunk(pos).runs());
            assert_eq!(loaded.chunk(pos).levels(), land.chunk(pos).levels());
        }
        assert!(loaded.take_unsaved(false).is_empty());

        // As it was before worlds had one file. One that was cut short loses only what was being added.
        let mut file = [VERSION, &1u32.to_le_bytes()].concat();
        for (pos, packed) in &saved {
            file.extend([pos.x as u32, pos.z as u32, packed.len() as u32].into_iter().flat_map(u32::to_le_bytes));
            file.extend(packed);
        }
        let old = Land::load_old(&file).unwrap();
        assert!(old.chunk(ChunkPos::new(5, -3)).runs() == land.chunk(ChunkPos::new(5, -3)).runs());
        let short = Land::load_old(&file[..file.len() - 9]).unwrap();
        assert!(short.has(ChunkPos::new(1, 0)) && !short.has(ChunkPos::new(5, -3)));

        // The world is on it, and so is what looks at it from afar.
        let mut sim = Sim::load_on(&made::sim(1, 2).save(), 2, Some(Arc::new(loaded))).unwrap();
        assert_eq!(sim.world.land.top(8, 8), (59, Block::Clay));
        sim.world.prepare(8, 8);
        assert_eq!(sim.world.block(8, 59, 8), Some(Block::Clay));
    }

    /// Land from when the world was 256 blocks high has more sky now.
    #[test]
    fn old_land_and_high_water_load() {
        let mut chunk = generate::generate(1, ChunkPos::new(0, 0));
        let mut old = vec![0, 2];
        for name in [Block::Stone.name(), Block::Air.name()] {
            old.push(name.len() as u8);
            old.extend(name.as_bytes());
        }
        old.extend([WATER_LEVEL as u8, 255]);
        (0..SIZE * SIZE).for_each(|i| old.extend([0, i as u8 / 2, 1, 254 - i as u8 / 2]));
        let loaded = unpack(&old).unwrap();
        for (x, z) in all_columns() {
            assert_eq!((loaded.top(x, z), loaded.level(x, z)), ((x * SIZE + z) / 2, WATER_LEVEL));
        }
        assert!(unpack(&old[..old.len() - 2]).is_none());

        chunk.set(3, 400, 5, Block::Water);
        let loaded = unpack(&pack(&chunk, &[])).unwrap();
        assert!(loaded.runs() == chunk.runs() && loaded.levels() == chunk.levels());
        assert_eq!(loaded.level(3, 5), 400);
    }

    #[test]
    fn felled_trees_are_gone_from_afar() {
        let (mut sim, ground) = start();
        let cells = |pos: ChunkPos| {
            let all = (0..4).flat_map(|x| (0..4).map(move |z| (x, z)));
            all.map(move |(x, z)| (pos.x * 4 + x, pos.z * 4 + z))
        };
        let mut trees = ChunkPos::of_block(ground.x, ground.z)
            .within(2)
            .into_iter()
            .flat_map(cells)
            .filter_map(|(x, z)| sim.world.land.tree(x, z));
        let tree = trees.find(|t| t.species == Species::Spruce).expect("there's one");
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        let land = sim.world.land.clone();
        sim.world.take_away(&tree);
        sim.world.survey(usize::MAX);
        assert_eq!(land.tree(cell.0, cell.1), None);
        assert!(land.edits(0).contains(&ChunkPos::of_block(tree.x, tree.z)));

        // Also once it's been loaded.
        let loaded = Sim::load_on(&sim.save(), 2, Some(land.saved_and_loaded()));
        assert_eq!(loaded.unwrap().world.land.tree(cell.0, cell.1), None);
    }

    #[test]
    fn trees_that_grew_are_seen_from_afar_whichever_way_around_they_are_said_to_be() {
        let (sim, ground) = start();
        let (land, pos) = (&sim.world.land, ChunkPos::of_block(ground.x, ground.z));
        let cell = IVec2::new(ground.x, ground.z).div_euclid(IVec2::splat(TREE_CELL));
        let tree = Tree { species: Species::Birch, height: 5, x: ground.x, y: ground.y, z: ground.z };
        let around = ChunkPos::new(pos.x + AROUND / SIZE, pos.z - AROUND / SIZE);
        let mut chunk = land.chunk(pos);
        // So that it has changed each time.
        for (y, said) in [(200, pos), (210, around)] {
            chunk.set(3, y, 5, Block::Stone);
            land.resurvey(said, &chunk, vec![tree]);
            assert!(land.tree(cell.x, cell.y).is_some_and(|t| t.is_at(tree.x, tree.z)), "{said:?}");
        }
    }

    #[test]
    fn fish_live_where_there_is_water_now() {
        let (mut sim, ground) = start();
        assert!(!fish::is_deep(&sim.world.land, ground.x, ground.z));
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Water));
        }
        sim.world.survey(usize::MAX);
        let at = Vec2::new(ground.x as f32 + 0.5, ground.z as f32 + 0.5);
        assert!(fish::is_deep(&sim.world.land, ground.x, ground.z));
        assert_eq!(sim.world.level(ground.x, ground.z), ground.y);
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_some());
        for p in square(ground, 3) {
            (0..3).for_each(|y| sim.world.set(p - IVec3::Y * y, Block::Dirt));
        }
        sim.world.survey(usize::MAX);
        assert!(!sim.world.land.is_wet(ground.x, ground.z));
        assert!(sim.world.place_to_swim(at.into(), &mut Random(1)).is_none());
    }

    #[test]
    fn animals_go_by_the_ground_there_is_now() {
        let (mut sim, ground) = start();
        // A pit.
        for p in square(ground, 4) {
            (-12..=8).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
        }
        let y = |sim: &Sim| sim.world.place_to_stand(Point::from(ground.as_vec3() + 0.5)).map(|p| p.y as i32);
        assert_eq!(y(&sim), Some(ground.y - 12));
        // A hill.
        for p in square(ground, 4) {
            (-12..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Dirt));
        }
        assert_eq!(y(&sim), Some(ground.y + 21));
        // But a roof isn't one.
        for p in square(ground, 4) {
            (1..=20).for_each(|y| sim.world.set(p + IVec3::Y * y, Block::Air));
            sim.world.set(p + IVec3::Y * 4, Block::Dirt);
        }
        assert_eq!(y(&sim), Some(ground.y + 1));
    }
}
