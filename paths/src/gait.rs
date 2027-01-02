//! What a body can do on its way.

use glam::IVec3;
use taiga_chunks::chunk_manager::ChunkManager;
use taiga_matter::digging::Claws;
use taiga_matter::{Block, Point};

/// What a body can get over, and through.
#[derive(Default)]
pub struct Gait {
    /// How high it is, and how high it jumps, also out of water, in blocks.
    pub tall: f32,
    pub leaps: f32,
    pub leaps_out: f32,
    /// The same out of shallow water, also from where it would swim if that were full.
    pub leaps_from_shallows: f32,
    /// How much worse than land it finds water, in tenths of blocks, if it goes in at all.
    pub wet: Option<u32>,
    /// How fast water can run for it to go in, in blocks per second, if that matters.
    pub stems: Option<f32>,
    /// Whether it gets through animal flaps.
    pub fits_flaps: bool,
    /// Whether it gets at what it wants also where it couldn't stand, like food in a crate.
    pub reaches_in: bool,
    /// Whether it lives under water, and whether it's a bird in the air.
    pub swims: bool,
    pub flies: bool,
    /// What it digs with, if it does.
    pub claws: Option<Claws>,
    /// Whether it brings down what it wants, or digs up to it.
    pub digs_up: bool,
    /// What it doesn't go near, and how far it stays from that.
    pub shuns: Vec<(Point, f32)>,
    /// What it doesn't run into while it flees.
    pub flees: Option<(Point, f32)>,
}

impl Gait {
    /// The same, but it doesn't run into what it flees from.
    pub fn fleeing(self, from: Point, pos: Point) -> Self {
        Self { flees: Some((from, from.distance(pos))), ..self }
    }
}

/// Seconds to get all that's in a cell out of the way, if these claws can.
pub fn clearing_time(chunks: &ChunkManager, p: IVec3, claws: &Claws) -> Option<f32> {
    let (block, snow) = (chunks.at(p)?, chunks.snow_at(p));
    let snow = snow.map(|(layers, _)| Some(f32::from(layers) * claws.time(Block::Snow1)?));
    match snow {
        Some(time) if block.lying_snow().is_some() || !block.is_solid() => time,
        Some(time) => Some(time? + claws.time(block)?),
        None => claws.time(block),
    }
}
