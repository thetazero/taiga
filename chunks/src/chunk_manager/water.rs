//! The water in chunks: how full of it each cell is, how frozen, and how warm. How it flows, freezes and warms isn't known here.

use super::ChunkManager;
use crate::chunk::{ChunkPos, SIZE, in_chunk, nth_column};
use crate::generate::WATER_LEVEL;
use crate::hash::HashMap;
use crate::noise::noise_over;
use crate::places::Places;
use crate::torus::near;
use crate::{Block, Point};
use glam::{IVec3, Vec3};
use taiga_matter::passing::lets_air_by;
use taiga_matter::water::{FULL, around_block, kept, sixteenths};

/// Only this many blocks of water mix, and are looked at for how deep it is.
pub const DEEPEST: i32 = 8;
/// The temperature at which water is the heaviest.
pub const HEAVIEST: f32 = 4.0;
/// How warm the top of water is that doesn't freeze anywhere.
pub const UNFROZEN: f32 = 0.5;
/// How much the thickness of ice differs from place to place, as a share of that.
const PATCHY: f32 = 0.35;
/// And by how many blocks besides.
const EARLY: f32 = 0.06;
/// What's this close to the top of the ice around a block is on it.
const ON_ICE: f32 = 0.05;

/// A column of water.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Water {
    /// How warm its topmost block is, and the rest with the ground under it.
    pub top: f32,
    pub bottom: f32,
    /// How thick the ice on it is, in blocks.
    pub ice: f32,
    /// How much warmer than that all of it is, because it came from a hot spring.
    pub warm: f32,
    /// How much water there is, frozen or not, in blocks, as ice stays where it froze when that sinks. If it's 0, there's as
    /// much as it looks like.
    pub holds: f32,
}

impl Default for Water {
    fn default() -> Self {
        Self { top: HEAVIEST, bottom: HEAVIEST, ice: 0.0, warm: 0.0, holds: 0.0 }
    }
}

impl ChunkManager {
    /// Whether there's water in a cell along with a block. That's so if it's known how full it is.
    pub fn is_soaked(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.is_soaked_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    pub fn is_soaked_with(&self, p: IVec3, block: Block) -> bool {
        block.holds_water() && self.has_fill(p)
    }

    /// Whether there's water in a cell, even if there's thin ice on it, with a block in it or not.
    pub fn has_water(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.has_water_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    pub fn has_water_with(&self, p: IVec3, block: Block) -> bool {
        block.is_water() || (self.is_soaked_with(p, block) && !self.is_iced_with(p, block))
    }

    /// What there is around the block that's in a cell, if that's in water: that, or some kind of ice.
    pub fn around(&self, p: IVec3, block: Block) -> Option<Block> {
        // That's asked for every block around every body, so what's quick to tell comes first.
        if !block.holds_water() {
            return None;
        }
        self.fills.get(&ChunkPos::of_block(p.x, p.z))?.get(&p).map(|&fill| around_block(fill))
    }

    /// Whether there's ice around a block that carries what's on it.
    #[inline]
    pub fn is_iced_with(&self, p: IVec3, block: Block) -> bool {
        self.around(p, block).is_some_and(Block::is_ice)
    }

    /// Whether there's something solid in a cell, or ice around a block that isn't, as a ladder.
    pub fn is_firm(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| block.is_solid() || self.is_iced_with(p, block))
    }

    /// The ice in a cell that something with its bottom this high up is in, rather than on top of.
    pub fn ice_against(&self, p: IVec3, bottom: f32) -> Option<Block> {
        let is_on_it = || bottom > p.y as f32 + FULL - ON_ICE && self.at(p).is_some_and(|b| self.is_iced_with(p, b));
        self.ice_in(p).filter(|_| !is_on_it())
    }

    /// Whether something with its bottom this high up is over the ice around a block, as on top of the block, and not on it.
    pub fn is_over_ice(&self, p: IVec3, bottom: f32) -> bool {
        bottom > p.y as f32 + FULL + ON_ICE && self.at(p).is_some_and(|block| self.is_iced_with(p, block))
    }

    /// Whether the block in a cell bears what's over that by itself, whatever is around it, as upper slabs do.
    pub fn bears_over_water(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|b| b.holds_water() && b.bears_snow())
    }

    /// The ice in a cell, even if it's thin, with a block in it or not.
    pub fn ice_in(&self, p: IVec3) -> Option<Block> {
        let block = self.at(p)?;
        Some(self.around(p, block).unwrap_or(block)).filter(|b| b.is_frozen())
    }

    /// Whether something in a cell, at this height, is in the water there. With no block to stand on, it is, or soon will be.
    pub fn reaches_water(&self, p: IVec3, y: f32) -> bool {
        self.has_water(p) && (!self.is_soaked(p) || y < p.y as f32 + self.fill(p))
    }

    /// Whether there's water in a cell that's higher than this in it, frozen or not.
    pub fn is_flooded(&self, p: IVec3, up: f32) -> bool {
        self.is_wet_at(p) && self.fill(p) > up
    }

    /// Whether an animal here swims, and doesn't stand on something over the water.
    pub fn is_swimming(&self, pos: Point) -> bool {
        let at = pos + Vec3::Y * 0.3;
        self.reaches_water(at.floor().as_ivec3(), at.y)
    }

    /// There may be a block in it, and it may be frozen.
    pub fn is_wet_at(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| block.is_wet() || self.is_soaked_with(p, block))
    }

    /// What there is in a cell once this is put there: without a block, the water or ice that was around the last one stays.
    pub fn left_by(&self, p: IVec3, block: Block) -> Block {
        let around = self.at(p).filter(|_| block == Block::Air).and_then(|there| self.around(p, there));
        around.unwrap_or(block)
    }

    /// How many sixteenths of a cell the water around a block fills, if there is any.
    pub fn soaked_by(&self, p: IVec3) -> Option<u8> {
        self.kept_in(p).filter(|_| self.is_soaked(p)).map(sixteenths)
    }

    /// How full a cell of water is, 0 to 1.
    pub fn fill(&self, p: IVec3) -> f32 {
        if self.is_wet_at(p + IVec3::Y) {
            return 1.0;
        }
        self.kept_in(p).map_or(FULL, |fill| f32::from(sixteenths(fill)) / 16.0)
    }

    pub fn has_fill(&self, p: IVec3) -> bool {
        self.kept_in(p).is_some()
    }

    /// In sixteenths.
    pub fn set_fill(&mut self, p: IVec3, fill: Option<u8>) {
        let pos = ChunkPos::of_block(p.x, p.z);
        if let Some(fill) = fill {
            self.fills.or_default(pos).insert(p, fill);
            // Rivers get there from afar.
            self.note(pos);
        } else if let Some(fills) = self.fills.get_mut(&pos) {
            fills.remove(&p);
        }
    }

    /// How full the topmost cells of water are in a chunk and right around it, in sixteenths, unless that's as usual. They
    /// have coordinates next to those of the chunk.
    pub fn fills_around(&self, pos: ChunkPos) -> Places<IVec3, u8> {
        let is_by = |v: i32, chunk: i32| (chunk * SIZE - 1..=(chunk + 1) * SIZE).contains(&v);
        let corner = IVec3::new(pos.x, 0, pos.z) * SIZE;
        let chunks = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ChunkPos::new(pos.x + x, pos.z + z)));
        let fills = chunks.filter_map(|pos| self.fills.get(&pos)).flatten().map(|(&p, &fill)| (near(p, corner), fill));
        fills.filter(|(p, _)| is_by(p.x, pos.x) && is_by(p.z, pos.z)).collect()
    }

    /// Whether a point is in water.
    pub fn is_in_water(&self, at: impl Into<Point>) -> bool {
        let at = at.into();
        let p = at.floor().as_ivec3();
        self.has_water(p) && at.y - at.y.floor() < self.fill(p)
    }

    /// How much of the way up from a point is in water, in blocks.
    pub fn water_between(&self, from: Vec3, up: f32) -> f32 {
        let (lo, hi) = (from.y, from.y + up);
        let cells = (lo.floor() as i32..=hi.floor() as i32).map(|y| from.floor().as_ivec3().with_y(y));
        let wet = cells.filter(|&p| self.has_water(p));
        wet.map(|p| (hi.min(p.y as f32 + self.fill(p)) - lo.max(p.y as f32)).max(0.0)).sum()
    }

    /// The y of the topmost water in a column, frozen or not, or if there's none, where it was.
    pub fn water_top(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.get(&ChunkPos::of_block(x, z)) else { return WATER_LEVEL };
        chunk.water_top(x, z)
    }

    pub fn kept_in(&self, p: IVec3) -> Option<u8> {
        self.fills.get(&ChunkPos::of_block(p.x, p.z))?.get(&p).copied()
    }

    /// Whether there's air over a cell of water, or snow, and no more water.
    pub fn has_air_over(&self, p: IVec3) -> bool {
        let above = p + IVec3::Y;
        self.at(above).is_some_and(|b| (lets_air_by(b) || b.is_snow()) && !self.is_soaked_with(above, b))
    }

    /// How deep the water in a column is, frozen or not, if it's open to the air. Snow doesn't matter.
    pub fn open_water(&self, p: IVec3) -> Option<i32> {
        self.at(p).filter(|_| self.is_wet_at(p) && self.has_air_over(p))?;
        let below = (1..DEEPEST).take_while(|&y| self.is_wet_at(p - IVec3::Y * y));
        Some(1 + below.count() as i32)
    }

    /// The column of water at a place. Where it isn't known, it's as water is at first.
    pub fn water_in(&self, p: IVec3) -> Water {
        let waters = self.waters.get(&ChunkPos::of_block(p.x, p.z));
        waters.and_then(|w| w.get(nth_column(p.x, p.z))).copied().unwrap_or_default()
    }

    /// The column of water at a place, to change it, if it's known.
    pub fn water_at(&mut self, p: IVec3) -> Option<&mut Water> {
        self.waters.get_mut(&ChunkPos::of_block(p.x, p.z))?.get_mut(nth_column(p.x, p.z))
    }

    /// How thick the ice is in one place, on this water.
    pub fn ice_at(&self, p: IVec3, water: Water) -> f32 {
        let patch = noise_over(self.land.seed() ^ 0x1CED, p.x as f32, p.z as f32, 9.0);
        // Some freezes a bit before the rest, so that chunks' edges don't show.
        let first =
            (water.ice.min(1.0) - (water.top + water.warm) * EARLY / UNFROZEN) * (1.0 + PATCHY * patch) + EARLY * patch;
        first.min(1.0) + (water.ice - 1.0).max(0.0)
    }

    /// How thick the ice is on the water that this is the top of.
    pub fn ice_thickness(&self, p: IVec3) -> Option<f32> {
        let waters = self.waters.get(&ChunkPos::of_block(p.x, p.z))?;
        waters.get(nth_column(p.x, p.z)).map(|&water| self.ice_at(p, water))
    }

    /// The topmost cell with water in a column, frozen or not, with a block in it or not.
    pub fn surface_in(&self, x: i32, z: i32) -> IVec3 {
        let pos = ChunkPos::of_block(x, z);
        let Some(chunk) = self.get(&pos).filter(|_| self.fills.contains_key(&pos)) else {
            return IVec3::new(x, self.water_top(x, z), z);
        };
        let column = chunk.under_sky(x, z);
        let is_soaked = |y: &i32| self.is_soaked_with(IVec3::new(x, *y, z), column[*y as usize]);
        let soaked = (0..column.len() as i32).rev().find(is_soaked);
        IVec3::new(x, chunk.water_top_with(x, z, soaked), z)
    }

    /// Whether there's ice somewhere in the water over a cell.
    pub fn is_under_ice(&self, p: IVec3) -> bool {
        let mut over = (p.y + 1..).map(|y| p.with_y(y)).take_while(|&p| self.is_wet_at(p));
        over.any(|p| self.ice_in(p).is_some())
    }

    /// The topmost cell in each column of a chunk that has water along with a block, and what's around that there: water, or
    /// some kind of ice.
    pub fn soaked_tops(&self, pos: ChunkPos) -> impl Iterator<Item = ((i32, i32), (i32, Block))> + use<> {
        let mut tops: HashMap<_, (i32, Block)> = HashMap::default();
        for &p in self.fills.get(&pos).into_iter().flat_map(|fills| fills.keys()) {
            let Some(around) = self.at(p).and_then(|block| self.around(p, block)) else { continue };
            let top = tops.entry(in_chunk(p.x, p.z)).or_insert((p.y, around));
            if p.y > top.0 {
                *top = (p.y, around);
            }
        }
        tops.into_iter()
    }

    /// Have the water around a block freeze or thaw. Returns whether there is any. A chunk isn't saved because of that.
    pub fn freeze_around(&mut self, p: IVec3, ice: Block) -> bool {
        let pos = ChunkPos::of_block(p.x, p.z);
        let Some(fill) = self.fills.get_mut(&pos).and_then(|fills| fills.get_mut(&p)) else { return false };
        *fill = kept(sixteenths(*fill), ice);
        self.stir(pos);
        true
    }

    /// What's in a chunk along with its blocks changed: the snow or the water around them.
    pub fn stir(&mut self, pos: ChunkPos) {
        *self.stirred.entry(pos).or_default() += 1;
    }

    /// How often that was. As long as it and `Chunk::stamp` stay the same, so does what a body meets there.
    pub fn stirred(&self, pos: &ChunkPos) -> u64 {
        self.stirred.get(pos).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Land;
    use std::sync::Arc;

    #[test]
    fn a_cell_can_have_both_a_block_and_water_that_freezes() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let pos = ChunkPos::new(0, 0);
        chunks.load(pos, Arc::default());
        let p = IVec3::new(3, 70, 5);
        chunks.set(p, Block::Fence);
        assert!(!chunks.is_wet_at(p) && !chunks.freeze_around(p, Block::Ice), "there's no water to freeze");
        chunks.set_fill(p, Some(8));
        assert!(chunks.has_water(p) && chunks.fill(p) == 0.5);
        assert!(chunks.is_in_water(p.as_vec3() + 0.4) && !chunks.is_in_water(p.as_vec3() + 0.6));
        assert!(chunks.freeze_around(p, Block::Ice));
        assert_eq!((chunks.ice_in(p), chunks.has_water(p), chunks.fill(p)), (Some(Block::Ice), false, 0.5));
        assert!(chunks.is_firm(p) && chunks.is_wet_at(p) && chunks.open_water(p) == Some(1));
        assert_eq!(chunks.left_by(p, Block::Air), Block::Ice, "it stays without the block");
        assert_eq!(chunks.soaked_tops(pos).collect::<Vec<_>>(), [((3, 5), (70, Block::Ice))]);
    }

    #[test]
    fn what_is_known_of_a_chunk_is_let_go_of_with_it() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let pos = ChunkPos::new(0, 0);
        chunks.load(pos, Arc::default());
        chunks.set_fill(IVec3::new(3, 70, 5), Some(8));
        chunks.buried.or_default(pos);
        chunks.waters.or_default(pos);
        chunks.grounds.insert(pos, Vec::new());
        chunks.stir(pos);
        chunks.evict(&pos);
        chunks.events_for_world();
        let wet = [chunks.fills.contains_key(&pos), chunks.waters.contains_key(&pos)];
        let others = [chunks.buried.contains_key(&pos), chunks.grounds.contains_key(&pos)];
        assert_eq!((wet, others, chunks.stirred(&pos)), ([false; 2], [false; 2], 0));
    }
}
