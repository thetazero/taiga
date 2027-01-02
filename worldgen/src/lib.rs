//! What was at a place before anyone touched it, from the seed alone: terrain, rivers, lakes, mountains, caves, ores, and the
//! trees and plants on it.
//!
//! It never knows what has changed since. That's kept in `taiga-chunks`, which makes each chunk once, from what's here. No other crate may
//! depend on this one.

pub mod areas;
pub mod background;
mod blocks;
pub mod boulders;
pub mod caves;
pub mod chunks;
pub mod coal;
pub mod cones;
pub mod copper;
pub mod craters;
pub mod depths;
pub mod dungeons;
pub mod flowers;
pub mod forges;
pub mod generate;
pub mod geothermal;
pub mod giants;
pub mod grass;
pub mod iron;
pub mod lairs;
pub mod lakes;
pub mod mines;
pub mod mountains;
pub mod overview;
pub mod plan;
pub mod rivers;
pub mod rock;
pub mod soil;
pub mod species;
pub mod veins;
pub mod volcanoes;

use glam::IVec2;

/// The column where new players start, in every new world.
pub const START: IVec2 = IVec2::ZERO;
