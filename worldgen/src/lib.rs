//! What was at a place before anyone touched it, from the seed alone: terrain, rivers, lakes, mountains, caves, ores, and the
//! trees and plants on it.
//!
//! There's more than one world gen: `v1`, which is frozen, and `v2`, which is worked on. See `origin` for how they're picked.
//!
//! It never knows what has changed since. That's kept in `taiga-chunks`, which makes each chunk once, from what's here. No other crate may
//! depend on this one.

pub mod areas;
pub mod background;
pub mod boulders;
pub mod caves;
pub mod chunks;
pub mod coal;
pub mod cones;
pub mod copper;
pub mod craters;
pub mod depths;
pub mod flowers;
pub mod generate;
pub mod geothermal;
pub mod giants;
pub mod grass;
pub mod iron;
pub mod lairs;
pub mod lakes;
pub mod mountains;
pub mod origin;
pub mod overview;
pub mod plan;
pub mod rivers;
pub mod rock;
pub mod soil;
pub mod species;
mod v1;
mod v2;
pub mod veins;

use glam::IVec2;
pub use origin::{Origin, WorldGen};

/// The column where new players start, in every new world.
pub const START: IVec2 = IVec2::ZERO;
