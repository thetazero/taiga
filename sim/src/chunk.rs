use crate::Block;
use crate::generate::WATER_LEVEL;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Width of a chunk along x and z, in blocks.
pub const SIZE: i32 = 16;
/// Height of the world, in blocks.
pub const HEIGHT: i32 = 512;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    pub fn containing(p: Vec3) -> Self {
        Self::of_block(p.x.floor() as i32, p.z.floor() as i32)
    }

    pub fn of_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(SIZE), z.div_euclid(SIZE))
    }

    pub fn distance_squared(self, other: Self) -> i32 {
        (self.x - other.x).pow(2) + (self.z - other.z).pow(2)
    }

    /// Every position within `radius`, nearest first.
    pub fn within(self, radius: i32) -> Vec<Self> {
        let mut all: Vec<_> = (-radius..=radius)
            .flat_map(|x| (-radius..=radius).map(move |z| Self::new(self.x + x, self.z + z)))
            .filter(|p| p.distance_squared(self) <= radius * radius)
            .collect();
        all.sort_by_key(|p| p.distance_squared(self));
        all
    }
}

/// A full-height column of blocks, `SIZE` by `SIZE`.
#[derive(Clone)]
pub struct Chunk {
    blocks: Box<[Block]>,
    /// As `level`.
    levels: Box<[u16]>,
    /// The columns of big lakes, as they were generated: a bit for each z, by x.
    lakes: [u16; SIZE as usize],
}

impl Default for Chunk {
    fn default() -> Self {
        Self {
            blocks: vec![Block::Air; (SIZE * SIZE * HEIGHT) as usize].into(),
            levels: vec![WATER_LEVEL as u16; (SIZE * SIZE) as usize].into(),
            lakes: [0; SIZE as usize],
        }
    }
}

impl Chunk {
    pub(crate) fn new(blocks: Box<[Block]>, levels: Box<[u16]>) -> Self {
        Self { blocks, levels, lakes: [0; SIZE as usize] }
    }

    pub(crate) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub(crate) fn levels(&self) -> &[u16] {
        &self.levels
    }

    /// The blocks and levels, to change what a server told to.
    pub(crate) fn parts(&mut self) -> (&mut [Block], &mut [u16]) {
        (&mut self.blocks, &mut self.levels)
    }

    pub(crate) fn index(x: i32, y: i32, z: i32) -> usize {
        debug_assert!((0..SIZE).contains(&x) && (0..HEIGHT).contains(&y) && (0..SIZE).contains(&z));
        ((x * SIZE + z) * HEIGHT + y) as usize
    }

    /// Where the block is that's so far into `blocks`.
    pub(crate) fn cell(pos: ChunkPos, i: usize) -> glam::IVec3 {
        let i = i as i32;
        glam::IVec3::new(pos.x * SIZE + i / HEIGHT / SIZE, i % HEIGHT, pos.z * SIZE + i / HEIGHT % SIZE)
    }

    pub(crate) fn lakes(&self) -> &[u16] {
        &self.lakes
    }

    pub(crate) fn set_lakes(&mut self, lakes: [u16; SIZE as usize]) {
        self.lakes = lakes;
    }

    /// Coordinates are relative to the chunk.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        self.blocks[Self::index(x, y, z)]
    }

    /// The y of the highest block of the water in a column, frozen or not. If there's none, of what there was, or of
    /// water close by.
    pub fn level(&self, x: i32, z: i32) -> i32 {
        self.levels[(x * SIZE + z) as usize].into()
    }

    pub(crate) fn set_level(&mut self, x: i32, z: i32, y: i32) {
        self.levels[(x * SIZE + z) as usize] = y as u16;
    }

    /// Note which columns are of big lakes.
    pub(crate) fn find_lakes(&mut self) {
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            if self.level(x, z) == WATER_LEVEL && self.get(x, WATER_LEVEL, z) == Block::Water {
                self.lakes[x as usize] |= 1 << z;
            }
        }
    }

    pub(crate) fn is_lake(&self, x: i32, z: i32) -> bool {
        self.lakes[x as usize] >> z & 1 == 1
    }

    /// The y of the topmost water in a column, frozen or not, or where there'd be some as generated.
    pub fn water_top(&self, x: i32, z: i32) -> i32 {
        let top = self.under_sky(x, z).iter().rposition(|b| b.is_wet());
        top.map_or_else(|| self.level(x, z), |y| y as i32)
    }

    /// The highest there is.
    pub(crate) fn highest_level(&self) -> i32 {
        self.levels.iter().copied().max().map_or(WATER_LEVEL, i32::from)
    }

    /// All the blocks in a column, from the bottom up.
    pub fn column(&self, x: i32, z: i32) -> &[Block] {
        let start = Self::index(x, 0, z);
        &self.blocks[start..start + HEIGHT as usize]
    }

    /// The same, without most of the air on top. Most of a column is that, so this is quicker to look through.
    pub fn under_sky(&self, x: i32, z: i32) -> &[Block] {
        let column = self.column(x, z);
        // In big steps.
        let is_air = |part: &&[Block]| part.iter().fold(true, |air, &b| air & (b == Block::Air));
        let sky = column.rchunks(32).take_while(is_air).count() * 32;
        &column[..column.len() - sky]
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, block: Block) {
        let i = Self::index(x, y, z);
        let before = std::mem::replace(&mut self.blocks[i], block);
        let is_wet = |b: Block| b.is_water() || b.is_ice();
        if is_wet(block) != is_wet(before) {
            let level = self.level(x, z);
            if is_wet(block) && (y > level || !is_wet(self.get(x, level, z))) {
                self.set_level(x, z, y);
            } else if is_wet(before)
                && y == level
                && let Some(y) = (0..y).rev().find(|&y| is_wet(self.get(x, y, z)))
            {
                self.set_level(x, z, y);
            }
        }
    }

    /// The y of the highest block in a column that isn't air or water.
    pub fn top(&self, x: i32, z: i32) -> i32 {
        self.under_sky(x, z).iter().rposition(|b| b.is_solid()).map_or(0, |y| y as i32)
    }
}
