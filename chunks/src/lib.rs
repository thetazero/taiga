//! The chunks of a world, and what its land is like. Each chunk is made once, from what `taiga-worldgen` says was there. From then
//! on there's only that one, as it is now, in memory or in the world's file. Blocks are read and set here, and so are the water,
//! the snow and the ice around them, and how warm it is there. It's listed what changed. What a change sets off, like water that
//! flows, is in `taiga-sim`.
//!
//! Only this crate can make chunks: `taiga-sim` and the game don't depend on `taiga-worldgen`, and get the rest of that from
//! here, but not `chunks::generate`. So nobody can ask what a chunk was like at first, once there is one.

pub mod atlas;
pub mod by_chunk;
pub mod changes;
pub mod chunk_manager;
pub mod currents;
pub mod growing;
pub mod land;
pub mod lookup;
pub mod metrics;
pub mod msgpack;
pub mod restored;
pub mod saved;
pub mod shelf;
pub mod terrain;
pub mod wire;

pub use land::Land;

// All of `taiga-worldgen` but `chunks` and `origin`, which make chunks. Never add those, or `taiga_worldgen` itself. What's at
// a place in a world is asked of its `Origin`: functions here that take a seed are only the first world gen's.
pub use taiga_worldgen::{
    Origin, START, WorldGen, areas, background, boulders, caves, coal, cones, copper, craters, depths, flowers,
    generate, geothermal, giants, grass, iron, lairs, lakes, mountains, overview, plan, rivers, rock, soil, species,
    veins,
};

use taiga_matter::{Block, ChunkPos, DAY, Flat, Point, block, chunk, hash, noise, places, ranks, torus};
