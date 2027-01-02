//! Tall grass. A sprout comes up by chance, see `wild`, and gets higher by a stage at a time. There's nothing else to know
//! of it than its blocks.

use crate::{Block, World};
use glam::IVec3;
pub(crate) use taiga_chunks::grass::*;
pub use taiga_matter::grass::*;

/// How many warm days each stage takes on average, up to `ONE_BLOCK`. It's also how long grass takes to spread by a block.
pub const STAGE_DAYS: f32 = 0.2 / 1.5;
/// The same for those above. So it's of all heights for most of a summer.
const HIGHER_DAYS: f32 = 16.0 / 9.0;

/// Whether snow takes tall grass that so many layers lie around, and lay before: once it's a full block, or melts.
pub(crate) fn goes_in_snow(before: u8, now: u8) -> bool {
    now >= 8 || (now == 0 && before > 0)
}

/// How many warm days it takes on average to get from this stage to the next.
pub(crate) fn days_to_next(stage: u8) -> f32 {
    if stage < ONE_BLOCK { STAGE_DAYS } else { HIGHER_DAYS }
}

impl World {
    /// The top of tall grass goes when what's under it does.
    pub(crate) fn drop_grass_top(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        if !self.at(p).is_some_and(Block::holds_grass_top) && self.at(above).is_some_and(Block::is_grass_top) {
            self.put(above, Block::Air);
        }
    }
}
