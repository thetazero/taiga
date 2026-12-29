//! The currents that a world has, by chunk: see `taiga_chunks::currents`.

pub(crate) use taiga_chunks::currents::*;

use crate::{ChunkPos, World};

impl World {
    /// What goes over the borders of a chunk that was just generated: by those in memory, as they have it now. For the others
    /// that there are, that's done already: see `goes_on`.
    pub(crate) fn add_borders(&mut self, pos: ChunkPos, mut planned: Borders) {
        for (side, border) in planned.iter_mut().enumerate() {
            if let Some(known) = self.borders.get(&beside(pos, side)) {
                *border = goes_on(side, known);
            }
        }
        self.borders.or_insert(pos, planned);
    }

    /// Note what goes over a border now, for the chunks on both sides of it.
    pub(crate) fn note_border(&mut self, pos: ChunkPos, side: usize, crossings: Vec<Crossing>) {
        let other = beside(pos, side);
        for (pos, side, crossings) in [(other, opposite(side), turned(&crossings)), (pos, side, crossings)] {
            if self.borders.get(&pos).is_some_and(|b| !is_about(&b[side], &crossings)) {
                self.borders.or_default(pos)[side] = crossings;
            }
        }
    }
}
