//! Trees that stand, and the sticks that fall from them.

use crate::chunk::HEIGHT;
use crate::generate::Tree;
use crate::noise::{hash, hash01};
use crate::torus::off_flat;
use crate::{Block, DAY, Flat, PlayerId, Sim, Someone, TICK, Weather, World};
use glam::{IVec2, IVec3};

/// How far from players sticks fall, in blocks along x and z.
const FALL_REACH: i32 = 48;
/// How often one would fall, in seconds, if there were trees everywhere.
const FALL_INTERVAL: f32 = 2.0;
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
}

impl World {
    /// Where a stick that comes off a tree in this column lands.
    fn under_tree(&self, x: i32, z: i32) -> Option<IVec3> {
        let mut p = IVec3::new(x, HEIGHT - 1, z);
        let mut tree = false;
        loop {
            let block = self.at(p)?;
            let leaves = |p| self.at(p).is_some_and(Block::is_leaves);
            tree |= leaves(p);
            let passes = block == Block::Air || leaves(p) || (block.is_snow() && leaves(p - IVec3::Y));
            if !passes || p.y == 0 {
                let lands = tree && block.holds_sticks() && !block.is_log();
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

    /// Sticks fall when what's under them goes.
    pub(crate) fn lower_sticks(&mut self, p: IVec3) {
        let above = p + IVec3::Y;
        if self.at(above) != Some(Block::Sticks) || self.at(p).is_some_and(Block::holds_sticks) {
            return;
        }
        self.set_snow(above, Block::Air);
        let mut to = p;
        while to.y > 0 && self.at(to - IVec3::Y) == Some(Block::Air) {
            to.y -= 1;
        }
        if self.at(to) == Some(Block::Air) && self.at(to - IVec3::Y).is_some_and(Block::holds_sticks) {
            self.set_snow(to, Block::Sticks);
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
        let logs = tree.column();
        let cells: Vec<_> = logs.chain(self.leaves_of(tree)).collect();
        for p in cells {
            if self.at(p).is_some_and(|b| b.is_log() || b.is_leaves()) {
                self.set(p, self.left_without(p));
                // The snow on its branches.
                if self.at(p + IVec3::Y).is_some_and(Block::is_snow) {
                    self.set(p + IVec3::Y, Block::Air);
                }
            }
        }
        self.forget_tree(tree.x, tree.z);
    }
}

impl Sim {
    /// Now and then, sticks fall from trees near the player. Like snow, they're only saved where something
    /// else was changed.
    pub(crate) fn drop_sticks(&mut self) {
        let seed = self.world.seed();
        let tick = (self.time / f64::from(TICK)) as i32;
        let falls = |rate: f32| hash01(seed ^ 0x571, tick, 0) < rate * TICK / FALL_INTERVAL;
        // Nearly always, it's not even in the worst storm.
        if !falls(STORM_FALL) {
            return;
        }
        let center = self.player.pos.floor().as_ivec3();
        let random = |salt: i32| (hash(seed ^ 0x572, tick, salt) % (2 * FALL_REACH as u32 + 1)) as i32 - FALL_REACH;
        let at = IVec2::new(center.x + random(0), center.z + random(1));
        if self.sheds_for(at) != Some(self.id) {
            return;
        }
        // As it is there, not where the player is, so that it doesn't matter whose turn it is.
        let there = Flat::new(at.x as f32, at.y as f32).with_y(0.0);
        let storm = self.weather().at(there).storm.max(Weather::new(seed, self.time - AFTER_STORM).at(there).storm);
        if let Some(p) = self.world.under_tree(at.x, at.y)
            && !self.world.has_sticks_near(p)
            && falls(fall_rate(self.world.at(p - IVec3::Y).is_some_and(Block::is_snow), storm))
        {
            self.world.set_snow(p, Block::Sticks);
            self.world.log_change(p, false);
        }
    }

    /// Whose sticks fall in a column: only one of those near it, so that no more fall there the more of them there are.
    fn sheds_for(&self, at: IVec2) -> Option<PlayerId> {
        let reaches = |p: &Someone| {
            let from = p.player.pos.floor().as_ivec3();
            off_flat(at, IVec2::new(from.x, from.z)).abs().max_element() <= FALL_REACH
        };
        self.everyone().filter(reaches).map(|p| p.id).min()
    }
}

/// How often sticks fall, compared to when it's calm and there's no snow on the ground.
fn fall_rate(on_snow: bool, storm: f32) -> f32 {
    let calm = if on_snow { WINTER_FALL } else { 1.0 };
    calm + (STORM_FALL - calm) * storm
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn sticks_fall_for_only_one_of_those_near() {
        let (a, b) = (PlayerId(1), PlayerId(2));
        let mut sim = Sim::new(1, 1);
        sim.start_as(a);
        sim.join(b);
        let from = sim.player.pos.floor().as_ivec3();
        let away = |sim: &mut Sim, x: i32| {
            let pos = sim.player.pos + Vec3::X * x as f32;
            sim.as_player(b, |sim| sim.player.pos = pos);
        };
        // How many columns of a row across all that they reach are each one's.
        let row = |sim: &Sim, id| {
            let reach = -200..200;
            reach.filter(|x| sim.sheds_for(IVec2::new(from.x + x, from.z)) == Some(id)).count() as i32
        };
        let all = 2 * FALL_REACH + 1;
        for (x, others) in [(0, 0), (30, 30), (-30, 30), (all, all), (150, all)] {
            away(&mut sim, x);
            assert_eq!((row(&sim, a), row(&sim, b)), (all, others), "{x} away");
        }
    }

    #[test]
    fn more_sticks_fall_in_storms_and_fewer_on_snow() {
        assert_eq!([false, true].map(|snow| fall_rate(snow, 0.0)), [1.0, WINTER_FALL]);
        assert_eq!([false, true].map(|snow| fall_rate(snow, 1.0)), [STORM_FALL; 2]);
    }
}
