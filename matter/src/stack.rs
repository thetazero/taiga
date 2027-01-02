//! Some of an item, with all that's true of it: how old food is, how worn a tool is, and what's on a fishing rod. It's one
//! thing, so what the item is never changes without the rest, and nothing is kept beside it.

use crate::food::{RUINING, spoiling};
use crate::ranks::Sorts;
use crate::{DAY, Item, Keeps};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;

/// Food that's this close to as bad, out of 1, counts as the same.
const ALIKE: f32 = 0.05;

/// What a slot holds, or a heap on the ground.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Stack {
    item: Item,
    state: State,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
enum State {
    Plain {
        count: u32,
    },
    /// How many are how bad, the worst first: 0 is fresh, and 1 has gone bad.
    Food {
        ages: Vec<(u32, f32)>,
    },
    /// Only one: a tool, clothes, or a torch that has burned. `worn` is how often it has been used, or for how long.
    Used {
        worn: u32,
        bait: Option<Bait>,
    },
}

/// What's on a fishing rod.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bait {
    pub item: Item,
    pub count: u32,
    /// How bad it is, 0 to 1.
    pub rot: f32,
}

impl Bait {
    /// All of a stack, about as old as it is.
    pub fn of(stack: &Stack) -> Self {
        let bad: f32 = stack.ages().iter().map(|&(count, rot)| count as f32 * rot).sum();
        Self { item: stack.item, count: stack.count(), rot: bad / stack.count().max(1) as f32 }
    }

    /// As it is once it's taken off.
    pub fn stack(self) -> Stack {
        Stack::new(self.item, self.count).aged(self.rot)
    }

    /// With more of the same.
    pub fn with(self, more: Bait) -> Self {
        let ((count, rot), item) = (mixed((self.count, self.rot), (more.count, more.rot)), self.item);
        Self { item, count, rot }
    }

    pub fn weight(self) -> f32 {
        self.item.weight() * self.count as f32
    }
}

fn mixed(a: (u32, f32), b: (u32, f32)) -> (u32, f32) {
    let count = a.0 + b.0;
    (count, (a.1 * a.0 as f32 + b.1 * b.0 as f32) / count.max(1) as f32)
}

/// Add some to those of each age. Bad food stays bad, and good food good.
fn add_age(ages: &mut Vec<(u32, f32)>, new: (u32, f32)) {
    if new.0 == 0 {
        return;
    }
    let is_like = |old: &(u32, f32)| (old.1 - new.1).abs() < ALIKE && (old.1 < 1.0) == (new.1 < 1.0);
    match ages.iter_mut().find(|old| is_like(old)) {
        Some(old) => *old = mixed(*old, new),
        None => ages.push(new),
    }
    ages.sort_by_rank(|age| Reverse(age.1));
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

impl Stack {
    /// Fresh and unused. It's only one, if they don't stack: see `all`.
    pub fn new(item: Item, count: u32) -> Self {
        let state = if item.is_food() {
            State::Food { ages: if count > 0 { vec![(count, 0.0)] } else { Vec::new() } }
        } else if item.is_single() && count > 0 {
            State::Used { worn: 0, bait: None }
        } else {
            State::Plain { count }
        };
        Self { item, state }
    }

    /// As many as that, in as many stacks as it takes.
    pub fn all(item: Item, count: u32) -> Vec<Self> {
        let (stacks, each) = if item.is_single() { (count, 1) } else { (count.min(1), count) };
        (0..stacks).map(|_| Self::new(item, each)).collect()
    }

    /// The same, but all of it is this bad, if it's food.
    pub fn aged(mut self, rot: f32) -> Self {
        let count = self.count();
        if let State::Food { ages } = &mut self.state {
            *ages = Vec::new();
            add_age(ages, (count, rot));
        }
        self
    }

    /// The same, but it has been used this often, if it's one of something that wears. It isn't worn out yet.
    pub fn used(mut self, worn: u32) -> Self {
        if let Some(lasts) = self.item.durability().filter(|_| worn > 0 && self.count() == 1) {
            self.state = State::Used { worn: worn.min(lasts - 1), bait: self.bait() };
        }
        self
    }

    pub fn item(&self) -> Item {
        self.item
    }

    pub fn count(&self) -> u32 {
        match &self.state {
            State::Plain { count } => *count,
            State::Food { ages } => ages.iter().map(|age| age.0).sum(),
            State::Used { .. } => 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    /// With what's on it.
    pub fn weight(&self) -> f32 {
        self.item.weight() * self.count() as f32 + self.bait().map_or(0.0, Bait::weight)
    }

    /// How many are how bad, 0 to 1, the worst first, if it's food.
    pub fn ages(&self) -> &[(u32, f32)] {
        if let State::Food { ages } = &self.state { ages } else { &[] }
    }

    /// How bad the worst of it is, 0 to 1.
    pub fn rot(&self) -> f32 {
        self.ages().first().map_or(0.0, |age| age.1)
    }

    /// How much of it has gone bad.
    pub fn rotten(&self) -> u32 {
        self.ages().iter().filter(|age| age.1 >= 1.0).map(|age| age.0).sum()
    }

    /// How often it has been used.
    pub fn worn(&self) -> u32 {
        if let State::Used { worn, .. } = self.state { worn } else { 0 }
    }

    /// How much is left of it, 0 to 1, if it wears.
    pub fn condition(&self) -> Option<f32> {
        Some(1.0 - self.worn() as f32 / self.item.durability()? as f32)
    }

    pub fn bait(&self) -> Option<Bait> {
        if let State::Used { bait, .. } = self.state { bait } else { None }
    }

    /// Nothing but fishing rods has any.
    pub fn set_bait(&mut self, new: Option<Bait>) {
        if let State::Used { bait, .. } = &mut self.state
            && self.item == Item::FishingRod
        {
            *bait = new;
        }
    }

    /// Whether they can be in one stack.
    pub fn joins(&self, other: &Stack) -> bool {
        let is_used = |stack: &Stack| matches!(stack.state, State::Used { .. });
        self.item == other.item && !is_used(self) && !is_used(other)
    }

    /// Add what joins it.
    pub fn add(&mut self, other: Stack) {
        match (&mut self.state, other.state) {
            (State::Plain { count }, State::Plain { count: more }) => *count += more,
            (State::Food { ages }, State::Food { ages: more }) => more.into_iter().for_each(|age| add_age(ages, age)),
            _ => {}
        }
    }

    /// Take as many as that, or all there are, the oldest first.
    pub fn take(&mut self, most: u32) -> Stack {
        self.take_some(most, false)
    }

    /// The same, but those last.
    pub fn take_newest(&mut self, most: u32) -> Stack {
        self.take_some(most, true)
    }

    fn take_some(&mut self, mut most: u32, newest: bool) -> Stack {
        if most >= self.count() {
            return std::mem::replace(self, Stack::new(self.item, 0));
        }
        let mut taken = Stack::new(self.item, 0);
        match (&mut self.state, &mut taken.state) {
            (State::Food { ages }, State::Food { ages: taken }) => {
                while most > 0
                    && let Some(age) = if newest { ages.last_mut() } else { ages.first_mut() }
                {
                    let count = age.0.min(most);
                    (age.0, most) = (age.0 - count, most - count);
                    add_age(taken, (count, age.1));
                    ages.retain(|age| age.0 > 0);
                }
            }
            (State::Plain { count }, State::Plain { count: taken }) => (*count, *taken) = (*count - most, most),
            _ => {}
        }
        taken
    }

    /// Have it become something else. Food is no fresher for it, and a torch is as worn.
    pub fn turned(self, item: Item) -> Stack {
        let (count, worn) = (self.count(), self.worn());
        let mut turned = Stack::new(item, count).used(worn);
        if let (State::Food { ages }, State::Food { ages: before }) = (&mut turned.state, self.state) {
            *ages = before;
        }
        turned
    }

    /// Use it this many times, if it's one of something that wears. Returns whether that wears it out.
    pub fn wear(&mut self, by: u32) -> bool {
        let Some(lasts) = self.item.durability().filter(|_| self.count() == 1) else { return false };
        let worn = self.worn() + by;
        *self = std::mem::replace(self, Stack::new(self.item, 0)).used(worn);
        worn >= lasts
    }

    /// Let it lie for a while.
    pub fn spoil(&mut self, temperature: f32, dt: f32) {
        match &mut self.state {
            State::Food { ages } => ages.iter_mut().for_each(|age| age.1 = spoiled(self.item, age.1, temperature, dt)),
            State::Used { bait: Some(bait), .. } => bait.rot = spoiled(bait.item, bait.rot, temperature, dt),
            _ => {}
        }
    }

    /// Let it be rained on for a while, this hard.
    pub(crate) fn rain_on(&mut self, rain: f32, dt: f32) {
        if let State::Food { ages } = &mut self.state {
            ages.iter_mut().for_each(|age| age.1 = (age.1 + rain * dt / RUINING).min(1.0));
        }
    }

    /// Take off what has gone bad, as what's left of that, also if it's bait.
    pub fn take_bad(&mut self) -> Vec<Stack> {
        let mut bad = Vec::new();
        if let Some(bait) = self.bait().filter(|bait| bait.rot >= 1.0) {
            self.set_bait(None);
            bad.push(Stack::new(bait.item.gone_bad(), bait.count));
        }
        let rotten = self.rotten();
        if rotten > 0 {
            self.take(rotten);
            bad.push(Stack::new(self.item.gone_bad(), rotten));
        }
        bad
    }

    /// Up to as many as that of what's fresh are this bad. Returns how many.
    pub fn make_old(&mut self, most: u32, rot: f32) -> u32 {
        let State::Food { ages } = &mut self.state else { return 0 };
        let Some(fresh) = ages.iter_mut().find(|age| age.1 == 0.0) else { return 0 };
        let count = fresh.0.min(most);
        fresh.0 -= count;
        ages.retain(|age| age.0 > 0);
        add_age(ages, (count, rot));
        count
    }
}

/// How worn some things are, as if that were going bad, the most worn first, if any are. Of torches, only those that have burned.
pub(crate) fn wear_of(stacks: &[Stack]) -> Vec<(u32, f32)> {
    let mut all = Vec::new();
    if stacks.iter().any(|stack| stack.worn() > 0) {
        let used = stacks.iter().filter(|stack| matches!(stack.state, State::Used { .. }));
        used.filter_map(Stack::condition).for_each(|left| add_age(&mut all, (1, 1.0 - left)));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Berry, LIT_TORCH, TORCH, Vessel};

    const BERRIES: Item = Item::Berries(Berry::Blueberry);

    fn of_two_ages() -> Stack {
        let mut stack = Stack::new(BERRIES, 2);
        stack.add(Stack::new(BERRIES, 3).aged(0.5));
        stack
    }

    #[test]
    fn the_oldest_food_is_taken_first_or_last() {
        let (mut stack, mut same) = (of_two_ages(), of_two_ages());
        assert_eq!(stack.ages(), [(3, 0.5), (2, 0.0)]);
        assert_eq!((stack.take(4).ages(), stack.ages()), (&[(3, 0.5), (1, 0.0)][..], &[(1, 0.0)][..]));
        assert_eq!((same.take_newest(3).ages(), same.ages()), (&[(1, 0.5), (2, 0.0)][..], &[(2, 0.5)][..]));
    }

    #[test]
    fn what_goes_bad_comes_off_and_has_no_age() {
        let mut stack = of_two_ages();
        stack.make_old(1, 1.0);
        assert_eq!(stack.take_bad(), [Stack::new(Item::Rotten, 1)]);
        assert_eq!((stack.count(), stack.take_bad().len()), (4, 0));
        let mut milk = Stack::new(Item::Milk(Vessel::Pot), 2).aged(1.0);
        assert_eq!(milk.take_bad(), [Stack::new(Vessel::Pot.empty(), 2)]);
        assert!(milk.is_empty());
    }

    #[test]
    fn torches_stack_until_they_have_burned() {
        let fresh = Stack::new(TORCH, 5);
        let mut lit = Stack::new(TORCH, 1).turned(LIT_TORCH);
        assert!(fresh.joins(&lit.clone().turned(TORCH)), "it was only just lit");
        assert!(!lit.wear(7) && !lit.joins(&lit));
        let out = lit.turned(TORCH);
        assert!(!fresh.joins(&out) && out.worn() == 7 && out.clone().turned(LIT_TORCH).worn() == 7);
    }

    #[test]
    fn bait_is_as_heavy_and_goes_as_bad_on_a_rod() {
        let mut rod = Stack::new(Item::FishingRod, 1);
        rod.set_bait(Some(Bait::of(&Stack::new(BERRIES, 5))));
        assert!((rod.weight() - Item::FishingRod.weight() - 5.0 * BERRIES.weight()).abs() < 0.001);
        rod.spoil(15.0, 1.0);
        assert!(rod.bait().is_some_and(|bait| bait.rot > 0.0) && rod.take_bad().is_empty());
        rod.spoil(15.0, 1000.0 * DAY as f32);
        assert_eq!((rod.take_bad(), rod), (vec![Stack::new(Item::Rotten, 5)], Stack::new(Item::FishingRod, 1)));
    }

    #[test]
    fn honey_never_goes_bad() {
        // It had been going bad in older worlds.
        for rot in [0.0, 0.5, 1.0] {
            let mut honey = Stack::new(Item::Honey, 1).aged(rot);
            honey.spoil(30.0, 1000.0 * DAY as f32);
            assert_eq!(honey.rot(), 0.0);
        }
    }
}
