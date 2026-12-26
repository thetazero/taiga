//! Cones hang among the needles of full-grown spruces, pines and larches. Each block of those with cones has one to pick, and
//! after that it's a block of leaves like any other. They grow back slowly, by chance, like all that's wild: see `wild`.
//! Neither frost nor winter takes them. Squirrels bring some to their hoards: see `squirrels`.

use crate::chunk::Chunk;
use crate::generate::{Species, TREE_REACH, Tree};
use crate::noise::place_hash01;
use crate::saplings::around;
use crate::torus::wrap;
use crate::{Block, ChunkPos, FLAT_SIDES, World};
use glam::IVec3;

/// How many of the leaves of a tree that bears cones can have some.
const SHARE: f32 = 0.04;

impl Block {
    /// Whether it's leaves, or twigs, with cones on them.
    pub fn has_cones(self) -> bool {
        matches!(self, Block::SpruceCones | Block::PineCones | Block::LarchCones | Block::LarchTwigCones)
    }

    /// The same leaves without any. Anything else is as it is.
    pub fn without_cones(self) -> Self {
        match self {
            Block::SpruceCones => Block::SpruceLeaves,
            Block::PineCones => Block::PineLeaves,
            Block::LarchCones => Block::LarchLeaves,
            Block::LarchTwigCones => Block::LarchTwigs,
            other => other,
        }
    }

    /// The other way around, if cones grow on it.
    fn with_cones(self) -> Option<Self> {
        match self {
            Block::SpruceLeaves => Some(Block::SpruceCones),
            Block::PineLeaves => Some(Block::PineCones),
            Block::LarchLeaves => Some(Block::LarchCones),
            Block::LarchTwigs => Some(Block::LarchTwigCones),
            _ => None,
        }
    }

    /// How many cones there are to eat, on a tree or in a hoard, if any.
    pub(crate) fn cone_count(self) -> Option<u8> {
        if self.has_cones() { Some(1) } else { self.cones() }
    }
}

impl Species {
    pub(crate) fn bears_cones(self) -> bool {
        matches!(self, Species::Spruce | Species::Pine | Species::Larch)
    }

    /// How many cones hang on one in new land, on average.
    pub(crate) fn usual_cones(self) -> f32 {
        let leaves = match self {
            Species::Spruce => 83.0,
            Species::Pine => 63.0,
            Species::Larch => 25.0,
            _ => 0.0,
        };
        leaves * SHARE
    }
}

/// Whether leaves in a place are among those that cones grow on.
fn is_spot(seed: u32, p: IVec3) -> bool {
    place_hash01(seed ^ 0xC04E ^ (p.y as u32) << 16, p.x, p.z) < SHARE
}

impl Tree {
    /// Put all its blocks as they are in new land: with all the cones that there can be.
    pub(crate) fn put_with_cones(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
        let bears = self.species.bears_cones();
        self.put(seed, &mut |x, y, z, block| {
            let cones = block.with_cones().filter(|_| bears && is_spot(seed, IVec3::new(x, y, z)));
            put(x, y, z, cones.unwrap_or(block));
        });
    }
}

impl World {
    /// Where cones hang in a chunk, or can.
    pub(crate) fn cone_spots(&self, pos: ChunkPos, chunk: &Chunk) -> Vec<IVec3> {
        let seed = self.land.tree_seed();
        let trees = around(pos).flat_map(|pos| self.trees_in_chunk(pos)).filter(|t| t.species.bears_cones());
        let mut spots = Vec::new();
        for tree in trees {
            let reach = -TREE_REACH..=TREE_REACH;
            let columns =
                reach.clone().flat_map(|dx| reach.clone().map(move |dz| (wrap(tree.x + dx), wrap(tree.z + dz))));
            for (x, z) in columns.filter(|&(x, z)| ChunkPos::of_block(x, z) == pos) {
                let column = chunk.under_sky(x, z);
                // Its top is only leaves.
                let its = (tree.y + 1..=tree.y + tree.height + 2).take_while(|y| (*y as usize) < column.len());
                let here = its.map(|y| (column[y as usize].without_cones().in_leaf(), IVec3::new(x, y, z)));
                let bears = here.filter(|(block, p)| Some(*block) == tree.species.leaves() && is_spot(seed, *p));
                spots.extend(bears.map(|(_, p)| p));
            }
        }
        // Branches of several trees can be in the same column.
        spots.sort_unstable_by_key(|p| (p.x, p.z, p.y));
        spots.dedup();
        spots
    }

    /// Those of a loaded chunk where there are none now.
    pub(crate) fn cones_missing(&self, pos: ChunkPos) -> Vec<IVec3> {
        let Some(chunk) = self.chunk(pos) else { return Vec::new() };
        let mut spots = self.cone_spots(pos, chunk);
        spots.retain(|p| !chunk.at(*p).has_cones());
        spots
    }

    /// Cones grow in some of the spots without any, by chance. Those are no longer missing. Returns whether any did.
    pub(crate) fn grow_cones(&mut self, missing: &mut Vec<IVec3>, seed: u32, grows: impl Fn(f32) -> bool) -> bool {
        let before = missing.len();
        missing.retain(|&p| {
            let chance = place_hash01(seed ^ 0xC04F ^ (p.y as u32) << 16, p.x, p.z);
            let cones = self.at(p).and_then(Block::with_cones).filter(|_| grows(chance));
            cones.into_iter().for_each(|block| self.put(p, block));
            cones.is_none()
        });
        missing.len() < before
    }

    /// Up to so many cones are gone from a tree or a hoard.
    pub(crate) fn take_cones(&mut self, p: IVec3, count: u8) {
        let Some(here) = self.at(p) else { return };
        if here.has_cones() {
            self.put(p, here.without_cones());
        } else if let Some(there) = here.cones() {
            let left = there.saturating_sub(count);
            let left = if left > 0 { Block::of_cones(left) } else { self.left_without(p) };
            self.set(p, left);
        }
        self.log_change(p, false);
    }

    /// Where one stands on the ground to get at cones, if it reaches so many blocks up: under them, or beside.
    pub(crate) fn below_cones(&self, p: IVec3, reach: i32) -> Vec<IVec3> {
        let is_open = |p: &IVec3| self.at(*p).is_some_and(|b| !b.is_solid());
        let down = |side: IVec3| {
            let first = i32::from(side == IVec3::ZERO);
            (first..=reach.max(1)).map(move |y| p + side - IVec3::Y * y).take_while(is_open)
        };
        let up = FLAT_SIDES.map(|side| p + side + IVec3::Y);
        std::iter::once(IVec3::ZERO).chain(FLAT_SIDES).flat_map(down).chain(up).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::HEIGHT;
    use crate::generate::{TREE_CELL, lie_for_plants};
    use crate::{Input, Item, Sim, made};

    const ALL: [Block; 4] = [Block::SpruceCones, Block::PineCones, Block::LarchCones, Block::LarchTwigCones];

    #[test]
    fn leaves_with_cones_are_leaves_like_any_other() {
        for block in ALL {
            assert_eq!(block.without_cones().with_cones(), Some(block));
            let same = |is: fn(Block) -> bool| is(block) == is(block.without_cones());
            assert!(block.is_leaves() && same(Block::is_solid) && same(Block::stops_rain) && same(Block::is_shed));
            assert!(!block.lit_differently(block.without_cones()), "{block:?}");
        }
        assert_eq!(Block::LarchTwigCones.in_leaf(), Block::LarchCones, "winter doesn't take them");
        assert_eq!(Block::BirchLeaves.with_cones(), None);
    }

    /// The numbers go by that where nobody was.
    #[test]
    fn about_as_many_cones_hang_on_new_land_as_it_seems() {
        let (mut seems, mut hang) = (0.0, 0.0);
        for i in 0..900 {
            let (cell_x, cell_z) = (i % 30 * 262, i / 30 * 274);
            seems += lie_for_plants(1, cell_x * TREE_CELL + 1, cell_z * TREE_CELL + 1).cones;
            let Some(tree) = crate::generate::tree(1, cell_x, cell_z) else { continue };
            let mut cones = crate::places::PlaceSet::default();
            tree.put_with_cones(1, &mut |x, y, z, block| {
                let p = IVec3::new(x, y, z);
                if block.has_cones() {
                    cones.insert(p)
                } else {
                    cones.remove(&p)
                };
            });
            hang += cones.len() as f32;
        }
        assert!(hang > 100.0 && (0.8..1.25).contains(&(seems / hang)), "{seems} {hang}");
    }

    fn settled() -> Sim {
        let mut sim = made::sim(1, 3);
        sim.animals.spawning = false;
        while !sim.world.is_settled() {
            sim.tick(&Input::default());
        }
        sim
    }

    /// The cones that hang in the chunks around the player, and their spots.
    fn around_player(sim: &Sim) -> (Vec<IVec3>, Vec<IVec3>) {
        let chunks = ChunkPos::containing(sim.player.pos).within(1);
        let world = &sim.world;
        let spots = chunks.iter().flat_map(|pos| world.cone_spots(*pos, world.chunk(*pos).unwrap())).collect();
        let cells = chunks.iter().flat_map(|pos| pos.columns()).flat_map(|(x, z)| (0..HEIGHT).map(move |y| (x, y, z)));
        let cells = cells.map(|(x, y, z)| IVec3::new(x, y, z));
        (cells.filter(|p| world.at(*p).is_some_and(Block::has_cones)).collect(), spots)
    }

    #[test]
    fn cones_hang_in_their_spots_and_grow_back_only_there() {
        let mut sim = settled();
        let (mut hang, mut spots) = around_player(&sim);
        let key = |p: &IVec3| (p.x, p.z, p.y);
        hang.sort_unstable_by_key(key);
        spots.sort_unstable_by_key(key);
        assert!(hang.len() > 10 && hang == spots, "{} in {} spots", hang.len(), spots.len());
        hang.iter().for_each(|p| sim.world.take_cones(*p, 1));
        assert!(around_player(&sim).0.is_empty());
        let pos = ChunkPos::of_block(hang[0].x, hang[0].z);
        let mut missing = sim.world.cones_missing(pos);
        let all = missing.len();
        assert!(!sim.world.grow_cones(&mut missing, 1, |_| false));
        assert!(sim.world.grow_cones(&mut missing, 1, |_| true) && missing.is_empty());
        assert!(all > 0 && around_player(&sim).0.len() == all);
    }

    #[test]
    fn a_picked_cone_leaves_the_leaves() {
        let mut sim = settled();
        let p = around_player(&sim).0[0];
        let leaves = sim.world.at(p).unwrap().without_cones();
        let pick = |sim: &mut Sim| {
            let block = sim.world.at(p).unwrap();
            sim.gather(p, block).iter().map(|(item, batch)| (*item, batch.count)).collect::<Vec<_>>()
        };
        assert_eq!(pick(&mut sim), [(Item::Cone, 1)]);
        assert_eq!(sim.world.at(p), Some(leaves));
        assert!(!pick(&mut sim).contains(&(Item::Cone, 1)));
    }
}
