//! How warm the ground is, and with that, any place that nothing heats. What makes it warmer or colder isn't known here.

use super::ChunkManager;
use crate::Block;
use crate::chunk::{ChunkPos, nth_column};
use crate::lookup::Lookup;
use crate::rivers::HOT;
use glam::{IVec2, IVec3};
use taiga_matter::passing::{ICE_CONDUCTIVITY, lets_air_by, material, passes, under_snow};
use taiga_matter::{FLAT_SIDES, SIDES};

/// How thick layers are, from the top, in blocks. Below the last, it's as warm as that.
pub const THICK: [f32; LAYERS] = [1.0, 1.0, 2.0, 4.0, 8.0, 16.0];
pub const LAYERS: usize = 6;
/// How deep their middles are.
pub const MIDDLES: [f32; LAYERS] = [0.5, 1.5, 3.0, 6.0, 12.0, 24.0];
/// How far from the side of a cliff that makes a difference, in blocks.
const ASIDE: i32 = 3;
/// Air is indoors if there's something this near, in blocks, in at least so many of the six directions.
pub const WALL_REACH: i32 = 8;
const WALLS: usize = 4;

/// How warm the ground in a column is, layer by layer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Column {
    /// The y of its topmost block.
    pub top: i32,
    pub layers: [f32; LAYERS],
}

impl Column {
    /// How warm it is at a y, if that's not above it.
    pub fn at(&self, y: i32) -> Option<f32> {
        (y <= self.top).then(|| self.at_depth((self.top - y) as f32 + 0.5))
    }

    /// How warm it is this far under the top.
    pub fn at_depth(&self, depth: f32) -> f32 {
        let Some(below) = MIDDLES.iter().position(|&m| m > depth) else { return self.layers[LAYERS - 1] };
        let Some(above) = below.checked_sub(1) else { return self.layers[0] };
        let along = (depth - MIDDLES[above]) / (MIDDLES[below] - MIDDLES[above]);
        self.layers[above] + (self.layers[below] - self.layers[above]) * along
    }

    /// Ground was dug away, or put on top. What's left stays as warm.
    pub fn move_top(&mut self, top: i32) {
        if top != self.top {
            let lower = (self.top - top) as f32;
            let layers = MIDDLES.map(|m| self.at_depth((m + lower).max(0.0)));
            *self = Self { top, layers };
        }
    }
}

/// The ground in a column, to ask about many places in it: what's around it is only looked up once.
pub struct GroundIn<'a> {
    chunks: &'a ChunkManager,
    /// In the column, at the bottom of the world.
    foot: IVec3,
    pub column: &'a Column,
    /// The tops of those on each side of it, by how far away they are, once they're known.
    around: [Option<[Option<i32>; 4]>; ASIDE as usize],
}

impl GroundIn<'_> {
    /// How warm it is in a place, if that's in the ground. In a cliff or a boulder, it's as deep as it's far from the side.
    pub fn at(&mut self, y: i32) -> Option<f32> {
        match self.depth(y) {
            Some(depth) => Some(self.column.at_depth(depth)),
            None => self.over_hole(y),
        }
    }

    /// How warm it is in what's left of the ground over a hole, like a burrow, whose floor is the top of the column. It's
    /// thin, so that's as warm as the topmost of the nearest ground beside it, if there's only ground up to there.
    fn over_hole(&mut self, y: i32) -> Option<f32> {
        let (chunks, p) = (self.chunks, self.foot.with_y(y));
        let is_ground = |p: IVec3| chunks.at(p).is_some_and(Block::is_ground);
        if !is_ground(p) {
            return None;
        }
        for far in 1..=ASIDE {
            for (top, side) in self.tops(far).into_iter().zip(FLAT_SIDES) {
                if top.is_some_and(|top| top >= y) && (1..=far).all(|i| is_ground(p + side * i)) {
                    let beside = p + side * far;
                    return chunks.column(beside.x, beside.z).map(|c| c.layers[0]);
                }
            }
        }
        None
    }

    /// The tops of the columns this far beside it.
    fn tops(&mut self, far: i32) -> [Option<i32>; 4] {
        let (chunks, foot) = (self.chunks, self.foot);
        *self.around[far as usize - 1].get_or_insert_with(|| {
            FLAT_SIDES.map(|side| foot + side * far).map(|p| chunks.column(p.x, p.z).map(|c| c.top))
        })
    }

    /// How deep a place in the ground is, counted from its nearest open side.
    pub fn depth(&mut self, y: i32) -> Option<f32> {
        let depth = self.column.top - y;
        if depth < 0 {
            return None;
        }
        let depth = (1..=depth.min(ASIDE)).find(|&d| self.is_open(y, d)).map_or(depth, |d| d - 1);
        Some(depth as f32 + 0.5)
    }

    /// Whether there's air this far beside it. Water doesn't count: the ground beside it passes heat to and from it.
    fn is_open(&mut self, y: i32, far: i32) -> bool {
        let (chunks, foot) = (self.chunks, self.foot);
        let beside = FLAT_SIDES.map(|side| foot + side * far);
        let is_dry = |p: IVec3| !chunks.is_wet_at(p.with_y(y));
        self.tops(far).iter().zip(beside).any(|(top, p)| top.is_some_and(|top| top < y) && is_dry(p))
    }
}

/// Whether air is indoors: it mostly has walls, a floor or a roof around it, so it doesn't matter if one has a hole in it.
pub fn has_walls(blocks: &Lookup, p: IVec3) -> bool {
    let is_wall = |p| blocks.at(p).is_some_and(|block| material(block).is_some());
    let walled = |side: IVec3| (1..=WALL_REACH).any(|i| is_wall(p + side * i));
    // It's asked all the time, so only as many are looked at as it takes. Most likely, it's open above.
    let (mut walls, mut open) = (0, 0);
    for side in SIDES.into_iter().rev() {
        if walled(side) {
            walls += 1
        } else {
            open += 1
        }
        if walls == WALLS || open > SIDES.len() - WALLS {
            break;
        }
    }
    walls >= WALLS
}

impl ChunkManager {
    /// The ground in a column, if it's known.
    pub fn column(&self, x: i32, z: i32) -> Option<&Column> {
        match self.grounds.get(&ChunkPos::of_block(x, z)) {
            Some(columns) => columns.get(nth_column(x, z)),
            None => self.far_grounds.get(&IVec2::new(x, z)),
        }
    }

    /// Whether it's known how warm the ground is in a column. Until then, it counts as warm as the air.
    pub fn knows_ground(&self, p: IVec3) -> bool {
        self.column(p.x, p.z).is_some()
    }

    /// How warm the ground is in a place, if there is any.
    pub fn ground_at(&self, p: IVec3) -> Option<f32> {
        self.ground_in(p.x, p.z)?.at(p.y)
    }

    fn ground_depth(&self, p: IVec3) -> Option<f32> {
        self.ground_in(p.x, p.z)?.depth(p.y)
    }

    /// The same for a whole column, if it's known.
    pub fn ground_in(&self, x: i32, z: i32) -> Option<GroundIn<'_>> {
        let column = self.column(x, z)?;
        Some(GroundIn { chunks: self, foot: IVec3::new(x, 0, z), column, around: [None; ASIDE as usize] })
    }

    /// Where there's air underground, how warm that is, unless something heats it.
    pub fn air_underground(&self, p: IVec3) -> Option<f32> {
        let ground = self.column(p.x, p.z)?.at(p.y)?;
        (self.at(p).is_none() || self.is_indoors(p)).then_some(ground)
    }

    /// How deep in the ground a place is, if it's as warm as that is when nothing heats it.
    pub fn depth(&self, p: IVec3) -> Option<f32> {
        match self.at(p) {
            Some(block) if block.is_wet() => None,
            Some(block) if !lets_air_by(block) => self.ground_depth(p),
            block => {
                let depth = self.column(p.x, p.z)?.top - p.y;
                (depth >= 0 && (block.is_none() || self.is_indoors(p))).then_some(depth as f32 + 0.5)
            }
        }
    }

    /// How warm it is in a place that nothing heats, by how warm it is outdoors there.
    pub fn unheated_by(&self, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        match self.at(p) {
            Some(block) if self.has_water_with(p, block) => {
                let water = self.water_in(p);
                let is_top = !self.is_wet_at(p + IVec3::Y);
                self.warm_at(p) + if is_top { water.top } else { water.bottom }
            }
            Some(block) if block.is_ice() || self.is_iced_with(p, block) => {
                // In the middle of it, with water of 0 degrees below.
                let ice = self.water_in(p).ice / ICE_CONDUCTIVITY;
                outdoors().min(0.0) * 0.5 * ice * passes(ice, under_snow(self.snow_on(p) as f32))
            }
            // It's as warm as what comes out of it.
            Some(Block::HotSpring) => HOT,
            Some(block) if !lets_air_by(block) => self.ground_at(p).unwrap_or_else(outdoors),
            _ => self.air_underground(p).unwrap_or_else(outdoors),
        }
    }

    /// Whether the air in a place is indoors: see `has_walls`.
    pub fn is_indoors(&self, p: IVec3) -> bool {
        has_walls(&Lookup::new(self), p)
    }

    /// How warm the topmost ground in a loaded chunk is, on average, if it's known.
    pub fn soil_in(&self, pos: ChunkPos) -> Option<f32> {
        let columns = self.grounds.get(&pos).filter(|columns| !columns.is_empty())?;
        Some(columns.iter().map(|c| c.layers[0]).sum::<f32>() / columns.len() as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Land;
    use crate::chunk::SIZE;
    use std::sync::Arc;

    #[test]
    fn what_is_left_of_ground_stays_as_warm_as_it_was() {
        let was = Column { top: 60, layers: [0.0, 1.0, 2.0, 4.0, 6.0, 8.0] };
        let mut dug = was;
        dug.move_top(57);
        assert_eq!(dug.at(58), None);
        let off = |y: i32| (dug.at(y).unwrap() - was.at(y).unwrap()).abs();
        assert!((20..=57).all(|y| off(y) < 0.3), "{dug:?}");
    }

    #[test]
    fn a_place_is_as_warm_as_the_ground_or_the_air_that_it_is_in() {
        let mut chunks = ChunkManager::told(Arc::new(Land::new(1)), 2);
        let pos = ChunkPos::new(0, 0);
        chunks.load(pos, Arc::default());
        (0..=60).for_each(|y| _ = chunks.set(IVec3::new(8, y, 8), Block::Stone));
        let p = IVec3::new(8, 50, 8);
        assert_eq!(chunks.unheated_by(|| -20.0, p), -20.0, "how warm the ground is isn't known yet");
        chunks.grounds.insert(pos, vec![Column { top: 60, layers: [3.0; LAYERS] }; (SIZE * SIZE) as usize]);
        assert_eq!(chunks.unheated_by(|| -20.0, p), 3.0);
        assert_eq!(chunks.unheated_by(|| -20.0, p.with_y(61)), -20.0);
        assert_eq!((chunks.soil_in(pos), chunks.depth(p.with_y(61))), (Some(3.0), None));
    }
}
