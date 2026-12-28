//! How animals get tame. A wild one only takes food from someone's hand when it's hungry, so whoever wants it pens it in where
//! nothing grows, and waits. Each meal fills one of its hearts, and it's tame once they're all full: see `tame`. That takes one
//! meal of most kinds, and several of those that are worth more. After each, it's a while until it takes the next.
//!
//! From the first bite on, players see its hearts, and when it's hungry again. The more of them are full, the closer it
//! lets players get. Once one is, it stays where it is when the players are away, like tame ones, and isn't in a herd any more.
//! If a player hits it, they're all empty again.

use crate::animals::{Animal, Kind};
use crate::ecology::HUNGRY;
use crate::young::Life;

/// How much food a meal is, of what it needs in a day. It's far less than what it lacks, so that it's no work to feed a moose.
const MEAL: f32 = 0.1;
/// For how many days it takes no more after one.
const SATED: f32 = 0.5;

impl Kind {
    /// How many meals it takes until it's tame, which is how many hearts it has.
    pub fn hearts(self) -> u8 {
        if matches!(self, Kind::Moose | Kind::Wolf) { 5 } else { 1 }
    }
}

impl Life {
    /// Whether it's tame, or has had a whole meal from someone's hand. Then it's no longer one of the wild ones, and stays.
    pub fn is_kept(&self) -> bool {
        self.tame || self.hearts >= 1.0
    }

    pub(crate) fn turn_wild(&mut self) {
        (self.tame, self.hearts, self.sated) = (false, 0.0, 0.0);
    }
}

impl Animal {
    /// Whether it would take food from someone's hand if it isn't tame.
    pub(crate) fn takes_food(&self) -> bool {
        // It finishes a meal that it began when it was just hungry enough.
        let rest = if self.life.hearts.fract() > 0.0 { MEAL / self.kind.species().endures } else { 0.0 };
        self.life.sated <= 0.0 && self.food < HUNGRY + rest
    }

    /// How near it lets players come, of how near a wild one does: 1 is as wary as that, and 0 is tame.
    pub(crate) fn shyness(&self) -> f32 {
        if self.life.tame { 0.0 } else { 1.0 - self.life.hearts.floor() / f32::from(self.kind.hearts()) }
    }

    /// It ate a piece from someone's hand that made it this much fuller.
    pub(crate) fn trust(&mut self, fills: f32) {
        if self.life.tame {
            return;
        }
        let had = self.life.hearts.floor();
        // However much there's in a piece, it's one meal.
        self.life.hearts = (self.life.hearts + fills * self.kind.species().endures / MEAL).min(had + 1.0);
        if self.life.hearts > had && self.life.hearts.fract() == 0.0 {
            self.life.sated = SATED;
        }
        if self.life.hearts >= self.kind.hearts().into() {
            (self.life.tame, self.life.hearts, self.life.sated) = (true, 0.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::senses::Creature;
    use crate::{Item, made};
    use glam::Vec3;

    fn wild(kind: Kind, food: f32) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        animal.food = food;
        animal
    }

    /// Feed it hay for as long as it takes any. Returns how many pieces that were.
    fn feed(animal: &mut Animal) -> u32 {
        let fills = animal.kind.filled_by_piece(Item::Fiber.feeds());
        let mut pieces = 0;
        while !animal.life.tame && animal.takes_food() {
            animal.food += fills;
            animal.trust(fills);
            pieces += 1;
        }
        pieces
    }

    #[test]
    fn moose_take_five_meals_and_others_one() {
        for (kind, meals, hay) in [
            (Kind::Moose, 5, 30..60),
            (Kind::Deer, 1, 5..15),
            (Kind::Sheep, 1, 1..15),
            (Kind::Goose, 1, 1..3),
            (Kind::Hare, 1, 1..4),
        ] {
            let mut animal = wild(kind, 0.6);
            for meal in 1..=meals {
                assert!(!animal.life.tame, "{kind:?} before meal {meal}");
                let pieces = feed(&mut animal);
                assert!(hay.contains(&pieces), "{kind:?} ate {pieces}");
                assert!(animal.life.tame || animal.life.hearts == meal as f32);
                assert_eq!(feed(&mut animal), 0, "it isn't hungry");
                animal.life.sated = 0.0;
            }
            assert!(animal.life.tame, "{kind:?}");
        }
    }

    #[test]
    fn a_wild_one_only_takes_food_when_it_is_hungry() {
        assert!(!wild(Kind::Deer, HUNGRY + 0.01).takes_food() && wild(Kind::Deer, HUNGRY - 0.01).takes_food());
        // Also the rest of a meal.
        let mut moose = wild(Kind::Moose, HUNGRY - 1e-4);
        feed(&mut moose);
        assert_eq!(moose.life.hearts, 1.0);
        assert!(moose.food > HUNGRY);
    }

    #[test]
    fn a_big_piece_is_only_one_meal() {
        let mut moose = wild(Kind::Moose, 0.5);
        moose.trust(0.5);
        assert_eq!(moose.life.hearts, 1.0);
    }

    #[test]
    fn with_each_heart_it_lets_players_closer() {
        let sim = made::sim(1, 1);
        let mut moose = Animal::at(Kind::Moose, sim.player.pos);
        let player = Creature::player(sim.everyone().next().unwrap());
        let mut lets = |hearts: u8| {
            moose.life.hearts = hearts.into();
            let fears = |far: &i32| {
                let there = Creature { pos: moose.pos + Vec3::X * *far as f32 * 0.1, noise: 10.0, ..player };
                moose.hears_any(&[there]).is_some()
            };
            (0..200).take_while(fears).count()
        };
        let all: Vec<_> = (0..5).map(&mut lets).collect();
        assert!(all.windows(2).all(|w| w[1] < w[0]) && all[4] > 0, "{all:?}");
    }

    #[test]
    fn a_hit_empties_its_hearts() {
        use crate::damage::{Harm, Victim};
        let mut sim = made::sim(1, 1);
        let mut moose = Animal::at(Kind::Moose, sim.player.pos);
        (moose.life.hearts, moose.life.sated) = (3.0, 0.3);
        sim.animals.all = vec![moose];
        sim.harm(Victim::Animal(0), Harm::weapon(0.1, sim.id, sim.player.pos, Vec3::X));
        let life = sim.animals.all[0].life;
        assert_eq!((life.hearts, life.sated, life.is_kept()), (0.0, 0.0, false));
    }

    #[test]
    fn players_see_when_one_that_was_fed_is_hungry_again() {
        let mut moose = wild(Kind::Moose, 0.6);
        assert!(!moose.wants_food(), "nobody has fed it yet");
        moose.life.hearts = 1.0;
        assert!(moose.wants_food());
        moose.life.sated = 0.1;
        assert!(!moose.wants_food());
    }
}
