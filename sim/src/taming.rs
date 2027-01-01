//! How animals get tame. A wild one only takes food from someone's hand when it's hungry, so whoever wants it pens it in where
//! nothing grows, and waits. Each of its hearts takes a set amount of food to fill, and it's tame once they're all full: see
//! `tame`. However big a piece is, it fills no more than one. Most kinds have one, and those that are worth more have several. Once it's no longer hungry, it keeps what it has
//! of them, and eats on when it's hungry again.
//!
//! From the first bite on, players see its hearts, and when it's hungry. The more of them are full, the closer it
//! lets players get. Once one is, it stays where it is when the players are away, like tame ones, and isn't in a herd any more.
//! If a player hits it before it's tame, they're all empty again.
//!
//! Until it's tame, a wolf goes for players as any wild one does: if it's hungry, or they're too close. It also does if they
//! hold out meat, so whoever feeds it stays out of its reach. With each heart, one that isn't hungry lets them closer.

use crate::animals::{Animal, Kind};
use crate::ecology::HUNGRY;
use crate::young::Life;

/// How much food fills a heart, of what it needs in a day.
const HEART: f32 = 0.1;

impl Kind {
    /// How many hearts it has, which are all full once it's tame.
    pub fn hearts(self) -> u8 {
        if matches!(self, Kind::Moose | Kind::Wolf) { 5 } else { 1 }
    }
}

impl Life {
    /// Whether it's tame, or has a full heart. Then it's no longer one of the wild ones, and stays.
    pub fn is_kept(&self) -> bool {
        self.tame || self.hearts >= 1.0
    }
}

impl Animal {
    /// Whether it would take food from someone's hand if it isn't tame.
    pub(crate) fn takes_food(&self) -> bool {
        self.food < HUNGRY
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
        self.life.hearts += (fills * self.kind.species().endures / HEART).min(1.0);
        if self.life.hearts >= self.kind.hearts().into() {
            (self.life.tame, self.life.hearts, self.foe) = (true, 0.0, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::senses::Creature;
    use crate::{Cure, Item, Meat, Piece, made};
    use glam::Vec3;

    fn wild(kind: Kind, food: f32) -> Animal {
        let mut animal = Animal::at(kind, Vec3::ZERO);
        animal.food = food;
        animal
    }

    /// Feed it hay, or a wolf meat, for as long as it takes any. Returns how many pieces that were.
    fn feed(animal: &mut Animal) -> u32 {
        let fills = animal.kind.filled_by_piece(animal.kind.fodder().feeds());
        let mut pieces = 0;
        while !animal.life.tame && animal.takes_food() {
            animal.food += fills;
            animal.trust(fills);
            pieces += 1;
        }
        pieces
    }

    #[test]
    fn moose_and_wolves_take_five_hearts_of_food_and_others_one() {
        for (kind, takes) in [
            (Kind::Moose, 150..250),
            (Kind::Wolf, 2..20),
            (Kind::Deer, 5..15),
            (Kind::Sheep, 1..15),
            (Kind::Goose, 1..3),
            (Kind::Hare, 1..4),
        ] {
            let mut animal = wild(kind, 0.3);
            let pieces = feed(&mut animal);
            assert!(animal.life.tame && takes.contains(&pieces), "{kind:?} ate {pieces}");
        }
    }

    #[test]
    fn the_biggest_piece_fills_only_one_heart() {
        let mut wolf = wild(Kind::Wolf, 0.3);
        let roast = Item::Meat(Meat::Game(Piece::Large), Cure::Roast);
        for hearts in 1..5 {
            wolf.trust(Kind::Wolf.filled_by_piece(roast.feeds()));
            assert_eq!((wolf.life.hearts, wolf.life.tame), (hearts as f32, false));
        }
        wolf.trust(Kind::Wolf.filled_by_piece(roast.feeds()));
        assert!(wolf.life.tame);
    }

    #[test]
    fn it_only_takes_food_while_it_is_hungry_and_keeps_its_hearts() {
        assert_eq!(feed(&mut wild(Kind::Moose, HUNGRY)), 0);
        let heart = HEART / Kind::Moose.species().endures;
        let mut moose = wild(Kind::Moose, HUNGRY - heart * 1.5);
        feed(&mut moose);
        let had = moose.life.hearts;
        assert!((1.4..1.7).contains(&had) && !moose.life.tame, "{had}");
        assert_eq!(feed(&mut moose), 0);
        moose.food = HUNGRY - heart;
        feed(&mut moose);
        assert!(moose.life.hearts > had + 0.9);
    }

    #[test]
    fn with_each_heart_it_lets_players_closer() {
        let sim = made::sim(1, 1);
        let mut moose = Animal::at(Kind::Moose, sim.entities.me.player.pos);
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
    fn with_each_heart_a_wolf_lets_players_closer_before_it_charges() {
        for (hearts, tame, far, charges) in
            [(0.0, false, 3.5, true), (2.0, false, 3.5, false), (2.0, false, 2.0, true), (0.0, true, 0.5, false)]
        {
            let mut sim = made::sim(1, 1);
            sim.time = 1.5 * crate::DAY;
            let mut wolf = Animal::at(Kind::Wolf, sim.entities.me.player.pos + Vec3::X * far);
            (wolf.food, wolf.life.hearts, wolf.life.tame) = (0.95, hearts, tame);
            sim.animals.spawning = false;
            sim.entities.animals = vec![wolf].into();
            (0..4).for_each(|_| sim.tick_animals());
            assert_eq!(sim.entities.animals[0].foe.is_some(), charges, "{hearts} hearts, tame: {tame}, {far} off");
        }
    }

    #[test]
    fn a_hit_empties_its_hearts() {
        use crate::damage::{Actor, Harm};
        use crate::senses::Who;
        let mut sim = made::sim(1, 1);
        let mut moose = Animal::at(Kind::Moose, sim.entities.me.player.pos);
        moose.life.hearts = 3.0;
        sim.entities.animals = vec![moose].into();
        let (by, harm) = (sim.entities.me.id, Harm::weapon(0.1, sim.entities.me.player.pos, Vec3::X));
        let animal = Who::Animal(sim.entities.animals[0].id);
        sim.turn().hurt(Actor::Player(by), animal, harm);
        let life = sim.entities.animals[0].life;
        assert_eq!((life.hearts, life.is_kept()), (0.0, false));
    }

    #[test]
    fn players_see_when_one_that_was_fed_is_hungry_again() {
        let mut moose = wild(Kind::Moose, 0.6);
        assert!(!moose.wants_food(), "nobody has fed it yet");
        moose.life.hearts = 1.0;
        assert!(moose.wants_food());
        moose.food = HUNGRY;
        assert!(!moose.wants_food());
    }
}
