//! Looking at the whole world at once, on a grid. With something quick, like `generate::glimpse`, that takes a moment, and
//! none of it is generated for it.

use crate::background;
use crate::ranks::Sorts;
use crate::torus::AROUND;
use glam::IVec2;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

const MOST_THREADS: usize = 8;

/// What `look` tells of the middle of each square, in rows from the north, each from the west. There are this many squares
/// along x and z. It's `None` if it was cancelled.
///
/// It shares the work, so mind where it's called from: see `share`.
pub fn overview<T: Send>(
    (width, height): (usize, usize),
    cancelled: &AtomicBool,
    look: impl Fn(IVec2) -> T + Sync,
) -> Option<Vec<T>> {
    Some(share(height, cancelled, row((width, height), look))?.into_iter().flatten().collect())
}

/// What `look` tells of the squares in a row.
fn row<T>((width, height): (usize, usize), look: impl Fn(IVec2) -> T) -> impl Fn(usize) -> Vec<T> {
    move |row| {
        let z = middle(row, height);
        (0..width).map(|column| look(IVec2::new(middle(column, width), z))).collect()
    }
}

/// How far something is that takes long, for whoever waits for it. They can also give up on it.
#[derive(Default)]
pub struct Progress {
    cancelled: AtomicBool,
    /// How much is done, of `WHOLE`.
    done: AtomicU32,
}

const WHOLE: f32 = 1e6;

impl Progress {
    /// How much is done, of 100. It's not all of it before it's over.
    pub fn percent(&self) -> u8 {
        (self.part() * 100.0).min(99.0) as u8
    }

    /// The same, 0 to 1.
    fn part(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / WHOLE
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// This much of it is done now, 0 to 1. It's `None` if it was cancelled.
    pub(crate) fn reach(&self, part: f32) -> Option<()> {
        self.done.fetch_max((part * WHOLE) as u32, Ordering::Relaxed);
        (!self.cancelled.load(Ordering::Relaxed)).then_some(())
    }

    /// `share` some of it. Once that's done, it has got to this part.
    pub(crate) fn share<T: Send>(&self, to: f32, count: usize, work: impl Fn(usize) -> T + Sync) -> Option<Vec<T>> {
        let (from, done) = (self.part(), AtomicUsize::new(0));
        let work = |i| {
            let found = work(i);
            let done = done.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = self.reach(from + (to - from) * done as f32 / count as f32);
            found
        };
        let found = share(count, &self.cancelled, work)?;
        self.reach(to)?;
        Some(found)
    }

    /// The same for an `overview`.
    pub(crate) fn overview<T: Send>(
        &self,
        to: f32,
        size: (usize, usize),
        look: impl Fn(IVec2) -> T + Sync,
    ) -> Option<Vec<T>> {
        Some(self.share(to, size.1, row(size, look))?.into_iter().flatten().collect())
    }
}

/// Do something for each number up to `count`, in several threads, and return what came of it, in order. It's `None` if it
/// was cancelled.
///
/// Those threads give way to others, so don't call it from one that does: see `background`.
pub(crate) fn share<T: Send>(count: usize, cancelled: &AtomicBool, work: impl Fn(usize) -> T + Sync) -> Option<Vec<T>> {
    // Some are left for what's on the screen. More would mostly wait for each other, to look up lakes.
    let threads =
        std::thread::available_parallelism().map_or(4, usize::from).saturating_sub(2).clamp(1, MOST_THREADS).min(count);
    let next = AtomicUsize::new(0);
    let some = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count || cancelled.load(Ordering::Relaxed) {
                return done;
            }
            done.push((i, work(i)));
        }
    };
    let mut done: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| background::spawn_in(scope, some)).collect();
        workers.into_iter().flat_map(|w| w.join().expect("looking at land doesn't panic")).collect()
    });
    done.sort_by_rank(|d| d.0);
    (done.len() == count).then(|| done.into_iter().map(|d| d.1).collect())
}

/// The block in the middle of one of the squares, if there are this many around the world.
pub fn middle(i: usize, count: usize) -> i32 {
    ((i as f32 + 0.5) / count as f32 * AROUND as f32) as i32 - AROUND / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_goes_from_part_to_part_until_its_cancelled() {
        let progress = Progress::default();
        let seen = progress.share(0.5, 4, |_| progress.percent()).unwrap();
        assert!(seen.iter().all(|percent| *percent < 50) && progress.percent() == 50);
        assert_eq!(progress.share(0.6, 0, |_| ()), Some(Vec::new()));
        assert_eq!(progress.percent(), 60);
        progress.reach(1.0).unwrap();
        assert_eq!(progress.percent(), 99);
        progress.cancel();
        assert!(progress.reach(1.0).is_none() && progress.share(1.0, 4, |_| ()).is_none());
    }

    #[test]
    fn it_goes_from_the_north_west_to_the_south_east() {
        let all = overview((4, 2), &AtomicBool::new(false), |p| (p.x, p.y)).unwrap();
        let xs = [-12_000, -4_000, 4_000, 12_000];
        let expected: Vec<_> = [-8_000, 8_000].iter().flat_map(|z| xs.map(|x| (x, *z))).collect();
        assert_eq!(all, expected);
        assert!(overview((4, 2), &AtomicBool::new(true), |_| ()).is_none());
    }
}
