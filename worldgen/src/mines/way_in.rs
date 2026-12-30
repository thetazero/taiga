//! The way into a hillside, and what's in front of it.

use super::blocks::{Blocks, rails_along, square};
use super::links::{HALF, HIGH};
use super::rooms::Door;
use crate::boulders;
use crate::caves;
use crate::generate::{bare_ground, is_wet};
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_matter::Block;
use taiga_matter::block::WAYS;

/// How far it goes into the hill before anything else starts, how much higher than its floor the ground is by then, and how uneven
/// it may be in front of it: they made that level.
pub(super) const LEVEL: i32 = 9;
const UPHILL: i32 = 5;
const UNEVEN: i32 = 2;
/// How far nothing grows around the mouth: as far as the hill is cut away over it.
pub(super) const CLEAR: i32 = LEVEL;
/// How high the ground is there, at least, so that there's room for a mine under it.
const LOWEST: i32 = 60;
/// The highest steps of the hill that are cut away to go on with the roof.
pub(super) const STEPS: i32 = 2;
/// How likely each block of the roof of the hut is gone.
const RUINED: f32 = 0.55;

#[derive(Clone, Copy)]
pub(super) struct WayIn {
    pub mouth: IVec2,
    /// Into the hill.
    pub way: IVec2,
    /// The y of the ground at the mouth.
    pub ground: i32,
}

impl WayIn {
    /// If that's at the foot of a hillside.
    pub fn find(seed: u32, mouth: IVec2) -> Option<Self> {
        let ground = bare_ground(seed, mouth.x, mouth.y);
        if ground < LOWEST {
            return None;
        }
        let up = |way: &IVec2| bare_ground(seed, mouth.x + way.x * LEVEL, mouth.y + way.y * LEVEL);
        let way = WAYS.map(|way| way.xz()).into_iter().max_by_key(up)?;
        let over = |along: i32, aside: i32| {
            let at = mouth + way * along + way.perp() * aside;
            bare_ground(seed, at.x, at.y) - ground
        };
        if over(LEVEL, 0) < UPHILL || over(-3, 0).abs() > UNEVEN {
            return None;
        }
        let covered = [-HALF - 1, HALF + 1].iter().all(|&side| over(LEVEL, side) >= UPHILL);
        let mut front = (-5..=0).flat_map(|a| (-HALF - 1..=HALF + 1).map(move |b| (a, b)));
        let is_free = |p: IVec2| !is_wet(seed, p.x, p.y) && boulders::at(seed, p.x, p.y).is_none();
        if !covered
            || !front.all(|(along, aside)| over(along, aside).abs() <= UNEVEN)
            || !square(mouth, CLEAR).step_by(2).all(is_free)
            || caves::opens_near(seed, mouth.x, mouth.y, CLEAR as f32)
        {
            return None;
        }
        Some(Self { mouth, way, ground })
    }

    /// Where it ends, and the rest of the mine starts.
    pub fn end(&self) -> Door {
        Door { at: self.cell(LEVEL, 0, self.ground + 1), way: IVec3::new(self.way.x, 0, self.way.y) }
    }

    /// A cell so far along from the mouth, so far to the side, and this high.
    pub fn cell(&self, along: i32, aside: i32, y: i32) -> IVec3 {
        let at = self.mouth + self.way * along + self.way.perp() * aside;
        IVec3::new(at.x, y, at.y)
    }

    pub fn build(&self, blocks: &mut Blocks) {
        let way = self.end().way;
        for along in -5..=LEVEL {
            for aside in -HALF..=HALF {
                let floor = self.cell(along, aside, self.ground);
                blocks.set(floor, Block::Gravel);
                (1..=UNEVEN).for_each(|down| blocks.wall(floor - IVec3::Y * down, Block::Stone));
                let high = if along < 0 { HIGH + 2 } else { HIGH };
                (1..=high).for_each(|y| blocks.hollow(floor + IVec3::Y * y));
                if aside == 0 && (-1..LEVEL).contains(&along) {
                    blocks.set(floor + IVec3::Y, rails_along(way));
                }
            }
            if (0..LEVEL).contains(&along) && along % 3 == 0 {
                blocks.frame(self.cell(along, 0, self.ground + 1), way, HIGH);
            }
        }
        self.board_over(blocks);
        // It's seen at night, too, and that something is still in there.
        blocks.set(self.cell(LEVEL - 1, HALF, self.ground + 1), Block::PaleLantern);
        self.build_heap(blocks);
        self.build_hut(blocks);
    }

    /// What they dug out lies beside it.
    fn build_heap(&self, blocks: &mut Blocks) {
        const OUT: i32 = 3;
        let heap = self.cell(-4, -6, 0).xz();
        for off in square(IVec2::ZERO, OUT) {
            let at = heap + off;
            let over = OUT - off.abs().element_sum() + i32::from(blocks.is_lucky(0.3));
            let ground = bare_ground(blocks.seed, at.x, at.y);
            for y in ground + 1..=ground + over.max(0) {
                let block = if blocks.is_lucky(0.7) { Block::Gravel } else { Block::Stone };
                blocks.set(IVec3::new(at.x, y, at.y), block);
            }
        }
    }

    /// Put boards around the way in for as long as it sticks out of the hill, or it'd fill with snow.
    fn board_over(&self, blocks: &mut Blocks) {
        for (along, aside) in (0..=LEVEL).flat_map(|a| (-HALF - 1..=HALF + 1).map(move |b| (a, b))) {
            let is_side = aside.abs() > HALF;
            // Little steps where the roof meets the hill would each get a drift of their own, like towers.
            let roof = self.cell(along, aside, self.ground + HIGH + 1);
            let hill = bare_ground(blocks.seed, roof.x, roof.z);
            if hill - roof.y <= STEPS {
                for y in roof.y + 1..=hill {
                    blocks.set(IVec3::new(roof.x, y, roof.z), Block::Air);
                }
            }
            for up in if is_side { 1 } else { HIGH + 1 }..=HIGH + 1 {
                let p = self.cell(along, aside, self.ground + up);
                if bare_ground(blocks.seed, p.x, p.z) < p.y {
                    blocks.wall(p, Block::DeadPlanks);
                }
            }
        }
    }

    /// The hut in front of it, of which half has fallen in. It's left out where the ground is too steep.
    fn build_hut(&self, blocks: &mut Blocks) {
        const WIDE: i32 = 2;
        const WALLS: i32 = 3;
        let middle = self.cell(-4, 6, 0).xz();
        if !square(middle, WIDE).all(|p| (bare_ground(blocks.seed, p.x, p.y) - self.ground).abs() <= UNEVEN) {
            return;
        }
        for off in square(IVec2::ZERO, WIDE) {
            let at = middle + off;
            let sides = off.abs().cmpeq(IVec2::splat(WIDE));
            // Its door is to the way in, where that's not uphill.
            let is_door = off == -self.way.perp() * WIDE;
            let leans = off.dot(self.way.perp());
            // The far side fell in.
            let high = if leans > 0 { WALLS - leans - i32::from(blocks.random.next() < 0.5) } else { WALLS };
            for y in self.ground - UNEVEN..=self.ground + WALLS + 1 {
                let up = y - self.ground;
                let block = match up {
                    ..=0 => Block::DeadPlanks,
                    _ if sides.all() && up <= high => Block::DeadLog,
                    _ if sides.any() && up <= high && !(is_door && up <= 2) => Block::DeadPlanks,
                    _ if up == WALLS + 1 && leans <= 0 && (sides.any() || blocks.random.next() >= RUINED) => {
                        Block::DeadPlanks
                    }
                    _ => Block::Air,
                };
                blocks.set(IVec3::new(at.x, y, at.y), block);
            }
        }
    }
}
