//! How many times a second something happens, like ticks or frames.

use std::time::Duration;

/// Counts that.
#[derive(Clone, Copy, Default)]
pub struct Rate {
    /// Since when, and how many.
    since: Option<Duration>,
    count: u32,
    per_second: Option<u32>,
}

impl Rate {
    /// It happens now, which is this long since some start.
    pub fn count(&mut self, now: Duration) {
        let since = *self.since.get_or_insert(now);
        self.count += 1;
        let passed = now.saturating_sub(since).as_secs_f32();
        if passed >= 1.0 {
            // The first began it.
            self.per_second = Some(((self.count - 1) as f32 / passed).round() as u32);
            (self.since, self.count) = (Some(now), 1);
        }
    }

    /// How many there were in the last second. None until there was one.
    pub fn per_second(&self) -> Option<u32> {
        self.per_second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_counted_each_second() {
        let mut rate = Rate::default();
        let mut now = Duration::ZERO;
        let mut every = |ms, times| {
            for _ in 0..times {
                rate.count(now);
                now += Duration::from_millis(ms);
            }
            rate.per_second()
        };
        assert_eq!(every(16, 60), None);
        assert!(matches!(every(16, 65), Some(62..=63)));
        assert_eq!(every(50, 60), Some(20));
    }
}
