//! Charcoal: wood that got hot in a retort. As there's no air in there, it can't burn. It goes in a cast with
//! iron ore, which doesn't melt without it.

use crate::Item;

/// How many logs fit in a retort.
pub const RETORT_HOLDS: u32 = 4;
/// How hot wood has to get, in degrees.
pub const CHARS_AT: f32 = 400.0;

impl Item {
    /// How much charcoal it makes, if it's wood that fits in a retort.
    pub fn chars_into(self) -> Option<u32> {
        match self {
            Item::Block(block) if block.is_full_log() => Some(2),
            Item::Block(block) if block.is_thin_log() => Some(1),
            _ => None,
        }
    }
}
