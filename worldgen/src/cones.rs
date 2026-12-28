//! Cones that hang among the needles of full-grown spruces, pines and larches: on which leaves, and how many.

use crate::generate::{Species, Tree};
use glam::IVec3;
use taiga_matter::Block;
use taiga_matter::noise::place_hash01;

/// How many of the leaves of a tree that bears cones can have some.
const SHARE: f32 = 0.04;

impl Species {
    pub fn bears_cones(self) -> bool {
        matches!(self, Species::Spruce | Species::Pine | Species::Larch | Species::GiantPine | Species::GiantLarch)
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
pub fn is_spot(seed: u32, p: IVec3) -> bool {
    place_hash01(seed ^ 0xC04E ^ (p.y as u32) << 16, p.x, p.z) < SHARE
}

impl Tree {
    /// Put all its blocks as they are in new land: with all the cones that there can be.
    pub fn put_with_cones(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
        let bears = self.species.bears_cones();
        self.put(seed, &mut |x, y, z, block| {
            let cones = block.with_cones().filter(|_| bears && is_spot(seed, IVec3::new(x, y, z)));
            put(x, y, z, cones.unwrap_or(block));
        });
    }
}
