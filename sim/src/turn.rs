//! What someone can do in their turn. They have what's around them and the others apart from each other, and from themselves, so
//! that they can change all three: a wolf bites a deer in its turn, and that hurts it at once.

use crate::dragons::Bolt;
use crate::players::Players;
use crate::{Animal, Apart, Boat, Drop, List, PlayerId, Setting, Sim, Sled};
use std::ops::{Deref, DerefMut};

/// All that moves but the animal whose turn it is, if it's one's.
pub(crate) struct AllOthers<'a> {
    pub me: &'a mut Players,
    pub animals: Apart<'a, Animal>,
    /// Those that doze while everyone sleeps.
    pub aside: &'a [Animal],
    pub sleds: &'a mut List<Sled>,
    pub boats: &'a mut List<Boat>,
    pub drops: &'a mut Vec<Drop>,
    pub bolts: &'a mut Vec<Bolt>,
}

/// Someone's turn. It's read as what's around them.
pub(crate) struct Turn<'a> {
    pub entities: AllOthers<'a>,
    pub around: &'a mut Setting,
}

impl Deref for Turn<'_> {
    type Target = Setting;

    #[inline]
    fn deref(&self) -> &Setting {
        self.around
    }
}

impl DerefMut for Turn<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Setting {
        self.around
    }
}

impl Sim {
    /// The turn of a player, or of nobody in particular.
    pub(crate) fn turn(&mut self) -> Turn<'_> {
        let crate::Entities { me, animals, aside, sleds, boats, drops, bolts, .. } = &mut self.entities;
        let entities = AllOthers { me, animals: Apart::all(animals), aside, sleds, boats, drops, bolts };
        Turn { entities, around: &mut self.around }
    }

    /// One of `Entities::animals`, and its turn.
    pub(crate) fn turn_of(&mut self, i: usize) -> (&mut Animal, Turn<'_>) {
        let crate::Entities { me, animals, aside, sleds, boats, drops, bolts, .. } = &mut self.entities;
        let (animal, animals) = Apart::of(animals, i);
        let entities = AllOthers { me, animals, aside, sleds, boats, drops, bolts };
        (animal, Turn { entities, around: &mut self.around })
    }
}

impl Turn<'_> {
    /// Do something as if it were a player's turn. None if they aren't here.
    pub(crate) fn as_player<T>(&mut self, id: PlayerId, what: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let before = self.entities.me.pass_to(id)?;
        let done = what(self);
        self.entities.me.pass_back(before);
        Some(done)
    }
}

#[cfg(test)]
mod tests {
    use crate::animals::{Biter, Kind};
    use crate::damage::Harm;
    use crate::senses::Who;
    use crate::{Animal, made};
    use glam::Vec3;

    #[test]
    fn what_one_does_in_its_turn_is_done_at_once() {
        let mut sim = made::sim(1, 1);
        let at = sim.entities.me.player.pos;
        for kind in [Kind::Wolf, Kind::Deer] {
            let mut animal = Animal::at(kind, at);
            animal.food = 0.3;
            sim.entities.animals.push(animal);
        }
        let me = sim.entities.me.id;
        let deer = sim.entities.animals[1].id;
        let (wolf, mut turn) = sim.turn_of(0);
        for victim in [Who::Animal(deer), Who::Player(me)] {
            let bite = Harm::bite(Biter::of(wolf, 1000.0), Vec3::ZERO);
            turn.strike(wolf, victim, bite);
        }
        assert!(wolf.food > 0.3, "it has eaten");
        assert!(turn.entities.animals.get_mut(1).unwrap().is_dead());
        assert!(turn.entities.me.player.is_dead());
    }
}
