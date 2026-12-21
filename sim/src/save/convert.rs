//! Worlds from before chunks were saved whole. They had land as it was generated, and what was different: some of the blocks
//! or all of them, trees that grew, and what beavers did. That's put together once, and the original is dropped.

use crate::chunk::Chunk;
use crate::currents::Borders;
use crate::forage;
use crate::land::Made;
use crate::originals::Originals;
use crate::saplings::Growing;
use crate::{Block, ChunkPos, World};
use glam::IVec3;
use std::sync::Arc;

impl World {
    /// Put a chunk in as it was generated, to be changed to what it became.
    pub(super) fn add_original(&mut self, originals: &Originals, pos: ChunkPos) {
        if self.chunks.exists(&pos) {
            return;
        }
        if let Some((chunk, dens)) = originals.known(pos) {
            // Its rivers are planned once water moves there.
            let mut made = Made::new(pos, chunk, dens, Borders::default());
            self.land.add_made(pos, &mut made);
            self.add_trees(pos, &made);
            self.chunks.restore(pos, Arc::new(made.chunk));
        } else {
            // Not even that was saved.
            self.make_chunk(pos);
        }
        self.chunks.pack(usize::MAX);
    }

    /// What of these grows back is what grew there before anything happened.
    pub(super) fn add_taken(&mut self, pos: ChunkPos, taken: impl IntoIterator<Item = IVec3>) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for p in taken {
            if let Some(block) = forage::grew_at(&chunk, p) {
                self.forage.taken.or_default(pos).insert(p, block);
            }
        }
    }

    /// What was picked before it grew back is as if it had been eaten.
    pub(super) fn find_picked(&mut self, pos: ChunkPos, now: &Chunk) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for (p, block) in forage::picked(self.seed(), pos, &chunk, now) {
            self.forage.taken.or_default(pos).insert(p, block);
        }
    }

    /// Have there be a tree that grew, instead of the one that was generated in its place.
    pub(super) fn regrow(&mut self, growing: Growing) {
        let seed = self.seed();
        let (x, z) = (growing.ground.x, growing.ground.z);
        let before = self.growing_in(x, z).copied();
        // Those that were generated didn't say how high they are.
        let as_generated = before.filter(|b| b.stage == growing.stage && growing.height == 0);
        let growing = as_generated.map_or(growing, |b| Growing { height: b.height, ..growing }).measured(seed);
        if let Some(before) = before {
            let others = self.trees_blocks_around(x, z);
            for (p, block) in before.blocks(self.land.tree_seed()) {
                if self.known_block(p) == Some(block) && !others.contains(&p) {
                    self.change_unseen(p, Block::Air);
                }
            }
        }
        for (p, block) in growing.blocks(self.land.tree_seed()) {
            if self.known_block(p).is_some_and(|b| b == Block::Air || b.is_leaves() && !block.is_leaves()) {
                self.change_unseen(p, block);
            }
        }
        self.add_growing(growing);
    }

    /// Change a block that nobody could have seen before.
    fn change_unseen(&mut self, p: IVec3, block: Block) {
        if let Some(chunk) = self.chunk_mut(ChunkPos::of_block(p.x, p.z)) {
            let (x, z) = crate::chunk::in_chunk(p.x, p.z);
            chunk.set(x, p.y, z, block);
        }
    }

    /// The trees that were generated are only left where they still stand.
    pub(super) fn forget_felled(&mut self, pos: ChunkPos) {
        let Some(chunk) = self.known_chunk(pos) else { return };
        for tree in self.trees_in_chunk(pos) {
            if !tree.trunk().all(|p| chunk.at(p).is_log()) {
                self.forget_tree(tree.x, tree.z);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::land::pack;
    use crate::originals::Originals;
    use crate::save::format::Growing;
    use crate::save::{Chunk, VERSION, WHOLE, within};
    use crate::{Block, ChunkPos, Save, Sim, made};
    use glam::IVec3;

    /// Neither land as any version generated it, what was changed there, nor what grew, is lost.
    #[test]
    fn older_worlds_are_put_together_once() {
        let far = ChunkPos::new(40, 5);
        let at = |x, y, z| IVec3::new(far.x * 16 + x, y, far.z * 16 + z);
        let mut odd = crate::chunk::Chunk::default();
        for (x, z) in crate::chunk::all_columns() {
            (0..60).for_each(|y| odd.set(x, y, z, Block::Stone));
            odd.set(x, 60, z, Block::Grass);
        }
        odd.set(2, 61, 2, Block::RipeBlueberryBush);
        let originals = Originals::saved(1, [(far, pack(&odd))]);

        // What was there of it before was only what differs.
        let sim = made::sim(1, 1);
        let mut save = sim.save();
        save.state.version = WHOLE - 1;
        save.chunks.clear();
        let tree = Growing {
            ground: within(at(8, 60, 8)),
            species: "birch".into(),
            stage: 2,
            height: 9,
            ..Growing::default()
        };
        let chunk = Chunk {
            changed: true,
            names: vec!["stone".into()],
            places: vec![within(at(4, 61, 4))],
            blocks: vec![0],
            taken: vec![within(at(2, 61, 2))],
            growing: vec![tree],
            ..Chunk::default()
        };
        save.chunks.insert((far.x, far.z), chunk);

        let load = |save: &Save, originals| Sim::load_noting(save, 1, Some(made::land(1)), originals).unwrap().0;
        let check = |sim: &Sim| {
            let block = |x, y, z| sim.world.known_block(at(x, y, z)).unwrap();
            assert_eq!((block(4, 61, 4), block(0, 59, 0), block(0, 60, 0)), (Block::Stone, Block::Stone, Block::Grass));
            assert!((61..69).all(|y| block(8, y, 8).is_log()));
            assert_eq!(sim.world.growing_in(at(8, 0, 8).x, at(8, 0, 8).z).unwrap().height, 9);
            let taken = sim.world.forage.taken.get(&far).unwrap();
            assert_eq!(taken.get(&at(2, 61, 2)), Some(&Block::RipeBlueberryBush));
            assert_eq!(sim.world.land.ground(at(0, 0, 0).x, at(0, 0, 0).z), 60);
        };
        let mut sim = load(&save, Some(&originals));
        check(&sim);
        // Then all there is is saved, and it doesn't take the original any more.
        assert_eq!(sim.snapshot(false).chunks_to_write(), sim.world.chunks.all().count());
        let again = sim.save().reread().unwrap();
        assert_eq!(again.state.version, VERSION);
        check(&load(&again, None));
    }
}
