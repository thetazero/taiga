//! Every place in a square or a box, one after the other.
//!
//! It's the same type for all of them, so that there's less to compile than with a `flat_map` over ranges in each place.

use std::ops::{Range, RangeInclusive};

/// From the first up to the last, which is one before the first if there's none.
pub trait Span {
    fn ends(self) -> (i32, i32);
}

impl Span for Range<i32> {
    fn ends(self) -> (i32, i32) {
        (self.start, self.end - 1)
    }
}

impl Span for RangeInclusive<i32> {
    fn ends(self) -> (i32, i32) {
        self.into_inner()
    }
}

/// All pairs, those with the lowest of the first ones first.
pub fn grid(a: impl Span, b: impl Span) -> Grid {
    Grid(cells(0..=0, a, b))
}

/// The same with three.
pub fn cells(a: impl Span, b: impl Span, c: impl Span) -> Cells {
    let [a, b, c] = [a.ends(), b.ends(), c.ends()];
    let is_empty = [a, b, c].iter().any(|(first, last)| first > last);
    Cells { next: (!is_empty).then_some((a.0, b.0, c.0)), a, b, c }
}

#[derive(Clone, Debug)]
pub struct Grid(Cells);

impl Iterator for Grid {
    type Item = (i32, i32);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(_, a, b)| (a, b))
    }
}

#[derive(Clone, Debug)]
pub struct Cells {
    next: Option<(i32, i32, i32)>,
    a: (i32, i32),
    b: (i32, i32),
    c: (i32, i32),
}

impl Iterator for Cells {
    type Item = (i32, i32, i32);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let now = self.next?;
        let (a, b, c) = now;
        self.next = if c < self.c.1 {
            Some((a, b, c + 1))
        } else if b < self.b.1 {
            Some((a, b + 1, self.c.0))
        } else if a < self.a.1 {
            Some((a + 1, self.b.0, self.c.0))
        } else {
            None
        };
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_over_the_same_in_the_same_order_as_ranges_in_each_other() {
        let nested = (-2..=1).flat_map(|a| (3..5).flat_map(move |b| (-1..=1).map(move |c| (a, b, c))));
        assert!(cells(-2..=1, 3..5, -1..=1).eq(nested));
        let nested = (-2..=1).flat_map(|a| (3..5).map(move |b| (a, b)));
        assert!(grid(-2..=1, 3..5).eq(nested));
    }

    #[test]
    fn there_is_nothing_in_it_if_any_side_has_nothing() {
        assert_eq!(grid(0..0, 0..5).count() + grid(0..5, 0..0).count() + cells(0..5, 0..5, 1..=0).count(), 0);
        assert_eq!(grid(3..=3, 3..=3).count(), 1);
    }
}
