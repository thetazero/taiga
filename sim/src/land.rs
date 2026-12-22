//! What the land of a world is like, seen from afar: for the map, the far view, and animals where nothing is loaded.
//!
//! Where there's a chunk, that's by a short summary of it as it is now, which is kept with it. The chunks themselves are
//! `ChunkManager`'s. Where there's none yet, it's a guess from the seed.

use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE, in_chunk, nth_column};
use crate::currents::{self, Borders, Within};
use crate::depths::SpiderNest;
use crate::generate::{Species, TREE_CELL, Tree};
use crate::hash::HashMap;
use crate::lairs::Lair;
use crate::rivers::{Deep, Meanwhile, STANDS, Spring};
use crate::rock;
use crate::terrain::{Generated, Terrain};
use crate::torus::{laps, wrap_cell, wrap_chunk};
use crate::wire::{self, In, Out};
use crate::{Block, Flat, Point};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock, TryLockError, TryLockResult};

pub struct Land {
    pub seed: u32,
    /// What it's like where there's no chunk yet.
    pub(crate) terrain: Box<dyn Terrain>,
    kept: RwLock<Kept>,
}

/// All of it by where it is in the middle of the world: see `torus`.
#[derive(Default)]
struct Kept {
    /// Of every chunk that there is.
    surveys: HashMap<ChunkPos, Latest>,
    /// The highest `Latest::number` there is.
    last: u64,
    /// The ways into caves with their mouth in them, if there are any.
    dens: HashMap<ChunkPos, Vec<Vec<IVec3>>>,
}

/// What a chunk is like now, and when it became that.
#[derive(Clone)]
struct Latest {
    survey: Arc<Survey>,
    /// Each time that one is new or has changed, it gets the next number. So what's new to someone is all with a higher
    /// number than they know.
    number: u64,
    /// Whether it was just generated, so that whoever had guessed what's there needn't look again.
    as_guessed: bool,
}

impl Kept {
    /// A chunk is like this now.
    fn put(&mut self, pos: ChunkPos, survey: Arc<Survey>, as_guessed: bool) {
        let before = self.surveys.get(&pos);
        if before.is_some_and(|before| before.survey == survey) {
            return;
        }
        let as_guessed = as_guessed && before.is_none();
        self.last += 1;
        self.surveys.insert(pos, Latest { survey, number: self.last, as_guessed });
    }

    /// Those that are new or have changed since a number, in no order.
    fn since(&self, number: u64) -> impl Iterator<Item = (&ChunkPos, &Latest)> {
        // Mostly there are none, and this is asked all the time.
        let all = (number < self.last).then_some(&self.surveys);
        all.into_iter().flatten().filter(move |(_, latest)| latest.number > number)
    }

    /// The same, but only those that don't look as anyone would guess. `known` is then up to date.
    fn edits(&self, known: &mut u64) -> Vec<ChunkPos> {
        let edits = self.since(std::mem::replace(known, self.last)).filter(|(_, latest)| !latest.as_guessed);
        edits.map(|(pos, _)| *pos).collect()
    }
}

/// A chunk that was just generated, with what's known of it.
pub(crate) struct Made {
    pub chunk: Chunk,
    /// The trees in it.
    pub trees: Vec<Tree>,
    /// The ways into caves.
    dens: Vec<Vec<IVec3>>,
    /// Where its rivers come from and go to.
    pub borders: Borders,
    pub currents: Within,
}

impl Made {
    pub fn new(pos: ChunkPos, chunk: Chunk, dens: Vec<Vec<IVec3>>, (borders, currents): (Borders, Within)) -> Self {
        let trees = trees_of(wrap_chunk(pos), &chunk);
        Self { chunk, trees, dens, borders, currents }
    }
}

/// How much of its land a client was told of.
#[derive(Default)]
pub(crate) struct LandTold {
    /// The `Latest::number` that each chunk had when it was told of that.
    chunks: HashMap<ChunkPos, u64>,
    /// Up to which number it was looked what's new, and what of that is still to be told, the oldest last.
    looked: u64,
    left: Vec<ChunkPos>,
}

/// What chunks look like from afar that a client doesn't know of yet, or that changed since, and `Latest::as_guessed`.
#[derive(Default)]
pub(crate) struct LandNews(Vec<(ChunkPos, Arc<Survey>, bool)>);

/// What both a server and a client elsewhere know of the land: see `Message`.
#[derive(Default)]
pub(crate) struct LandKnown(HashMap<ChunkPos, Arc<Survey>>);

impl LandNews {
    pub fn write(&self, out: &mut Out, known: &mut LandKnown) {
        out.uint(self.0.len() as u64);
        for (pos, survey, as_guessed) in &self.0 {
            out.int(pos.x.into());
            out.int(pos.z.into());
            out.uint((*as_guessed).into());
            let was = known.0.insert(*pos, survey.clone());
            let (was, now) = (was.map_or_else(Default::default, |was| was.to_bytes()), survey.to_bytes());
            (0..2).for_each(|i| out.patch(&was[i], &now[i]));
        }
    }

    pub fn read(from: &mut In, known: &mut LandKnown) -> Option<Self> {
        let mut all = Vec::new();
        for _ in 0..from.count()? {
            let pos = ChunkPos::new(from.int()? as i32, from.int()? as i32);
            let as_guessed = from.uint()? != 0;
            let was = known.0.get(&pos).map_or_else(Default::default, |was| was.to_bytes());
            let survey = Arc::new(Survey::of_bytes(&from.patch(&was[0])?, &from.patch(&was[1])?)?);
            known.0.insert(pos, survey.clone());
            all.push((pos, survey, as_guessed));
        }
        Some(Self(all))
    }
}

/// A column of land, as seen from above, without trees, snow and ice.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Column {
    /// The y of the highest block, and what that is.
    y: u16,
    top: Block,
    /// The y of the ground, under what's built on it: as `ground_of`.
    ground: u16,
    /// As `Chunk::level`.
    level: u16,
}

/// What a chunk is like now.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Survey {
    columns: Vec<Column>,
    /// The trees that stand there.
    trees: Vec<Tree>,
    /// Where springs are.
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

/// The y of the highest ground in a column, but for earth or stone right on top of something built, like a roof on walls.
/// 0 if there's none. A ledge or the roof of a cave is ground, however thin, unlike for `World::is_ground`: that's for
/// where to stand, and looks at what's beside it too, which can be in chunks that there aren't yet.
fn ground_of(column: &[Block]) -> i32 {
    let is_built = |b: &Block| b.is_solid() && !b.is_ground() && !b.is_wild();
    let on_built = |y: usize| column[y.saturating_sub(2)..y].iter().any(is_built);
    (0..column.len()).rev().find(|&y| column[y].is_ground() && !on_built(y)).map_or(0, |y| y as i32)
}

impl Survey {
    /// The columns, first a byte of each and then the next, as those are much alike. And the rest.
    fn to_bytes(&self) -> [Vec<u8>; 2] {
        let column = |c: &Column| {
            // Nearly always, that's nothing.
            let built = c.y.wrapping_sub(c.ground);
            let [[a, b], [c, d], [e, f], [g, h]] = [c.y, built, c.level, c.top as u16].map(u16::to_le_bytes);
            [a, b, c, d, e, f, g, h]
        };
        let columns: Vec<_> = self.columns.iter().map(column).collect();
        let rest = wire::to_bytes(&(&self.trees, &self.springs));
        [(0..8).flat_map(|i| columns.iter().map(move |c| c[i])).collect(), rest]
    }

    fn of_bytes(columns: &[u8], rest: &[u8]) -> Option<Self> {
        const ALL: usize = (SIZE * SIZE) as usize;
        if columns.len() != 8 * ALL {
            return None;
        }
        let column = |i: usize| {
            let [a, b, c, d, e, f, g, h] = std::array::from_fn(|byte| columns[byte * ALL + i]);
            let [y, built, level, top] = [[a, b], [c, d], [e, f], [g, h]].map(u16::from_le_bytes);
            Some(Column { y, top: *Block::ALL.get(usize::from(top))?, ground: y.wrapping_sub(built), level })
        };
        let columns = (0..ALL).map(column).collect::<Option<Vec<_>>>()?;
        let (trees, springs) = In(rest).get()?;
        Some(Self { columns, trees, springs })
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
            let level = if dry { chunk.level(x, z).min(y) } else { chunk.water_top(x, z) };
            let ground = ground_of(&column[..=y as usize]);
            Column { y: y as u16, top: column[y as usize], ground: ground as u16, level: level as u16 }
        })
        .collect()
    }

    /// Of a chunk with these trees, all of which are in the middle of the world.
    fn new(pos: ChunkPos, chunk: &Chunk, mut trees: Vec<Tree>) -> Self {
        trees.retain(|t| {
            let column = chunk.column(t.x, t.z);
            t.trunk().all(|p| column.get(p.y as usize).is_some_and(|b| b.is_log()))
        });
        let is_tree = |x: i32, z: i32| trees.iter().any(|t| in_chunk(t.x, t.z) == (x, z));
        let columns = Self::columns(chunk, is_tree);
        // They stay where they came out, whatever's put on them.
        let springs = chunk.filled().filter(|(_, block)| block.is_spring());
        let springs = springs.map(|(i, block)| (Chunk::cell(pos, i), block)).collect();
        Self { columns, trees, springs }
    }

    fn column(&self, x: i32, z: i32) -> Column {
        self.columns[nth_column(x, z)]
    }
}

/// The trees in a chunk that was just generated.
fn trees_of(pos: ChunkPos, chunk: &Chunk) -> Vec<Tree> {
    let mut trees = Vec::new();
    for (i, column) in (0..).zip(Survey::columns(chunk, |_, _| true)) {
        let (x, z) = (i / SIZE, i % SIZE);
        let above = &chunk.column(x, z)[column.y as usize + 1..];
        let Some(species) = above.first().and_then(|&log| species(log, column.top)) else { continue };
        let height = above.iter().take_while(|&&b| b == species.log()).count() as i32 + species.tip();
        trees.push(Tree { x: pos.x * SIZE + x, y: column.y.into(), z: pos.z * SIZE + z, height, species });
    }
    trees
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
pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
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

    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    pub fn i32(&mut self) -> Option<i32> {
        Some(self.u32()? as i32)
    }

    fn names(&mut self) -> Option<Vec<Block>> {
        let count = self.u8()?;
        let name = |_| {
            let len = self.u8()?;
            let name = std::str::from_utf8(self.bytes(len.into())?).ok()?;
            Some(Block::named(name).unwrap_or(Block::Dirt))
        };
        (0..count).map(name).collect()
    }

    pub fn dens(&mut self) -> Option<Vec<Vec<IVec3>>> {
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

/// A chunk in a lot less memory. First how many ways into caves follow, which were kept here once, then the names of the
/// blocks that are in it, the levels of water, and runs of the same block. Last, if any of the levels doesn't fit a byte,
/// how often that overflows.
pub(crate) fn pack(chunk: &Chunk) -> Vec<u8> {
    let mut out = vec![0];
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

/// The blocks that are in a chunk that was packed.
pub(crate) fn blocks_in(packed: &[u8]) -> Option<Vec<Block>> {
    let mut read = Reader(packed);
    read.dens()?;
    read.names()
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
    let names = read.names()?;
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

/// The same trees, in the middle of the world. Not all have to be as far around it as their chunk is said to be.
fn in_middle(trees: Vec<Tree>) -> Vec<Tree> {
    trees.into_iter().map(|t| t.moved(-laps(t.x, t.z))).collect()
}

/// How far to move a column by whole laps around the world, to get it the closest to a point.
fn laps_to(p: IVec2, to: Vec2) -> IVec2 {
    let off = to.floor().as_ivec2() - p;
    laps(off.x, off.y)
}

impl LandNews {
    pub(crate) fn add(&mut self, later: Self) {
        self.0.extend(later.0);
    }
}

impl Land {
    pub fn new(seed: u32) -> Self {
        Self::on(seed, Box::new(Generated(seed)))
    }

    pub(crate) fn on(seed: u32, terrain: Box<dyn Terrain>) -> Self {
        Self { seed, terrain, kept: RwLock::default() }
    }

    /// Whether there's a chunk.
    pub fn has(&self, pos: ChunkPos) -> bool {
        self.kept.read().unwrap().surveys.contains_key(&wrap_chunk(pos))
    }

    /// There's a chunk now, or it was loaded. `as_guessed` is as in `Latest`.
    fn add(&self, pos: ChunkPos, chunk: &Chunk, trees: Vec<Tree>, dens: Vec<Vec<IVec3>>, as_guessed: bool) {
        let pos = wrap_chunk(pos);
        let survey = Arc::new(Survey::new(pos, chunk, in_middle(trees)));
        let kept = &mut *self.kept.write().unwrap();
        kept.put(pos, survey, as_guessed);
        if !dens.is_empty() {
            kept.dens.insert(pos, dens);
        }
    }

    /// The same, for one from a save.
    pub(crate) fn restore(&self, pos: ChunkPos, chunk: &Chunk, trees: Vec<Tree>, dens: Vec<Vec<IVec3>>) {
        self.add(pos, chunk, trees, dens, false);
    }

    /// The same, for one that was just generated.
    pub(crate) fn add_made(&self, pos: ChunkPos, made: &mut Made) {
        self.add(pos, &made.chunk, made.trees.clone(), std::mem::take(&mut made.dens), true);
    }

    /// The ways into caves with their mouth in a chunk.
    pub(crate) fn dens_in(&self, pos: ChunkPos) -> Vec<Vec<IVec3>> {
        self.kept.read().unwrap().dens.get(&wrap_chunk(pos)).cloned().unwrap_or_default()
    }

    /// What a chunk is like now, if there is one. What's in it is in the middle of the world.
    fn survey(&self, pos: ChunkPos) -> Option<Arc<Survey>> {
        self.kept.read().unwrap().surveys.get(&wrap_chunk(pos)).map(|latest| latest.survey.clone())
    }

    /// A chunk has changed, and is like this now, with these trees.
    pub(crate) fn resurvey(&self, pos: ChunkPos, chunk: &Chunk, trees: Vec<Tree>) {
        if self.has(pos) {
            let now = Survey::new(wrap_chunk(pos), chunk, in_middle(trees));
            self.kept.write().unwrap().put(wrap_chunk(pos), Arc::new(now), false);
        }
    }

    /// What a client doesn't know yet, if this is how much it was told before: these chunks, as it's told of all of them
    /// now, and no more than `most` others that are new or have changed.
    pub(crate) fn news(&self, told: &mut LandTold, now: impl Iterator<Item = ChunkPos>, most: usize) -> LandNews {
        let kept = self.kept.read().unwrap();
        if told.left.is_empty() {
            let mut new: Vec<_> = kept.since(told.looked).map(|(pos, latest)| (latest.number, *pos)).collect();
            new.sort_unstable_by_key(|(number, _)| std::cmp::Reverse(*number));
            told.left = new.into_iter().map(|(_, pos)| pos).collect();
            told.looked = kept.last;
        }
        let mut news = Vec::new();
        let mut tell = |pos: ChunkPos, latest: &Latest| {
            let is_new = told.chunks.insert(pos, latest.number) != Some(latest.number);
            if is_new {
                news.push((pos, latest.survey.clone(), latest.as_guessed));
            }
            is_new
        };
        for pos in now.map(wrap_chunk) {
            if let Some(latest) = kept.surveys.get(&pos) {
                tell(pos, latest);
            }
        }
        let mut count = 0;
        while count < most
            && let Some(pos) = told.left.pop()
        {
            // As it is by now.
            count += usize::from(tell(pos, &kept.surveys[&pos]));
        }
        LandNews(news)
    }

    /// What a server told, unless another thread is using the land. Then it stays in `news`, to be tried again: a frame
    /// can't wait for threads that only run when there's time left.
    pub(crate) fn learn(&self, news: &mut LandNews) {
        if news.0.is_empty() {
            return;
        }
        let Some(mut kept) = unless_busy(self.kept.try_write()) else { return };
        for (pos, survey, as_guessed) in news.0.drain(..) {
            kept.put(pos, survey, as_guessed);
        }
    }

    /// Chunks that look different from afar since this was last asked with the same `known`, which is 0 at first. Each is in
    /// it once, in no order.
    pub fn edits(&self, known: &mut u64) -> Vec<ChunkPos> {
        self.kept.read().unwrap().edits(known)
    }

    /// The same, but none if another thread is changing the land, so that a frame doesn't wait for it.
    pub fn edits_unless_busy(&self, known: &mut u64) -> Vec<ChunkPos> {
        unless_busy(self.kept.try_read()).map_or_else(Vec::new, |kept| kept.edits(known))
    }

    fn column(&self, x: i32, z: i32) -> Option<Column> {
        Some(self.survey(ChunkPos::of_block(x, z))?.column(x, z))
    }

    /// What the shapes of trees go by.
    pub(crate) fn tree_seed(&self) -> u32 {
        self.terrain.tree_seed(self.seed)
    }

    /// The y and the block of the top of the land in a column, or of what's built on it.
    pub fn top(&self, x: i32, z: i32) -> (i32, Block) {
        self.column(x, z).map_or_else(|| self.terrain.top(x, z), |c| (c.y.into(), c.top))
    }

    /// What the top of the land was made of before anyone was there. That tells how damp it is.
    pub(crate) fn natural_top(&self, x: i32, z: i32) -> Block {
        self.terrain.top(x, z).1
    }

    pub fn ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.y.into())
    }

    /// The same, but not of what's built on it.
    pub(crate) fn bare_ground(&self, x: i32, z: i32) -> i32 {
        self.column(x, z).map_or_else(|| self.terrain.ground(x, z), |c| c.ground.into())
    }

    /// The rock that's in a column, and the y of the ground there, without what's built on it.
    pub fn rock(&self, x: i32, z: i32) -> (i32, rock::Column) {
        (self.bare_ground(x, z), rock::Column::new(self.seed, x, z))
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

    /// The trees that stand in a tree cell. There's one at most, unless more grew.
    pub(crate) fn trees_in_cell(&self, cell_x: i32, cell_z: i32) -> Vec<Tree> {
        let laps = laps(cell_x * TREE_CELL, cell_z * TREE_CELL);
        let (cell_x, cell_z) = (wrap_cell(cell_x, TREE_CELL), wrap_cell(cell_z, TREE_CELL));
        let is_in = |t: &&Tree| (t.x.div_euclid(TREE_CELL), t.z.div_euclid(TREE_CELL)) == (cell_x, cell_z);
        match self.survey(ChunkPos::of_block(cell_x * TREE_CELL, cell_z * TREE_CELL)) {
            Some(survey) => survey.trees.iter().filter(is_in).map(|t| t.moved(laps)).collect(),
            None => self.terrain.tree(cell_x, cell_z).map(|t| t.moved(laps)).into_iter().collect(),
        }
    }

    /// The tree that stands in a tree cell, if there is one.
    pub fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        self.trees_in_cell(cell_x, cell_z).into_iter().next()
    }

    /// The tree that stands in a column.
    pub(crate) fn tree_in(&self, x: i32, z: i32) -> Option<Tree> {
        let trees = self.trees_in_cell(x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
        trees.into_iter().find(|t| t.is_at(x, z))
    }

    /// Those that stand in tree cells up to so far from that of a column.
    pub(crate) fn trees_near(&self, x: i32, z: i32, cells: i32) -> impl Iterator<Item = Tree> {
        let (cx, cz) = (x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL));
        let around = (-cells..=cells).flat_map(move |dx| (-cells..=cells).map(move |dz| (cx + dx, cz + dz)));
        around.flat_map(move |(x, z)| self.trees_in_cell(x, z))
    }

    /// Where springs are in a chunk, if there is one.
    pub(crate) fn springs(&self, pos: ChunkPos) -> Vec<(IVec3, Block)> {
        let laps = laps(pos.x * SIZE, pos.z * SIZE);
        let moved = |&(p, block): &(IVec3, Block)| (p + IVec3::new(laps.x, 0, laps.y), block);
        self.survey(pos).map_or_else(Vec::new, |s| s.springs.iter().map(moved).collect())
    }

    /// What rivers bring over the borders of a chunk that's just generated, and how they go in it.
    pub(crate) fn planned_rivers(&self, pos: ChunkPos, chunk: &Chunk) -> (Borders, Within) {
        let pos = wrap_chunk(pos);
        let runs = self.terrain.runs_near(pos.x * SIZE + SIZE / 2, pos.z * SIZE + SIZE / 2, SIZE);
        let water = |x: i32, z: i32| {
            let y = chunk.level(x, z);
            let deep = chunk.column(x, z).iter().take(y as usize + 1).rev().take_while(|b| b.is_wet()).count();
            (deep > 0).then_some((y, (deep - 1) as f32 + STANDS))
        };
        (currents::planned(pos, &runs, water), currents::planned_within(pos, &runs))
    }

    /// How much warmer the water in each column of a square usually is than other water, as in `Terrain::warm_in`.
    pub(crate) fn warm_in(&self, corner: (i32, i32), width: i32) -> Vec<f32> {
        let (warm, springs) = self.terrain.warm_in(corner, width);
        // Land from before there were hot springs has others instead.
        let is_cold = |s: &Spring| {
            let pos = ChunkPos::of_block(s.x, s.z);
            let is_it = |(p, block): &(IVec3, Block)| (p.x, p.z) == (s.x, s.z) && *block == s.tier.block();
            self.has(pos) && !self.springs(pos).iter().any(is_it)
        };
        if springs.iter().all(is_cold) { Vec::new() } else { warm }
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
        dens.retain(|way| !kept.surveys.contains_key(&wrap_chunk(ChunkPos::of_block(way[0].x, way[0].z))));
        let nearest = |way: &Vec<IVec3>| {
            let first = way.first()?;
            let by = laps_to(IVec2::new(first.x, first.z), at);
            Some(way.iter().map(|p| p + IVec3::new(by.x, 0, by.y)).collect::<Vec<_>>())
        };
        dens.extend(kept.dens.values().flatten().filter_map(nearest).filter(|way| far(way) < distance));
        dens.sort_by(|a, b| far(a).total_cmp(&far(b)));
        dens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Random;
    use crate::chunk::all_columns;
    use crate::chunk_manager::generated_for_a_test;
    use crate::fish;
    use crate::generate::WATER_LEVEL;
    use crate::torus::AROUND;
    use crate::{Point, Sim, World, made};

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
            let mut world = World::new(seed, 1);
            let land = world.land.clone();
            let generated = Land::new(seed);
            for pos in ChunkPos::new(seed as i32 * 40, 0).within(6) {
                world.make_chunk(pos);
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
        let (mut world, client) = (World::new(1, 1), Land::new(1));
        let pos = ChunkPos::new(3, 4);
        world.make_chunk(pos);
        let server = &world.land;
        let mut news = server.news(&mut LandTold::default(), std::iter::empty(), usize::MAX);
        let used = client.kept.read().unwrap();
        client.learn(&mut news);
        assert!(!used.surveys.contains_key(&pos) && news.0.len() == 1);
        // What comes meanwhile isn't lost either.
        news.add(LandNews::default());
        drop(used);
        client.learn(&mut news);
        assert!(client.has(pos) && news.0.is_empty());
    }

    #[test]
    fn each_chunk_is_told_of_once_as_it_is_now() {
        let land = Land::new(1);
        let mut chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
        let [a, b, c] = [1, 2, 3].map(|x| ChunkPos::new(x, 0));
        let mut dig = |pos: ChunkPos| {
            let y = chunk.top(0, 0);
            chunk.set(0, y, 0, Block::Air);
            land.resurvey(pos, &chunk, Vec::new());
        };
        for pos in [a, b, c] {
            land.add_made(pos, &mut Made::new(pos, generated_for_a_test(1, pos), Vec::new(), Default::default()));
        }
        let mut seen = 0;
        assert!(land.edits(&mut seen).is_empty(), "they're as guessed");
        (0..20).for_each(|_| dig(b));
        assert_eq!((land.edits(&mut seen), land.edits(&mut seen)), (vec![b], vec![]));

        let mut told = LandTold::default();
        let mut tell = |now: &[ChunkPos], most: usize| {
            let news = land.news(&mut told, now.iter().copied(), most).0;
            news.into_iter().map(|(pos, survey, _)| (pos, survey == land.survey(pos).unwrap())).collect::<Vec<_>>()
        };
        // One that's needed at once isn't told of again later. The others are, the one that changed last at the end.
        assert_eq!(tell(&[c], 1), [(c, true), (a, true)]);
        // It changes before it's told of, and is told of once.
        dig(b);
        assert_eq!(tell(&[], 9), [(b, true)]);
        assert!(tell(&[], 9).is_empty());
        dig(a);
        assert_eq!(tell(&[c], 9), [(a, true)]);
    }

    /// Land from when the world was 256 blocks high has more sky now.
    #[test]
    fn old_land_and_high_water_load() {
        let mut chunk = generated_for_a_test(1, ChunkPos::new(0, 0));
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
        let loaded = unpack(&pack(&chunk)).unwrap();
        assert!(loaded.runs() == chunk.runs() && loaded.levels() == chunk.levels());
        assert_eq!(loaded.level(3, 5), 400);
    }

    #[test]
    fn what_a_chunk_looks_like_from_afar_is_read_as_it_was_written() {
        let chunk = generated_for_a_test(1, ChunkPos::new(2, 3));
        let trees = trees_of(ChunkPos::new(2, 3), &chunk);
        let mut survey = Survey::new(ChunkPos::new(2, 3), &chunk, trees);
        survey.columns[5].ground = 7;
        assert!(!survey.trees.is_empty());
        let [columns, rest] = survey.to_bytes();
        assert!(Survey::of_bytes(&columns, &rest) == Some(survey));
        assert!(Survey::of_bytes(&columns[1..], &rest).is_none());
    }

    #[test]
    fn the_ground_is_what_is_under_buildings() {
        use Block::{Air, Dirt, LooseDirt, Planks, Stone};
        let ground = |on_it: &[Block]| ground_of(&[&[Stone, Stone, Dirt], on_it].concat());
        assert_eq!(ground(&[]), 2);
        assert_eq!(ground(&[Planks, Air, Planks]), 2);
        assert_eq!(ground(&[Planks, Planks, Dirt]), 2, "a roof of earth on a wall");
        assert_eq!(ground(&[Air, Air, Dirt]), 5, "a ledge, or a cave under it");
        assert_eq!(ground(&[LooseDirt, Dirt]), 4, "over a burrow");
        assert_eq!(ground(&[Dirt]), 3, "it's been raised");
        assert_eq!((ground_of(&[Stone]), ground_of(&[Air])), (0, 0));
    }

    #[test]
    fn nothing_seems_built_on_generated_land() {
        // The first has a thin ledge.
        let surveys = [(39, 0), (0, 0), (51, 93)].map(|(x, z)| {
            let pos = ChunkPos::new(x, z);
            let chunk = generated_for_a_test(1, pos);
            Survey::new(pos, &chunk, trees_of(pos, &chunk))
        });
        let built = surveys.into_iter().flat_map(|s| s.columns).filter(|c| c.ground != c.y).count();
        assert_eq!(built, 0);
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
        assert!(land.edits(&mut 0).contains(&ChunkPos::of_block(tree.x, tree.z)));

        // Also once it's been loaded.
        let loaded = made::load(&sim.save(), 2);
        assert_eq!(loaded.unwrap().world.land.tree(cell.0, cell.1), None);
    }

    #[test]
    fn trees_that_grew_are_seen_from_afar_whichever_way_around_they_are_said_to_be() {
        let (sim, ground) = start();
        let (land, pos) = (&sim.world.land, ChunkPos::of_block(ground.x, ground.z));
        let cell = IVec2::new(ground.x, ground.z).div_euclid(IVec2::splat(TREE_CELL));
        let tree = Tree { species: Species::Birch, height: 5, x: ground.x, y: ground.y, z: ground.z };
        let around = ChunkPos::new(pos.x + AROUND / SIZE, pos.z - AROUND / SIZE);
        let mut chunk = sim.world.known_chunk(pos).unwrap().copy();
        tree.trunk().for_each(|p| chunk.set(p.x & 15, p.y, p.z & 15, Block::ThinBirchLog));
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
