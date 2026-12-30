//! Chunks catch up in the time that's left in a tick, so that a server that's busy has new land a bit later, rather than fewer
//! ticks. Only a server that runs goes by the clock: otherwise, as in tests, the same always happens in the same tick.

use std::time::{Duration, Instant};

/// How much time chunks get per tick, on average, when nothing is left of it: they never stop. A chunk takes 3 to 4 ms, so
/// that's enough for land to be there before someone who runs is, and for who joins not to wait for minutes.
const LEAST: Duration = Duration::from_millis(2);
/// The usual is an average, in which the last one counts for one in so many.
const LAST_COUNTS: u32 = 8;
/// Whatever takes longer counts as this, about a tick: if the machine stalls once, chunks don't wait for seconds after it.
const MOST: Duration = Duration::from_millis(16);

#[derive(Default)]
pub(crate) struct Pace {
    /// When the next tick is due, if it goes by the clock.
    due: Option<Instant>,
    /// Since when the rest of this tick goes on, after chunks caught up.
    since: Option<Instant>,
    /// How long that rest usually takes.
    rest: Duration,
    /// How long a chunk usually takes.
    chunk: Duration,
    /// How much of what the last chunk took is yet to be made up for by `LEAST`.
    owed: Duration,
}

impl Pace {
    /// A tick may begin, and this is when the one after it is due.
    pub fn begin(&mut self, due: Instant) {
        self.due = Some(due);
    }

    /// The tick is over.
    pub fn end(&mut self) {
        self.owed = self.owed.saturating_sub(LEAST);
        if let Some(since) = self.since.take() {
            self.rest = usual(self.rest, since.elapsed());
        }
    }

    /// Whether another chunk may catch up now.
    pub fn has_time(&self) -> bool {
        self.due.is_none_or(|due| self.fits(due.saturating_duration_since(Instant::now())))
    }

    /// Whether another may with so much left until the next tick is due.
    fn fits(&self, left: Duration) -> bool {
        left >= self.rest + self.chunk || self.owed.is_zero()
    }

    /// One caught up, which took so long.
    pub fn add(&mut self, took: Duration) {
        self.chunk = usual(self.chunk, took);
        self.owed = took.min(MOST);
    }

    /// That's all for this tick.
    pub fn go_on(&mut self) {
        self.since = Some(Instant::now());
    }
}

fn usual(before: Duration, last: Duration) -> Duration {
    (before * (LAST_COUNTS - 1) + last.min(MOST)) / LAST_COUNTS
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Chunks took 4 ms lately, and the rest of a tick takes 6.
    fn busy() -> Pace {
        Pace { rest: ms(6), chunk: ms(4), owed: ms(4), ..Pace::default() }
    }

    #[test]
    fn a_chunk_catches_up_only_if_the_rest_of_the_tick_still_fits() {
        assert!(busy().fits(ms(10)));
        assert!(!busy().fits(ms(9)));
    }

    #[test]
    fn with_no_time_left_chunks_get_the_least_on_average() {
        let (mut pace, mut count) = (Pace { owed: Duration::ZERO, ..busy() }, 0);
        for _ in 0..400 {
            while pace.fits(Duration::ZERO) {
                pace.add(ms(4));
                count += 1;
            }
            pace.end();
        }
        assert_eq!(LEAST * 400, ms(4) * count);
    }

    #[test]
    fn after_a_stall_chunks_go_on_as_soon_as_there_is_time() {
        let mut pace = busy();
        pace.add(ms(500));
        assert!(!pace.fits(ms(10)) && pace.fits(ms(12)));
        // Nor do they wait for long without any.
        (0..MOST.div_duration_f32(LEAST) as u32).for_each(|_| pace.end());
        assert!(pace.fits(Duration::ZERO));
    }

    #[test]
    fn without_a_clock_there_is_always_time() {
        assert!(busy().has_time());
    }
}
