//! Tall grass. Where it grows and how far along it is follow from the seed, from how long grass has
//! been growing in this world, the last winter, and when the player or snow cut it down, so that's all there
//! is to save.

use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::noise::{hash01, noise};
use crate::snow::Heights;
use crate::{Block, DAY, World};
use glam::IVec3;
use std::sync::Arc;

/// How many stages of growth there are.
pub const STAGES: u8 = 5;
/// About how long a stage takes, in seconds.
pub const STAGE: f64 = DAY / 4.0;
/// The tallest that's only one block.
const ONE_BLOCK: u8 = 3;

/// Chunks this near to the player grow often enough to watch; others only now and then.
const NEAR: i32 = 3;
const NEAR_INTERVAL: f64 = 5.0;
const FAR_INTERVAL: f64 = 60.0;
const CHUNKS_PER_STEP: usize = 4;

impl Block {
    /// Tall grass at a stage from 1 up, and what's above it. None at all is air.
    fn of_grass(stage: u8) -> (Self, Self) {
        match stage {
            0 => (Block::Air, Block::Air),
            1 => (Block::TallGrass1, Block::Air),
            2 => (Block::TallGrass2, Block::Air),
            3 => (Block::TallGrass3, Block::Air),
            4 => (Block::TallGrass4, Block::TallGrassTop4),
            _ => (Block::TallGrass5, Block::TallGrassTop5),
        }
    }

    pub fn is_tall_grass(self) -> bool {
        (Block::TallGrass1 as u8..=Block::TallGrassTop5 as u8).contains(&(self as u8))
    }

    /// How many layers of snow lie around it, 1 to 7, if it's snowy grass.
    pub fn snowy_grass(self) -> Option<u8> {
        let first = Block::SnowyGrass1 as u8;
        (first..=Block::SnowyGrass7 as u8).contains(&(self as u8)).then(|| self as u8 - first + 1)
    }

    /// Snowy grass among this many layers of snow: none of it is air, and a full block hides the grass.
    pub(crate) fn of_snowy_grass(layers: u8) -> Self {
        match layers {
            0 | 8.. => Block::of_snow(layers, false),
            n => Self::ALL[(Block::SnowyGrass1 as u8 + n - 1) as usize],
        }
    }

    /// What it becomes when the first snow falls on it.
    pub(crate) fn snowed_on(self) -> Self {
        match self {
            Block::TallGrass3 | Block::TallGrass4 | Block::TallGrass5 => Block::SnowyGrass1,
            _ => Block::Snow1,
        }
    }

    /// Whether the top of tall grass stands on it.
    fn holds_grass_top(self) -> bool {
        self.is_tall_grass() || self.snowy_grass().is_some() || matches!(self.snow(), Some((8, _)))
    }

    /// The upper block of tall grass.
    pub fn is_grass_top(self) -> bool {
        matches!(self, Block::TallGrassTop4 | Block::TallGrassTop5)
    }
}

/// Whether tall grass grows in a column, if the ground there is grassy: in some places densely.
fn grows(seed: u32, x: i32, z: i32) -> bool {
    let density = 0.35 + 0.8 * noise(seed ^ 0x6A, x as f32 / 20.0, z as f32 / 20.0);
    hash01(seed ^ 0x6B, x, z) < density.clamp(0.05, 0.85)
}

/// The stage at which a column's grass is grown: one to two blocks high.
fn grown(seed: u32, x: i32, z: i32) -> u8 {
    ONE_BLOCK + (hash01(seed ^ 0x6C, x, z) * f32::from(STAGES - ONE_BLOCK + 1)) as u8
}

impl World {
    /// Time passes for grass.
    pub(crate) fn age_grass(&mut self, dt: f32) {
        if !self.has_snow() {
            self.grass_age += f64::from(dt);
        }
    }

    /// Snow falls on a cell, or melts there: grass in it dies, and once there's room it's back, as a sprout.
    pub(crate) fn snow_kills_grass(&mut self, p: IVec3) {
        if self.grass_grows_at(p) {
            self.cut_grass.insert(p, self.grass_age - self.stage_time(p));
            if let Some(last) = self.grown.get_mut(&ChunkPos::of_block(p.x, p.z)) {
                *last = f64::NEG_INFINITY;
            }
        }
    }

    /// Whether a chunk has the grass it should have, give or take.
    pub fn is_grown(&self, pos: ChunkPos) -> bool {
        self.grown.contains_key(&pos)
    }

    /// Let chunks catch up with the age of grass, the nearest first.
    pub(crate) fn grow_grass(&mut self, center: ChunkPos) {
        let due = |pos: &ChunkPos| {
            let near = pos.distance_squared(center) <= NEAR * NEAR;
            let interval = if near { NEAR_INTERVAL } else { FAR_INTERVAL };
            match self.grown.get(pos) {
                Some(last) => self.grass_age - last >= interval,
                // Where the last winter's snow fell depends on what's around.
                None => self.last_winter.is_none() || self.is_surrounded(*pos),
            }
        };
        let mut due: Vec<_> = self.chunks.keys().copied().filter(due).collect();
        due.sort_unstable_by_key(|pos| pos.distance_squared(center));
        for pos in due.into_iter().take(CHUNKS_PER_STEP) {
            self.grow(pos);
        }
    }

    fn grow(&mut self, pos: ChunkPos) {
        let is_new = self.grown.insert(pos, self.grass_age).is_none();
        // It may not have been loaded when that winter's snow killed its grass.
        let missed = self.last_winter.filter(|_| is_new).map(|winter| (winter, Heights::new(self, pos)));
        // Where a bit of snow outlasts the winter, its grass doesn't.
        let winter = self.has_snow();
        let room = |b: Block| b == Block::Air || b.is_tall_grass() || (b.snowy_grass().is_some() && !winter);
        let chunk = self.chunks[&pos].clone();
        let mut grown = Vec::new();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            let column = IVec3::new(pos.x * SIZE + x, 0, pos.z * SIZE + z);
            if !grows(self.seed(), column.x, column.z) {
                continue;
            }
            // Down to the ground. Trees let enough light through, but roofs don't.
            let mut y = HEIGHT - 1;
            let mut covered = false;
            while y > 0 && chunk.get(x, y, z) != Block::Grass {
                let block = chunk.get(x, y, z);
                covered |= block.is_solid() && (!block.is_leaves() || self.is_placed(column + IVec3::Y * y));
                y -= 1;
            }
            y += 1;
            if y <= 1 || y + 1 >= HEIGHT || !room(chunk.get(x, y, z)) {
                continue;
            }
            let p = column + IVec3::Y * y;
            if let Some((winter, heights)) = &missed
                && self.cut_grass.get(&p).is_none_or(|&cut| cut < winter.thawed - self.stage_time(p))
                && self.snow_reaches(p - IVec3::Y, winter.deepest, heights)
            {
                self.cut_grass.insert(p, winter.thawed - self.stage_time(p));
            }
            let has_room_above = room(chunk.get(x, y + 1, z));
            let stage = match self.grass_stage(p) {
                _ if covered => 0,
                stage if has_room_above => stage,
                stage => stage.min(ONE_BLOCK),
            };
            let (block, above) = Block::of_grass(stage);
            if chunk.get(x, y, z) != block {
                grown.push((x, y, z, block));
            }
            if has_room_above && chunk.get(x, y + 1, z) != above {
                grown.push((x, y + 1, z, above));
            }
        }
        if grown.is_empty() {
            return;
        }
        drop(chunk);
        // These aren't changes to save: it would grow the same again.
        let chunk = Arc::make_mut(self.chunks.get_mut(&pos).expect("it's loaded"));
        for (x, y, z, block) in grown {
            chunk.set(x, y, z, block);
        }
        // One for all of it, as with snow.
        self.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), false);
    }

    /// How long a stage takes in a column: each grows at its own pace.
    fn stage_time(&self, p: IVec3) -> f64 {
        STAGE * f64::from(0.75 + 0.5 * hash01(self.seed() ^ 0x6D, p.x, p.z))
    }

    /// How far grass has grown at a place where it does; 0 if it hasn't sprouted.
    fn grass_stage(&self, p: IVec3) -> u8 {
        let seed = self.seed();
        let stage = self.stage_time(p);
        let stages = match self.cut_grass.get(&p) {
            // Rounding mustn't make a fresh sprout of 0.999 stages.
            Some(cut) => (self.grass_age - cut) / stage + 1e-6,
            // The world starts out with some of every stage.
            None => self.grass_age / stage + f64::from(hash01(seed ^ 0x6E, p.x, p.z)) * f64::from(STAGES + 1),
        };
        (stages.max(0.0) as u8).min(grown(seed, p.x, p.z))
    }

    fn grass_grows_at(&self, p: IVec3) -> bool {
        self.at(p - IVec3::Y) == Some(Block::Grass) && grows(self.seed(), p.x, p.z)
    }

    /// Something was done to a cell: grass there has to start over.
    pub(crate) fn cut_grass(&mut self, p: IVec3) {
        if self.grass_grows_at(p) {
            self.cut_grass.insert(p, self.grass_age);
        }
    }

    /// The top of tall grass goes when what's under it does.
    pub(crate) fn drop_grass_top(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        let pos = ChunkPos::of_block(p.x, p.z);
        if !self.at(p).is_some_and(Block::holds_grass_top)
            && self.at(above).is_some_and(Block::is_grass_top)
            && let Some(chunk) = self.chunks.get_mut(&pos)
        {
            // If it stood on snow, it was saved.
            if let Some(saved) = self.changes.get_mut(&pos).and_then(|c| c.get_mut(&above)) {
                *saved = Block::Air;
            }
            Arc::make_mut(chunk).set(p.x.rem_euclid(SIZE), above.y, p.z.rem_euclid(SIZE), Block::Air);
        }
    }
}
