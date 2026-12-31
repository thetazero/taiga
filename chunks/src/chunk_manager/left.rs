//! Memory is given back to the system after many chunks were let go of.

/// When this many were let go of in one go, as after someone went far away, their memory is given back to the system. Not when
/// someone walks on: others take it then, and those who hold on to memory may have to wait while it's given back.
const MANY_CHUNKS: usize = 20_000;
/// It's still the same go as long as at least this many are let go of in each tick.
const AT_ONCE: usize = 100;

/// How many chunks were let go of in one go.
#[derive(Default)]
pub(super) struct Left(usize);

impl Left {
    /// So many more were in this tick. Returns whether that was the end of a lot of them.
    pub fn add(&mut self, count: usize) -> bool {
        if count >= AT_ONCE {
            self.0 += count;
            return false;
        }
        std::mem::take(&mut self.0) >= MANY_CHUNKS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_given_back_after_many_chunks_go_at_once_but_not_for_walking() {
        let mut left = Left::default();
        assert!((0..100).all(|_| !left.add(256)));
        assert!(left.add(3) && !left.add(3));
        // At each border of a chunk, a row of them goes, and few in between.
        assert!((0..1000).all(|_| !left.add(256) && !left.add(4)));
        // All of them right now.
        assert!(!left.add(MANY_CHUNKS) && left.add(0));
    }
}
