//! All there are of a kind of entity, each known by its `id` from when it's added until it's gone.

use crate::Entity;
use serde::{Deserialize, Serialize};
use std::ops::{Deref, DerefMut, RangeBounds};
use taiga_matter::Point;

/// It's read as a slice. What's added gets an `id`, unless it has one already, as what was here before does.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct List<T> {
    all: Vec<T>,
    /// The last `id` that was given.
    last: u32,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self { all: Vec::new(), last: 0 }
    }
}

impl<T: DerefMut<Target = Entity>> List<T> {
    pub fn push(&mut self, mut new: T) {
        if new.id == 0 {
            new.id = self.last + 1;
        }
        self.last = self.last.max(new.id);
        self.all.push(new);
    }

    /// Where it is among all.
    pub fn position(&self, id: u32) -> Option<usize> {
        self.all.iter().position(|one| one.id == id)
    }

    pub fn by_id(&self, id: u32) -> Option<&T> {
        self.all.iter().find(|one| one.id == id)
    }

    pub fn by_id_mut(&mut self, id: u32) -> Option<&mut T> {
        self.all.iter_mut().find(|one| one.id == id)
    }

    /// Those that are closer than this to a point.
    pub fn near(&self, at: Point, far: f32) -> impl Iterator<Item = &T> {
        self.all.iter().filter(move |one| one.pos.distance(at) < far)
    }
}

impl<T> List<T> {
    pub fn remove(&mut self, i: usize) -> T {
        self.all.remove(i)
    }

    pub fn pop(&mut self) -> Option<T> {
        self.all.pop()
    }

    /// Keep those that this is true of.
    pub fn retain(&mut self, keeps: impl FnMut(&T) -> bool) {
        self.all.retain(keeps);
    }

    pub fn retain_mut(&mut self, keeps: impl FnMut(&mut T) -> bool) {
        self.all.retain_mut(keeps);
    }

    /// Take out those that this is true of.
    pub fn extract_if(&mut self, takes: impl FnMut(&mut T) -> bool) -> impl Iterator<Item = T> {
        self.all.extract_if(.., takes)
    }

    pub fn drain(&mut self, those: impl RangeBounds<usize>) -> impl Iterator<Item = T> {
        self.all.drain((those.start_bound().cloned(), those.end_bound().cloned()))
    }

    /// Take all from there on.
    pub fn split_off(&mut self, at: usize) -> Vec<T> {
        self.all.split_off(at)
    }

    /// Have these instead, which have an `id` already, as they were in here before.
    pub fn swap_all(&mut self, others: &mut Vec<T>) {
        std::mem::swap(&mut self.all, others);
    }

    pub fn truncate(&mut self, most: usize) {
        self.all.truncate(most);
    }

    pub fn clear(&mut self) {
        self.all.clear();
    }
}

impl<T> Deref for List<T> {
    type Target = [T];

    #[inline]
    fn deref(&self) -> &[T] {
        &self.all
    }
}

impl<T> DerefMut for List<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.all
    }
}

impl<T: DerefMut<Target = Entity>> Extend<T> for List<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, new: I) {
        new.into_iter().for_each(|one| self.push(one));
    }
}

impl<T: DerefMut<Target = Entity>> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(all: I) -> Self {
        let mut list = Self::default();
        list.extend(all);
        list
    }
}

impl<T: DerefMut<Target = Entity>> From<Vec<T>> for List<T> {
    fn from(all: Vec<T>) -> Self {
        all.into_iter().collect()
    }
}

impl<T: DerefMut<Target = Entity>, const N: usize> From<[T; N]> for List<T> {
    fn from(all: [T; N]) -> Self {
        all.into_iter().collect()
    }
}

impl<T> IntoIterator for List<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.all.into_iter()
    }
}

impl<'a, T> IntoIterator for &'a List<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.all.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut List<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.all.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[derive(Debug, PartialEq)]
    struct Thing {
        entity: Entity,
    }

    crate::is_entity!(Thing);

    fn at(x: f32) -> Thing {
        Thing { entity: Entity::at(Vec3::X * x) }
    }

    #[test]
    fn each_keeps_its_id_and_none_is_given_twice() {
        let mut list: List<_> = [1.0, 2.0, 3.0].map(at).into_iter().collect();
        let ids = |list: &List<Thing>| list.iter().map(|one| one.id).collect::<Vec<_>>();
        assert_eq!(ids(&list), [1, 2, 3]);
        let gone = list.remove(2);
        list.push(at(4.0));
        assert_eq!(ids(&list), [1, 2, 4]);
        assert_eq!((list.by_id(3), list.position(4)), (None, Some(2)));
        // It's back, and one comes from elsewhere.
        list.push(gone);
        list.push(Thing { entity: Entity { id: 9, ..Entity::at(Vec3::ZERO) } });
        list.push(at(5.0));
        assert_eq!(ids(&list), [1, 2, 4, 3, 9, 10]);
    }

    #[test]
    fn those_near_a_point_are_found() {
        let list: List<_> = [1.0, 2.0, 3.0].map(at).into_iter().collect();
        assert_eq!(list.near(Point::from(Vec3::ZERO), 2.5).count(), 2);
    }
}
