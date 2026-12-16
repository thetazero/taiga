//! Tame deer give milk, into a pot or a bucket. They make it of what they eat, as long as they have young that aren't
//! grown. It's to drink, or in a fire it becomes cheese, which keeps.

use crate::animals::Kind;
use crate::ecology::Roamer;
use crate::hash::HashSet;
use crate::sound::Material;
use crate::{Block, Item, Sim, Sound};
use serde::{Deserialize, Serialize};

/// How much milk one that's fed makes in a day, of the most that it has, and how much food all of that takes: about two
/// thirds of what it eats in a day besides.
const A_DAY: f32 = 1.0;
const COSTS: f32 = 0.1;
/// It makes some as long as it has at least this much food in it.
const FED: f32 = 0.5;
/// How much hunger a potful stills.
const POTFUL: f32 = 15.0;
/// Float sums fall a little short.
const ROUNDING: f32 = 1e-3;

/// What milk is carried in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Vessel {
    /// Of fired clay.
    Pot,
    /// Of copper.
    Bucket,
}

impl Vessel {
    pub const ALL: [Self; 2] = [Vessel::Pot, Vessel::Bucket];

    pub fn empty(self) -> Item {
        match self {
            Vessel::Pot => Item::Block(Block::Pot),
            Vessel::Bucket => Item::Bucket,
        }
    }

    /// How many potfuls fit in it. A deer has two at most.
    pub(crate) fn potfuls(self) -> u32 {
        match self {
            Vessel::Pot => 1,
            Vessel::Bucket => 2,
        }
    }

    /// How much hunger the milk in it stills.
    pub(crate) fn feeds(self) -> f32 {
        POTFUL * self.potfuls() as f32
    }

    /// How much of the milk that a deer has at most fills it.
    fn takes(self) -> f32 {
        self.potfuls() as f32 / Vessel::Bucket.potfuls() as f32
    }
}

impl Item {
    /// Which one it is, if milk can go in it.
    pub(crate) fn vessel(self) -> Option<Vessel> {
        Vessel::ALL.into_iter().find(|vessel| vessel.empty() == self)
    }

    /// What's left when what's in it is used up.
    pub(crate) fn emptied(self) -> Option<Self> {
        match self {
            Item::Milk(vessel) => Some(vessel.empty()),
            _ => None,
        }
    }

    /// What it is once it has gone bad. Milk is poured out.
    pub fn gone_bad(self) -> Self {
        self.emptied().unwrap_or(Item::Rotten)
    }
}

impl Kind {
    fn gives_milk(self) -> bool {
        self == Kind::Deer
    }
}

/// Let tame ones that have young make milk for this many days. What wild ones make, their young drink.
pub(crate) fn make(roamers: &mut [Roamer], days: f32) {
    let nursed: HashSet<u32> =
        roamers.iter().filter(|r| r.life.is_young() && r.health > 0.0).map(|r| r.life.mother).collect();
    for r in roamers.iter_mut().filter(|r| r.kind.gives_milk() && r.life.tame && r.life.id > 0) {
        if r.food > FED && !r.life.is_young() && nursed.contains(&r.life.id) {
            let made = (A_DAY * days).min(1.0 - r.life.milk).max(0.0);
            r.life.milk += made;
            r.food -= made * COSTS;
        }
    }
}

impl Sim {
    /// The animal that's looked at, if it's one to milk, and what's in hand to milk it into.
    pub(crate) fn to_milk(&self) -> Option<(usize, Vessel)> {
        let vessel = self.inventory.held().and_then(Item::vessel)?;
        let is_milked = |i: &usize| {
            let animal = &self.animals.all[*i];
            animal.kind.gives_milk() && animal.life.tame && !animal.is_young()
        };
        self.animal_in_reach().filter(is_milked).map(|i| (i, vessel))
    }

    /// Milk the animal that's looked at, if there's a pot or a bucket in hand, and it has enough to fill that. Returns
    /// whether it's one to milk at all.
    pub(crate) fn milk(&mut self, pressed: bool) -> bool {
        let Some((i, vessel)) = self.to_milk() else { return false };
        let has_enough = self.animals.all[i].life.milk + ROUNDING >= vessel.takes();
        if pressed && has_enough && self.inventory.take(vessel.empty(), 1) {
            let animal = &mut self.animals.all[i];
            animal.life.milk = (animal.life.milk - vessel.takes()).max(0.0);
            let at = animal.middle();
            self.inventory.add(Item::Milk(vessel), 1);
            self.hands.swing = Some(0.0);
            self.make_noise(Sound::Place(Material::Water), at);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::young::Life;
    use glam::Vec2;

    /// How much milk a deer has after a day, and how much less food.
    fn after_a_day(food: f32, tame: bool) -> (f32, f32) {
        let deer = |life, food| {
            let kind = Kind::Deer;
            Roamer {
                kind,
                pos: Vec2::ZERO.into(),
                food,
                health: 1.0,
                hibernating: false,
                life,
                near: None,
                carries: None,
            }
        };
        let mother = deer(Life { id: 1, tame, ..Life::default() }, food);
        let mut all = [mother, deer(Life { age: 0.0, mother: 1, tame, ..Life::default() }, 0.9)];
        (0..40).for_each(|_| make(&mut all, 1.0 / 32.0));
        assert_eq!(all[1].life.milk, 0.0);
        (all[0].life.milk, food - all[0].food)
    }

    #[test]
    fn milk_takes_food() {
        let (milk, food) = after_a_day(0.9, true);
        assert!((milk - 1.0).abs() < ROUNDING && (food - COSTS).abs() < ROUNDING, "{milk}, {food}");
        assert_eq!(after_a_day(FED, true), (0.0, 0.0));
        assert_eq!(after_a_day(0.9, false), (0.0, 0.0));
    }

    #[test]
    fn only_those_with_young_that_live_make_milk() {
        let deer = |life, health| {
            let kind = Kind::Deer;
            Roamer {
                kind,
                pos: Vec2::ZERO.into(),
                food: 0.9,
                health,
                hibernating: false,
                life,
                near: None,
                carries: None,
            }
        };
        let mother = deer(Life { id: 1, tame: true, ..Life::default() }, 1.0);
        let fawn = |mother, health| deer(Life { age: 0.0, mother, tame: true, ..Life::default() }, health);
        for (young, makes) in [(fawn(1, 1.0), true), (fawn(2, 1.0), false), (fawn(1, 0.0), false)] {
            let mut all = [mother.clone(), young];
            make(&mut all, 0.1);
            assert_eq!(all[0].life.milk > 0.0, makes);
        }
    }
}
