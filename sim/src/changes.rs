//! What changed, for those who catch up with it now and then. Neither of these grows for as long as a world runs.

use crate::chunk::ChunkPos;
use crate::hash::HashMap;
use crate::torus::wrap_chunk;
use crate::world::Change;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};

/// Every change to a loaded block, oldest first, until all who read it have seen it: see `trim`.
#[derive(Default)]
pub(crate) struct Log {
    changes: Vec<Change>,
    /// How much of `changes` each reader has seen. Those that are gone are dropped in `trim`.
    readers: Mutex<Vec<Weak<AtomicUsize>>>,
}

/// Someone who reads a `Log`. They're told what changes from when they first ask. Nothing is kept for them before that, or
/// once this is dropped.
#[derive(Default)]
pub struct LogReader(Option<Arc<AtomicUsize>>);

impl Log {
    /// All that's still kept.
    pub fn all(&self) -> &[Change] {
        &self.changes
    }

    pub fn push(&mut self, change: Change) {
        self.changes.push(change);
    }

    /// Take back what was added since there was this much, before anyone saw that.
    pub fn take_back(&mut self, from: usize) -> Vec<Change> {
        self.changes.split_off(from)
    }

    /// What's new since they last asked. Nothing if they read another log until now.
    pub fn read(&self, reader: &mut LogReader) -> &[Change] {
        let end = self.changes.len();
        let mut readers = self.readers.lock().unwrap();
        if let Some(seen) = &reader.0
            && readers.iter().any(|r| r.as_ptr() == Arc::as_ptr(seen))
        {
            return &self.changes[seen.swap(end, Relaxed)..];
        }
        let seen = Arc::new(AtomicUsize::new(end));
        readers.push(Arc::downgrade(&seen));
        reader.0 = Some(seen);
        &[]
    }

    /// Forget what everyone has seen.
    pub fn trim(&mut self) {
        let readers = self.readers.get_mut().unwrap();
        readers.retain(|r| r.strong_count() > 0);
        let there: Vec<_> = readers.iter().filter_map(Weak::upgrade).collect();
        let seen = there.iter().map(|r| r.load(Relaxed)).min().unwrap_or(self.changes.len());
        self.changes.drain(..seen);
        for reader in there {
            reader.fetch_sub(seen, Relaxed);
        }
    }
}

/// Chunks that no longer look like they did from afar, the one that changed last at the end. Each is in it once, so there
/// are never more than have changed. All of them are kept, as whoever joins later has to be told of them.
#[derive(Default)]
pub(crate) struct Edits {
    /// By the number of its last change, where it was said to be.
    chunks: BTreeMap<u64, ChunkPos>,
    /// Those numbers, by where chunks are in the middle of the world.
    numbers: HashMap<ChunkPos, u64>,
    last: u64,
}

impl Edits {
    pub fn push(&mut self, pos: ChunkPos) {
        self.last += 1;
        if let Some(before) = self.numbers.insert(wrap_chunk(pos), self.last) {
            self.chunks.remove(&before);
        }
        self.chunks.insert(self.last, pos);
    }

    /// Those that changed after the change with this number, but no more than `most`. The number becomes that of the last of
    /// them. It's 0 for who knows of none.
    pub fn since(&self, known: &mut u64, most: usize) -> Vec<ChunkPos> {
        let new = self.chunks.range((Excluded(*known), Unbounded)).take(most);
        new.map(|(&number, &pos)| {
            *known = number;
            pos
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::SIZE;
    use crate::torus::AROUND;
    use glam::IVec3;

    fn change(x: i32) -> Change {
        Change { at: IVec3::new(x, 0, 0), relit: false }
    }

    fn read(log: &Log, reader: &mut LogReader) -> Vec<i32> {
        log.read(reader).iter().map(|change| change.at.x).collect()
    }

    #[test]
    fn a_log_keeps_what_someone_has_not_seen() {
        let (mut log, mut quick, mut slow) = (Log::default(), LogReader::default(), LogReader::default());
        log.push(change(0));
        assert!(read(&log, &mut quick).is_empty() && read(&log, &mut slow).is_empty());
        log.push(change(1));
        assert_eq!(read(&log, &mut quick), [1]);
        log.trim();
        assert_eq!(log.all().len(), 1, "one of them hasn't seen it");
        log.push(change(2));
        assert_eq!((read(&log, &mut quick), read(&log, &mut slow)), (vec![2], vec![1, 2]));
        log.trim();
        assert!(log.all().is_empty());

        log.push(change(3));
        assert_eq!(read(&log, &mut quick), [3]);
        // Who's gone isn't waited for.
        drop(slow);
        log.trim();
        assert!(log.all().is_empty());
    }

    #[test]
    fn nothing_is_logged_for_long_if_nobody_reads_it() {
        let mut log = Log::default();
        log.push(change(1));
        log.trim();
        assert!(log.all().is_empty());
    }

    #[test]
    fn a_reader_can_go_on_to_another_world() {
        let (mut old, mut new, mut reader) = (Log::default(), Log::default(), LogReader::default());
        read(&old, &mut reader);
        (0..5).for_each(|x| old.push(change(x)));
        read(&old, &mut reader);
        new.push(change(6));
        assert!(read(&new, &mut reader).is_empty());
        new.push(change(7));
        assert_eq!(read(&new, &mut reader), [7]);
        old.trim();
        assert!(old.all().is_empty());
    }

    #[test]
    fn a_chunk_that_changed_many_times_is_told_of_once() {
        let (a, b) = (ChunkPos::new(1, 2), ChunkPos::new(3, 4));
        let (mut edits, mut known) = (Edits::default(), 0);
        (0..500).for_each(|_| edits.push(a));
        edits.push(b);
        assert_eq!(edits.since(&mut 0, usize::MAX), [a, b]);
        // A few at a time.
        assert_eq!(edits.since(&mut known, 1), [a]);
        assert_eq!(edits.since(&mut known, 1), [b]);
        assert!(edits.since(&mut known, 1).is_empty());
        // It's news again to who knew it, also if it's said to be a lap around the world.
        let around = ChunkPos::new(a.x + AROUND / SIZE, a.z);
        edits.push(around);
        assert_eq!(edits.since(&mut known, usize::MAX), [around]);
        assert_eq!(edits.since(&mut 0, usize::MAX), [b, around]);
    }
}
