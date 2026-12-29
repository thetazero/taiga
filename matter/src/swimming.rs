//! What blocks are to those that swim, or walk around water.

use crate::Block;

pub fn is_wet(block: Block) -> bool {
    block.is_water() || block.is_ice()
}

/// Whether something stands on it, or can't get through it from above. What lies on ice doesn't count, nor do leaves.
pub fn holds(block: Block) -> bool {
    block.is_solid() && !block.is_any_ice() && !block.is_snow() && !block.is_leaves()
}

/// Whether it can make a difference to where animals can go that a block became another.
pub fn matters(before: Block, now: Block) -> bool {
    let kind = |b: Block| (is_wet(b), holds(b));
    kind(before) != kind(now)
}
