//! The ways into mines, and what's in front of them: into a hillside, or down from a house on level ground.

use super::CELL;
use crate::blocks::{Blocks, rails_along, side_of, square, stairs_up};
use crate::boulders;
use crate::caves;
use crate::dungeons::links::{HALF, HIGH};
use crate::dungeons::rooms::Door;
use crate::generate::{bare_ground, is_wet};
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::noise::{place_hash, place_hash01};

/// How far it goes into the hill before anything else starts, how much higher than its floor the ground is by then, and how uneven
/// it may be in front of it: they made that level.
pub(super) const LEVEL: i32 = 9;
const UPHILL: i32 = 5;
const UNEVEN: i32 = 2;
/// How far nothing grows around the mouth: past where the hill is cut away over it, and past the back wall of a house.
pub(super) const CLEAR: i32 = LEVEL + 2;
/// How high the ground is there, at least, so that there's room for a mine under it.
const LOWEST: i32 = 60;
/// The highest steps of the hill that are cut away to go on with the roof.
pub(super) const STEPS: i32 = 2;
/// How likely each block of the roof of the hut is gone.
const RUINED: f32 = 0.55;

/// How likely it's a house, and how far that goes to its sides, how high it is, and how high the frame on top of it is.
const HOUSES: f32 = 0.4;
const HOUSE: i32 = 3;
const WALLS: i32 = 4;
const TOWER: i32 = 5;
/// How far into it the stairs start.
const STAIRS: i32 = 3;

#[derive(Clone, Copy)]
pub(super) struct WayIn {
    /// Whether it's a house on level ground.
    pub is_house: bool,
    pub mouth: IVec2,
    /// Into the hill.
    pub way: IVec2,
    /// The y of the ground at the mouth.
    pub ground: i32,
}

impl WayIn {
    /// If there's a place for one there: each square of land has only one kind, or most would be the one that fits more places.
    pub fn find(seed: u32, mouth: IVec2) -> Option<Self> {
        let cell = mouth.div_euclid(IVec2::splat(CELL)) * CELL;
        let is_house = place_hash01(seed ^ 0x3150, cell.x, cell.y) < HOUSES;
        if is_house { Self::find_level(seed, mouth) } else { Self::find_hillside(seed, mouth) }
    }

    /// If that's dry and level.
    fn find_level(seed: u32, mouth: IVec2) -> Option<Self> {
        let ground = bare_ground(seed, mouth.x, mouth.y);
        let way = WAYS[place_hash(seed ^ 0x3151, mouth.x, mouth.y) as usize % 4].xz();
        let is_level = |at: IVec2| (bare_ground(seed, at.x, at.y) - ground).abs() <= 1;
        let is_free = |p: IVec2| !is_wet(seed, p.x, p.y) && boulders::at(seed, p.x, p.y).is_none();
        let mut house =
            (-4..=LEVEL + 2).flat_map(|a| (-HOUSE - 1..=HOUSE + 1).map(move |b| mouth + way * a + way.perp() * b));
        let fits = ground >= LOWEST
            && house.all(is_level)
            && square(mouth, CLEAR).step_by(2).all(is_free)
            && !caves::opens_near(seed, mouth.x, mouth.y, CLEAR as f32);
        fits.then_some(Self { is_house: true, mouth, way, ground })
    }

    /// If that's at the foot of a hillside.
    fn find_hillside(seed: u32, mouth: IVec2) -> Option<Self> {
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
        Some(Self { is_house: false, mouth, way, ground })
    }

    /// Where it ends, and the rest of the mine starts.
    pub fn end(&self) -> Door {
        Door { at: self.cell(LEVEL, 0, self.floor(LEVEL)), way: IVec3::new(self.way.x, 0, self.way.y) }
    }

    /// How high one stands so far along.
    fn floor(&self, along: i32) -> i32 {
        let down = if self.is_house { (along - STAIRS).clamp(0, LEVEL - STAIRS - 1) } else { 0 };
        self.ground + 1 - down
    }

    /// A cell so far along from the mouth, so far to the side, and this high.
    pub fn cell(&self, along: i32, aside: i32, y: i32) -> IVec3 {
        let at = self.mouth + self.way * along + self.way.perp() * aside;
        IVec3::new(at.x, y, at.y)
    }

    pub fn build(&self, blocks: &mut Blocks) {
        if self.is_house {
            self.build_house(blocks);
            self.build_heap(blocks);
            return;
        }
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

    /// Bricks around stairs that go down, under a roof that keeps the snow out, and over that the frame that they hauled ore up with.
    fn build_house(&self, blocks: &mut Blocks) {
        let way = self.end().way;
        for (along, aside) in (-3..=LEVEL + 1).flat_map(|a| (-HOUSE..=HOUSE).map(move |b| (a, b))) {
            let (is_in, is_way) = (along >= 0, aside.abs() <= HALF);
            let is_wall = is_in && (along == 0 || along > LEVEL || aside.abs() == HOUSE);
            let p = |up: i32| self.cell(along, aside, self.ground + up);
            if !is_in {
                if is_way {
                    blocks.set(p(0), Block::Gravel);
                    (1..=WALLS).for_each(|up| blocks.hollow(p(up)));
                }
                continue;
            }
            for up in -1..=WALLS + 1 {
                let is_door = along == 0 && is_way && (1..=HIGH).contains(&up);
                let block = match up {
                    _ if up == WALLS + 1 => Block::DeadPlanks,
                    _ if is_door => Block::Air,
                    ..=0 => blocks.bricks(),
                    _ if is_wall && (along == 0 || along > LEVEL) && aside.abs() == HOUSE => Block::DeadLog,
                    _ if is_wall => blocks.bricks(),
                    _ => Block::Air,
                };
                blocks.set(p(up), block);
            }
        }
        for (along, aside) in (STAIRS + 1..=LEVEL).flat_map(|a| (-HALF..=HALF).map(move |b| (a, b))) {
            let floor = self.cell(along, aside, self.floor(along));
            (floor.y..=self.ground.max(floor.y + HIGH)).for_each(|y| blocks.hollow(floor.with_y(y)));
            let bricks = blocks.bricks();
            blocks.set(floor - IVec3::Y, bricks);
            if along < LEVEL {
                blocks.set(floor, stairs_up(Block::StoneStairs, -way));
            }
        }
        // At the bottom, the floor of the house goes on over it.
        for (along, aside) in (LEVEL - 1..=LEVEL).flat_map(|a| (-HALF..=HALF).map(move |b| (a, b))) {
            blocks.set(self.cell(along, aside, self.ground), Block::DeadPlanks);
        }
        for (along, aside) in [(2, -HOUSE), (2, HOUSE), (LEVEL - 1, -HOUSE), (LEVEL - 1, HOUSE)] {
            (2..=TOWER + 1)
                .for_each(|up| blocks.set(self.cell(along, aside, self.ground + WALLS + up), Block::DeadLog));
        }
        for along in [2, LEVEL - 1] {
            let across = Block::DeadLog.turned(side_of(way));
            (-HOUSE..=HOUSE).for_each(|b| blocks.set(self.cell(along, b, self.ground + WALLS + TOWER + 1), across));
        }
        for along in 3..LEVEL - 1 {
            blocks.set(self.cell(along, 0, self.ground + WALLS + TOWER + 1), Block::DeadLog.turned(way));
        }
        let top = self.ground + 1;
        blocks.put(self.cell(1, 2, top), Block::DeadCrate);
        blocks.put(self.cell(2, -2, top), Block::PaleLantern);
        blocks.put(self.cell(LEVEL - 2, 2, top), Block::PaleLantern);
        blocks.pile(self.cell(LEVEL, -2, top), Block::DeadLog);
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
