//! What things are, with no world around them: blocks and items, what shape they have, how they pile up and spoil, and where
//! places are on a world that wraps around.
//!
//! What can be answered from a thing itself, what's next to it and a few numbers that are passed in, is here. What has to be
//! looked up in the world is in `taiga-sim`: also animals, players, saves and the network. Time and weather are in
//! `taiga-climate`.

pub mod about;
pub mod antlers;
pub mod beds;
pub mod bees;
pub mod block;
pub mod bodies;
pub mod by_seed;
pub mod chairs;
pub mod charcoal;
pub mod chunk;
pub mod cones;
pub mod crops;
pub mod dark;
pub mod digging;
pub mod driving;
pub mod embers;
pub mod engines;
pub mod facing;
pub mod feeding;
pub mod flowers;
pub mod fodder;
pub mod food;
pub mod forge_doors;
pub mod grass;
pub mod ground;
pub mod hash;
pub mod heading;
pub mod ice;
pub mod ingots;
pub mod item;
pub mod ladders;
pub mod latitude;
pub mod lava;
pub mod loot;
pub mod meat;
pub mod metal;
pub mod milk;
pub mod mowing;
pub mod nests;
pub mod noise;
pub mod noodles;
pub mod passing;
pub mod places;
pub mod placing;
pub mod point;
pub mod pots;
pub mod rails;
pub mod ranks;
pub mod rays;
pub mod reach;
pub mod reeds;
pub mod saplings;
pub mod shade;
pub mod shape;
pub mod shields;
pub mod signs;
pub mod small;
pub mod spun;
pub mod stack;
pub mod swimming;
pub mod tables;
pub mod teeth;
pub mod torches;
pub mod torus;
pub mod trapdoors;
pub mod turning;
pub mod twigs;
pub mod water;
pub mod weight;
pub mod wood;

pub use about::Keeps;
pub use block::Block;
pub use chunk::{Chunk, ChunkPos};
pub use crops::{Berry, Bush, Sown};
pub use item::{
    CANDLE, CLOTHES, FUR_CLOTHES, Group, Item, LINEN_CLOTHES, LIT_CANDLE, LIT_TALLOW_CANDLE, LIT_TORCH, Need, RECIPES,
    Recipe, TALLOW_CANDLE, TORCH, WOOL_CLOTHES,
};
pub use meat::{Cure, Meat, Piece};
pub use metal::{Metal, Tool};
pub use milk::Vessel;
pub use nests::EggOf;
pub use noodles::Noodles;
pub use point::{Flat, Point};
pub use stack::{Bait, Stack};

use glam::IVec3;

/// The y of the highest water block of big lakes. Rivers and ponds are higher.
pub const WATER_LEVEL: i32 = 48;
/// Length of a day, in seconds.
pub const DAY: f64 = 16.0 * 60.0;
/// How long before a fire's fuel runs out it starts to fade, and how long its coals last after that, in seconds.
pub const FADES: f32 = 30.0;
pub const COALS: f32 = 60.0;
/// The heat that a burning campfire gets from its wood, per second. How that makes it hot is in `embers.rs`.
pub const FIRE_HEAT: f32 = 700.0;
/// The four cells beside one.
pub const FLAT_SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
/// The same, and those over and under it.
pub const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];
