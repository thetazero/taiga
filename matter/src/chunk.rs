//! The chunks that the world is cut up into: where each is, which columns are in it, and the blocks of one.

use crate::passing::is_same_wall;
use crate::ranks::Sorts;
use crate::torus::{AROUND, wrap_cell};
use crate::{Block, WATER_LEVEL, dark};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU64, Ordering};

/// Width of a chunk along x and z, in blocks.
pub const SIZE: i32 = 16;
/// Height of the world, in blocks.
pub const HEIGHT: i32 = 512;

/// All columns of a chunk, in the order of `nth_column`.
pub fn all_columns() -> impl Iterator<Item = (i32, i32)> + Clone {
    (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z)))
}

/// Where a column of the world is in its chunk.
#[inline]
pub fn in_chunk(x: i32, z: i32) -> (i32, i32) {
    (x.rem_euclid(SIZE), z.rem_euclid(SIZE))
}

/// Which of `all_columns` a column is, of the world or of a chunk.
#[inline]
pub fn nth_column(x: i32, z: i32) -> usize {
    let (x, z) = in_chunk(x, z);
    (x * SIZE + z) as usize
}

/// Where a chunk is. It's the same one however often someone went around the world to get there: see `torus`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl PartialEq for ChunkPos {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        let (x, z) = (self.x - other.x, self.z - other.z);
        (x | z) == 0 || (x % CHUNKS_AROUND == 0 && z % CHUNKS_AROUND == 0)
    }
}

impl Eq for ChunkPos {}

impl Hash for ChunkPos {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.x.rem_euclid(CHUNKS_AROUND), self.z.rem_euclid(CHUNKS_AROUND)).hash(state);
    }
}

impl ChunkPos {
    pub fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    pub fn containing(p: impl Into<Vec3>) -> Self {
        let p = p.into();
        Self::of_block(p.x.floor() as i32, p.z.floor() as i32)
    }

    pub fn of_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(SIZE), z.div_euclid(SIZE))
    }

    /// Its columns, as in the world.
    pub fn columns(self) -> impl Iterator<Item = (i32, i32)> + Clone {
        all_columns().map(move |(x, z)| (self.x * SIZE + x, self.z * SIZE + z))
    }

    /// Whether it's no more than so many chunks from another along either axis.
    pub fn is_within(self, other: Self, reach: i32) -> bool {
        let off = |by| wrap_cell(by, SIZE).abs() <= reach;
        off(self.x - other.x) && off(self.z - other.z)
    }

    pub fn distance_squared(self, other: Self) -> i32 {
        let off = |a: i32, b: i32| wrap_cell(a - b, SIZE).pow(2);
        off(self.x, other.x) + off(self.z, other.z)
    }

    /// Every position within `radius`, nearest first.
    pub fn within(self, radius: i32) -> Vec<Self> {
        let mut all: Vec<_> = self.around(radius).collect();
        all.sort_by_rank(|p| p.distance_squared(self));
        all
    }

    /// The same in no particular order, which is quicker.
    pub fn around(self, radius: i32) -> impl Iterator<Item = Self> {
        (-radius..=radius)
            .flat_map(move |x| (-radius..=radius).map(move |z| Self::new(self.x + x, self.z + z)))
            .filter(move |p| p.distance_squared(self) <= radius * radius)
    }
}

/// How many chunks there are around the world.
const CHUNKS_AROUND: i32 = AROUND / SIZE;

/// How high to store a chunk with something at this y.
fn stored_for(y: i32) -> i32 {
    ((y / STEP + 1) * STEP).max(USUAL)
}

/// Whether what's stored of two columns is the same, but for the air on top.
fn is_same(a: &[Block], b: &[Block]) -> bool {
    let (low, high) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let (same, rest) = high.split_at(low.len());
    same == low && rest.iter().all(|&b| b == Block::Air)
}

/// A column without most of the air on top.
fn without_sky(column: &[Block]) -> &[Block] {
    // In big steps.
    let is_air = |part: &&[Block]| part.iter().fold(true, |air, &b| air & (b == Block::Air));
    let sky = column.rchunks(32).take_while(is_air).count() * 32;
    &column[..column.len().saturating_sub(sky)]
}

/// How much higher what's stored of a chunk gets at a time, in blocks.
const STEP: i32 = 32;
/// How much is stored of one to begin with.
const USUAL: i32 = 2 * STEP;

/// A full-height column of blocks, `SIZE` by `SIZE`.
///
/// Most of it is sky, which would take most of the memory. So it's only stored up to some height, and there's nothing but air
/// over that.
///
/// A column can be given by where it is in the world or in the chunk: that's the same one.
#[derive(Clone)]
pub struct Chunk {
    /// By x, z and y, as high as `stored`.
    blocks: Box<[Block]>,
    stored: i32,
    /// As `level`.
    levels: Box<[u16]>,
    /// The columns of big lakes, as they were generated: a bit for each z, by x.
    lakes: [u16; SIZE as usize],
    /// See `stamp`.
    stamp: u64,
    /// See `walls`.
    walls: u64,
    /// See `lights`.
    lights: u64,
}

/// Another stamp than any chunk has, with room to count up from it.
fn new_stamp() -> u64 {
    static CHUNKS: AtomicU64 = AtomicU64::new(1);
    CHUNKS.fetch_add(1, Ordering::Relaxed) << 32
}

impl Default for Chunk {
    fn default() -> Self {
        Self {
            blocks: vec![Block::Air; (SIZE * SIZE * USUAL) as usize].into(),
            stored: USUAL,
            levels: vec![WATER_LEVEL as u16; (SIZE * SIZE) as usize].into(),
            lakes: [0; SIZE as usize],
            stamp: new_stamp(),
            walls: new_stamp(),
            lights: 0,
        }
    }
}

impl Chunk {
    /// Of all the blocks, in the order of `index`.
    pub fn new(blocks: &[Block], levels: Box<[u16]>) -> Self {
        let columns = || blocks.chunks(HEIGHT as usize);
        let top = columns().filter_map(|column| without_sky(column).iter().rposition(|&b| b != Block::Air)).max();
        let stored = stored_for(top.map_or(0, |y| y as i32));
        let blocks = columns().map(|column| &column[..stored as usize]).collect::<Vec<_>>().concat();
        Self {
            blocks: blocks.into(),
            stored,
            levels,
            lakes: [0; SIZE as usize],
            stamp: new_stamp(),
            walls: new_stamp(),
            lights: 0,
        }
    }

    /// The columns by x and z, each without some of the air on top. They're all as long.
    pub fn columns(&self) -> impl Iterator<Item = &[Block]> {
        self.blocks.chunks(self.stored as usize)
    }

    /// All the blocks that aren't air, and where each is in a list of all of them: see `cell`.
    pub fn filled(&self) -> impl Iterator<Item = (usize, Block)> {
        let all = self.columns().enumerate().flat_map(|(i, column)| {
            let first = i * HEIGHT as usize;
            column.iter().enumerate().map(move |(y, &block)| (first + y, block))
        });
        all.filter(|(_, block)| *block != Block::Air)
    }

    /// How often each block is there in a row, in a list of all of them.
    pub fn runs(&self) -> Vec<(Block, usize)> {
        let mut runs: Vec<(Block, usize)> = Vec::new();
        let mut add = |block: Block, count: usize| match runs.last_mut().filter(|last| last.0 == block) {
            Some(last) => last.1 += count,
            None => runs.push((block, count)),
        };
        for column in self.columns() {
            column.chunk_by(|a, b| a == b).for_each(|run| add(run[0], run.len()));
            add(Block::Air, HEIGHT as usize - column.len());
        }
        runs
    }

    /// What's in other cells than in another chunk: where in a list of all of them, what's there in the other, and what's
    /// here. They're in order.
    pub fn unlike(&self, other: &Self) -> Vec<(usize, Block, Block)> {
        let mut all = Vec::new();
        for (i, (here, there)) in self.columns().zip(other.columns()).enumerate().filter(|(_, c)| !is_same(c.0, c.1)) {
            let at = |column: &[Block], y: usize| column.get(y).copied().unwrap_or_default();
            let cells = (0..here.len().max(there.len())).map(|y| (y, at(there, y), at(here, y)));
            all.extend(cells.filter(|c| c.1 != c.2).map(|(y, was, now)| (i * HEIGHT as usize + y, was, now)));
        }
        all
    }

    /// Whether all in a column is as in another chunk.
    pub fn has_same_column(&self, other: &Self, x: i32, z: i32) -> bool {
        is_same(self.column(x, z), other.column(x, z))
    }

    pub fn levels(&self) -> &[u16] {
        &self.levels
    }

    /// Change what a server told to, by where it is in a list of all. False if there's no such place.
    pub fn tell_block(&mut self, i: usize, to: impl FnOnce(Block) -> Option<Block>) -> bool {
        let (column, y) = (i as i32 / HEIGHT, i as i32 % HEIGHT);
        if i >= (SIZE * SIZE * HEIGHT) as usize {
            return false;
        }
        let Some(block) = to(self.get(column / SIZE, y, column % SIZE)) else { return false };
        self.put(column / SIZE, y, column % SIZE, block);
        true
    }

    pub fn tell_level(&mut self, i: usize, y: u16) {
        self.levels[i] = y;
    }

    /// Where a block is in a list of all.
    pub fn index(p: glam::IVec3) -> usize {
        debug_assert!((0..HEIGHT).contains(&p.y));
        nth_column(p.x, p.z) * HEIGHT as usize + p.y as usize
    }

    /// Where the block is that's so far into a list of all.
    pub fn cell(pos: ChunkPos, i: usize) -> glam::IVec3 {
        let i = i as i32;
        glam::IVec3::new(pos.x * SIZE + i / HEIGHT / SIZE, i % HEIGHT, pos.z * SIZE + i / HEIGHT % SIZE)
    }

    /// The same blocks in another chunk, which has a stamp of its own.
    pub fn copy(&self) -> Self {
        Self { stamp: new_stamp(), walls: new_stamp(), ..self.clone() }
    }

    /// As long as a chunk of the world has the same one, none of its blocks have changed.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The same, but it only changes with what decides where rooms are. Plants that grow and are eaten don't.
    pub fn walls(&self) -> u64 {
        self.walls
    }

    /// How often something in it changed that decides where it's dark, with `walls`.
    pub fn lights(&self) -> u64 {
        self.lights
    }

    pub fn lakes(&self) -> &[u16] {
        &self.lakes
    }

    pub fn set_lakes(&mut self, lakes: [u16; SIZE as usize]) {
        self.lakes = lakes;
    }

    /// Coordinates are relative to the chunk.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        debug_assert!((0..SIZE).contains(&x) && (0..HEIGHT).contains(&y) && (0..SIZE).contains(&z));
        if y < self.stored { self.blocks[((x * SIZE + z) * self.stored + y) as usize] } else { Block::Air }
    }

    /// The block at a place in the world that's in this chunk. Above and below the world, there's air.
    #[inline]
    pub fn at(&self, p: glam::IVec3) -> Block {
        let (x, z) = in_chunk(p.x, p.z);
        if (0..HEIGHT).contains(&p.y) { self.get(x, p.y, z) } else { Block::Air }
    }

    /// Change a block and nothing else. Returns what it was.
    fn put(&mut self, x: i32, y: i32, z: i32, block: Block) -> Block {
        debug_assert!((0..SIZE).contains(&x) && (0..HEIGHT).contains(&y) && (0..SIZE).contains(&z));
        if y >= self.stored {
            if block == Block::Air {
                return Block::Air;
            }
            self.store_up_to(stored_for(y));
        }
        self.stamp += 1;
        let before = std::mem::replace(&mut self.blocks[((x * SIZE + z) * self.stored + y) as usize], block);
        if before != block {
            self.walls += u64::from(!is_same_wall(before, block));
            self.lights += u64::from(!dark::is_as_dark(before, block));
        }
        before
    }

    /// The same, for a chunk that's still being made: as nobody has seen it, nothing has to note what changed.
    #[inline]
    pub fn lay(&mut self, x: i32, y: i32, z: i32, block: Block) {
        self.fill((x, z), y..=y, block);
        if block.is_wet() && y > self.level(x, z) {
            self.set_level(x, z, y);
        }
    }

    /// Have some of a column of such a chunk be this, however high its water ever was.
    #[inline]
    pub fn fill(&mut self, (x, z): (i32, i32), ys: RangeInclusive<i32>, block: Block) {
        let (low, high) = ys.into_inner();
        if low > high {
            return;
        }
        debug_assert!((0..SIZE).contains(&x) && low >= 0 && high < HEIGHT && (0..SIZE).contains(&z));
        if high >= self.stored {
            if block == Block::Air {
                return self.fill((x, z), low..=self.stored - 1, block);
            }
            self.store_up_to(stored_for(high));
        }
        let column = ((x * SIZE + z) * self.stored) as usize;
        self.blocks[column + low as usize..=column + high as usize].fill(block);
    }

    /// The blocks in a column of such a chunk, as in `column`.
    pub fn column_mut(&mut self, x: i32, z: i32) -> &mut [Block] {
        let stored = self.stored as usize;
        let start = nth_column(x, z) * stored;
        &mut self.blocks[start..start + stored]
    }

    fn store_up_to(&mut self, stored: i32) {
        let sky = vec![Block::Air; (stored - self.stored) as usize];
        self.blocks = self.columns().flat_map(|column| [column, &sky]).flatten().copied().collect();
        self.stored = stored;
    }

    /// The highest y that water ever had in a column, or water close by. For where it is now, see `water_top`.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.levels[nth_column(x, z)].into()
    }

    pub fn set_level(&mut self, x: i32, z: i32, y: i32) {
        self.levels[nth_column(x, z)] = y as u16;
    }

    /// Note which columns are of big lakes.
    pub fn find_lakes(&mut self) {
        for (x, z) in all_columns() {
            if self.level(x, z) == WATER_LEVEL && self.get(x, WATER_LEVEL, z) == Block::Water {
                self.lakes[x as usize] |= 1 << z;
            }
        }
    }

    pub fn is_lake(&self, x: i32, z: i32) -> bool {
        let (x, z) = in_chunk(x, z);
        self.lakes[x as usize] >> z & 1 == 1
    }

    /// The y of the topmost water in a column, frozen or not, or if there's none, where it was.
    pub fn water_top(&self, x: i32, z: i32) -> i32 {
        let top = self.under_sky(x, z).iter().rposition(|b| b.is_wet());
        top.map_or_else(|| self.level(x, z), |y| y as i32)
    }

    /// The same, if the topmost water around a block in the column is that high up.
    pub fn water_top_with(&self, x: i32, z: i32, soaked: Option<i32>) -> i32 {
        let top = self.water_top(x, z);
        let (x, z) = in_chunk(x, z);
        soaked.map_or(top, |y| if self.get(x, top, z).is_wet() { top.max(y) } else { y })
    }

    /// The highest there is.
    pub fn highest_level(&self) -> i32 {
        self.levels.iter().copied().max().map_or(WATER_LEVEL, i32::from)
    }

    /// The blocks in a column, from the bottom up. There may be more over those, which is all air.
    pub fn column(&self, x: i32, z: i32) -> &[Block] {
        let stored = self.stored as usize;
        let start = nth_column(x, z) * stored;
        &self.blocks[start..start + stored]
    }

    /// The same, with all the air on top.
    pub fn whole_column(&self, x: i32, z: i32) -> [Block; HEIGHT as usize] {
        let (mut whole, column) = ([Block::Air; HEIGHT as usize], self.column(x, z));
        whole[..column.len()].copy_from_slice(column);
        whole
    }

    /// The same, without most of the air on top. Most of a column is that, so this is quicker to look through.
    pub fn under_sky(&self, x: i32, z: i32) -> &[Block] {
        without_sky(self.column(x, z))
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, block: Block) {
        self.put(x, y, z, block);
        // It stays as high when the water goes, so that a river that dried up comes back as deep as it was.
        if block.is_wet() && y > self.level(x, z) {
            self.set_level(x, z, y);
        }
    }

    /// The y of the highest solid block in a column: not of plants or thin snow on it. 0 if there's none.
    pub fn top(&self, x: i32, z: i32) -> i32 {
        self.under_sky(x, z).iter().rposition(|b| b.is_solid()).map_or(0, |y| y as i32)
    }

    /// The y of the highest block in a column that rain lands on. 0 if there's none.
    pub fn rained_on(&self, x: i32, z: i32) -> i32 {
        self.under_sky(x, z).iter().rposition(|b| b.stops_rain()).map_or(0, |y| y as i32)
    }
}

/// How far a chunk is from the closest of some others, squared.
pub fn chunks_from(centers: &[ChunkPos], pos: ChunkPos) -> i32 {
    centers.iter().map(|center| pos.distance_squared(*center)).min().unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_that_are_laid_are_as_those_that_are_set() {
        let (mut set, mut laid) = (Chunk::default(), Chunk::default());
        let high = HEIGHT - 1;
        for (y, block) in
            [(3, Block::Stone), (high, Block::Air), (200, Block::Water), (high, Block::Stone), (3, Block::Air)]
        {
            set.set(5, y, 9, block);
            laid.lay(5, y, 9, block);
        }
        (10..=20).for_each(|y| set.set(5, y, 9, Block::Granite));
        laid.fill((5, 9), 10..=20, Block::Granite);
        assert!(set.runs() == laid.runs() && set.levels() == laid.levels());
    }

    #[test]
    fn only_what_is_needed_of_the_sky_is_stored() {
        let mut chunk = Chunk::default();
        chunk.set(3, 200, 4, Block::Air);
        assert_eq!(chunk.stored, USUAL);
        chunk.set(3, 10, 4, Block::Stone);
        chunk.set(15, 200, 15, Block::Planks);
        assert_eq!(chunk.stored, 224);
        let there = |chunk: &Chunk| [(3, 10, 4), (15, 200, 15), (3, 200, 4)].map(|(x, y, z)| chunk.get(x, y, z));
        assert_eq!(there(&chunk), [Block::Stone, Block::Planks, Block::Air]);
        assert_eq!(chunk.get(0, HEIGHT - 1, 0), Block::Air);
        // The highest there can be.
        chunk.set(0, HEIGHT - 1, 0, Block::Stone);
        assert_eq!((chunk.stored, chunk.get(0, HEIGHT - 1, 0)), (HEIGHT, Block::Stone));
        assert_eq!(there(&chunk), [Block::Stone, Block::Planks, Block::Air]);
    }

    #[test]
    fn it_is_known_how_high_water_was_once_it_is_gone() {
        let mut chunk = Chunk::default();
        chunk.set_level(3, 4, 60);
        (61..=64).for_each(|y| chunk.set(3, y, 4, Block::Water));
        let heights = |chunk: &Chunk| (chunk.level(3, 4), chunk.water_top(3, 4));
        assert_eq!(heights(&chunk), (64, 64));
        chunk.set(3, 64, 4, Block::Air);
        chunk.set(3, 63, 4, Block::Air);
        assert_eq!(heights(&chunk), (64, 62));
        (61..=62).for_each(|y| chunk.set(3, y, 4, Block::Air));
        // It comes back from the bottom up.
        chunk.set(3, 61, 4, Block::Water);
        assert_eq!(heights(&chunk), (64, 61));
    }

    #[test]
    fn places_in_the_world_are_found_in_the_chunk() {
        let mut chunk = Chunk::default();
        chunk.set(15, 70, 4, Block::Stone);
        // West of the middle of the world.
        let p = glam::IVec3::new(-1, 70, 2 * SIZE + 4);
        assert_eq!([0, 1, -100, HEIGHT].map(|up| chunk.at(p + glam::IVec3::Y * up)), {
            [Block::Stone, Block::Air, Block::Air, Block::Air]
        });
        assert_eq!((chunk.top(p.x, p.z), chunk.top(15, 4), chunk.top(14, 4)), (70, 70, 0));
        let pos = ChunkPos::of_block(p.x, p.z);
        assert_eq!(Chunk::cell(pos, Chunk::index(p)), p);
        assert_eq!(pos.columns().nth(nth_column(p.x, p.z)), Some((p.x, p.z)));
    }

    #[test]
    fn how_much_is_stored_makes_no_difference() {
        let (mut low, mut high) = (Chunk::default(), Chunk::default());
        low.set(3, 10, 4, Block::Stone);
        high.set(3, 10, 4, Block::Stone);
        high.set(5, 300, 6, Block::Stone);
        assert!(!low.has_same_column(&high, 5, 6) && !high.has_same_column(&low, 5, 6));
        let there = Chunk::index(glam::IVec3::new(5, 300, 6));
        assert_eq!(low.unlike(&high), [(there, Block::Stone, Block::Air)]);
        high.set(5, 300, 6, Block::Air);
        assert!(high.stored > low.stored);
        assert!(low.has_same_column(&high, 5, 6) && low.unlike(&high).is_empty() && low.runs() == high.runs());
        assert_eq!(low.runs().iter().map(|run| run.1).sum::<usize>(), (SIZE * SIZE * HEIGHT) as usize);
        let whole: Vec<_> = low.runs().into_iter().flat_map(|(b, count)| std::iter::repeat_n(b, count)).collect();
        let again = Chunk::new(&whole, high.levels.clone());
        assert!(again.stored == low.stored && again.unlike(&low).is_empty());
        assert_eq!(whole[Chunk::index(glam::IVec3::new(3, 10, 4))], Block::Stone);
    }
}
