//! The snow in chunks: on the ground, where it's blocks, and around what stands in it. Where it falls, slides and melts isn't
//! known here.

use super::ChunkManager;
use crate::block::Table;
use crate::chunk::ChunkPos;
use crate::places::Places;
use crate::{Block, Point};
use glam::{IVec3, Vec3};
use std::sync::LazyLock;

/// How deep snow that slid down can get, in blocks, and more layers than lie anywhere.
pub const DEEPEST: i32 = 24;
/// How high the step of what has one is, in layers: where those in their cell begin.
const LOWER_STEP: u8 = 4;

/// Whether snow falls through or past it, to the ground, where it may bury it.
#[inline]
pub fn lets_snow_by(block: Block) -> bool {
    // It's asked all the time.
    static LETS: LazyLock<Table<bool>> = LazyLock::new(|| Block::table(find_lets_snow_by));
    LETS[block as usize]
}

fn find_lets_snow_by(block: Block) -> bool {
    (matches!(block, Block::Air | Block::Sticks) || block.is_twigs() || block.is_tall_grass() || block.stands_in_snow())
        && !block.has_step()
}

/// Whether snow that gets to a block through the one above falls on. It does past leaves right under twigs or other leaves, as
/// there's no room for it to lie on them.
pub fn falls_past(block: Block, above: Option<Block>) -> bool {
    lets_snow_by(block) || (block.is_leaves() && above.is_some_and(Block::is_leaves))
}

impl ChunkManager {
    /// How many layers high the snow is around something that stands in it.
    pub fn buried(&self, p: IVec3) -> u8 {
        self.at(p).map_or(0, |block| self.buried_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    fn buried_with(&self, p: IVec3, block: Block) -> u8 {
        if !block.stands_in_snow() {
            return 0;
        }
        let chunk = self.buried.get(&ChunkPos::of_block(p.x, p.z));
        chunk.and_then(|b| b.get(&p)).copied().unwrap_or(0)
    }

    /// All of those in a chunk.
    pub fn buried_in(&self, pos: ChunkPos) -> Places<IVec3, u8> {
        self.buried.get(&pos).cloned().unwrap_or_default()
    }

    /// Whether what stands in a cell is in water or ice, so that no snow can lie around it.
    pub fn keeps_snow_out(&self, p: IVec3, block: Block) -> bool {
        block.stands_in_snow() && self.is_soaked_with(p, block)
    }

    /// The snow in a cell, whether or not something stands in it: layers, and whether they're packed.
    pub fn snow_at(&self, p: IVec3) -> Option<(u8, bool)> {
        self.snow_with(p, self.at(p)?)
    }

    /// The same, for the block that's there.
    #[inline]
    fn snow_with(&self, p: IVec3, block: Block) -> Option<(u8, bool)> {
        let buried = self.buried_with(p, block);
        if buried > 0 { Some((buried, false)) } else { block.lying_snow() }
    }

    /// Whether a point is under the top of loose snow.
    pub fn is_in_loose_snow(&self, at: Point) -> bool {
        let p = at.floor().as_ivec3();
        self.snow_at(p).is_some_and(|(layers, packed)| !packed && at.y - at.y.floor() < f32::from(layers) / 8.0)
    }

    /// The first cell from here up that isn't full of loose snow. What's seen of someone in the snow is lit as it is there.
    pub fn over_loose_snow(&self, p: IVec3) -> IVec3 {
        (0..).map(|up| p + IVec3::Y * up).find(|&p| !self.is_full_of_loose_snow(p)).unwrap_or(p)
    }

    /// Whether whoever wades through the loose snow in a cell can be all the way down in it.
    pub fn is_full_of_loose_snow(&self, p: IVec3) -> bool {
        self.floats_at(p, 0).is_some_and(|height| height >= 1.0)
    }

    /// Whether snow lies on a step in a cell, and not on top of the ice around that.
    pub fn has_step(&self, p: IVec3) -> bool {
        self.at(p).is_some_and(|block| self.has_step_with(p, block))
    }

    /// The same, for the block that's there.
    #[inline]
    fn has_step_with(&self, p: IVec3, block: Block) -> bool {
        // Whatever has one stands in snow, and that's quicker to tell.
        block.stands_in_snow() && block.has_step() && !self.is_iced_with(p, block)
    }

    /// The same as `snow_at`, without counting the step of what has one.
    pub fn layers_at(&self, p: IVec3) -> Option<(u8, bool)> {
        let block = self.at(p)?;
        let (layers, packed) = self.snow_with(p, block)?;
        Some((if self.has_step_with(p, block) { layers.saturating_sub(LOWER_STEP) } else { layers }, packed))
    }

    /// The loose snow under someone's feet, and how many layers it is.
    pub fn snow_underfoot(&self, feet: Point) -> Option<(IVec3, u8)> {
        [feet, feet + Vec3::NEG_Y * 0.1].into_iter().find_map(|p| {
            let p = p.floor().as_ivec3();
            let (layers, packed) = self.layers_at(p)?;
            (!packed).then_some((p, layers))
        })
    }

    /// The snow that's in a cell along with what it lies on, as on a step, isn't on top of what's below.
    pub fn covering(&self, p: IVec3) -> Option<(u8, bool)> {
        let block = self.at(p)?;
        self.snow_with(p, block).filter(|_| !self.has_step_with(p, block))
    }

    /// What's left in a cell when what stands in it is taken away.
    pub fn left_without(&self, p: IVec3) -> Block {
        Block::of_snow(self.layers_at(p).filter(|_| self.buried(p) > 0).map_or(0, |s| s.0))
    }

    /// The highest y in a column that isn't air, or anything else that snow falls past or buries.
    pub fn highest(&self, x: i32, z: i32) -> i32 {
        let Some(chunk) = self.get(&ChunkPos::of_block(x, z)) else { return 0 };
        let column = chunk.under_sky(x, z);
        let stops = |(y, &block): (usize, &Block)| {
            let p = IVec3::new(x, y as i32, z);
            // Most of it is air.
            block != Block::Air
                && (!falls_past(block, column.get(y + 1).copied())
                    || (block.stands_in_snow() && (self.buried(p) > 0 || self.keeps_snow_out(p, block))))
        };
        let mut down = column.iter().enumerate().rev();
        down.find(|&at| stops(at)).map_or(0, |(y, _)| y as i32)
    }

    /// What the snow in a column lies on, if `top` is the top of the snow.
    pub fn under_snow(&self, mut top: IVec3) -> IVec3 {
        for _ in 0..DEEPEST {
            if self.covering(top).is_none() {
                break;
            }
            top.y -= 1;
        }
        top
    }

    /// Layers of snow lying on a block.
    pub fn snow_on(&self, p: IVec3) -> i32 {
        let on_step = self.layers_at(p).filter(|_| self.has_step(p)).map_or(0, |s| s.0);
        i32::from(on_step) + self.snow_above(p)
    }

    /// Those that are in the cells above it.
    pub fn snow_above(&self, p: IVec3) -> i32 {
        (1..=DEEPEST).map_while(|dy| self.covering(p + IVec3::Y * dy)).map(|(layers, _)| i32::from(layers)).sum()
    }

    /// Set how many layers high the snow is around something. Whether that's held up isn't looked at.
    pub fn bury(&mut self, p: IVec3, layers: u8) {
        let layers = match layers {
            _ if self.at(p).is_some_and(|block| self.keeps_snow_out(p, block)) => 0,
            // The first is on the step, and so is the last.
            1..LOWER_STEP if self.has_step(p) => LOWER_STEP + 1,
            LOWER_STEP if self.has_step(p) => 0,
            layers => layers,
        };
        let pos = ChunkPos::of_block(p.x, p.z);
        if layers > 0 {
            self.buried.or_default(pos).insert(p, layers);
            self.stir(pos);
        } else if let Some(chunk) = self.buried.get_mut(&pos)
            && chunk.remove(&p).is_some()
        {
            self.stir(pos);
        }
    }

    /// How high in a cell those float who wade through the loose snow in it, if there's any.
    pub fn floats_at(&self, p: IVec3, sinks: u8) -> Option<f32> {
        let (layers, packed) = self.snow_at(p)?;
        // Feet get through the snow on a step, unless it fills the cell.
        if packed || layers < 8 && self.at(p).is_some_and(Block::has_step) {
            return None;
        }
        // Only into the topmost.
        let sinks = if sinks > 0 && self.snow_at(p + IVec3::Y).is_some() { 0 } else { sinks };
        Some(Block::of_snow(layers).standing_height_with(sinks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Land;
    use std::sync::Arc;

    #[test]
    fn snow_lies_on_the_ground_and_around_what_stands_in_it_but_not_in_water() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let pos = ChunkPos::new(0, 0);
        chunks.load(pos, Arc::default());
        let ground = IVec3::new(3, 70, 5);
        chunks.set(ground, Block::Stone);
        chunks.set(ground + IVec3::Y, Block::Fence);
        assert_eq!((chunks.snow_on(ground), chunks.stirred(&pos)), (0, 0));
        chunks.bury(ground + IVec3::Y, 8);
        chunks.set(ground + IVec3::Y * 2, Block::of_snow(3));
        assert_eq!((chunks.snow_on(ground), chunks.stirred(&pos)), (11, 1));
        assert_eq!(chunks.left_without(ground + IVec3::Y), Block::of_snow(8));
        assert_eq!(chunks.highest(3, 5), 72);
        assert_eq!(chunks.under_snow(ground + IVec3::Y * 2), ground);
        // With water around it.
        chunks.set_fill(ground + IVec3::Y, Some(14));
        chunks.bury(ground + IVec3::Y, 8);
        assert_eq!(chunks.buried(ground + IVec3::Y), 0);
    }
}
