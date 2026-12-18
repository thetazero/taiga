//! What holds blocks up. One with anything under it is fine. One with nothing under it holds on to those beside it, and can
//! only be so many steps from one that's fine: see `Block::reach`. If it's too far, it falls, and what stood on it then has
//! nothing under it either.
//!
//! So nothing depends on what's higher up, and it's settled layer by layer from the bottom.

use crate::block::Table;
use crate::chunk::{ChunkPos, HEIGHT, SIZE};
use crate::places::{Places, same};
use crate::{Block, World};
use glam::IVec3;
use std::borrow::Cow;
use std::sync::LazyLock;

/// How many steps sideways each can be from what has something under it: rock and what's built of it, and whole logs, then
/// other wood, and all that's soft, like earth.
const STRONG: u8 = 8;
const LIGHT: u8 = 6;
const SOFT: u8 = 3;
/// How far any reaches at most.
pub const REACH: i32 = STRONG as i32;
/// How many steps away it is, if it touches nothing that holds, and if it's too far from that.
const LOOSE: u8 = u8::MAX;
const FAR: u8 = LOOSE - 1;

/// What's about to come down.
#[derive(Default, Debug)]
pub struct Failing {
    /// Those that touch nothing that holds. The lowest are first.
    pub floating: Vec<IVec3>,
    /// Those that are too far from what does, and what stands on them.
    pub too_far: Vec<IVec3>,
}

impl Block {
    /// Whether it holds up what's on it, and has to be held up itself.
    #[inline]
    pub(crate) fn holds(self) -> bool {
        self.reach().is_some()
    }

    /// How many steps sideways it can be from a block that has something under it. It's `None` for what doesn't have to be
    /// held up.
    #[inline]
    pub(crate) fn reach(self) -> Option<u8> {
        // It's asked all the time.
        static REACHES: LazyLock<Table<Option<u8>>> = LazyLock::new(|| Block::table(Block::find_reach));
        REACHES[self as usize]
    }

    fn find_reach(self) -> Option<u8> {
        use Block::*;
        let holds = (self.is_solid() && self != Mound) || self.is_opened() || self.in_fence();
        holds.then(|| match self.in_spruce() {
            // It's loose, but one can dig a tunnel through it.
            Snow => 1,
            _ if self.is_thatch() => LIGHT,
            // As the whole block.
            _ if self.is_stairs() => self.whole().find_reach().unwrap_or(0),
            StoneSlab | StoneTopSlab | StoneWall | StoneBricks | RockSalt | CoalSeam => STRONG,
            _ if self.is_stone() || self.is_ore() || self.is_spring() => STRONG,
            _ if self.is_log() && !self.is_thin_log() => STRONG,
            Slab | TopSlab | ShingleSlab | ShingleTopSlab | ClayBricks | ClaySlab | ClayTopSlab | ClayWall => LIGHT,
            _ if self.is_planks() || self.is_shingles() || self.is_log() || self.is_leaves() => LIGHT,
            _ => SOFT,
        })
    }

    /// Whether one that's beside it can hold it. Only leaves hold on to leaves.
    fn holds_on_to(self, other: Self) -> bool {
        self.is_leaves() || !other.is_leaves()
    }
}

/// The blocks in a chunk and around it, and how many steps each is from one that has something under it.
struct Layers<'a> {
    columns: Vec<Cow<'a, [Block]>>,
    corner: IVec3,
    /// By y, then z, then x. Only those that have nothing under them that holds.
    out: Vec<(IVec3, u8, Block)>,
}

impl<'a> Layers<'a> {
    /// What's farther out than this is as if it held.
    const MARGIN: i32 = 2 * REACH;
    const WIDTH: i32 = SIZE + 2 * Self::MARGIN;

    fn new(world: &'a World, pos: ChunkPos, added: &[(IVec3, Block)]) -> Self {
        let corner = IVec3::new(pos.x * SIZE - Self::MARGIN, 0, pos.z * SIZE - Self::MARGIN);
        let mut columns = Vec::with_capacity((Self::WIDTH * Self::WIDTH) as usize);
        for (z, x) in (0..Self::WIDTH).flat_map(|z| (0..Self::WIDTH).map(move |x| (z, x))) {
            let (x, z) = (corner.x + x, corner.z + z);
            let chunk = world.chunk(ChunkPos::of_block(x, z));
            // Whatever is there, it holds.
            let mut column = Cow::Borrowed(chunk.map_or(&[][..], |chunk| chunk.under_sky(x, z)));
            for (p, block) in added.iter().filter(|(p, _)| same((p.x, p.z), (x, z))) {
                let column = column.to_mut();
                column.resize(column.len().max(p.y as usize + 1), Block::Air);
                column[p.y as usize] = *block;
            }
            columns.push(column);
        }
        let mut layers = Self { columns, corner, out: Vec::new() };
        layers.settle(world);
        layers
    }

    fn settle(&mut self, world: &World) {
        let width = Self::WIDTH as usize;
        let count = width * width;
        let is_unknown: Vec<bool> = (0..count)
            .map(|i| {
                let at = self.corner + IVec3::new((i % width) as i32, 0, (i / width) as i32);
                world.chunk(ChunkPos::of_block(at.x, at.z)).is_none()
            })
            .collect();
        // Up to where all is solid, nothing has to be worked out.
        let deep = |column: &[Block]| column.iter().take_while(|b| b.is_stone()).count();
        let known = self.columns.iter().zip(&is_unknown).filter(|(_, unknown)| !**unknown);
        let from = known.map(|(column, _)| deep(column)).min().unwrap_or(0);
        let to = self.columns.iter().map(|c| c.len()).max().unwrap_or(0).min(HEIGHT as usize);
        // Whether what's in the layer below holds what's on it.
        let mut bears = vec![true; count];
        // Or whether it's about to come down.
        let mut creaks = vec![false; count];
        let mut steps = vec![LOOSE; count];
        let mut next: Vec<usize> = Vec::new();
        for y in from..to {
            let mut hangs = Vec::new();
            for (i, column) in self.columns.iter().enumerate() {
                let block = column.get(y).copied().unwrap_or(Block::Air);
                steps[i] = LOOSE;
                if is_unknown[i] {
                    steps[i] = 0;
                } else if block.holds() {
                    // Ice floats.
                    let floats = block.is_any_ice() && y > 0 && column[y - 1].is_wet();
                    if y == 0 || bears[i] || floats { steps[i] = 0 } else { hangs.push(i) }
                }
            }
            // Those beside what holds, then those beside them.
            next.clear();
            let around = |i: usize| {
                let (x, z) = (i % width, i / width);
                [
                    (x > 0, i.wrapping_sub(1)),
                    (x + 1 < width, i + 1),
                    (z > 0, i.wrapping_sub(width)),
                    (z + 1 < width, i + width),
                ]
            };
            let block = |i: usize| self.columns[i].get(y).copied().unwrap_or(Block::Air);
            let mut step = 1;
            let mut left = hangs.clone();
            while !left.is_empty() && step as i32 <= REACH + 1 {
                next.clear();
                for &i in &left {
                    let here = block(i);
                    let holds = |j: usize| {
                        steps[j] == step - 1
                            && (is_unknown[j]
                                || steps[j] <= block(j).reach().unwrap_or(0) && here.holds_on_to(block(j)))
                    };
                    // Past the edge, it's as if it held.
                    if around(i).into_iter().any(|(is_in, j)| if is_in { holds(j) } else { step == 1 }) {
                        next.push(i);
                    }
                }
                if next.is_empty() {
                    break;
                }
                next.iter().for_each(|&i| steps[i] = step);
                left.retain(|&i| steps[i] == LOOSE);
                step += 1;
            }
            // What's past those, or stands on them, comes down with them.
            let is_far = |steps: &[u8], i: usize| steps[i] != LOOSE && steps[i] > block(i).reach().unwrap_or(0);
            let mut far: Vec<usize> =
                hangs.iter().copied().filter(|&i| is_far(&steps, i) || steps[i] == LOOSE && creaks[i]).collect();
            while let Some(i) = far.pop() {
                steps[i] = FAR;
                let beside = around(i).into_iter().filter(|(is_in, j)| *is_in && steps[*j] == LOOSE).map(|(_, j)| j);
                far.extend(beside.filter(|&j| block(j).holds()));
            }
            let at = |i: usize| self.corner + IVec3::new((i % width) as i32, y as i32, (i / width) as i32);
            self.out.extend(hangs.iter().map(|&i| (at(i), steps[i], block(i))));
            for i in 0..count {
                let block = block(i);
                let holds = |reach: u8| steps[i] <= reach && block != Block::Stump;
                // Plants deep in snow have more of it on top.
                let is_buried = || block.is_plant() && world.snow_at(at(i)).is_some_and(|s| s.0 == 8);
                creaks[i] = steps[i] == FAR;
                bears[i] = is_unknown[i] || block.reach().map_or_else(is_buried, holds);
            }
        }
    }

    fn failing(&self) -> Failing {
        let corner = self.corner + IVec3::new(REACH, 0, REACH);
        let near = |p: &IVec3| {
            let width = 0..Self::WIDTH - 2 * REACH;
            width.contains(&(p.x - corner.x)) && width.contains(&(p.z - corner.z))
        };
        let mut failing = Failing::default();
        for &(p, steps, _) in self.out.iter().filter(|(p, ..)| near(p)) {
            if steps == LOOSE {
                failing.floating.push(p);
            } else if steps == FAR {
                failing.too_far.push(p);
            }
        }
        failing
    }
}

/// How close it is to falling: the last step that it reaches is still under 1, and from 1 on, it falls.
fn used(steps: u8, block: Block) -> f32 {
    let reach = block.reach().unwrap_or(0);
    if steps > reach { 1.0 } else { f32::from(steps) / f32::from(reach + 1) }
}

impl World {
    /// What's about to come down in and around a chunk.
    pub fn failing(&self, pos: ChunkPos) -> Failing {
        Layers::new(self, pos, &[]).failing()
    }

    /// How close blocks in a chunk are to falling, for those with nothing under them. At 1, they fall.
    pub fn stresses(&self, pos: ChunkPos) -> Places<IVec3, f32> {
        let layers = Layers::new(self, pos, &[]);
        let here = layers.out.iter().filter(|(p, ..)| ChunkPos::of_block(p.x, p.z) == pos);
        here.map(|&(p, steps, block)| (p, used(steps, block))).collect()
    }

    /// How close to falling the worst of these blocks would be, if they were there. At 1, it'd fall.
    pub fn stress_with(&self, added: &[(IVec3, Block)]) -> f32 {
        let Some((first, _)) = added.first() else { return 0.0 };
        let layers = Layers::new(self, ChunkPos::of_block(first.x, first.z), added);
        let these = layers.out.iter().filter(|(p, ..)| added.iter().any(|(q, _)| same(*p, *q)));
        these.map(|&(_, steps, block)| used(steps, block)).fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    const BASE: IVec3 = IVec3::new(8, 120, 8);

    /// A world with a pole of this up from the ground, to BASE.
    fn with_pole(block: Block) -> World {
        let mut world = made::world(1, 2);
        let ground = world.prepare(BASE.x, BASE.z).floor().as_ivec3().y;
        (ground - 3..=BASE.y).for_each(|y| world.set(BASE.with_y(y), block));
        world
    }

    fn beam(world: &mut World, from: IVec3, steps: i32, block: Block) {
        (1..=steps).for_each(|x| world.set(from + IVec3::X * x, block));
    }

    /// How many blocks would come down.
    fn falls(world: &World) -> [usize; 2] {
        let failing = world.failing(ChunkPos::of_block(BASE.x, BASE.z));
        [failing.floating.len(), failing.too_far.len()]
    }

    #[test]
    fn a_beam_holds_as_far_as_it_reaches() {
        for block in [Block::Dirt, Block::Planks, Block::Stone, Block::SpruceLog] {
            let reach = i32::from(block.reach().unwrap());
            for more in 0..3 {
                let mut world = with_pole(block);
                beam(&mut world, BASE, reach + more, block);
                assert_eq!(falls(&world), [0, more as usize], "{block:?} {more}");
            }
        }
    }

    #[test]
    fn a_prop_makes_it_longer() {
        let mut world = with_pole(Block::Planks);
        beam(&mut world, BASE, 12, Block::Planks);
        assert_eq!(falls(&world), [0, 6]);
        // It's only as good as what it stands on.
        world.set(BASE + IVec3::new(6, -1, 0), Block::Planks);
        assert_eq!(falls(&world), [1, 6]);
        for y in 1..90 {
            world.set(BASE + IVec3::new(6, -y, 0), Block::Planks);
        }
        assert_eq!(falls(&world), [0, 0]);
    }

    #[test]
    fn whatever_stands_on_something_is_fine_so_stairs_go_on_forever() {
        let mut world = with_pole(Block::Planks);
        beam(&mut world, BASE, 6, Block::Planks);
        // Any weight of it.
        (1..30).for_each(|y| world.set(BASE + IVec3::new(6, y, 0), Block::Stone));
        beam(&mut world, BASE + IVec3::new(6, 1, 0), 6, Block::Planks);
        assert_eq!(falls(&world), [0, 0]);
    }

    #[test]
    fn what_stands_on_what_falls_comes_down_with_it() {
        let mut world = with_pole(Block::Planks);
        beam(&mut world, BASE, 7, Block::Planks);
        (1..4).for_each(|y| world.set(BASE + IVec3::new(7, y, 0), Block::Stone));
        assert_eq!(falls(&world), [0, 4]);
    }

    #[test]
    fn nothing_hangs_from_what_is_above_it() {
        let mut world = with_pole(Block::Stone);
        beam(&mut world, BASE, 2, Block::Stone);
        world.set(BASE + IVec3::new(2, -1, 0), Block::Stone);
        assert_eq!(falls(&world), [1, 0]);
    }

    #[test]
    fn only_leaves_hold_on_to_leaves() {
        for (block, floating) in [(Block::SpruceLeaves, 0), (Block::Planks, 1)] {
            let mut world = with_pole(Block::SpruceLog);
            world.set(BASE + IVec3::X, Block::SpruceLeaves);
            world.set(BASE + IVec3::X * 2, block);
            assert_eq!(falls(&world), [floating, 0], "{block:?}");
        }
    }

    #[test]
    fn what_is_soft_reaches_less() {
        let reach = |block: Block| block.reach().unwrap();
        assert!(reach(Block::Dirt) < reach(Block::Planks) && reach(Block::Planks) < reach(Block::Stone));
        assert_eq!(reach(Block::Stairs), reach(Block::Planks));
        for block in [Block::Air, Block::Water, Block::Shrub, Block::Snow2] {
            assert_eq!(block.reach(), None, "{block:?}");
        }
        assert!(Block::ALL.iter().all(|b| b.reach().is_none_or(|r| i32::from(r) <= REACH)));
    }

    #[test]
    fn stress_is_how_much_reach_is_used_up() {
        let mut world = with_pole(Block::Planks);
        beam(&mut world, BASE, 3, Block::Planks);
        let stresses = world.stresses(ChunkPos::of_block(BASE.x, BASE.z));
        assert_eq!(stresses.get(&(BASE + IVec3::X * 3)), Some(&(3.0 / 7.0)));
        assert_eq!(stresses.get(&BASE), None, "it stands");
        // As it's shown before it's placed, so it is.
        for (x, y, expected) in [(4, 0, 4.0 / 7.0), (3, 1, 0.0), (7, 0, 1.0)] {
            assert_eq!(world.stress_with(&[(BASE + IVec3::new(x, y, 0), Block::Planks)]), expected, "{x} {y}");
        }
    }
}
