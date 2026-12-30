//! How things are turned into few bytes, for what goes over the network: as how they differ from what the other side was told
//! last, which both keep. Whatever is read may be broken, so then there's `None`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::array::from_fn;

/// Arrays of any length.
pub mod array {
    use super::*;
    use serde::de::Error;

    pub fn serialize<T: Serialize, S: Serializer, const N: usize>(all: &[T; N], to: S) -> Result<S::Ok, S::Error> {
        all[..].serialize(to)
    }

    pub fn deserialize<'de, T: DeserializeOwned, D: Deserializer<'de>, const N: usize>(
        from: D,
    ) -> Result<[T; N], D::Error> {
        let all = Vec::<T>::deserialize(from)?;
        all.try_into().map_err(|all: Vec<T>| D::Error::invalid_length(all.len(), &"another length"))
    }
}

/// A message that's being written.
#[derive(Default)]
pub struct Out(pub Vec<u8>);

/// What's left to read of one.
pub struct In<'a>(pub &'a [u8]);

/// How many bytes have to be the same between two that aren't, for it to be worth it to leave them out.
const GAP: usize = 3;

impl Out {
    /// Small numbers take fewer bytes.
    pub fn uint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.0.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.0.push(v as u8);
    }

    /// The same for those that may be less than 0.
    pub fn int(&mut self, v: i64) {
        self.uint((v << 1 ^ v >> 63) as u64);
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.uint(bytes.len() as u64);
        self.0.extend(bytes);
    }

    pub fn put(&mut self, v: &impl Serialize) {
        self.0.extend(to_bytes(v));
    }

    /// Bytes, as how they differ from others.
    pub fn patch(&mut self, old: &[u8], new: &[u8]) {
        let differ = |i: &usize| old[*i] != new[*i];
        if old.len() != new.len() {
            let least = old.len().min(new.len());
            let start = (0..least).find(differ).unwrap_or(least);
            let end = (0..least - start).find(|i| old[old.len() - 1 - i] != new[new.len() - 1 - i]);
            let end = end.unwrap_or(least - start);
            self.uint(0);
            self.uint(start as u64);
            self.uint(end as u64);
            return self.bytes(&new[start..new.len() - end]);
        }
        let mut parts: Vec<(usize, usize)> = Vec::new();
        for i in (0..new.len()).filter(differ) {
            match parts.last_mut() {
                Some(part) if i < part.1 + GAP => part.1 = i + 1,
                _ => parts.push((i, i + 1)),
            }
        }
        self.uint(parts.len() as u64 + 1);
        let mut at = 0;
        for (from, to) in parts {
            self.uint((from - at) as u64);
            self.bytes(&new[from..to]);
            at = to;
        }
    }

    /// Something that the other side was told before, if `told` isn't empty.
    pub fn news(&mut self, now: &impl Serialize, told: &mut Vec<u8>) {
        let now = to_bytes(now);
        self.patch(told, &now);
        *told = now;
    }

    /// Cells of a chunk by their index, in order, and a number for each: one byte if it's small. Those next to each
    /// other are cheap.
    pub fn cells(&mut self, cells: &[(usize, i16)], height: usize) {
        self.uint(cells.len() as u64);
        let (mut column, mut y) = (0, 0);
        // All of the same sort together, as they're often the same.
        let mut ys = Out::default();
        for (i, _) in cells {
            self.uint((i / height - column) as u64);
            ys.int((i % height) as i64 - y);
            (column, y) = (i / height, (i % height) as i64);
        }
        self.0.extend(ys.0);
        cells.iter().for_each(|c| self.int(c.1.into()));
    }
}

impl<'a> In<'a> {
    pub fn uint(&mut self) -> Option<u64> {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            v |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(v);
            }
        }
        None
    }

    pub fn int(&mut self) -> Option<i64> {
        self.uint().map(|v| (v >> 1) as i64 ^ -((v & 1) as i64))
    }

    /// How many of something follow, each of which takes a byte or more.
    pub fn count(&mut self) -> Option<usize> {
        let count = self.uint()? as usize;
        (count <= self.0.len()).then_some(count)
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|byte| byte[0])
    }

    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let count = self.count()?;
        self.take(count)
    }

    pub fn get<T: DeserializeOwned>(&mut self) -> Option<T> {
        let (v, rest) = postcard::take_from_bytes(self.0).ok()?;
        self.0 = rest;
        Some(v)
    }

    pub fn patch(&mut self, old: &[u8]) -> Option<Vec<u8>> {
        let parts = self.uint()?;
        if parts == 0 {
            let (start, end) = (self.uint()? as usize, self.uint()? as usize);
            let end = old.len().checked_sub(end)?;
            return Some([old.get(..start)?, self.bytes()?, old.get(end..)?].concat());
        }
        let (mut new, mut at) = (old.to_vec(), 0_usize);
        for _ in 1..parts {
            at = at.checked_add(self.uint()? as usize)?;
            let part = self.bytes()?;
            new.get_mut(at..at.checked_add(part.len())?)?.copy_from_slice(part);
            at += part.len();
        }
        Some(new)
    }

    pub fn news<T: DeserializeOwned>(&mut self, told: &mut Vec<u8>) -> Option<T> {
        *told = self.patch(told)?;
        In(told).get()
    }

    pub fn cells(&mut self, height: usize) -> Option<Vec<(usize, i16)>> {
        let count = self.count()?;
        let columns = (0..count).map(|_| self.uint()).collect::<Option<Vec<_>>>()?;
        let ys = (0..count).map(|_| self.int()).collect::<Option<Vec<_>>>()?;
        let numbers = (0..count).map(|_| self.int()?.try_into().ok()).collect::<Option<Vec<i16>>>()?;
        let (mut column, mut y) = (0_usize, 0_i64);
        let places = columns.into_iter().zip(ys).zip(numbers);
        let cells = places.map(|((across, up), number)| {
            (column, y) = (column.checked_add(across as usize)?, y.checked_add(up)?);
            let y = usize::try_from(y).ok().filter(|y| *y < height)?;
            Some((column.checked_mul(height)? + y, number))
        });
        cells.collect()
    }
}

pub fn to_bytes(v: &impl Serialize) -> Vec<u8> {
    postcard::to_stdvec(v).expect("it can be turned into bytes")
}

/// What a number in a row is expected to be, if it's as before.
#[derive(Clone, Copy)]
pub enum Expect {
    Same,
    /// It changes by as much as it did last.
    Step,
    /// It changes by as much as another one is now, which comes before it.
    By(usize),
}

impl Expect {
    /// What a number is expected to be now, that was this and last changed by this much. `now` is the row as far as it's
    /// known.
    pub fn next(self, was: i32, step: i32, now: &[i32]) -> i32 {
        match self {
            Self::Same => was,
            Self::Step => was.wrapping_add(step),
            Self::By(other) => was.wrapping_add(now[other]),
        }
    }
}

/// Told again and again of many things of a kind, each a row of numbers. What they're known by comes first.
pub struct Rows<const N: usize> {
    keys: usize,
    expect: [Expect; N],
    rows: Vec<[i32; N]>,
    steps: Vec<[i32; N]>,
}

impl<const N: usize> Rows<N> {
    pub fn new(keys: usize, expect: [Expect; N]) -> Self {
        assert!(N < 64, "which ones changed fits in a number");
        Self { keys, expect, rows: Vec::new(), steps: Vec::new() }
    }

    /// What the nth number of a row is expected to be. `by` is the row as far as it's known.
    fn expected(&self, old: Option<usize>, last: &[i32; N], n: usize, by: &[i32; N]) -> i32 {
        let Some(old) = old else { return last[n] };
        self.expect[n].next(self.rows[old][n], self.steps[old][n], by)
    }

    fn step(&self, old: Option<usize>, now: &[i32; N]) -> [i32; N] {
        old.map_or([0; N], |old| from_fn(|n| now[n].wrapping_sub(self.rows[old][n])))
    }

    pub fn write(&mut self, out: &mut Out, rows: Vec<[i32; N]>) {
        out.uint(rows.len() as u64);
        // They mostly stay in the same order.
        let (mut next, mut same, mut last) = (0, 0, [0; N]);
        let mut places: Option<std::collections::HashMap<&[i32], usize>> = None;
        let mut steps = Vec::with_capacity(rows.len());
        for row in &rows {
            let key = &row[..self.keys];
            let is_next = self.rows.get(next).is_some_and(|old| &old[..self.keys] == key);
            let old = if is_next {
                Some(next)
            } else {
                let all = || self.rows.iter().enumerate().rev().map(|(i, old)| (&old[..self.keys], i)).collect();
                places.get_or_insert_with(all).get(key).copied()
            };
            let off: [i32; N] = from_fn(|n| row[n].wrapping_sub(self.expected(old, &last, n, row)));
            steps.push(self.step(old, row));
            last = *row;
            if is_next && off == [0; N] {
                (same, next) = (same + 1, next + 1);
                continue;
            }
            out.uint(same);
            out.uint(old.map_or(0, |old| {
                let ahead = old as i64 - next as i64;
                1 + (ahead << 1 ^ ahead >> 63) as u64
            }));
            out.uint((0..N).filter(|&n| off[n] != 0).map(|n| 1 << n).sum());
            off.iter().filter(|v| **v != 0).for_each(|&v| out.int(v.into()));
            (same, next) = (0, old.map_or(next, |old| old + 1));
        }
        if same > 0 {
            out.uint(same);
        }
        (self.rows, self.steps) = (rows, steps);
    }

    pub fn read(&mut self, from: &mut In) -> Option<Vec<[i32; N]>> {
        let count = from.uint()? as usize;
        let (mut next, mut last) = (0_usize, [0; N]);
        let (mut rows, mut steps) = (Vec::new(), Vec::new());
        while rows.len() < count {
            for _ in 0..from.uint()? {
                // There are no more of them than there were.
                self.rows.get(next)?;
                last = self.row(Some(next), &last, [0; N]);
                steps.push(self.step(Some(next), &last));
                rows.push(last);
                next += 1;
            }
            if rows.len() >= count {
                break;
            }
            let old = match from.uint()? {
                0 => None,
                v => {
                    let ahead = (v - 1 >> 1) as i64 ^ -((v - 1 & 1) as i64);
                    let old = usize::try_from((next as i64).checked_add(ahead)?).ok()?;
                    self.rows.get(old)?;
                    next = old + 1;
                    Some(old)
                }
            };
            let changed = from.uint()?;
            let mut off = [0; N];
            for (_, off) in off.iter_mut().enumerate().filter(|(n, _)| changed >> n & 1 == 1) {
                *off = from.int()? as i32;
            }
            last = self.row(old, &last, off);
            steps.push(self.step(old, &last));
            rows.push(last);
        }
        (self.rows, self.steps) = (rows.clone(), steps);
        (rows.len() == count).then_some(rows)
    }

    /// One that's so far off from what's expected.
    fn row(&self, old: Option<usize>, last: &[i32; N], off: [i32; N]) -> [i32; N] {
        let mut row = [0; N];
        for n in 0..N {
            row[n] = self.expected(old, last, n, &row).wrapping_add(off[n]);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::Random;

    #[test]
    fn blocks_are_told_by_number() {
        for (number, &block) in crate::Block::ALL.iter().enumerate() {
            let told = to_bytes(&block);
            assert_eq!(told, to_bytes(&(number as u32)));
            assert_eq!(In(&told).get(), Some(block));
        }
        assert!(In(&to_bytes(&crate::Block::ALL.len())).get::<crate::Block>().is_none(), "there's no such block");
    }

    #[test]
    fn numbers_of_any_size_come_back() {
        let all = [0, 1, -1, 63, -64, 64, 300, i64::from(i32::MIN), i64::MAX, i64::MIN];
        let mut out = Out::default();
        all.iter().for_each(|&v| out.int(v));
        assert!(out.0[..5].iter().all(|b| *b < 0x80));
        let mut from = In(&out.0);
        assert!(all.iter().all(|&v| from.int() == Some(v)) && from.0.is_empty() && from.int().is_none());
    }

    #[test]
    fn bytes_come_back_from_how_they_differ() {
        let all: [&[u8]; 7] = [b"", b"abcdefgh", b"abXdefgY", b"abcdefgh", b"abcd--efgh", b"aaaa", b"aaaaaa"];
        for (old, new) in all.iter().flat_map(|old| all.iter().map(move |new| (old, new))) {
            let mut out = Out::default();
            out.patch(old, new);
            assert_eq!(In(&out.0).patch(old).as_deref(), Some(*new));
            // Less of it, or of something else, does no harm.
            (0..out.0.len()).for_each(|len| drop(In(&out.0[..len]).patch(old)));
            all.iter().for_each(|other| drop(In(&out.0).patch(other)));
        }
    }

    #[test]
    fn rows_come_back_however_they_change() {
        let rows = || Rows::<4>::new(1, [Expect::Same, Expect::Same, Expect::By(1), Expect::Step]);
        let (mut to, mut from) = (rows(), rows());
        let mut random = Random(5);
        let mut all: Vec<[i32; 4]> = Vec::new();
        for i in 0..300 {
            for row in &mut all {
                if random.next() < 0.1 {
                    row[1] = (random.next() * 9.0) as i32 - 4;
                }
                (row[2], row[3]) = (row[2].wrapping_add(row[1]), row[3].wrapping_add(7));
            }
            match i % 10 {
                0 | 1 => all.push([i, i32::MAX, i32::MIN, 3]),
                // Two that can't be told apart.
                2 => all.insert(all.len() / 2, [7, 1, 2, 3]),
                3 => drop(all.remove(all.len() / 3)),
                4 => all.reverse(),
                _ => {}
            }
            let mut out = Out::default();
            to.write(&mut out, all.clone());
            (0..out.0.len()).for_each(|len| drop(rows().read(&mut In(&out.0[..len]))));
            assert_eq!(from.read(&mut In(&out.0)).as_ref(), Some(&all));
        }
        // What's as expected takes next to nothing.
        for _ in 0..2 {
            all.iter_mut().for_each(|row| (row[2], row[3]) = (row[2].wrapping_add(row[1]), row[3].wrapping_add(7)));
            let mut out = Out::default();
            to.write(&mut out, all.clone());
            assert_eq!(from.read(&mut In(&out.0)).as_ref(), Some(&all));
            assert!(all.len() > 20);
        }
        all.iter_mut().for_each(|row| (row[2], row[3]) = (row[2].wrapping_add(row[1]), row[3].wrapping_add(7)));
        let mut out = Out::default();
        to.write(&mut out, all.clone());
        assert!(out.0.len() <= 4, "{} bytes", out.0.len());
    }
}
