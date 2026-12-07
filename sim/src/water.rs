//! Water: lakes and rivers flood whatever is open to them, up to their level, and never run out.
//! They're all level with each other, at `WATER_LEVEL`.

use crate::chunk::ChunkPos;
use crate::generate::WATER_LEVEL;
use crate::{Block, World};
use glam::IVec3;
use std::collections::HashSet;

/// Ways that water goes. Up too: it rises to its level at the far end of a tunnel.
const WAYS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

impl Block {
    /// Whether it's dry, but water could get in.
    pub(crate) fn is_floodable(self) -> bool {
        !self.is_water() && !self.is_solid()
    }
}

impl World {
    /// Flood the spaces that these cells are part of, if they're open to water.
    pub(crate) fn flood(&mut self, cells: impl IntoIterator<Item = IVec3>) {
        let mut seen = HashSet::new();
        for start in cells {
            let mut space = Vec::new();
            let mut wet = false;
            let mut next = vec![start];
            while let Some(p) = next.pop() {
                if p.y > WATER_LEVEL || !self.at(p).is_some_and(Block::is_floodable) || !seen.insert(p) {
                    continue;
                }
                space.push(p);
                for p in WAYS.map(|way| p + way) {
                    wet |= self.at(p).is_some_and(Block::is_water);
                    next.push(p);
                }
            }
            if wet {
                for p in space {
                    // Water goes through an open door or gate, and washes anything else away.
                    if !self.at(p).is_some_and(|b| b.is_open_door() || b == Block::OpenGate) {
                        self.set(p, Block::Water);
                    }
                }
            }
        }
    }

    /// Let water go on into, and out of, chunks that were just loaded.
    pub(crate) fn flood_loaded(&mut self, loaded: &[ChunkPos]) {
        let chunks: HashSet<_> = loaded
            .iter()
            .flat_map(|pos| {
                [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, z)| ChunkPos::new(pos.x + x, pos.z + z))
            })
            .collect();
        // Nothing below the water is generated dry, so only what has changed can be.
        let changes = chunks.iter().filter_map(|pos| self.changes.get(pos)).flatten();
        let dry: Vec<_> =
            changes.filter(|(p, block)| p.y <= WATER_LEVEL && block.is_floodable()).map(|(p, _)| *p).collect();
        self.flood(dry);
    }
}
