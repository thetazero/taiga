//! Where the land of a world comes from: which world gen makes it, and its seed.

use crate::areas::Area;
use crate::caves::{Cave, Guess};
use crate::chunks::Trees;
use crate::depths::System;
use crate::generate::{Glimpse, Lie, Tree};
use crate::lairs::{Lair, Lairs};
use crate::overview::Progress;
use crate::rivers::{Deep, Places, Run, Spring};
use crate::{v1, v2};
use std::fmt::{Display, Formatter};
use std::rc::Rc;
use std::str::FromStr;
use std::sync::Arc;
use taiga_matter::Block;
use taiga_matter::chunk::{Chunk, ChunkPos};

/// Which world gen makes the land of a world. That's picked when the world is made, and stays.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum WorldGen {
    #[default]
    V1,
    V2,
}

impl WorldGen {
    pub const ALL: [Self; 2] = [Self::V1, Self::V2];

    /// As it's saved.
    pub fn name(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|worldgen| worldgen.name() == name)
    }

    /// The one after it, and after the last one the first.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

/// All that the land of a new world goes by. What's at a place is asked of this, never of a seed alone: another world gen may
/// have put something else there.
///
/// It's written like `7`, or like `v2-7` if it's not the usual world gen.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Origin {
    pub worldgen: WorldGen,
    pub seed: u32,
}

impl From<u32> for Origin {
    /// With the usual world gen.
    fn from(seed: u32) -> Self {
        Self { worldgen: WorldGen::default(), seed }
    }
}

impl Display for Origin {
    fn fmt(&self, f: &mut Formatter) -> std::fmt::Result {
        if self.worldgen != WorldGen::default() {
            write!(f, "{}-", self.worldgen.name())?;
        }
        write!(f, "{}", self.seed)
    }
}

impl FromStr for Origin {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let (worldgen, seed) = s.split_once('-').unwrap_or((WorldGen::default().name(), s));
        let worldgen = WorldGen::named(worldgen).ok_or(format!("there's no world gen {worldgen}"))?;
        Ok(Self { worldgen, seed: seed.parse().map_err(|_| format!("{seed} isn't a seed"))? })
    }
}

/// Each of these asks the function with its name in the module of the world gen.
macro_rules! asks {
    ($($(#[$about:meta])* $name:ident($($given:ident: $of:ty),*) -> $told:ty;)*) => {
        impl Origin {
            $($(#[$about])*
            pub fn $name(self, $($given: $of),*) -> $told {
                match self.worldgen {
                    WorldGen::V1 => v1::$name(self.seed, $($given),*),
                    WorldGen::V2 => v2::$name(self.seed, $($given),*),
                }
            })*
        }
    };
}

asks! {
    /// The y and the block of the top of the ground in a column.
    top(x: i32, z: i32) -> (i32, Block);
    ground(x: i32, z: i32) -> i32;
    rough_height(x: i32, z: i32) -> f32;
    level(x: i32, z: i32) -> i32;
    is_wet(x: i32, z: i32) -> bool;
    is_deep_lake(x: i32, z: i32, deep: i32) -> bool;
    under_bridge(x: i32, z: i32) -> Option<[i32; 2]>;
    glimpse(x: i32, z: i32) -> Glimpse;
    lie_for_plants(x: i32, z: i32) -> Lie;
    tree(cell_x: i32, cell_z: i32) -> Option<Tree>;
    plant(x: i32, z: i32, top: (Block, i32), slopes: bool) -> Option<Block>;
    berries(x: i32, z: i32, ground: Block) -> f32;
    clover(x: i32, z: i32, ground: Block) -> f32;
    sedge_share(x: i32, z: i32, ground: Block, on_shore: bool) -> f32;
    reed_share(x: i32, z: i32, ground: (Block, i32), above_water: i32) -> f32;
    shrub_share(x: i32, z: i32, ground: Block, slopes: bool) -> f32;
    grass_density(x: i32, z: i32) -> f32;
    flower_share(x: i32, z: i32) -> f32;
    flower(turn: u32, x: i32, z: i32) -> Option<Block>;
    caves(x: i32, z: i32, width: i32) -> Vec<Rc<Cave>>;
    depths(x: i32, z: i32, width: i32) -> Vec<Arc<System>>;
    area(x: i32, z: i32) -> Area;
    guess_cave(cell_x: i32, cell_z: i32) -> Option<Guess>;
    guess_depths(cell: (i32, i32), cave: &Guess) -> Option<(Vec<ChunkPos>, u32)>;
    pick_lairs() -> Vec<Lair>;
    geothermal(x: i32, z: i32) -> f32;
    runs_near(x: i32, z: i32, far: i32) -> Vec<Run>;
    places(x: i32, z: i32) -> Places;
    all_springs() -> Vec<Spring>;
    all_deep(progress: (&Progress, f32)) -> Option<Vec<Deep>>;
}

/// Make a chunk, as `chunks::generate`: the same goes for who may call it.
pub fn generate(from: Origin, pos: ChunkPos, trees: &Trees, lairs: &Lairs) -> Chunk {
    match from.worldgen {
        WorldGen::V1 => v1::generate(from.seed, pos, trees, lairs),
        WorldGen::V2 => v2::generate(from.seed, pos, trees, lairs),
    }
}

/// Grass and flowers grow on a chunk that was just made. Also only for who made it.
pub fn sow(from: Origin, pos: ChunkPos, chunk: &mut Chunk) {
    match from.worldgen {
        WorldGen::V1 => v1::sow(from.seed, pos, chunk),
        WorldGen::V2 => v2::sow(from.seed, pos, chunk),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_read_as_it_was_written() {
        for worldgen in WorldGen::ALL {
            let origin = Origin { worldgen, seed: 7 };
            assert_eq!(origin.to_string().parse(), Ok(origin));
            assert_eq!(WorldGen::named(worldgen.name()), Some(worldgen));
        }
        assert_eq!("7".parse(), Ok(Origin::from(7)));
        assert_eq!("v2-7".parse(), Ok(Origin { worldgen: WorldGen::V2, seed: 7 }));
        for wrong in ["", "v2", "v2-", "v0-7", "-7", "v2-v2-7"] {
            assert!(wrong.parse::<Origin>().is_err(), "{wrong}");
        }
    }
}
