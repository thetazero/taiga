//! The gate of a forge, high up on the flank of its volcano, and the passage behind it.

use super::rooms::HIGH;
use crate::blocks::{Blocks, side_of};
use crate::dungeons::Space;
use crate::dungeons::links::End;
use crate::dungeons::rooms::{Door, Walls};
use crate::generate::{WATER_LEVEL, bare_ground};
use crate::volcanoes::Volcano;
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::noise::Random;

/// How high up it is, of how high the volcano is.
const GATE: f32 = 0.62;
/// How far the passage goes in, how much rock is left between it and the pit, and how far from there it's out at most.
const IN: i32 = 9;
const APART: i32 = 12;
const LONGEST: i32 = 70;

#[derive(Clone, Copy)]
pub(super) struct WayIn {
    /// Where the passage ends, in the middle of its floor, and the way out from there.
    from: IVec3,
    way: IVec3,
    /// How many blocks it's in the rock, and how many until the ground in front of it is lower.
    long: i32,
    end: i32,
}

impl WayIn {
    /// On one of the four sides, where the flank is that high.
    pub fn find(seed: u32, volcano: &Volcano, random: &mut Random) -> Option<Self> {
        let way = WAYS[(random.next() * 4.0) as usize % 4];
        let y = WATER_LEVEL + (GATE * volcano.high) as i32;
        let middle = IVec3::new(volcano.middle.x, y, volcano.middle.y);
        let ground = |n: i32, side: i32| {
            let at = (middle + way * n + side_of(way) * side).xz();
            bare_ground(seed, at.x, at.y)
        };
        let nearest = volcano.pit as i32 + APART;
        let is_out = |n: &i32| (-2..=2).all(|side| ground(*n, side) < y + HIGH);
        let out = (nearest + 4..nearest + LONGEST).find(is_out)?;
        // The ground in front of it slopes, so it goes on until that's lower.
        let end = (out..out + LONGEST).find(|&n| ground(n, 0) < y)? + 2;
        let start = (out - IN).max(nearest);
        Some(Self { from: middle + way * start, way, long: out - start, end: end - start })
    }

    /// The y that one stands at in it.
    pub fn floor(&self) -> i32 {
        self.from.y
    }

    /// Where to stand in front of it.
    pub fn gate(&self) -> IVec3 {
        self.from + self.way * (self.long + 1)
    }

    /// Where it ends, and the rest of the forge starts.
    pub fn end(&self) -> End {
        End { door: Door { at: self.from, way: -self.way }, walls: Walls::Basalt, deep: 0.0 }
    }

    pub fn space(&self) -> Space {
        let (to, around) = (self.from + self.way * self.end, IVec3::new(3, 1, 3));
        Space { low: self.from.min(to) - around, high: self.from.max(to) + around + IVec3::Y * (HIGH + 2) }
    }

    /// Whether what grows or lies in a column would be over what it digs out, or hang into that.
    pub fn is_by(&self, at: IVec2) -> bool {
        const AWAY: i32 = 2;
        let Space { low, high } = self.space();
        at.cmpge(low.xz() - AWAY).all() && at.cmple(high.xz() + AWAY).all()
    }

    pub fn build(&self, blocks: &mut Blocks) {
        let Self { from, way, long, end } = *self;
        let aside = side_of(way);
        for (n, side) in (0..end).flat_map(|n| (-2..=2i32).map(move |side| (n, side))) {
            let p = from + way * n + aside * side;
            if n >= long {
                // In the open.
                blocks.set(p - IVec3::Y, Block::BasaltBricks);
                (0..HIGH + 3).for_each(|y| blocks.hollow(p + IVec3::Y * y));
                continue;
            }
            // A frame every few blocks, and all of the last ones.
            let is_frame = n % 6 == 5 || n + 2 >= long;
            blocks.wall(p - IVec3::Y, Block::BasaltBricks);
            for y in 0..=HIGH {
                match () {
                    _ if side.abs() < 2 && y < HIGH => blocks.hollow(p + IVec3::Y * y),
                    _ if is_frame => blocks.wall(p + IVec3::Y * y, Block::Obsidian),
                    _ => blocks.wall(p + IVec3::Y * y, Block::BasaltBricks),
                }
            }
            if side == 0 && is_frame && n + 2 < long {
                blocks.set(p + IVec3::Y * HIGH, Block::Lava);
                blocks.set(p + IVec3::Y * (HIGH + 1), Block::Basalt);
            }
        }
        // Fires at the front corners of the terrace, that show from far off.
        for side in [-2, 2] {
            let p = from + way * (end - 1) + aside * side;
            (0..3).for_each(|y| blocks.set(p + IVec3::Y * y, if y == 2 { Block::Lava } else { Block::Obsidian }));
        }
    }
}
