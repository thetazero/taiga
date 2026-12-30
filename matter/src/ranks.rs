//! Sorting by numbers. The standard library's sorts are compiled anew for every type and every closure, which takes long, so
//! here there's only one, that sorts numbers.

use std::cmp::Reverse;

/// The numbers that something is sorted by: the first counts most.
type Ranks = [i64; 4];

/// What can be put in order as a number.
pub trait Rank {
    fn rank(self) -> i64;
}

macro_rules! ranks {
    ($($number:ty),*) => {
        $(impl Rank for $number {
            fn rank(self) -> i64 {
                self.into()
            }
        })*
    };
}
ranks!(bool, u8, i8, u16, i16, u32, i32, i64);

impl Rank for u64 {
    fn rank(self) -> i64 {
        (self ^ (1 << 63)) as i64
    }
}

impl Rank for usize {
    fn rank(self) -> i64 {
        (self as u64).rank()
    }
}

/// The same order as `total_cmp`.
impl Rank for f32 {
    fn rank(self) -> i64 {
        let bits = self.to_bits() as i32;
        i64::from(bits ^ ((bits >> 31) as u32 >> 1) as i32)
    }
}

impl<A: Rank> Rank for Reverse<A> {
    fn rank(self) -> i64 {
        !self.0.rank()
    }
}

/// One number, or a few of them.
pub trait Key {
    fn ranks(self) -> Ranks;
}

impl<A: Rank> Key for A {
    fn ranks(self) -> Ranks {
        [self.rank(), 0, 0, 0]
    }
}

impl<A: Rank, B: Rank> Key for (A, B) {
    fn ranks(self) -> Ranks {
        [self.0.rank(), self.1.rank(), 0, 0]
    }
}

impl<A: Rank, B: Rank, C: Rank> Key for (A, B, C) {
    fn ranks(self) -> Ranks {
        [self.0.rank(), self.1.rank(), self.2.rank(), 0]
    }
}

impl<A: Rank> Key for [A; 3] {
    fn ranks(self) -> Ranks {
        let [a, b, c] = self;
        (a, b, c).ranks()
    }
}

impl<A: Rank, B: Rank, C: Rank, D: Rank> Key for (A, B, C, D) {
    fn ranks(self) -> Ranks {
        [self.0.rank(), self.1.rank(), self.2.rank(), self.3.rank()]
    }
}

pub trait Sorts<T> {
    /// Sort by a number of each, or a few of them. Those with the same stay in order. It's only asked for once for each.
    fn sort_by_rank<K: Key>(&mut self, key: impl FnMut(&T) -> K);
}

impl<T> Sorts<T> for [T] {
    fn sort_by_rank<K: Key>(&mut self, mut key: impl FnMut(&T) -> K) {
        let mut ranks = Vec::with_capacity(self.len());
        for one in self.iter() {
            ranks.push((key(one).ranks(), ranks.len()));
        }
        order(&mut ranks, &mut |a, b| self.swap(a, b));
    }
}

/// Sort these, and swap what they're of the same way. Each comes with where it is.
fn order(ranks: &mut [(Ranks, usize)], swap: &mut dyn FnMut(usize, usize)) {
    if ranks.is_sorted() {
        return;
    }
    ranks.sort_unstable();
    for start in 0..ranks.len() {
        let mut to = start;
        // Each belongs where another one is, until that's the first again.
        loop {
            let from = std::mem::replace(&mut ranks[to].1, to);
            if from == start {
                break;
            }
            swap(to, from);
            to = from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_sorts_as_the_standard_library_does() {
        let hash = |i: u64| i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
        for count in [0, 1, 2, 3, 10, 200] {
            let all: Vec<(i32, f32, u64)> =
                (0..count).map(|i| ((hash(i) % 7) as i32 - 3, hash(i + 999) as f32 - 8e6, i)).collect();
            let (mut ours, mut theirs) = (all.clone(), all.clone());
            ours.sort_by_rank(|a| a.0);
            theirs.sort_by_key(|a| a.0);
            assert_eq!(ours, theirs);
            ours.sort_by_rank(|a| (Reverse(a.0), a.1));
            theirs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
            assert_eq!(ours, theirs);
        }
    }

    #[test]
    fn numbers_keep_their_order() {
        let floats = [f32::NEG_INFINITY, -2.5, -0.0, 0.0, 1e-9, 3.0, f32::INFINITY, f32::NAN];
        assert!(floats.map(Rank::rank).is_sorted_by(|a, b| a < b));
        assert!([0, 1, u64::MAX / 2, u64::MAX / 2 + 1, u64::MAX].map(Rank::rank).is_sorted_by(|a, b| a < b));
        assert!([i64::MAX, 1, 0, -1, i64::MIN].map(|n| Reverse(n).rank()).is_sorted_by(|a, b| a < b));
    }
}
