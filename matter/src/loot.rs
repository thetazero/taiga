//! What's in chests that nobody has opened yet. A table has pools, each of which is drawn from a few times, and each entry of a
//! pool is as likely as its weight says. What comes out only depends on the random numbers it's given.

use crate::metal::Metal;
use crate::noise::Random;
use crate::{Block, Item, TALLOW_CANDLE};

/// Something that may come out of a pool.
pub struct Entry {
    pub item: Item,
    /// How likely it is, compared to the others of its pool.
    pub weight: u32,
    /// How many there are of it each time, at least and at most.
    pub count: [u32; 2],
}

/// What's drawn from so many times, at least and at most.
pub struct Pool {
    pub draws: [u32; 2],
    pub entries: &'static [Entry],
}

pub struct Table(pub &'static [Pool]);

/// What miners left in their chests.
static MINERS: Table = Table(&[
    Pool { draws: [1, 1], entries: &[Entry { item: Item::WeakPotion, weight: 1, count: [1, 2] }] },
    Pool {
        draws: [2, 4],
        entries: &[
            Entry { item: Item::Nugget(Metal::Copper), weight: 3, count: [2, 4] },
            Entry { item: Item::Nugget(Metal::Iron), weight: 2, count: [1, 3] },
            Entry { item: Item::Coal, weight: 2, count: [2, 5] },
            Entry { item: TALLOW_CANDLE, weight: 2, count: [2, 4] },
        ],
    },
]);

/// What's by what they found, for whoever gets there.
static FOREMANS: Table = Table(&[
    Pool { draws: [1, 1], entries: &[Entry { item: Item::WeakPotion, weight: 1, count: [2, 3] }] },
    Pool { draws: [1, 1], entries: &[Entry { item: Item::Ingot(Metal::Iron), weight: 1, count: [4, 8] }] },
]);

impl Block {
    /// What's in it until someone opens it for the first time, if it's a chest that was in the world before anyone came.
    pub fn loot(self) -> Option<&'static Table> {
        match self {
            Block::OldChest => Some(&MINERS),
            Block::ForemansChest => Some(&FOREMANS),
            _ => None,
        }
    }
}

/// A whole number between these two, which it can be too.
fn draw_in(random: &mut Random, [least, most]: [u32; 2]) -> u32 {
    least + ((random.next() * (most - least + 1) as f32) as u32).min(most - least)
}

impl Pool {
    /// Which entry comes out, if `at` is this, from 0 up to the weight of all.
    fn pick(&self, mut at: u32) -> Option<&Entry> {
        self.entries.iter().find(|entry| {
            let is_it = at < entry.weight;
            at = at.saturating_sub(entry.weight);
            is_it
        })
    }

    fn draw(&self, random: &mut Random) -> Option<(Item, u32)> {
        let all: u32 = self.entries.iter().map(|e| e.weight).sum();
        let entry = self.pick(draw_in(random, [0, all.checked_sub(1)?]))?;
        Some((entry.item, draw_in(random, entry.count)))
    }
}

impl Table {
    /// What comes out this time. The same thing may be in there more than once.
    pub fn roll(&self, random: &mut Random) -> Vec<(Item, u32)> {
        let mut out = Vec::new();
        for pool in self.0 {
            let draws = draw_in(random, pool.draws);
            out.extend((0..draws).filter_map(|_| pool.draw(random)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_as_likely_as_its_weight_says() {
        let pool = &MINERS.0[1];
        let all: u32 = pool.entries.iter().map(|e| e.weight).sum();
        for entry in pool.entries {
            let picked = (0..all).filter(|&at| pool.pick(at).is_some_and(|e| e.item == entry.item)).count();
            assert_eq!(picked as u32, entry.weight, "{:?}", entry.item);
        }
        assert!(pool.pick(all).is_none());
    }

    #[test]
    fn miners_have_potions_and_nuggets_of_both_metals_in_the_numbers_they_say() {
        let mut random = Random(1);
        let rolls: Vec<_> = (0..300).map(|_| MINERS.roll(&mut random)).collect();
        let count = |item: Item| {
            let of = |roll: &Vec<(Item, u32)>| roll.iter().filter(|r| r.0 == item).map(|r| r.1).sum::<u32>();
            rolls.iter().map(of).collect::<Vec<_>>()
        };
        let potions = count(Item::WeakPotion);
        assert_eq!([potions.iter().min(), potions.iter().max()], [Some(&1), Some(&2)]);
        let [copper, iron] = [Metal::Copper, Metal::Iron].map(|metal| count(Item::Nugget(metal)).iter().sum::<u32>());
        assert!(copper > iron && iron > 200, "{copper} {iron}");
    }

    #[test]
    fn the_foreman_has_more_potions_and_no_chest_has_a_helmet() {
        let has = |table: &Table, item: Item| {
            let rolls = (0..50).flat_map(|start| table.roll(&mut Random(start * 100)));
            rolls.filter(|r| r.0 == item).map(|r| r.1).sum::<u32>()
        };
        assert!(has(&FOREMANS, Item::WeakPotion) > has(&MINERS, Item::WeakPotion));
        assert!([&FOREMANS, &MINERS].iter().all(|table| has(table, Item::MinersHelmet) == 0));
    }

    #[test]
    fn the_same_chest_always_has_the_same_in_it() {
        let [a, b, other] = [7, 7, 9000].map(|start| MINERS.roll(&mut Random(start)));
        assert!(a == b && a != other);
    }
}
