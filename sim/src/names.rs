//! What tame animals are called. Anyone can name one, or call it something else, and everyone sees it.

use crate::character::checked_name;
use crate::{Animal, Sim};

impl Sim {
    /// The tame animal that's looked at, by its `tag`, if the button that uses things would name it: when what's in hand
    /// is of no use to it or anything else, and there's no sled to tie to it or to take from it.
    pub fn to_name(&self) -> Option<u32> {
        let is_free = self.is_up()
            && self.entities.me.sleep.is_none()
            && self.entities.me.line.is_none()
            && !self.entities.me.hands.takes_aim();
        let does_else = || self.click_on_animal().is_some() || self.uses_held() || self.clicks_shield();
        let animal = &self.entities.animals[self.animal_in_reach().filter(|_| is_free)?];
        (self.can_be_named(animal) && !does_else()).then_some(animal.tag)
    }

    /// Whether the animal with this `tag` is still there to be named.
    pub fn is_nameable(&self, tag: u32) -> bool {
        self.entities.animals.iter().any(|a| a.tag == tag && self.can_be_named(a))
    }

    fn can_be_named(&self, animal: &Animal) -> bool {
        // Those that can't be told apart yet are only just there.
        animal.life.tame && !animal.is_dead() && animal.tag != 0
    }

    /// What an animal is called, if it's anything.
    pub fn name_of(&self, animal: &Animal) -> Option<&str> {
        self.names.get(&animal.life.id).filter(|_| self.can_be_named(animal)).map(String::as_str)
    }

    /// Call the animal with this `tag` that from now on, or nothing.
    pub(crate) fn name_animal(&mut self, tag: u32, name: &str) {
        if let Some(i) = self.entities.animals.iter().position(|a| a.tag == tag && self.can_be_named(a)) {
            self.give_name(i, name);
        }
    }

    /// The same for one of `entities.animals`, whether it's tame or not.
    pub fn give_name(&mut self, i: usize, name: &str) {
        self.tagged(i);
        let id = self.around.animals.ecology.name(&mut self.entities.animals[i].life);
        match checked_name(name) {
            name if name.is_empty() => self.names.remove(&id),
            name => self.names.insert(id, name),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Kind;
    use crate::sleds::Puller;
    use crate::{Action, Block, Item, Sled, made};
    use glam::Vec3;

    /// Someone who looks at a tame animal.
    fn before(kind: Kind) -> Sim {
        let mut sim = made::sim(1, 1);
        (sim.entities.me.player.yaw, sim.entities.me.player.pitch) = (0.0, -0.4);
        let ahead = sim.entities.me.player.look_direction().with_y(0.0).normalize();
        let mut animal = Animal::at(kind, sim.entities.me.player.pos + ahead * 1.5);
        (animal.life.tame, animal.tag) = (true, 7);
        sim.entities.animals = vec![animal];
        sim
    }

    fn called(sim: &Sim) -> Option<&str> {
        sim.name_of(&sim.entities.animals[0])
    }

    #[test]
    fn only_a_tame_one_that_lives_is_named() {
        let mut sim = before(Kind::Deer);
        assert_eq!(sim.to_name(), Some(7));
        sim.entities.animals[0].life.tame = false;
        assert_eq!(sim.to_name(), None);
        sim.act(&Action::NameAnimal(7, "Rudolf".into()));
        assert!(sim.names.is_empty(), "it's wild");
        (sim.entities.animals[0].life.tame, sim.entities.animals[0].health) = (true, 0.0);
        assert!(sim.to_name().is_none() && !sim.is_nameable(7));
    }

    #[test]
    fn what_the_button_did_before_comes_first() {
        let with = |kind, item| {
            let mut sim = before(kind);
            sim.entities.me.inventory.add(item, 1);
            assert_eq!(sim.entities.me.inventory.held(), Some(item));
            sim.to_name().is_some()
        };
        assert!(!with(Kind::Deer, Item::Fiber) && !with(Kind::Goose, Item::Grain), "it's fed");
        assert!(!with(Kind::Deer, Item::Bucket), "it's milked");
        assert!(!with(Kind::Deer, Item::Block(Block::Planks)), "they're placed");
        assert!(with(Kind::Goose, Item::Bucket) && with(Kind::Deer, Item::Hatchet));

        // Also with nothing behind it to place them on.
        let mut sim = before(Kind::Deer);
        sim.entities.me.player.pitch = 0.0;
        sim.entities.animals[0].pos.y = sim.entities.me.player.pos.y + 0.5;
        assert!(sim.target().is_none() && sim.to_name().is_some());
        sim.entities.me.inventory.add(Item::Block(Block::Planks), 1);
        assert_eq!(sim.to_name(), None);

        let mut sim = before(Kind::Deer);
        sim.entities.sleds.push(Sled::at(sim.entities.me.player.pos + Vec3::NEG_X * 3.0, 0.0));
        for (id, puller) in [(0, Puller::Player(sim.entities.me.id)), (3, Puller::Animal(3))] {
            (sim.entities.animals[0].life.id, sim.entities.sleds[0].ropes) = (id, vec![puller]);
            assert_eq!(sim.to_name(), None, "it's tied to the sled, or untied");
        }
    }

    #[test]
    fn it_can_be_called_something_else_or_nothing() {
        let mut sim = before(Kind::Goose);
        for (name, then) in [("Ada", Some("Ada")), ("  Ida\n", Some("Ida")), (" ", None)] {
            sim.act(&Action::NameAnimal(7, name.into()));
            assert_eq!(called(&sim), then);
        }
    }

    #[test]
    fn a_name_is_kept_when_the_world_is_saved() {
        let mut sim = before(Kind::Deer);
        sim.act(&Action::NameAnimal(7, "Rudolf".into()));
        let save = sim.save().reread().unwrap();
        let mut again = Sim::load_on(&save, 1, Some(made::land(1))).unwrap();
        again.tagged(0);
        assert_eq!(called(&again), Some("Rudolf"));
    }
}
