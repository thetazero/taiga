//! What land is like before anything happens to it: as it's generated from a seed, or as it was made up for tests.

use crate::caves::{self, Cave, Floor};
use crate::chunk::{Chunk, ChunkPos, SIZE};
use crate::depths::{self, SpiderNest};
use crate::fish::DEPTH;
use crate::generate::{self, Tree, WATER_LEVEL};
use crate::lairs::{self, Lair};
use crate::land::Made;
use crate::rivers::{self, Deep, Meanwhile, Run, Spring, Stretch};
use crate::{Block, lakes, rock};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) trait Terrain: Send + Sync {
    fn chunk(&self, pos: ChunkPos) -> Chunk;
    /// A chunk in the middle of the world, and all that's kept of it.
    fn make(&self, pos: ChunkPos) -> Made {
        let caves = self.caves(pos.x * SIZE, pos.z * SIZE, SIZE);
        let here = caves.iter().filter(|c| ChunkPos::of_block(c.mouth.x, c.mouth.z) == pos);
        Made::new(pos, self.chunk(pos), here.filter_map(|c| c.den()).collect())
    }
    /// The y and the block of the top of the ground in a column.
    fn top(&self, x: i32, z: i32) -> (i32, Block);
    fn ground(&self, x: i32, z: i32) -> i32;
    /// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
    fn level(&self, x: i32, z: i32) -> i32;
    fn is_wet(&self, x: i32, z: i32) -> bool;
    /// Whether there's deep water, as far as can be told quickly: rivers and ponds may be left out.
    fn seems_deep(&self, x: i32, z: i32) -> bool {
        self.ground(x, z) <= self.level(x, z) - DEPTH
    }
    /// Where that leaves out deep water, in the whole world. It takes several seconds. `meanwhile` is as for
    /// `rivers::all_deep`, for all basins that are looked at for it.
    fn also_deep(&self, _meanwhile: &Meanwhile) -> Vec<Deep> {
        Vec::new()
    }
    /// The tree in a tree cell, if there is one.
    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree>;
    /// What grows or lies in a column, given the top of the ground, and whether that's on a slope.
    fn plant(&self, x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block>;
    /// How likely a column has a berry bush, given the top of the ground.
    fn berries(&self, x: i32, z: i32, ground: Block) -> f32;
    /// The caves that may reach into a square, given its lowest corner and its width.
    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>>;
    /// The floors of caves in a square, given its lowest corner and its width.
    fn cave_floors(&self, x: i32, z: i32, width: i32) -> Vec<Floor>;
    /// Where dragons live, if any of that may be within so many blocks of a column.
    fn lairs(&self, z: i32, far: i32) -> Arc<Vec<Lair>>;
    /// Where cave spiders live in a square, given its lowest corner and its width.
    fn nests(&self, x: i32, z: i32, width: i32) -> Vec<SpiderNest>;
    /// The springs in the basins around a column, the nearest first.
    fn springs(&self, x: i32, z: i32) -> Vec<Spring>;
    /// The rivers within so many blocks of a column, and some that are farther.
    fn runs_near(&self, x: i32, z: i32, far: i32) -> Vec<Run>;
    /// The id of the basin that a column is in.
    fn basin(&self, x: i32, z: i32) -> (i32, i32);
    /// All the rivers of a basin, from the springs down.
    fn stretches(&self, basin: (i32, i32)) -> Vec<Stretch>;
    /// Whether a column is in a pond, or the pool of a spring.
    fn in_pond(&self, basin: (i32, i32), x: i32, z: i32) -> bool;
    /// How much warmer the water in each column of a square is than other water, because of hot springs, along z, then x. It's
    /// empty if none of it is. And which springs those may be.
    fn warm_in(&self, corner: (i32, i32), width: i32) -> (Vec<f32>, Vec<Spring>);
}

/// From a seed.
pub(crate) struct Generated(pub u32);

impl Terrain for Generated {
    fn chunk(&self, pos: ChunkPos) -> Chunk {
        generate::generate(self.0, pos)
    }

    fn top(&self, x: i32, z: i32) -> (i32, Block) {
        let (y, block) = generate::top(self.0, x, z);
        (y, rock::instead(self.0, (x, y, z), block))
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

    fn seems_deep(&self, x: i32, z: i32) -> bool {
        generate::glimpse(self.0, x, z).height as i32 <= WATER_LEVEL - DEPTH
    }

    fn also_deep(&self, meanwhile: &Meanwhile) -> Vec<Deep> {
        rivers::all_deep(self.0, meanwhile)
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        generate::tree(self.0, cell_x, cell_z)
    }

    fn plant(&self, x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block> {
        generate::plant(self.0, x, z, top, slopes)
    }

    fn berries(&self, x: i32, z: i32, ground: Block) -> f32 {
        generate::berries(self.0, x, z, ground)
    }

    fn caves(&self, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
        caves::near(self.0, x, z, width)
    }

    fn cave_floors(&self, x: i32, z: i32, width: i32) -> Vec<Floor> {
        let mut floors: Vec<_> =
            caves::near(self.0, x, z, width).iter().flat_map(|c| c.floors(self.0, x, z, width)).collect();
        floors.extend(depths::near(self.0, x, z, width).iter().flat_map(|s| s.floors(self.0, x, z, width)));
        floors
    }

    fn lairs(&self, z: i32, far: i32) -> Arc<Vec<Lair>> {
        if lairs::may_be_near(z, far) { lairs::all(self.0) } else { Arc::default() }
    }

    fn nests(&self, x: i32, z: i32, width: i32) -> Vec<SpiderNest> {
        let is_in = |n: &SpiderNest| (x..x + width).contains(&n.at.x) && (z..z + width).contains(&n.at.z);
        depths::near(self.0, x, z, width).iter().flat_map(|s| s.nests.iter().copied()).filter(is_in).collect()
    }

    fn springs(&self, x: i32, z: i32) -> Vec<Spring> {
        rivers::places(self.0, x, z).springs
    }

    fn runs_near(&self, x: i32, z: i32, far: i32) -> Vec<Run> {
        rivers::runs_near(self.0, x, z, far)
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

    fn warm_in(&self, corner: (i32, i32), width: i32) -> (Vec<f32>, Vec<Spring>) {
        rivers::warm_in(self.0, corner, width)
    }
}
