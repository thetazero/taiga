//! What land is like before anything happens to it: as it's generated from a seed, or as it was made up for tests.

use crate::caves::{self, Cave};
use crate::chunk::{Chunk, ChunkPos};
use crate::generate::{self, Tree};
use crate::rivers::{self, Run, Spring, Stretch};
use crate::{Block, lakes};
use glam::IVec3;
use std::rc::Rc;

pub(crate) trait Terrain: Send + Sync {
    fn chunk(&self, pos: ChunkPos) -> Chunk;
    /// The y and the block of the top of the ground in a column.
    fn top(&self, x: i32, z: i32) -> (i32, Block);
    fn ground(&self, x: i32, z: i32) -> i32;
    /// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
    fn level(&self, x: i32, z: i32) -> i32;
    fn is_wet(&self, x: i32, z: i32) -> bool;
    /// The tree in a tree cell, if there is one.
    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree>;
    /// What grows or lies in a column, given the top of the ground, and whether that's on a slope.
    fn plant(&self, x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block>;
    /// Whether a column is in a patch of berries, given the top of the ground.
    fn has_berries(&self, x: i32, z: i32, ground: Block) -> bool;
    /// The caves that may reach into a square, given its lowest corner and its width.
    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>>;
    /// The springs in the basins around a column, the nearest first.
    fn springs(&self, x: i32, z: i32) -> Vec<Spring>;
    /// The rivers within so many blocks of a column, and some that are farther.
    fn runs_near(&self, x: i32, z: i32, far: i32) -> Vec<Run>;
    /// Which of these columns of water, all close together, are of a river and not a pond.
    fn running(&self, columns: &[IVec3]) -> Vec<IVec3>;
    /// The id of the basin that a column is in.
    fn basin(&self, x: i32, z: i32) -> (i32, i32);
    /// All the rivers of a basin, from the springs down.
    fn stretches(&self, basin: (i32, i32)) -> Vec<Stretch>;
    /// Whether a column is in a pond, or the pool of a spring.
    fn in_pond(&self, basin: (i32, i32), x: i32, z: i32) -> bool;
}

/// From a seed.
pub(crate) struct Generated(pub u32);

impl Terrain for Generated {
    fn chunk(&self, pos: ChunkPos) -> Chunk {
        generate::generate(self.0, pos)
    }

    fn top(&self, x: i32, z: i32) -> (i32, Block) {
        generate::top(self.0, x, z)
    }

    fn ground(&self, x: i32, z: i32) -> i32 {
        generate::ground(self.0, x, z)
    }

    fn level(&self, x: i32, z: i32) -> i32 {
        generate::level(self.0, x, z)
    }

    fn is_wet(&self, x: i32, z: i32) -> bool {
        generate::is_wet(self.0, x, z)
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        generate::tree(self.0, cell_x, cell_z)
    }

    fn plant(&self, x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block> {
        generate::plant(self.0, x, z, top, slopes)
    }

    fn has_berries(&self, x: i32, z: i32, ground: Block) -> bool {
        generate::has_berries(self.0, x, z, ground)
    }

    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
        caves::near(self.0, x, z, width)
    }

    fn springs(&self, x: i32, z: i32) -> Vec<Spring> {
        rivers::places(self.0, x, z).springs
    }

    fn runs_near(&self, x: i32, z: i32, far: i32) -> Vec<Run> {
        rivers::runs_near(self.0, x, z, far)
    }

    fn running(&self, columns: &[IVec3]) -> Vec<IVec3> {
        rivers::running(self.0, columns)
    }

    fn basin(&self, x: i32, z: i32) -> (i32, i32) {
        lakes::basin(self.0, x as f32, z as f32).id
    }

    fn stretches(&self, basin: (i32, i32)) -> Vec<Stretch> {
        rivers::stretches(self.0, basin)
    }

    fn in_pond(&self, basin: (i32, i32), x: i32, z: i32) -> bool {
        rivers::in_pond(self.0, basin, x, z)
    }
}
