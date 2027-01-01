//! How much food feeds, in kcal: each has one number, for players and all animals, wherever they get it. A plant is worth
//! what's harvested from it, and what hunters catch goes by one table for real animals and those that are only numbers:
//! `KINDS`. How full food makes an animal goes by how much it needs, and by its `Species::efficiency`.

use crate::animals::Kind;
use crate::ecology::PECKISH;
use crate::regions::real;
use crate::young::Life;
pub use taiga_matter::feeding::*;

/// How many bites an animal eats in a day, whatever its size, where there's enough for whole ones.
const BITES: f32 = 20.0;

impl Kind {
    /// How many kcal it eats at most in one bite of what grows: the more it needs in a day, the more.
    pub(crate) fn bite_of_plants(self) -> f32 {
        self.must_eat() / BITES
    }

    /// The same of fodder, all of which it eats: see `filled_by_piece`.
    pub(crate) fn bite_of_fodder(self) -> f32 {
        1.0 / (BITES * self.species().endures * self.filled_by_piece(1.0))
    }

    /// How many kcal of food it has to eat in a day, if it catches nothing.
    pub(crate) fn must_eat(self) -> f32 {
        real::needs(self) / (self.species().efficiency * real::gets(self))
    }

    /// How much fuller food with so many kcal makes it, 0 to 1: the bigger it is, the less.
    pub(crate) fn filled_by(self, kcal: f32) -> f32 {
        kcal / (self.must_eat() * self.species().endures)
    }

    /// How much fuller a piece of food that it's given makes it, 0 to 1. It eats all of that, where a small one leaves most of
    /// a plant, so that it takes as much to keep one as what a wild one uses up. Hunters are given meat, which is worth as much
    /// to them as what they catch.
    pub(crate) fn filled_by_piece(self, kcal: f32) -> f32 {
        if self.species().hunts.is_some() { self.filled_by_catch(kcal) } else { self.filled_by(kcal) / self.uses_up() }
    }

    /// How much of food with so many kcal one that's this full eats, 0 to 1: a rat leaves most of a big piece.
    pub(crate) fn eats_of(self, kcal: f32, full: f32) -> f32 {
        ((1.0 - full) / self.filled_by(kcal)).clamp(0.0, 1.0)
    }

    /// How likely a plant is gone once one ate from it: as much goes missing as it eats. A small one leaves most of it.
    pub(crate) fn uses_up(self) -> f32 {
        self.species().efficiency.min(1.0)
    }

    /// How much fuller what it caught makes it, with so many kcal.
    pub(crate) fn filled_by_catch(self, kcal: f32) -> f32 {
        kcal / (real::needs(self) * self.species().endures)
    }

    /// How many kcal of food make it full, of what fills it best: those that hunt may live on plants too.
    pub(crate) fn takes_to_fill(self) -> f32 {
        let plants = self.uses_up() / self.filled_by(1.0);
        if self.species().hunts.is_some() { plants.min(1.0 / self.filled_by_catch(1.0)) } else { plants }
    }

    /// How full it gets at most, where 1 is as much as others eat at once. In caves, what's caught is big and hunters need
    /// little, so they live off the biggest until it's gone. Otherwise they'd waste most of it, and hunt far more than far away.
    pub(crate) fn holds(self) -> f32 {
        let biggest = if self.lives_in_caves() { real::biggest_prey(self) } else { 0.0 };
        (PECKISH + self.filled_by_catch(biggest)).max(1.0)
    }

    /// How much an animal is worth to whatever catches it, in kcal: as much as if both were only numbers.
    pub(crate) fn worth(self, life: &Life) -> f32 {
        real::kcal_in(self) * self.grown(life)
    }

    /// How many kcal are in one's body and in its stomach, if it's this full.
    pub(crate) fn kcal_with(self, life: &Life, food: f32) -> f32 {
        self.worth(life) + food * self.takes_to_fill()
    }

    /// How many are in one of its eggs: some of what that took of its mother.
    pub(crate) fn kcal_in_egg(self) -> f32 {
        self.species().young.costs * self.species().yields.young * self.takes_to_fill()
    }

    /// How much of a grown one it is. Of a dragon, which starts out as big as a bear, how many times one that has just hatched.
    pub(crate) fn grown(self, life: &Life) -> f32 {
        if self == Kind::IceDragon { life.size(self).powi(3) } else { life.grown_up() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Item;
    use crate::animals::Animal;

    use crate::eating::Mouthful;

    #[test]
    fn small_animals_eat_only_some_of_a_big_piece() {
        let rat = 1.0 / Kind::Rat.filled_by(1.0);
        assert!((Kind::Rat.eats_of(10_000.0, 0.0) - rat / 10_000.0).abs() < 1e-5 && rat < 2000.0);
        assert!((Kind::Rat.eats_of(rat, 0.5) - 0.5).abs() < 1e-5);
        assert_eq!([(10.0, 0.0), (rat, 1.0)].map(|(kcal, full)| Kind::Rat.eats_of(kcal, full)), [1.0, 0.0]);
    }

    #[test]
    fn food_has_as_many_kcal_for_players_as_for_animals() {
        for item in Item::all() {
            assert!(item.food().is_none_or(|food| food == item.feeds()), "{item:?}");
            let is_eaten = item.keeps().is_some() || Kind::Deer.likes(item) || item.is_bait();
            assert!(!is_eaten || item.feeds() > 0.0, "{item:?}");
        }
    }

    #[test]
    fn whatever_is_hunted_is_worth_something_and_its_young_less() {
        let grown = Life::default();
        let half = Life { age: grown.age / 2.0, ..grown };
        for kind in Kind::ALL.into_iter().filter(|k| k.is_hunted()) {
            let [young, grown] = [half, grown].map(|life| kind.worth(&life));
            assert!(grown > 0.0 && (young / grown - 0.5).abs() < 1e-4, "{kind:?}: {young}, {grown}");
        }
    }

    #[test]
    fn small_animals_use_up_fewer_plants_than_big_ones() {
        let uses = [Kind::Beetle, Kind::Rat, Kind::Hare, Kind::Deer, Kind::Bear].map(Kind::uses_up);
        assert!(0.0 < uses[0] && uses.is_sorted() && uses[2] < 0.5 && uses[3] == 1.0, "{uses:?}");
    }

    #[test]
    fn as_many_bites_last_any_animal_for_a_day() {
        for kind in Kind::ALL.into_iter().filter(|k| k.forages()) {
            let day = 1.0 / kind.species().endures;
            let bites = [kind.filled_by(kind.bite_of_plants()), kind.filled_by_piece(kind.bite_of_fodder())];
            assert!(bites.iter().all(|fills| (fills * BITES / day - 1.0).abs() < 1e-3), "{kind:?}: {bites:?}");
        }
        let bites = [Kind::Rat, Kind::Hare, Kind::Deer, Kind::Moose].map(Kind::bite_of_plants);
        assert!(bites.is_sorted() && (bites[3] / bites[2] - 4.0).abs() < 0.1, "{bites:?}");
    }

    #[test]
    fn a_dragon_lives_on_a_deer_for_over_two_days() {
        let days =
            Kind::IceDragon.filled_by_catch(Kind::Deer.worth(&Life::default())) * Kind::IceDragon.species().endures;
        assert!((2.0..3.0).contains(&days), "{days}");
    }

    #[test]
    fn hunters_in_caves_waste_nothing_of_what_they_catch() {
        for kind in [Kind::Salamander, Kind::CaveSpider] {
            let mut hunter = Animal::at(kind, glam::Vec3::ZERO);
            hunter.food = PECKISH;
            let kcal = Kind::Beetle.worth(&Life::default());
            crate::ecology::feast(kind, Mouthful::of(kcal), std::iter::once(&mut hunter));
            let food = hunter.food;
            assert!((food - PECKISH - kind.filled_by_catch(kcal)).abs() < 1e-4, "{kind:?} {food}");
        }
        assert_eq!([Kind::Wolf, Kind::Owl, Kind::Bat, Kind::Beetle].map(Kind::holds), [1.0; 4]);
    }

    #[test]
    fn the_bigger_a_hunter_is_the_less_full_the_same_meat_makes_it() {
        let hunters = [Kind::Salamander, Kind::Owl, Kind::Wolf, Kind::Bear, Kind::IceDragon];
        assert!(hunters.map(|kind| kind.filled_by_catch(3600.0)).is_sorted_by(|a, b| a > b));
    }
}
