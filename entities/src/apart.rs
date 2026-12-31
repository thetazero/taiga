//! One of many, apart from the others, so that both can change at once.

use crate::Entity;
use std::ops::DerefMut;

/// All of a list but one, which someone else has. They're still known by which of all they are.
pub struct Apart<'a, T> {
    before: &'a mut [T],
    after: &'a mut [T],
}

impl<T: DerefMut<Target = Entity>> Apart<'_, T> {
    /// Where one is among all, if it's not the one that's missing.
    pub fn position(&self, id: u32) -> Option<usize> {
        let missing = self.before.len();
        let i = self.iter().position(|one| one.id == id)?;
        // `after` begins past that one.
        Some(if i < missing { i } else { i + 1 })
    }
}

impl<'a, T> Apart<'a, T> {
    /// None is missing.
    pub fn all(all: &'a mut [T]) -> Self {
        Self { before: all, after: &mut [] }
    }

    /// One of all, and the others.
    pub fn of(all: &'a mut [T], one: usize) -> (&'a mut T, Self) {
        let (before, rest) = all.split_at_mut(one);
        let (one, after) = rest.split_first_mut().expect("it's one of them");
        (one, Self { before, after })
    }

    /// None if that's the one that's missing.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        match i.checked_sub(self.before.len()) {
            None => self.before.get_mut(i),
            // With `after` empty, it's either that one, or there's none.
            Some(i) => self.after.get_mut(i.checked_sub(1)?),
        }
    }

    /// Whether one of them comes after the one that's missing.
    pub fn is_later(&self, i: usize) -> bool {
        i > self.before.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.before.iter().chain(&*self.after)
    }

    /// All of them in order, with the one that's missing back in between.
    pub fn iter_with<'b>(&'b mut self, one: Option<&'b mut T>) -> impl Iterator<Item = &'b mut T> {
        self.before.iter_mut().chain(one).chain(&mut *self.after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_others_are_still_known_by_which_they_are() {
        let mut all = [0, 1, 2, 3];
        for i in 0..all.len() {
            let (one, mut others) = Apart::of(&mut all, i);
            assert_eq!(*one, i);
            assert_eq!(others.iter().copied().collect::<Vec<_>>(), (0..4).filter(|j| *j != i).collect::<Vec<_>>());
            assert_eq!((0..4).filter(|j| others.is_later(*j)).count(), 3 - i);
            assert_eq!((0..5).map(|j| others.get_mut(j).copied()).collect::<Vec<_>>(), {
                (0..5).map(|j| Some(j).filter(|j| *j != i && *j < 4)).collect::<Vec<_>>()
            });
        }
        let (one, mut others) = Apart::of(&mut all, 2);
        assert_eq!(others.iter_with(Some(one)).map(|i| *i).collect::<Vec<_>>(), [0, 1, 2, 3]);
        let mut whole = Apart::all(&mut all);
        assert_eq!([0, 3, 4].map(|i| whole.get_mut(i).copied()), [Some(0), Some(3), None]);
    }
}
