//! How many animals there are, and where, for whoever runs a server. Nothing in the game goes by this.
//!
//! Those on loaded land are real, and all others numbers: see `regions`. The few of those that wait for room to become real are
//! counted by where that would be. Eggs aren't counted, nor geese that only fly by.

use crate::animals::{Animal, Kind};
use crate::regions::Regions;
use crate::regions::real::number;
use crate::{Flat, Sim};

/// How many of a kind there are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Count {
    pub kind: Kind,
    /// On loaded land, and how many of those are tame.
    pub near: usize,
    pub tame: usize,
    /// On all other land. That's rarely a whole number.
    pub far: f64,
}

/// One on loaded land.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Near {
    /// As the game shows it.
    pub at: [f32; 3],
    pub tame: bool,
}

/// Some on land that isn't loaded.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Far {
    /// About where, along x and z: it's in the middle of a square of `regions::SIDE` chunks that they're anywhere in.
    pub at: [f32; 2],
    pub count: f32,
}

impl Sim {
    /// How many there are of each kind, in the order of `Kind::ALL`.
    pub fn count_animals(&self) -> Vec<Count> {
        let mut all = Kind::ALL.map(|kind| Count { kind, near: 0, tame: 0, far: 0.0 });
        for animal in self.real_animals() {
            let count = &mut all[animal.kind as usize];
            count.near += 1;
            count.tame += usize::from(animal.life.tame);
        }
        let numbers = self.populations.regions().map(Regions::counts);
        for count in &mut all {
            let number = numbers.zip(number(count.kind)).map_or(0.0, |(numbers, kind)| numbers[kind]);
            count.far = number + self.others_far(count.kind).count() as f64;
        }
        all.into()
    }

    /// Those on loaded land, and geese of this world that fly off from there, or are about to land.
    fn real_animals(&self) -> impl Iterator<Item = &Animal> {
        let flocks = self.animals.flocks.iter().filter(|flock| flock.lives_here || flock.goal.is_some());
        self.entities.living().chain(flocks.flat_map(|flock| &flock.geese))
    }

    /// Where those of a kind are that are real.
    pub fn near_animals(&self, kind: Kind) -> impl Iterator<Item = Near> {
        let all = self.real_animals().filter(move |animal| animal.kind == kind);
        all.map(|animal| Near { at: animal.pos.raw().into(), tame: animal.life.tame })
    }

    /// Where all others of that kind are. The same place may come several times.
    pub fn far_animals(&self, kind: Kind) -> impl Iterator<Item = Far> {
        let numbers = self.populations.regions().zip(number(kind));
        let numbers = numbers.into_iter().flat_map(|(regions, kind)| regions.places_of(kind));
        let all = numbers.chain(self.others_far(kind).map(|at| (at, 1.0)));
        all.map(|(at, count)| Far { at: at.raw().into(), count })
    }

    /// Where those are that aren't real, but no numbers either: who waits for room, and ice dragons, each of which is there,
    /// wherever it is.
    fn others_far(&self, kind: Kind) -> impl Iterator<Item = Flat> {
        let dragons = self.animals.ecology.dragons.iter().filter(move |dragon| dragon.kind == kind);
        self.populations.waiting_for_room(kind).chain(dragons.map(|dragon| dragon.pos.xz()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geese::Flock;
    use crate::made;
    use glam::Vec3;

    #[test]
    fn those_near_and_far_are_counted_by_kind() {
        let mut sim = made::sim(1, 1);
        sim.entities.animals.clear();
        for kind in [Kind::Hare, Kind::Moose, Kind::Hare] {
            sim.entities.animals.push(Animal::at(kind, Vec3::new(3.0, 70.0, -5.0)));
        }
        sim.entities.animals[0].life.tame = true;
        // One that isn't yet tame is still wild.
        sim.entities.animals[2].life.hearts = 1.0;
        // One that's dead is no longer there.
        let mut dead = Animal::at(Kind::Hare, Vec3::ZERO);
        (dead.health, dead.dead_for) = (0.0, 1.0);
        sim.entities.animals.push(dead);
        sim.animals.ecology.dragons = vec![Animal::at(Kind::IceDragon, Vec3::new(-900.0, 90.0, 400.0))];
        sim.populations.let_come(Kind::Hare, glam::Vec2::new(40.0, 50.0).into(), 2);

        let counts = sim.count_animals();
        let of = |kind| *counts.iter().find(|count| count.kind == kind).unwrap();
        assert_eq!(of(Kind::Hare), Count { kind: Kind::Hare, near: 2, tame: 1, far: 2.0 });
        assert_eq!(of(Kind::Moose), Count { kind: Kind::Moose, near: 1, tame: 0, far: 0.0 });
        assert_eq!(of(Kind::IceDragon), Count { kind: Kind::IceDragon, near: 0, tame: 0, far: 1.0 });
        let at = sim.entities.animals[1].pos.raw().into();
        assert_eq!(sim.near_animals(Kind::Moose).collect::<Vec<_>>(), [Near { at, tame: false }]);
        let far: Vec<_> = sim.far_animals(Kind::IceDragon).collect();
        // As tests also run with other coordinates: see `torus::start`.
        let at = sim.animals.ecology.dragons[0].pos.xz().raw().into();
        assert_eq!(far, [Far { at, count: 1.0 }]);
    }

    #[test]
    fn geese_in_the_air_count_unless_they_only_fly_by() {
        let mut sim = made::sim(1, 1);
        let goose = || Animal::at(Kind::Goose, Vec3::new(5.0, 120.0, 6.0));
        let flock = |count| Flock::seen((0..count).map(|_| goose()).collect());
        let mut leaves = flock(2);
        leaves.lives_here = true;
        let mut lands = flock(3);
        lands.goal = Some(goose().pos);
        sim.animals.flocks = vec![leaves, lands, flock(4)];
        let before = sim.entities.living().filter(|a| a.kind == Kind::Goose).count();
        assert_eq!(sim.near_animals(Kind::Goose).count(), before + 5);
        assert_eq!(sim.count_animals()[Kind::Goose as usize].near, before + 5);
    }
}
