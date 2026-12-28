//! Trees that stand, and the sticks that fall from them.

use crate::chunk::{HEIGHT, SIZE};
use crate::generate::Tree;
use crate::noise::{hash, place_hash, place_hash01};
use crate::players::chunks_from;
use crate::saplings::blocks_of;
use crate::torus::settle_chunk;
use crate::{Block, ChunkPos, DAY, FLAT_SIDES, Flat, Sim, TICK, TICK_RATE, World};
use glam::{IVec2, IVec3};

/// How far from players sticks fall, in chunks, squared.
const FALL_REACH: i32 = 10;
/// How often one would fall in a chunk, in seconds, if there were trees everywhere.
const FALL_INTERVAL: f32 = 74.0;
/// How often it's decided whether one does, in ticks: a second.
const FALL_TICKS: u32 = TICK_RATE as u32;
/// How much less often with snow on the ground, and how much more often in a storm.
const WINTER_FALL: f32 = 0.5;
const STORM_FALL: f32 = 6.0;
/// For how long after a storm it's still more often.
const AFTER_STORM: f64 = 3.0 / 24.0 * DAY;
/// Sticks don't fall this close to others, so that they never cover the ground.
const APART: i32 = 3;

impl Block {
    /// Whether sticks can lie on it.
    fn holds_sticks(self) -> bool {
        self.is_solid() || self.is_thin_snow()
    }

    /// Whether a rock or stick can be put on it.
    pub(crate) fn holds_lone(self) -> bool {
        self.is_level() || self.is_thin_snow()
    }
}

impl World {
    /// Where a stick that comes off a tree in this column lands.
    pub(crate) fn under_tree(&self, x: i32, z: i32) -> Option<IVec3> {
        let mut p = IVec3::new(x, HEIGHT - 1, z);
        let mut tree = false;
        loop {
            let block = self.at(p)?;
            let leaves = |p| self.at(p).is_some_and(Block::is_leaves);
            tree |= leaves(p);
            let passes = block == Block::Air || leaves(p) || (block.is_snow() && leaves(p - IVec3::Y));
            if !passes || p.y == 0 {
                // Roots are too low for what lies in the cell over them.
                let lands = tree && block.holds_sticks() && !block.is_log() && !block.is_roots();
                let above = p + IVec3::Y;
                return (lands && self.at(above) == Some(Block::Air)).then_some(above);
            }
            p.y -= 1;
        }
    }

    fn has_sticks_near(&self, p: IVec3) -> bool {
        let range = || -APART..=APART;
        range().any(|x| range().any(|z| (-1..=1).any(|y| self.at(p + IVec3::new(x, y, z)) == Some(Block::Sticks))))
    }

    /// Sticks fall when what's under them goes. So do rocks, and what was put there: where those can't lie, they
    /// become items.
    pub(crate) fn lower_sticks(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        let Some(block) = self.at(above).filter(|b| b.lies_on_snow()) else { return };
        if self.at(p).is_some_and(Block::holds_sticks) {
            return;
        }
        let is_kept = block.is_worth_having();
        let holds = |b: Block| if is_kept { b.holds_lone() } else { b.holds_sticks() };
        self.set_snow(above, Block::Air);
        let mut to = p;
        while to.y > 0 && self.at(to - IVec3::Y) == Some(Block::Air) {
            to.y -= 1;
        }
        if self.at(to) == Some(Block::Air) && self.at(to - IVec3::Y).is_some_and(holds) {
            self.set_snow(to, block);
        } else if is_kept {
            self.broken.push((above, block));
        }
    }

    /// The tree that a log is the trunk of, if it's one.
    pub(crate) fn tree_at(&self, p: IVec3) -> Option<Tree> {
        if !self.at(p)?.is_log() {
            return None;
        }
        self.tree_in(p.x, p.z).filter(|t| p.y > t.y)
    }

    /// Whether a tree has all of its trunk, rather than being a stump.
    pub(crate) fn stands(&self, tree: &Tree) -> bool {
        tree.trunk().all(|p| self.at(p).is_some_and(Block::is_log))
    }

    /// Have a whole tree be gone.
    pub(crate) fn take_away(&mut self, tree: &Tree) {
        let all = blocks_of(self.land.tree_seed(), tree);
        let logs = all.into_iter().filter(|(_, block)| block.is_log() || block.is_roots()).map(|(p, _)| p);
        let cells: Vec<_> = logs.chain(self.leaves_of(tree)).collect();
        for p in cells {
            if self.at(p).is_some_and(|b| b.is_log() || b.is_leaves() || b.is_roots()) {
                self.set(p, self.left_without(p));
                // The snow on its branches.
                if self.at(p + IVec3::Y).is_some_and(Block::is_snow) {
                    self.set(p + IVec3::Y, Block::Air);
                }
            }
        }
        self.forget_tree(tree.x, tree.z);
    }

    /// Beavers felled a tree while nobody was there, and took it away. The stump stays.
    pub(crate) fn fell(&mut self, tree: &Tree) {
        let foot = tree.foot();
        let layers = self.snow_around_trunk(foot);
        self.take_away(tree);
        self.set(foot, Block::Stump);
        self.set_stripped(foot, false);
        // It's as deep there as before, or as beside it.
        for up in 0..=layers / 8 {
            self.set_layers(foot + IVec3::Y * up, (layers - up * 8).min(8) as u8);
        }
    }

    /// How many layers of snow lie where a trunk stands. None can be in a cell with a thick one, so then it's the least that
    /// lies beside it.
    fn snow_around_trunk(&self, foot: IVec3) -> i32 {
        let over = |p: IVec3| self.snow_above(p - IVec3::Y);
        if self.at(foot).is_some_and(Block::is_thin_log) {
            return over(foot);
        }
        let sides = FLAT_SIDES.into_iter().map(|side| foot + side);
        let open = sides.filter(|&p| self.snow_at(p).is_some() || self.at(p).is_some_and(|b| !b.is_solid()));
        open.map(over).min().unwrap_or(0)
    }
}

impl Sim {
    /// Now and then, sticks fall from trees. Each chunk near anyone drops its own. Like snow, they're only saved where
    /// something else was changed.
    pub(crate) fn drop_sticks(&mut self) {
        if !self.ticks.is_multiple_of(FALL_TICKS) {
            return;
        }
        let seed = self.world.seed();
        let tick = (self.time / f64::from(TICK)) as i32;
        for pos in chunks_near(&self.centers()) {
            let falls = |rate: f32| falls(seed, tick, pos, rate);
            // Nearly always, it's not even in the worst storm.
            if !falls(STORM_FALL) {
                continue;
            }
            let at = column_in(seed, tick, pos);
            let there = Flat::new(at.x as f32, at.y as f32).with_y(0.0);
            let before = self.world.weather_at(self.time - AFTER_STORM);
            let storm = self.weather().at(there).storm.max(before.at(there).storm);
            if let Some(p) = self.world.under_tree(at.x, at.y)
                && !self.world.has_sticks_near(p)
                && falls(fall_rate(self.world.at(p - IVec3::Y).is_some_and(Block::is_snow), storm))
            {
                self.world.set_snow(p, Block::Sticks);
                self.world.log_change(p, false);
            }
        }
    }
}

/// The chunks where sticks fall, each of them once, however many are near it.
fn chunks_near(centers: &[ChunkPos]) -> Vec<ChunkPos> {
    let around = centers.iter().flat_map(|center| center.within(FALL_REACH.isqrt() + 1));
    let mut near: Vec<_> = around.filter(|pos| chunks_from(centers, *pos) <= FALL_REACH).map(settle_chunk).collect();
    near.sort_unstable_by_key(|pos| (pos.x, pos.z));
    near.dedup();
    near
}

/// Whether a stick comes off in a chunk in the `FALL_TICKS` from this tick. If it does at some rate, it also does at any higher one.
fn falls(seed: u32, tick: i32, pos: ChunkPos, rate: f32) -> bool {
    place_hash01(hash(seed ^ 0x571, tick, 0), pos.x * SIZE, pos.z * SIZE)
        < rate * FALL_TICKS as f32 * TICK / FALL_INTERVAL
}

/// The column of a chunk that it does so in.
fn column_in(seed: u32, tick: i32, pos: ChunkPos) -> IVec2 {
    let corner = IVec2::new(pos.x, pos.z) * SIZE;
    let i = (place_hash(hash(seed ^ 0x572, tick, 0), corner.x, corner.y) % (SIZE * SIZE) as u32) as i32;
    corner + IVec2::new(i / SIZE, i % SIZE)
}

/// How often sticks fall, compared to when it's calm and there's no snow on the ground.
fn fall_rate(on_snow: bool, storm: f32) -> f32 {
    let calm = if on_snow { WINTER_FALL } else { 1.0 };
    calm + (STORM_FALL - calm) * storm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    #[test]
    fn each_chunk_near_anyone_drops_sticks_once() {
        let one = ChunkPos::new(0, 0);
        let alone = chunks_near(&[one]).len();
        assert_eq!(alone, 37);
        // Up to right next to each other, and too far to share any.
        for (x, both) in [(0, alone), (1, 44), (7, 2 * alone), (100, 2 * alone)] {
            let near = chunks_near(&[one, ChunkPos::new(x, 0)]);
            assert_eq!(near.len(), both, "{x} away");
        }
    }

    #[test]
    fn sticks_fall_as_often_as_they_should() {
        let pos = ChunkPos::new(3, -5);
        let hours = 50.0;
        let ticks = (hours * 3600.0 / TICK) as i32;
        let fell = (0..ticks).step_by(FALL_TICKS as usize).filter(|&tick| falls(1, tick, pos, 1.0)).count() as f32;
        let expected = hours * 3600.0 / FALL_INTERVAL;
        assert!((fell / expected - 1.0).abs() < 0.2, "{fell} {expected}");
        let inside = |tick| {
            let at = column_in(1, tick, pos);
            ChunkPos::of_block(at.x, at.y) == pos
        };
        assert!((0..1000).all(inside));
    }

    #[test]
    fn more_sticks_fall_in_storms_and_fewer_on_snow() {
        assert_eq!([false, true].map(|snow| fall_rate(snow, 0.0)), [1.0, WINTER_FALL]);
        assert_eq!([false, true].map(|snow| fall_rate(snow, 1.0)), [STORM_FALL; 2]);
    }

    #[test]
    fn snow_is_as_deep_around_a_stump_as_it_was_around_the_tree() {
        let mut sim = made::sim(1, 3);
        made::settle(&mut sim);
        let world = &mut sim.world;
        let trees: Vec<_> = world.grown.keys().copied().flat_map(|pos| world.trees_in_chunk(pos)).collect();
        for (thin, layers) in [(true, 5), (true, 8), (true, 10), (false, 0), (false, 3), (false, 11)] {
            let is_one = |t: &&Tree| world.stands(t) && world.at(t.foot()).unwrap().is_thin_log() == thin;
            let tree = trees.iter().find(is_one).unwrap();
            let foot = tree.foot();
            let sides = FLAT_SIDES.map(|side| foot + side);
            for p in if thin { vec![foot] } else { sides.to_vec() } {
                if !thin {
                    world.set(p - IVec3::Y, Block::Dirt);
                    (0..3).for_each(|up| world.set(p + IVec3::Y * up, Block::Air));
                }
                world.set_layers(p, layers.min(8));
                world.set_layers(p + IVec3::Y, layers.saturating_sub(8));
            }
            world.fell(tree);
            assert_eq!(world.at(foot), Some(Block::Stump));
            assert_eq!(world.snow_above(foot - IVec3::Y), i32::from(layers), "thin: {thin}, {layers} layers");
        }
    }
}
