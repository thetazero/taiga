//! Water: lakes and rivers flood whatever is open to them, up to their level, and never run out.
//! Big lakes are all level with each other, at `WATER_LEVEL`. Rivers and ponds are higher: they fill what's dug beside
//! them, unless it would run off.

use crate::chunk::{ChunkPos, HEIGHT};
use crate::generate::WATER_LEVEL;
use crate::hash::HashSet;
use crate::{Block, World};
use glam::IVec3;

/// Ways that water goes. Up too: it rises to its level at the far end of a tunnel.
/// How many blocks of space rivers and ponds fill at most. In any more, their water would run off.
const MOST_FILLED: usize = 600;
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
        let mut seen = HashSet::default();
        for start in cells {
            if start.y > WATER_LEVEL {
                self.fill_from_river(start);
                continue;
            }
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
                self.fill(space);
            }
        }
    }

    fn fill(&mut self, space: Vec<IVec3>) {
        for p in space {
            // Water goes through an open door or gate, and washes anything else away.
            if !self.at(p).is_some_and(|b| b.is_open_door() || b == Block::OpenGate) {
                self.set(p, Block::Water);
            }
        }
    }

    /// Fill the space that a cell above the lakes is part of, if it's beside water.
    fn fill_from_river(&mut self, start: IVec3) {
        let is_wet = |p: IVec3| self.at(p).is_some_and(Block::is_water);
        // The top of what it's beside.
        let top = |p: IVec3| (p.y..HEIGHT).take_while(|&y| is_wet(p.with_y(y))).last();
        if !self.at(start).is_some_and(Block::is_floodable) {
            return;
        }
        let Some(level) = WAYS.iter().filter_map(|&way| top(start + way)).max() else { return };
        let (mut seen, mut space, mut next) = (HashSet::default(), Vec::new(), vec![start]);
        while let Some(p) = next.pop() {
            let Some(block) = self.at(p) else { return };
            if p.y > level || !block.is_floodable() || !seen.insert(p) {
                continue;
            }
            space.push(p);
            // Over where the river is lower, it goes on down.
            let here = self.level(p.x, p.z);
            if space.len() > MOST_FILLED || (here > WATER_LEVEL && p.y > here) {
                return;
            }
            next.extend(WAYS.map(|way| p + way));
        }
        self.fill(space);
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
