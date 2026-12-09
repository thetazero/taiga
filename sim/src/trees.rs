//! What trees give: sticks that fall from them, and logs when they're felled.

use crate::chunk::HEIGHT;
use crate::generate::{self, TREE_CELL, Tree};
use crate::hash::HashSet;
use crate::noise::{hash, hash01};
use crate::{Block, DAY, Sim, Sound, TICK, Weather, World};
use glam::{IVec3, Vec3};

/// How far from the player sticks fall, in blocks along x and z.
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
            let leaves = |p| self.at(p).is_some_and(Block::is_leaves) && !self.is_placed(p);
            tree |= leaves(p);
            let passes = block == Block::Air || leaves(p) || (block.is_snow() && leaves(p - IVec3::Y));
            if !passes || p.y == 0 {
                let lands = tree && block.holds_sticks() && !block.is_log() && !self.is_placed(p);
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

    /// The tree that a log is the trunk of, if it grew there.
    pub(crate) fn tree_at(&self, p: IVec3) -> Option<Tree> {
        if !self.at(p)?.is_log() || self.is_placed(p) {
            return None;
        }
        let tree = generate::tree(self.seed(), p.x.div_euclid(TREE_CELL), p.z.div_euclid(TREE_CELL))?;
        ((tree.x, tree.z) == (p.x, p.z)).then_some(tree)
    }

    /// Everywhere that a tree has leaves.
    fn leaves_of(&self, tree: &Tree) -> HashSet<IVec3> {
        let mut leaves = HashSet::default();
        tree.put(self.seed(), &mut |x, y, z, block| {
            if block.is_leaves() {
                leaves.insert(IVec3::new(x, y, z));
            }
        });
        leaves
    }

    /// Whether any of a tree's trunk is left.
    fn stands(&self, tree: &Tree) -> bool {
        (1..=tree.height).any(|y| self.tree_at(IVec3::new(tree.x, tree.y + y, tree.z)).is_some())
    }
}

impl Sim {
    /// Now and then, sticks fall from trees near the player. Like snow, they're only saved where something
    /// else was changed.
    pub(crate) fn drop_sticks(&mut self) {
        let seed = self.world.seed();
        let tick = (self.time / f64::from(TICK)) as i32;
        let storm = self.storm().max(Weather::new(seed, self.time - AFTER_STORM).at(self.player.pos).storm);
        let falls = |calm: f32| {
            let rate = calm + (STORM_FALL - calm) * storm;
            hash01(seed ^ 0x571, tick, 0) < rate * TICK / FALL_INTERVAL
        };
        if !falls(1.0) {
            return;
        }
        let center = self.player.pos.floor().as_ivec3();
        let random = |salt: i32| (hash(seed ^ 0x572, tick, salt) % (2 * FALL_REACH as u32 + 1)) as i32 - FALL_REACH;
        let (x, z) = (center.x + random(0), center.z + random(1));
        if let Some(p) = self.world.under_tree(x, z)
            && !self.world.has_sticks_near(p)
            && falls(if self.world.at(p - IVec3::Y).is_some_and(Block::is_snow) { WINTER_FALL } else { 1.0 })
        {
            self.world.set_snow(p, Block::Sticks);
            self.world.log_change(p, false);
        }
    }

    /// Have a whole tree fall away from the player. Returns how many logs it has.
    pub(crate) fn fell(&mut self, tree: &Tree) -> u32 {
        let away = IVec3::new(tree.x, 0, tree.z).as_vec3() + 0.5 - self.player.pos;
        self.fell_toward(tree, away, true)
    }

    /// Have it fall that way. `gives` is whether it leaves logs and sticks, which beavers take.
    pub(crate) fn fell_toward(&mut self, tree: &Tree, away: Vec3, gives: bool) -> u32 {
        self.make_noise(Sound::TreeFalls, IVec3::new(tree.x, tree.y + 2, tree.z).as_vec3() + 0.5);
        let trunk = (1..=tree.height).map(|y| IVec3::new(tree.x, tree.y + y, tree.z));
        let logs: Vec<_> =
            trunk.filter(|&p| self.world.at(p).is_some_and(Block::is_log) && !self.world.is_placed(p)).collect();
        let mut leaves = self.world.leaves_of(tree);
        // Not those of the trees around it.
        let cell = (tree.x.div_euclid(TREE_CELL), tree.z.div_euclid(TREE_CELL));
        for (dx, dz) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))).filter(|&d| d != (0, 0)) {
            if let Some(other) = generate::tree(self.world.seed(), cell.0 + dx, cell.1 + dz)
                && self.world.stands(&other)
            {
                let others = self.world.leaves_of(&other);
                leaves.retain(|p| !others.contains(p));
            }
        }
        leaves.retain(|&p| self.world.at(p).is_some_and(Block::is_leaves) && !self.world.is_placed(p));
        let notches = logs.iter().filter_map(|&p| Some((p, self.world.notch(p)?))).collect();
        let mut fallen = Vec::new();
        for &p in logs.iter().chain(&leaves) {
            fallen.extend(self.world.at(p).map(|block| (p, block)));
            self.world.set(p, self.world.left_without(p));
            // The snow on its branches.
            let above = p + IVec3::Y;
            if let Some(snow) = self.world.at(above).filter(|b| b.is_snow()) {
                fallen.push((above, snow));
                self.world.set(above, Block::Air);
            }
        }
        self.topple(fallen, notches, away, gives);
        logs.len() as u32
    }
}
