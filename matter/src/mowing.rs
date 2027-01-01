//! What a scythe cuts: all grass, clover and ripe crops around where it's swung.

use crate::{Block, Item, Tool};
use glam::IVec3;

/// How far to each side a stroke cuts, in blocks. A client keeps the chunks that far around what it digs: see `chunks_around`
/// in `sim`.
const WIDE: i32 = 2;
/// How far up and down, so that it works on slopes.
const HIGH: i32 = 1;
/// How many seconds a stroke would take with a scythe of stone. One of copper takes 0.35.
const STROKE: f32 = 0.6;

impl Block {
    /// Whether a scythe cuts it: tall grass, with the flowers and wild crops in it, clover that has grown, and ripe crops.
    pub fn is_mown(self) -> bool {
        self.is_tall_grass() || self.snowy_grass().is_some() || self == Block::Clover || self.is_ripe_crop()
    }

    /// Whether it's a plant that a scythe spares, so that it gets to ripen. One that froze never does.
    fn is_spared(self) -> bool {
        self == Block::SmallClover || (self.is_edible_crop() && !self.is_ripe_crop())
    }
}

/// Seconds to cut a plant with a scythe, which may be forever, if that's in hand and it's such a plant.
pub(crate) fn stroke_time(block: Block, held: Item) -> Option<f32> {
    let is_scythe = held.tool() == Some(Tool::Scythe);
    match block {
        _ if is_scythe && block.is_mown() => Some(STROKE / held.speed()),
        _ if is_scythe && block.is_spared() => Some(f32::INFINITY),
        _ => None,
    }
}

/// The cells that a stroke gets to, around the one that it's aimed at.
pub fn in_stroke(at: IVec3) -> impl Iterator<Item = IVec3> {
    let sides = move |y| (-WIDE..=WIDE).flat_map(move |x| (-WIDE..=WIDE).map(move |z| at + IVec3::new(x, y, z)));
    (-HIGH..=HIGH).flat_map(sides)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digging::time_with;
    use crate::{Berry, Bush, Metal, Sown};

    #[test]
    fn a_scythe_cuts_what_is_ripe_and_never_what_is_not() {
        let time = |block, metal| time_with(block, Some(Item::Tool(Tool::Scythe, metal)));
        let ripe = Sown::FIELD.map(|sown| sown.stage(3));
        for block in [Block::TallGrass1, Block::TallGrassTop5, Block::Fireweed, Block::SnowyGrass1, Block::Clover]
            .into_iter()
            .chain(ripe)
        {
            let (copper, helps) = time(block, Metal::Copper);
            assert!(block.is_mown() && helps && (0.3..0.4).contains(&copper), "{block:?}: {copper}");
            assert!(time(block, Metal::Iron).0 < copper);
        }
        let unripe = Sown::FIELD.into_iter().flat_map(|sown| (0..3).map(move |stage| sown.stage(stage)));
        for block in unripe.chain([Block::SmallClover]) {
            assert!(!block.is_mown() && time(block, Metal::Steel).0.is_infinite(), "{block:?}");
            assert!(time_with(block, None).0.is_finite());
        }
        let frozen = Block::ALL.iter().copied().filter(|b| b.is_frozen_crop());
        for block in frozen.chain([Block::Reeds, Berry::Blueberry.bush(Bush::Ripe), Block::Dirt]) {
            assert!(!block.is_mown() && time(block, Metal::Steel) == time_with(block, None), "{block:?}");
        }
    }
}
