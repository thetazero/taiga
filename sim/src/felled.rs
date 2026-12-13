//! How deep the notch is in a trunk that's being chopped.

use crate::chunk::SIZE;
use crate::hash::HashMap;
use crate::{ChunkPos, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// What chopping has cut out of a trunk.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Notch {
    /// The side it's on.
    pub side: IVec3,
    /// How far through it is, 0 to 1.
    pub progress: f32,
}

impl Notch {
    /// How many sizes it's drawn in.
    pub const SIZES: u8 = 8;

    /// From 1 up.
    pub fn size(self) -> u8 {
        ((self.progress * f32::from(Self::SIZES)).ceil() as u8).clamp(1, Self::SIZES)
    }
}

impl World {
    /// What's been cut out of a block of a tree.
    pub fn notch(&self, p: IVec3) -> Option<Notch> {
        self.notches.get(&p).copied()
    }

    /// All of those in a chunk and right around it.
    pub fn notches_around(&self, pos: ChunkPos) -> HashMap<IVec3, Notch> {
        let near = |v: i32, chunk: i32| (chunk * SIZE - 1..=(chunk + 1) * SIZE).contains(&v);
        self.notches.iter().filter(|(p, _)| near(p.x, pos.x) && near(p.z, pos.z)).map(|(p, n)| (*p, *n)).collect()
    }

    /// Cut into a tree from a side, unless it's already being cut from another.
    pub(crate) fn chop(&mut self, p: IVec3, side: IVec3, progress: f32) {
        let before = self.notch(p);
        let notch = Notch { side: before.map_or(side, |n| n.side), progress };
        self.notches.insert(p, notch);
        if before.map(Notch::size) != Some(notch.size()) {
            self.log_change(p, false);
        }
    }
}
