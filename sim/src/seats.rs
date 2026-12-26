//! How many players a server takes at once. Whoever's let in has a seat until they're gone.

use crate::players::PlayerId;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// All copies are of the same ones.
#[derive(Clone)]
pub(crate) struct Seats {
    /// Without a limit, there's always another.
    limit: Option<NonZeroUsize>,
    /// Who has one. Someone who comes back before it's known that they were gone is here twice, and counts once.
    taken: Arc<Mutex<Vec<PlayerId>>>,
}

/// Someone's, until it's dropped.
pub(crate) struct Seat {
    of: Seats,
    player: PlayerId,
}

impl Seats {
    pub fn new(limit: Option<NonZeroUsize>) -> Self {
        Self { limit, taken: Arc::default() }
    }

    /// A seat for this player, or why there's none. Of those who want the last one at once, only one gets it.
    pub fn take(&self, player: PlayerId) -> Result<Seat, String> {
        let mut taken = self.taken();
        if let Some(limit) = self.limit
            && !taken.contains(&player)
        {
            let count = (0..taken.len()).filter(|&i| !taken[..i].contains(&taken[i])).count();
            if count >= limit.get() {
                return Err(format!("it's full ({count} of {limit} players). Try again later"));
            }
        }
        taken.push(player);
        Ok(Seat { of: self.clone(), player })
    }

    fn taken(&self) -> MutexGuard<'_, Vec<PlayerId>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut taken = self.of.taken();
        if let Some(i) = taken.iter().position(|player| *player == self.player) {
            taken.swap_remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_server_has_no_seat_until_someone_leaves() {
        let seats = Seats::new(NonZeroUsize::new(2));
        let [a, b, c] = [1, 2, 3].map(PlayerId);
        let first = seats.take(a).unwrap();
        let _second = seats.take(b).unwrap();
        assert_eq!(seats.take(c).err().unwrap(), "it's full (2 of 2 players). Try again later");
        // Someone who's in it already can come back, and that takes no other seat.
        let again = seats.take(a).unwrap();
        drop(first);
        assert!(seats.take(c).is_err());
        drop(again);
        assert!(seats.take(c).is_ok());
    }

    #[test]
    fn without_a_limit_there_is_always_a_seat() {
        let seats = Seats::new(None);
        let all: Vec<_> = (1..=100).map(|n| seats.take(PlayerId(n))).collect();
        assert!(all.iter().all(Result::is_ok));
    }
}
