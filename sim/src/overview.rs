//! Looking at the whole world at once, on a grid. With something quick, like `generate::glimpse`, that takes a moment, and
//! none of it is generated for it.

use crate::background;
use crate::torus::AROUND;
use glam::IVec2;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MOST_THREADS: usize = 8;

/// What `look` tells of the middle of each square, in rows from the north, each from the west. There are this many squares
/// along x and z. It's `None` if it was cancelled.
///
/// It starts threads that give way to others, so don't call it from one that does: see `background`.
pub fn overview<T: Send>(
    (width, height): (usize, usize),
    cancelled: &AtomicBool,
    look: impl Fn(IVec2) -> T + Sync,
) -> Option<Vec<T>> {
    // Some are left for what's on the screen. More would mostly wait for each other, to look up lakes.
    let threads = std::thread::available_parallelism().map_or(4, usize::from).saturating_sub(2).clamp(1, MOST_THREADS);
    let next = AtomicUsize::new(0);
    let work = || {
        let mut rows = Vec::new();
        loop {
            let row = next.fetch_add(1, Ordering::Relaxed);
            if row >= height || cancelled.load(Ordering::Relaxed) {
                return rows;
            }
            let z = middle(row, height);
            rows.push((row, (0..width).map(|column| look(IVec2::new(middle(column, width), z))).collect::<Vec<_>>()));
        }
    };
    let mut rows: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| background::spawn_in(scope, work)).collect();
        workers.into_iter().flat_map(|w| w.join().expect("looking at land doesn't panic")).collect()
    });
    rows.sort_unstable_by_key(|row| row.0);
    (rows.len() == height).then(|| rows.into_iter().flat_map(|row| row.1).collect())
}

/// The block in the middle of one of the squares, if there are this many around the world.
pub fn middle(i: usize, count: usize) -> i32 {
    ((i as f32 + 0.5) / count as f32 * AROUND as f32) as i32 - AROUND / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_from_the_north_west_to_the_south_east() {
        let all = overview((4, 2), &AtomicBool::new(false), |p| (p.x, p.y)).unwrap();
        let xs = [-12_000, -4_000, 4_000, 12_000];
        let expected: Vec<_> = [-8_000, 8_000].iter().flat_map(|z| xs.map(|x| (x, *z))).collect();
        assert_eq!(all, expected);
        assert!(overview((4, 2), &AtomicBool::new(true), |_| ()).is_none());
    }
}
