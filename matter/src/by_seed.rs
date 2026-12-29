//! What takes long to work out about a whole new world, remembered for as long as the program runs: a game is only ever in a
//! few worlds, but tests make many of the same.

use std::sync::{Arc, Mutex, OnceLock};

/// By seed, or by all else that it depends on. Whoever needs that of one world doesn't wait for that of another.
pub struct BySeed<T, K = u32> {
    known: Mutex<Vec<(K, Arc<OnceLock<T>>)>>,
    /// Of how many worlds it's kept. The oldest goes first.
    worlds: usize,
}

impl<T: Clone, K: PartialEq> BySeed<T, K> {
    pub const fn new(worlds: usize) -> Self {
        Self { known: Mutex::new(Vec::new()), worlds }
    }

    /// That of a world, which is only made the first time.
    pub fn get(&self, seed: K, make: impl FnOnce() -> T) -> T {
        let slot = {
            let mut known = self.known.lock().unwrap();
            let slot = known.iter().find(|k| k.0 == seed).map(|k| k.1.clone());
            slot.unwrap_or_else(|| {
                if known.len() >= self.worlds {
                    known.remove(0);
                }
                known.push((seed, Arc::default()));
                known[known.len() - 1].1.clone()
            })
        };
        slot.get_or_init(make).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_made_once_until_there_are_too_many() {
        let (known, mut made) = (BySeed::new(2), Vec::new());
        for seed in [1, 1, 2, 1, 3, 2, 1] {
            let mut make = || made.push(seed);
            known.get(seed, &mut make);
        }
        assert_eq!(made, [1, 2, 3, 1]);
    }
}
