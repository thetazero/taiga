//! Some of an item, with all that's true of each piece: how old it is, how worn, and what's on it. It moves with them wherever they
//! go, so there's nothing to keep beside them.

use crate::food::{RUINING, spoiling};
use crate::ranks::Sorts;
use crate::{DAY, Item, Keeps};
use serde::{Deserialize, Serialize};

/// Food that's this close to as bad, out of 1, counts as the same.
const ALIKE: f32 = 0.05;

/// Pieces of an item that are alike.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Batch {
    pub count: u32,
    /// 0 is fresh, and 1 has gone bad.
    pub rot: f32,
    /// How often each has been used, or for how long clothes have.
    pub worn: u32,
    /// What's on each, if they're fishing rods.
    pub bait: Option<Bait>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bait {
    pub item: Item,
    pub count: u32,
    /// As in `Batch`.
    pub rot: f32,
}

impl Bait {
    pub fn new(item: Item, batch: Batch) -> Self {
        Self { item, count: batch.count, rot: batch.rot }
    }

    /// As it is once it's taken off.
    pub fn batch(self) -> Batch {
        Batch { rot: self.rot, ..Batch::new(self.count) }
    }

    fn weight(self) -> f32 {
        self.item.weight() * self.count as f32
    }
}

/// How bad something is after it lay for a while.
fn spoiled(item: Item, rot: f32, temperature: f32, dt: f32) -> f32 {
    match item.keeps() {
        Some(Keeps::Days(days)) => (rot + spoiling(temperature) * dt / (days * DAY as f32)).min(1.0),
        // In older worlds, honey went bad.
        Some(Keeps::Forever) => 0.0,
        None => rot,
    }
}

impl Batch {
    /// As many as that which are fresh, and haven't been used.
    pub const fn new(count: u32) -> Self {
        Self { count, rot: 0.0, worn: 0, bait: None }
    }

    /// Whether they're alike, and about as old. Bad food stays bad, and good food good.
    pub fn is_like(self, other: Batch) -> bool {
        (self.worn, self.bait) == (other.worn, other.bait)
            && (self.rot - other.rot).abs() < ALIKE
            && (self.rot < 1.0) == (other.rot < 1.0)
    }

    pub fn merge(&mut self, other: Batch) {
        let count = self.count + other.count;
        self.rot = (self.rot * self.count as f32 + other.rot * other.count as f32) / count as f32;
        self.count = count;
    }

    /// Let it lie for a while.
    pub fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        self.rot = spoiled(item, self.rot, temperature, dt);
        if let Some(bait) = &mut self.bait {
            bait.rot = spoiled(bait.item, bait.rot, temperature, dt);
        }
    }

    /// With what's on them.
    pub fn weight(self, item: Item) -> f32 {
        (item.weight() + self.bait.map_or(0.0, Bait::weight)) * self.count as f32
    }
}

/// All of an item in one place, the most worn and the oldest first.
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Pile(Vec<Batch>);

impl Pile {
    pub fn batches(&self) -> &[Batch] {
        &self.0
    }

    pub fn count(&self) -> u32 {
        self.0.iter().map(|b| b.count).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn weight(&self, item: Item) -> f32 {
        self.0.iter().map(|b| b.weight(item)).sum()
    }

    /// How much of it has gone bad.
    pub fn rotten(&self) -> u32 {
        self.0.iter().filter(|b| b.rot >= 1.0).map(|b| b.count).sum()
    }

    /// How bad the oldest of it is, 0 to 1.
    pub fn rot(&self) -> f32 {
        self.0.first().map_or(0.0, |b| b.rot)
    }

    /// How often the most used one has been.
    pub fn worn(&self) -> u32 {
        self.0.first().map_or(0, |b| b.worn)
    }

    /// What's on the first, if that's a fishing rod.
    pub fn bait(&self) -> Option<Bait> {
        self.0.first()?.bait
    }

    pub fn set_bait(&mut self, bait: Option<Bait>) {
        if let Some(rod) = self.0.first_mut() {
            rod.bait = bait;
        }
    }

    pub fn add(&mut self, new: Batch) {
        if new.count == 0 {
            return;
        }
        if let Some(old) = self.0.iter_mut().find(|b| b.is_like(new)) {
            old.merge(new);
        } else {
            self.0.push(new);
        }
        self.0.sort_by_rank(|a| (std::cmp::Reverse(a.worn), std::cmp::Reverse(a.rot)));
    }

    /// The same, if it's a pile of this. Of several torches, only one is ever partly used: if what's used of them adds up to a
    /// whole one, that's one less.
    pub fn add_of(&mut self, item: Item, new: Batch) {
        self.add(new);
        let Some(lasts) = item.durability().filter(|_| !item.is_single()) else { return };
        let worn: u32 = self.0.iter().map(|b| b.worn * b.count).sum();
        let (whole, part) = (self.count() - worn.div_ceil(lasts), worn % lasts);
        self.0.clear();
        if part > 0 {
            self.add(Batch { worn: part, ..Batch::new(1) });
        }
        self.add(Batch::new(whole));
    }

    /// Take as many as that, or all there are, the most worn and the oldest first.
    pub fn take(&mut self, count: u32) -> Vec<Batch> {
        let taken = take(self.0.iter_mut(), count);
        self.0.retain(|b| b.count > 0);
        taken
    }

    /// The same, but those last.
    pub fn take_newest(&mut self, count: u32) -> Vec<Batch> {
        let taken = take(self.0.iter_mut().rev(), count);
        self.0.retain(|b| b.count > 0);
        taken
    }

    /// Use the most used one this many times. Returns it if that wears it out.
    pub fn wear(&mut self, by: u32, lasts: u32) -> Option<Batch> {
        let mut one = self.take(1).pop()?;
        one.worn += by;
        if one.worn >= lasts {
            return Some(one);
        }
        self.add(one);
        None
    }

    /// Have the most used one have been used this often.
    pub fn set_worn(&mut self, worn: u32) {
        for one in self.take(1) {
            self.add(Batch { worn, ..one });
        }
    }

    /// As many of what's fresh as there are, up to all of `old`, are as old as that. Returns how many.
    pub fn make_old(&mut self, old: Batch) -> u32 {
        let Some(fresh) = self.0.iter_mut().find(|b| b.rot == 0.0) else { return 0 };
        let count = fresh.count.min(old.count);
        fresh.count -= count;
        self.0.retain(|b| b.count > 0);
        self.add(Batch { count, ..old });
        count
    }

    /// Let it lie for a while.
    pub fn spoil(&mut self, item: Item, temperature: f32, dt: f32) {
        for batch in &mut self.0 {
            batch.spoil(item, temperature, dt);
        }
    }

    /// Have bait that has gone bad come off. Returns how much that was.
    pub fn take_bad_bait(&mut self) -> u32 {
        let bad = |b: &mut Batch| Some(b.bait.take_if(|bait| bait.rot >= 1.0)?.count * b.count);
        self.0.iter_mut().filter_map(bad).sum()
    }

    /// Let it be rained on for a while, this hard.
    pub(crate) fn rain_on(&mut self, rain: f32, dt: f32) {
        for batch in &mut self.0 {
            batch.rot = (batch.rot + rain * dt / RUINING).min(1.0);
        }
    }
}

fn take<'a>(from: impl Iterator<Item = &'a mut Batch>, mut count: u32) -> Vec<Batch> {
    let mut taken = Vec::new();
    for batch in from {
        let n = batch.count.min(count);
        batch.count -= n;
        count -= n;
        if n > 0 {
            taken.push(Batch { count: n, ..*batch });
        }
    }
    taken
}

/// What's in a slot: some of an item. There's always at least one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stack {
    pub item: Item,
    pub pile: Pile,
}

impl Stack {
    pub fn new(item: Item, batch: Batch) -> Self {
        let mut pile = Pile::default();
        pile.add_of(item, batch);
        Self { item, pile }
    }

    pub fn count(&self) -> u32 {
        self.pile.count()
    }

    pub fn weight(&self) -> f32 {
        self.pile.weight(self.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Berry, TORCH};

    fn worn(count: u32, worn: u32) -> Batch {
        Batch { worn, ..Batch::new(count) }
    }

    #[test]
    fn tools_of_a_kind_are_each_as_worn_as_they_are() {
        let mut pile = Pile::default();
        [worn(1, 7), worn(1, 0), worn(1, 40), worn(1, 7)].into_iter().for_each(|b| pile.add_of(Item::Hatchet, b));
        assert_eq!(pile.batches(), [worn(1, 40), worn(2, 7), worn(1, 0)]);
        assert_eq!(pile.wear(5, 45), Some(worn(1, 45)));
        assert_eq!(pile.wear(5, 45), None);
        assert_eq!(pile.batches(), [worn(1, 12), worn(1, 7), worn(1, 0)]);
        assert_eq!(pile.take_newest(2), [worn(1, 0), worn(1, 7)]);
    }

    #[test]
    fn only_one_of_several_torches_is_partly_used() {
        let lasts = TORCH.durability().expect("they burn down");
        let mut pile = Pile::default();
        pile.add_of(TORCH, worn(1, lasts - 10));
        pile.add_of(TORCH, Batch::new(3));
        pile.add_of(TORCH, worn(1, 5));
        assert_eq!(pile.batches(), [worn(1, lasts - 5), worn(4, 0)]);
        pile.add_of(TORCH, worn(1, 5));
        assert_eq!(pile.batches(), [worn(5, 0)]);
    }

    #[test]
    fn bait_is_as_heavy_and_goes_as_bad_on_a_rod() {
        let bait = Item::Berries(Berry::Blueberry);
        let mut pile = Pile::default();
        pile.add(Batch { bait: Some(Bait::new(bait, Batch::new(5))), ..Batch::new(1) });
        let weight = Item::FishingRod.weight() + 5.0 * bait.weight();
        assert!((pile.weight(Item::FishingRod) - weight).abs() < 0.001);
        pile.spoil(Item::FishingRod, 15.0, 1.0);
        assert!(pile.rot() == 0.0 && pile.bait().is_some_and(|b| b.rot > 0.0) && pile.take_bad_bait() == 0);
        pile.spoil(Item::FishingRod, 15.0, 1000.0 * DAY as f32);
        assert!(pile.take_bad_bait() == 5 && pile.bait().is_none() && pile.count() == 1);
    }
}
