//! Going through the cells of a flat piece of land. As a type of its own it's compiled once, unlike a `flat_map` over a `map`,
//! which is another type wherever it's written, with all that iterators can do.

use std::ops::{Range, RangeInclusive};

/// From where up to where, without that.
#[derive(Clone, Copy, Debug)]
pub struct Span(i32, i32);

impl From<Range<i32>> for Span {
    fn from(range: Range<i32>) -> Self {
        Self(range.start, range.end)
    }
}

impl From<RangeInclusive<i32>> for Span {
    fn from(range: RangeInclusive<i32>) -> Self {
        Self(*range.start(), range.end() + 1)
    }
}

/// See `grid`.
#[derive(Clone, Debug)]
pub struct Grid {
    x: i32,
    z: i32,
    xs: Span,
    zs: Span,
}

/// All pairs of these numbers: for each of the first, all of the second.
pub fn grid(xs: impl Into<Span>, zs: impl Into<Span>) -> Grid {
    let (mut xs, zs) = (xs.into(), zs.into());
    if zs.0 >= zs.1 {
        xs.1 = xs.0;
    }
    Grid { x: xs.0, z: zs.0, xs, zs }
}

impl Iterator for Grid {
    type Item = (i32, i32);

    fn next(&mut self) -> Option<(i32, i32)> {
        if self.x >= self.xs.1 {
            return None;
        }
        let here = (self.x, self.z);
        self.z += 1;
        if self.z >= self.zs.1 {
            (self.x, self.z) = (self.x + 1, self.zs.0);
        }
        Some(here)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let rows = (self.xs.1 - self.x).max(0) as usize;
        let left = rows * (self.zs.1 - self.zs.0).max(0) as usize - (self.z - self.zs.0) as usize;
        (left, Some(left))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_through_the_same_as_two_loops() {
        for (a, b, c, d) in [(0, 3, 0, 2), (-2, 1, -3, -1), (0, 0, 0, 4), (0, 4, 2, 2), (3, 1, 0, 2), (0, 2, 3, 1)] {
            let loops: Vec<_> = (a..b).flat_map(|x| (c..d).map(move |z| (x, z))).collect();
            assert_eq!(grid(a..b, c..d).collect::<Vec<_>>(), loops);
            let loops: Vec<_> = (a..=b).flat_map(|x| (c..=d).map(move |z| (x, z))).collect();
            assert_eq!(grid(a..=b, c..=d).collect::<Vec<_>>(), loops);
        }
    }

    #[test]
    fn it_knows_how_many_are_left() {
        let mut cells = grid(-1..=1, 0..4);
        for left in (0..=12).rev() {
            assert_eq!(cells.size_hint(), (left, Some(left)));
            assert_eq!(cells.next().is_some(), left > 0);
        }
    }
}
