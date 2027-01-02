//! What changed in the world, for those who catch up with it now and then.

use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};

/// Somewhere that a block was changed.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub at: IVec3,
    /// Whether that also changes the light around it.
    pub relit: bool,
}

/// Every change to a loaded block, oldest first, until all who read it have seen it: see `trim`.
#[derive(Default)]
pub struct Log {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
