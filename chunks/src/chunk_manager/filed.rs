//! The chunks in the world's file, for `ChunkManager` and its threads, and for `Land` to say what those are like that aren't
//! in memory. Nobody else reads chunks from there.

use crate::chunk::ChunkPos;
use crate::hash::HashMap;
use crate::land::Survey;
use crate::shelf::Shelf;
use crate::torus::wrap_chunk;
use std::sync::{Arc, Mutex, OnceLock};

/// How many summaries are remembered. When there are more, it starts again.
const AFAR: usize = 2048;

#[derive(Default)]
pub(crate) struct Filed {
    /// None until the world is saved.
    shelf: OnceLock<Arc<Shelf>>,
    /// What some chunks are like that were asked for, or that there's none.
    afar: Mutex<HashMap<ChunkPos, Option<Arc<Survey>>>>,
}

impl Filed {
    pub(crate) fn shelf(&self) -> Option<&Arc<Shelf>> {
        self.shelf.get()
    }

    /// From now on, what isn't in memory is in this file.
    pub(super) fn keep_on(&self, shelf: Arc<Shelf>) {
        assert!(self.shelf.set(shelf).is_ok(), "a world is only in one file");
        self.afar.lock().unwrap().clear();
    }

    /// What a chunk is like from afar that isn't in memory, if there is one.
    pub(crate) fn survey(&self, pos: ChunkPos) -> Option<Arc<Survey>> {
        let (shelf, pos) = (self.shelf()?, wrap_chunk(pos));
        if let Some(known) = self.afar.lock().unwrap().get(&pos) {
            return known.clone();
        }
        // Meanwhile, others can look at the rest.
        let read = shelf.far(pos).unwrap_or_else(|error| panic!("{error}")).map(|surveyed| surveyed.survey);
        let mut afar = self.afar.lock().unwrap();
        if afar.len() >= AFAR {
            afar.clear();
        }
        afar.insert(pos, read.clone());
        read
    }

    /// These may have been read before they were changed.
    pub(crate) fn forget(&self, gone: &[ChunkPos]) {
        let mut afar = self.afar.lock().unwrap();
        gone.iter().for_each(|pos| drop(afar.remove(&wrap_chunk(*pos))));
    }
}
