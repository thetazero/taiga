//! Tall grass. Where it grows and how far along it is follow from the seed, from how long grass has
//! been growing in this world, and when the player or snow last put an end to it, so that's all there is
//! to save.
//!
//! The ground itself is different: what grows on it spreads onto bare dirt, and that's a change like any other.

use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::climate::warmth;
use crate::flowers::flower;
use crate::noise::{noise_over, place_hash01};
use crate::{Block, DAY, TICK, Weather, World};
use glam::IVec3;
use std::sync::Arc;

/// How many climates plants grow in, each a degree warmer than the one before, and which is that of the lowlands where
/// the player starts.
pub(crate) const CLIMATES: usize = 64;
const USUAL_CLIMATE: f32 = 32.0;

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

/// What spreads onto bare dirt beside it, in about a `STAGE`.
const SPREADING: [Block; 3] = [Block::Grass, Block::Moss, Block::Lichen];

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
            _ if self.is_flower() => Block::SnowyGrass1,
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
pub(crate) fn grows(seed: u32, x: i32, z: i32) -> bool {
    let density = 0.35 + 0.8 * noise_over(seed ^ 0x6A, x as f32, z as f32, 20.0);
    place_hash01(seed ^ 0x6B, x, z) < density.clamp(0.05, 0.85)
}

/// The stage at which a column's grass is grown: one to two blocks high. Flowers are one.
fn grown(seed: u32, x: i32, z: i32) -> u8 {
    if flower(seed, x, z).is_some() {
        return ONE_BLOCK;
    }
    ONE_BLOCK + (place_hash01(seed ^ 0x6C, x, z) * f32::from(STAGES - ONE_BLOCK + 1)) as u8
}

/// The climate of a place.
fn climate(p: IVec3) -> usize {
    ((warmth(p.as_vec3()) + USUAL_CLIMATE).round() as usize).min(CLIMATES - 1)
}

impl World {
    /// For how long plants have been growing at a place, in seconds.
    pub(crate) fn grass_age_at(&self, p: IVec3) -> f64 {
        self.grass_age + self.warm_age[climate(p)]
    }

    /// The same for a chunk, where it's the warmest.
    fn grass_age_in(&self, pos: ChunkPos) -> f64 {
        self.grass_age_at(IVec3::new(pos.x * SIZE, 0, pos.z * SIZE))
    }

    /// Let plants grow for a tick, but not in the cold.
    pub(crate) fn age_grass(&mut self, weather: &Weather) {
        for (i, age) in self.warm_age.iter_mut().enumerate() {
            if weather.typical_of(i as f32 - USUAL_CLIMATE).temperature > 0.0 {
                *age += f64::from(TICK);
            }
        }
    }

    /// What's in `cut_grass` about a cell.
    fn cut_at(&self, p: IVec3) -> Option<f64> {
        self.cut_grass.get(&ChunkPos::of_block(p.x, p.z))?.get(&p).copied()
    }

    pub(crate) fn note_cut(&mut self, p: IVec3, age: f64) {
        self.cut_grass.or_default(ChunkPos::of_block(p.x, p.z)).insert(p, age);
    }

    /// Snow falls on a cell, or melts there: grass in it dies, and once there's room it's back, as a sprout.
    pub(crate) fn snow_kills_grass(&mut self, p: IVec3) {
        if self.grass_grows_at(p) {
            self.note_cut(p, self.grass_age_at(p) - self.stage_time(p));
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
            self.grown.get(pos).is_none_or(|last| self.grass_age_in(*pos) - last >= interval)
        };
        let mut due: Vec<_> = self.chunks.keys().copied().filter(due).collect();
        due.sort_unstable_by_key(|pos| pos.distance_squared(center));
        for pos in due.into_iter().take(CHUNKS_PER_STEP) {
            self.grow(pos);
        }
    }

    /// The highest block in a column that isn't a tree's leaves, if it's dirt that something could grow on.
    fn bare_dirt(&self, x: i32, z: i32) -> Option<IVec3> {
        let column = self.chunks.get(&ChunkPos::of_block(x, z))?.column(x.rem_euclid(SIZE), z.rem_euclid(SIZE));
        let shades = |y: &i32| {
            let block = column[*y as usize];
            block.is_solid() && (!block.is_leaves() || self.is_placed(IVec3::new(x, *y, z)))
        };
        let y = (0..HEIGHT - 1).rev().find(shades)?;
        let above = column[y as usize + 1];
        let free = above == Block::Air || above.is_leaves() || (above.is_plant() && above.snowy_grass().is_none());
        let p = IVec3::new(x, y, z);
        (column[y as usize] == Block::Dirt && free && self.buried(p + IVec3::Y) == 0).then_some(p)
    }

    /// Grass, moss and lichen spread onto bare dirt in a chunk, as far as they should have by now.
    fn spread_grass(&mut self, pos: ChunkPos) {
        let columns = (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (pos.x * SIZE + x, pos.z * SIZE + z)));
        let mut bare: Vec<_> = columns.filter_map(|(x, z)| self.bare_dirt(x, z)).collect();
        // What one becomes spreads on from there.
        loop {
            let count = bare.len();
            bare.retain(|&p| !self.overgrow(p));
            if bare.len() == count {
                return;
            }
        }
    }

    /// Let what's beside bare dirt grow over it, if it's time. Whether it did.
    fn overgrow(&mut self, p: IVec3) -> bool {
        let around = (0..27).map(|i| p + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1));
        let now = self.grass_age_at(p + IVec3::Y);
        // Since when it's been there. Grass is the first to spread.
        let first = around
            .filter_map(|q| {
                let rank = SPREADING.iter().position(|b| self.at(q) == Some(*b))?;
                let since = self.cut_at(q + IVec3::Y).unwrap_or(f64::NEG_INFINITY);
                // As old here as it is there.
                Some((rank, now - (self.grass_age_at(q + IVec3::Y) - since)))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let Some((rank, since)) = first else { return false };
        // What was bare before anyone looked only counts from now on.
        let bare_since = self.cut_at(p + IVec3::Y).unwrap_or_else(|| {
            self.note_cut(p + IVec3::Y, now);
            now
        });
        let then = bare_since.max(since) + self.stage_time(p);
        if then > now {
            return false;
        }
        self.set(p, SPREADING[rank]);
        // It grows tall from then on.
        self.note_cut(p + IVec3::Y, then);
        true
    }

    pub(crate) fn grow(&mut self, pos: ChunkPos) {
        self.spread_grass(pos);
        self.grown.insert(pos, self.grass_age_in(pos));
        let room = |b: Block| b == Block::Air || b.is_tall_grass();
        let chunk = &self.chunks[&pos];
        let mut grown = Vec::new();
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
            let column = IVec3::new(pos.x * SIZE + x, 0, pos.z * SIZE + z);
            if !grows(self.seed(), column.x, column.z) {
                continue;
            }
            // Down to the ground. Trees let enough light through, but roofs don't.
            let mut y = chunk.under_sky(x, z).len() as i32 - 1;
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
            let has_room_above = room(chunk.get(x, y + 1, z));
            let stage = match self.grass_stage(p) {
                _ if covered || self.forage.is_taken(p) => 0,
                stage if has_room_above => stage,
                stage => stage.min(ONE_BLOCK),
            };
            let (block, above) = Block::of_grass(stage);
            let block = self.blooming(p.x, p.z).filter(|_| stage == ONE_BLOCK).unwrap_or(block);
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
        // These aren't changes to save: it would grow the same again.
        let chunk = Arc::make_mut(self.chunks.get_mut(&pos).expect("it's loaded"));
        for (x, y, z, block) in grown {
            chunk.set(x, y, z, block);
        }
        // One for all of it: the middle, as chunks around it needn't be drawn anew.
        self.log_change(IVec3::new(pos.x * SIZE + SIZE / 2, 0, pos.z * SIZE + SIZE / 2), false);
    }

    /// How long a stage takes in a column: each grows at its own pace.
    fn stage_time(&self, p: IVec3) -> f64 {
        STAGE * f64::from(0.75 + 0.5 * place_hash01(self.seed() ^ 0x6D, p.x, p.z))
    }

    /// How far grass has grown at a place where it does; 0 if it hasn't sprouted.
    fn grass_stage(&self, p: IVec3) -> u8 {
        let seed = self.seed();
        let stage = self.stage_time(p);
        let stages = match self.cut_at(p) {
            // Rounding mustn't make a fresh sprout of 0.999 stages.
            Some(cut) => (self.grass_age_at(p) - cut) / stage + 1e-6,
            // The world starts out with some of every stage.
            None => {
                self.grass_age_at(p) / stage + f64::from(place_hash01(seed ^ 0x6E, p.x, p.z)) * f64::from(STAGES + 1)
            }
        };
        (stages.max(0.0) as u8).min(grown(seed, p.x, p.z))
    }

    fn grass_grows_at(&self, p: IVec3) -> bool {
        self.at(p - IVec3::Y) == Some(Block::Grass) && grows(self.seed(), p.x, p.z)
    }

    /// Something was done to a cell: grass there has to start over, and so does what would spread onto dirt.
    pub(crate) fn cut_grass(&mut self, p: IVec3) {
        let uncovers_dirt = self.at(p - IVec3::Y) == Some(Block::Dirt) && !self.at(p).is_some_and(Block::is_solid);
        if self.grass_grows_at(p) || uncovers_dirt {
            self.note_cut(p, self.grass_age_at(p));
        }
        if self.at(p) == Some(Block::Dirt) {
            self.note_cut(p + IVec3::Y, self.grass_age_at(p + IVec3::Y));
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
