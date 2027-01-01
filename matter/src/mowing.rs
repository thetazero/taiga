//! What a scythe cuts: all grass, clover and ripe crops in a half circle in front of who swings it.

use crate::heading::ahead;
use crate::{Block, Item, Point, Tool};
use glam::{IVec3, Vec2, Vec3Swizzles};

/// How far up and down a stroke cuts, so that it works on slopes.
const HIGH: i32 = 1;
/// How many seconds a stroke takes, whatever the scythe is made of.
const STROKE: f32 = 0.36;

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
        _ if is_scythe && block.is_mown() => Some(STROKE),
        _ if is_scythe && block.is_spared() => Some(f32::INFINITY),
        _ => None,
    }
}

/// How far a stroke with this gets, in blocks, if it's a scythe: 3 with copper, and one more with each better metal.
pub fn stroke_reach(held: Item) -> Option<i32> {
    (held.tool() == Some(Tool::Scythe)).then(|| held.tier() as i32 + 1)
}

/// The cells that a stroke gets to, by someone who stands there, turned by this yaw: those with their middle in the half
/// circle in front of them, at about the height of the one that it's aimed at. That one is cut too, if it's farther away.
pub fn in_stroke(from: Point, yaw: f32, reach: i32, at: IVec3) -> impl Iterator<Item = IVec3> {
    let feet = from.floor().as_ivec3();
    let is_in = move |p: &IVec3| {
        let off = Vec2::splat(0.5) - Vec2::new(from.x - p.x, from.z - p.z);
        off.length() <= reach as f32 && off.dot(ahead(yaw).xz()) >= 0.0
    };
    let flat =
        (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| IVec3::new(feet.x + x, at.y, feet.z + z)));
    let cut = flat.filter(is_in).flat_map(|p| (-HIGH..=HIGH).map(move |y| p + IVec3::Y * y));
    cut.chain([at])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digging::time_with;
    use crate::torus::start;
    use crate::{Berry, Bush, Metal, Sown};
    use glam::Vec3;
    use std::f32::consts::PI;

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
            assert_eq!(time(block, Metal::Titanium).0, copper, "all are as fast");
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

    #[test]
    fn a_stroke_is_a_half_circle_in_front_that_grows_with_the_metal() {
        let reach = |metal| stroke_reach(Item::Tool(Tool::Scythe, metal));
        let metals = [Metal::Copper, Metal::Iron, Metal::Steel, Metal::Titanium];
        assert_eq!(metals.map(reach), [3, 4, 5, 6].map(Some));
        assert_eq!(stroke_reach(Item::Tool(Tool::Hoe, Metal::Copper)), None);
        // North is -z, and up here. It's drawn from where they stand, in the middle of the lowest row, or of the left column.
        let drawn = |yaw: f32| {
            let from = Point::from(Vec3::new(0.5, 0.0, 0.5));
            let cut: Vec<_> = in_stroke(from, yaw, 3, IVec3::ZERO).filter(|p| p.y == 0).collect();
            let row =
                |z| (-3..=3).map(|x| if cut.contains(&IVec3::new(x, 0, z)) { '#' } else { '.' }).collect::<String>();
            (-3..=3).map(row).collect::<Vec<_>>()
        };
        assert_eq!(drawn(0.0), ["...#...", ".#####.", ".#####.", "#######", ".......", ".......", "......."]);
        // Just past east, so that it isn't up to rounding which of the cells right beside them are in it.
        assert_eq!(
            drawn(PI / 2.0 + 0.01),
            [".......", "....##.", "....##.", "...####", "...###.", "...###.", "...#..."]
        );
    }

    #[test]
    fn a_stroke_goes_on_past_where_the_world_ends_and_gets_what_it_is_aimed_at() {
        let end = start();
        let from = Point::from(Vec3::new(end as f32 + 0.5, 0.0, 0.5));
        let far = IVec3::new(end, 0, -4);
        let cut: Vec<_> = in_stroke(from, 0.0, 3, far).collect();
        assert!(cut.contains(&far) && cut.iter().filter(|p| p.y == 0 && **p != far).count() == 18);
        assert!(cut.iter().all(|p| (-1..=1).contains(&p.y)));
    }
}
