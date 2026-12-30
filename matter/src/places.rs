//! Maps and sets of places. A place is the same one however often someone went around the world to get there: see `torus`.

use crate::hash;
use crate::torus::settle;
use glam::{IVec2, IVec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{hash_map, hash_set};
use std::hash::{Hash, Hasher};
use std::ops::Index;

/// A block, or a column of them.
pub trait Place: Copy + Eq {
    fn wrapped(self) -> Self;
    fn hash_to(self, state: &mut impl Hasher);
}

impl Place for IVec3 {
    fn wrapped(self) -> Self {
        Self::new(settle(self.x), self.y, settle(self.z))
    }

    fn hash_to(self, state: &mut impl Hasher) {
        self.wrapped().hash(state);
    }
}

/// Along x and z.
impl Place for IVec2 {
    fn wrapped(self) -> Self {
        Self::new(settle(self.x), settle(self.y))
    }

    fn hash_to(self, state: &mut impl Hasher) {
        self.wrapped().hash(state);
    }
}

/// A column, along x and z.
impl Place for (i32, i32) {
    fn wrapped(self) -> Self {
        (settle(self.0), settle(self.1))
    }

    fn hash_to(self, state: &mut impl Hasher) {
        self.wrapped().hash(state);
    }
}

/// Whether two places are the same.
pub fn same<P: Place>(a: P, b: P) -> bool {
    a == b || a.wrapped() == b.wrapped()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Key<P>(P);

impl<P: Place> PartialEq for Key<P> {
    fn eq(&self, other: &Self) -> bool {
        same(self.0, other.0)
    }
}

impl<P: Place> Eq for Key<P> {}

impl<P: Place> Hash for Key<P> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash_to(state);
    }
}

/// What's in some places. They come out with the coordinates that they were put in with.
#[derive(Clone, Debug)]
pub struct Places<P, V>(hash::HashMap<Key<P>, V>);

impl<P: Place, V> Places<P, V> {
    pub fn get(&self, p: &P) -> Option<&V> {
        self.0.get(&Key(*p))
    }

    pub fn get_mut(&mut self, p: &P) -> Option<&mut V> {
        self.0.get_mut(&Key(*p))
    }

    pub fn contains_key(&self, p: &P) -> bool {
        self.0.contains_key(&Key(*p))
    }

    pub fn insert(&mut self, p: P, v: V) -> Option<V> {
        self.0.insert(Key(p), v)
    }

    pub fn remove(&mut self, p: &P) -> Option<V> {
        self.0.remove(&Key(*p))
    }

    pub fn entry(&mut self, p: P) -> hash_map::Entry<'_, Key<P>, V> {
        self.0.entry(Key(p))
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&P, &mut V) -> bool) {
        self.0.retain(|p, v| keep(&p.0, v));
    }
}

impl<P, V> Places<P, V> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> Iter<'_, P, V> {
        self.0.iter().map(|(p, v)| (&p.0, v))
    }

    pub fn iter_mut(&mut self) -> IterMut<'_, P, V> {
        self.0.iter_mut().map(|(p, v)| (&p.0, v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &P> + Clone {
        self.0.keys().map(|p| &p.0)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + Clone {
        self.0.values()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.0.values_mut()
    }

    pub fn into_keys(self) -> impl Iterator<Item = P> {
        self.0.into_keys().map(|p| p.0)
    }

    pub fn into_values(self) -> impl Iterator<Item = V> {
        self.0.into_values()
    }

    pub fn drain(&mut self) -> impl Iterator<Item = (P, V)> {
        self.0.drain().map(|(p, v)| (p.0, v))
    }
}

type Iter<'a, P, V> = std::iter::Map<hash_map::Iter<'a, Key<P>, V>, fn((&'a Key<P>, &'a V)) -> (&'a P, &'a V)>;
type IterMut<'a, P, V> =
    std::iter::Map<hash_map::IterMut<'a, Key<P>, V>, fn((&'a Key<P>, &'a mut V)) -> (&'a P, &'a mut V)>;
type IntoIter<P, V> = std::iter::Map<hash_map::IntoIter<Key<P>, V>, fn((Key<P>, V)) -> (P, V)>;

impl<'a, P, V> IntoIterator for &'a Places<P, V> {
    type Item = (&'a P, &'a V);
    type IntoIter = Iter<'a, P, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, P, V> IntoIterator for &'a mut Places<P, V> {
    type Item = (&'a P, &'a mut V);
    type IntoIter = IterMut<'a, P, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<P, V> IntoIterator for Places<P, V> {
    type Item = (P, V);
    type IntoIter = IntoIter<P, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter().map(|(p, v)| (p.0, v))
    }
}

impl<P: Place, V> Extend<(P, V)> for Places<P, V> {
    fn extend<I: IntoIterator<Item = (P, V)>>(&mut self, all: I) {
        self.0.extend(all.into_iter().map(|(p, v)| (Key(p), v)));
    }
}

impl<P: Place, V> FromIterator<(P, V)> for Places<P, V> {
    fn from_iter<I: IntoIterator<Item = (P, V)>>(all: I) -> Self {
        Self(all.into_iter().map(|(p, v)| (Key(p), v)).collect())
    }
}

impl<P, V> Default for Places<P, V> {
    fn default() -> Self {
        Self(hash::HashMap::default())
    }
}

impl<P: Place, V: PartialEq> PartialEq for Places<P, V> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<P: Place, V> Index<&P> for Places<P, V> {
    type Output = V;

    fn index(&self, p: &P) -> &V {
        &self.0[&Key(*p)]
    }
}

impl<P: Serialize, V: Serialize> Serialize for Places<P, V> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self)
    }
}

impl<'de, P: Place + Deserialize<'de>, V: Deserialize<'de>> Deserialize<'de> for Places<P, V> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        hash::HashMap::deserialize(from).map(Self)
    }
}

/// Some places.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent, bound(deserialize = "P: Place + Deserialize<'de>"))]
pub struct PlaceSet<P>(hash::HashSet<Key<P>>);

impl<P: Place> PlaceSet<P> {
    pub fn contains(&self, p: &P) -> bool {
        self.0.contains(&Key(*p))
    }

    pub fn insert(&mut self, p: P) -> bool {
        self.0.insert(Key(p))
    }

    pub fn remove(&mut self, p: &P) -> bool {
        self.0.remove(&Key(*p))
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&P) -> bool) {
        self.0.retain(|p| keep(&p.0));
    }

    pub fn intersection<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = &'a P> {
        self.0.intersection(&other.0).map(|p| &p.0)
    }
}

impl<P> PlaceSet<P> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn iter(&self) -> SetIter<'_, P> {
        self.0.iter().map(|p| &p.0)
    }

    pub fn drain(&mut self) -> impl Iterator<Item = P> {
        self.0.drain().map(|p| p.0)
    }
}

type SetIter<'a, P> = std::iter::Map<hash_set::Iter<'a, Key<P>>, fn(&'a Key<P>) -> &'a P>;

impl<'a, P> IntoIterator for &'a PlaceSet<P> {
    type Item = &'a P;
    type IntoIter = SetIter<'a, P>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<P> IntoIterator for PlaceSet<P> {
    type Item = P;
    type IntoIter = std::iter::Map<hash_set::IntoIter<Key<P>>, fn(Key<P>) -> P>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter().map(|p| p.0)
    }
}

impl<P: Place> Extend<P> for PlaceSet<P> {
    fn extend<I: IntoIterator<Item = P>>(&mut self, all: I) {
        self.0.extend(all.into_iter().map(Key));
    }
}

impl<P: Place> FromIterator<P> for PlaceSet<P> {
    fn from_iter<I: IntoIterator<Item = P>>(all: I) -> Self {
        Self(all.into_iter().map(Key).collect())
    }
}

impl<P> Default for PlaceSet<P> {
    fn default() -> Self {
        Self(hash::HashSet::default())
    }
}

impl<P: Place> PartialEq for PlaceSet<P> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torus::AROUND;

    #[test]
    fn a_place_is_the_same_from_either_way_around() {
        let p = IVec3::new(AROUND / 2 - 1, 60, 5);
        let around = p - IVec3::new(AROUND, 0, -AROUND);
        let mut all = Places::default();
        all.insert(p, 1);
        *all.entry(around).or_insert(0) += 1;
        assert_eq!((all.len(), all.get(&around), all.keys().next()), (1, Some(&2), Some(&p)));
        assert!(!all.contains_key(&(p + IVec3::Y)) && all.remove(&around) == Some(2));
        let set: PlaceSet<_> = [p, around, p + IVec3::X].into_iter().collect();
        assert!(set.len() == 2 && set.contains(&(around + IVec3::X)));
    }
}
