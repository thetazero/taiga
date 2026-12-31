//! How animals grow up and get old.

use crate::animals::Kind;
use crate::climate::YEAR;
use crate::dragons;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::{Animal, DAY, Flat, PlayerId, Point, Sim};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// How many days a year has.
const YEAR_DAYS: f32 = (YEAR / DAY) as f32;
/// How many days it takes to grow up.
const GROWN: f32 = YEAR_DAYS;
/// How big one that was just born is, of a grown one, and how fast.
const BORN_SIZE: f32 = 0.45;
const BORN_SPEED: f32 = 0.65;
/// How wide and how high it is at least, so that it can be hit.
const SMALLEST: Vec2 = Vec2::new(0.3, 0.35);
/// How far from its mother it gets, in blocks, how close it comes then, and how much farther it gets until it runs to her.
const STAYS_CLOSE: f32 = 3.5;
const COMES_CLOSE: f32 = 2.0;
const LAGS: f32 = 6.0;

/// How old an animal is, and whose young.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Life {
    /// In days.
    pub age: f32,
    /// What its young know it by. 0 if it never had any.
    pub id: u32,
    /// Its mother's. 0 if she isn't known.
    pub mother: u32,
    /// Whether someone fed it as often as it takes, or its mother.
    pub tame: bool,
    /// Whose it is, if it's tame: see `tame`. Nobody's if that isn't known.
    pub owner: Option<PlayerId>,
    /// How many of its hearts are full while it isn't tame yet, with a part of one for what it had of the next: see `taming`.
    pub hearts: f32,
    /// How much milk it has to give, of the most it can: see `milk`.
    pub milk: f32,
    /// How many days ago it last had young, or if it never did, since when it could have been that.
    pub rested: f32,
    /// How much of its fleece is missing, 0 to 1, if it has one: see `wool`.
    pub shorn: f32,
    /// Whether it has a saddle on: see `riding`.
    pub saddled: bool,
}

impl Default for Life {
    fn default() -> Self {
        Self {
            age: GROWN,
            id: 0,
            mother: 0,
            tame: false,
            owner: None,
            hearts: 0.0,
            rested: 0.0,
            milk: 0.0,
            shorn: 0.0,
            saddled: false,
        }
    }
}

impl Life {
    /// Of a grown animal that turned up here. They aren't all the same age, and don't all have young at once.
    pub(crate) fn grown(kind: Kind, at: Flat) -> Self {
        let share = at.luck(0xA6E);
        let age = GROWN + (kind.species().lives * YEAR_DAYS - GROWN) * 0.6 * share;
        Self { age, rested: Self::rested(kind, at), ..Self::default() }
    }

    /// How long ago one had young of which that isn't known. It's not the same for all, or they'd all have some at once.
    pub(crate) fn rested(kind: Kind, at: Flat) -> f32 {
        at.luck(0x4E57) * kind.species().young.every
    }

    /// Of one that was just born, or hatched.
    pub(crate) fn born(mother: u32, tame: bool, owner: Option<PlayerId>) -> Self {
        Self { age: 0.0, mother, tame, owner, ..Self::default() }
    }

    pub fn is_young(&self) -> bool {
        self.age < GROWN
    }

    /// Whether it's old enough to have young. Dragons take far longer than others.
    pub(crate) fn may_breed(&self, kind: Kind) -> bool {
        !self.is_young() && (kind != Kind::IceDragon || self.years() >= dragons::MATURE)
    }

    pub(crate) fn is_over(&self, kind: Kind) -> bool {
        self.age >= kind.species().lives * YEAR_DAYS
    }

    /// Of one that's so many years old.
    pub fn aged(years: f32) -> Self {
        Self { age: years * YEAR_DAYS, ..Self::default() }
    }

    pub fn years(&self) -> f32 {
        self.age / YEAR_DAYS
    }

    /// How big it is, of a grown one. Dragons never stop growing: of one that has just hatched.
    pub fn size(&self, kind: Kind) -> f32 {
        if kind == Kind::IceDragon {
            return dragons::size(self.years());
        }
        // They come out of lava as they are, and never grow.
        if kind.is_of_lava() {
            return 1.0;
        }
        BORN_SIZE + (1.0 - BORN_SIZE) * self.grown_up()
    }

    /// How far it is from being born to grown, 0 to 1.
    pub(crate) fn grown_up(&self) -> f32 {
        (self.age / GROWN).clamp(0.0, 1.0)
    }

    /// How much health it has at most.
    pub fn health(&self, kind: Kind) -> f32 {
        let size = self.size(kind);
        kind.health() * if kind == Kind::IceDragon { dragons::toughness(size) } else { size }
    }
}

impl Animal {
    /// Whether it has young now, or lays an egg: if it's fat enough, and hasn't had any for a while. Tame ones need a bed for
    /// it too.
    pub(crate) fn may_have_young(&self) -> bool {
        let young = &self.kind.species().young;
        let is_ready = self.food >= young.fat && self.life.rested >= young.every;
        is_ready && self.life.may_breed(self.kind) && !self.hibernating && !self.is_dead()
    }

    /// It just had one.
    pub(crate) fn had_young(&mut self) {
        self.food = (self.food - self.kind.species().young.costs).max(0.0);
        self.life.rested = 0.0;
    }

    /// Whether it would have a tame young, not as an egg, if there's a bed for that. It needs one itself first.
    pub(crate) fn expects_tame(&self) -> bool {
        self.life.tame && self.bed.is_some() && self.kind.nests().is_none() && self.may_have_young()
    }

    pub fn is_young(&self) -> bool {
        self.life.is_young() && !self.kind.is_of_lava()
    }

    /// Whether it hunts, and fights back. The young only run, but for dragons, which lie in their mother's lair.
    pub(crate) fn fights(&self) -> bool {
        self.kind.fights() && (!self.is_young() || self.kind == Kind::IceDragon)
    }

    /// Whether others keep away from it. Beetles only fight those that hurt them, and frost walkers are the death of what's
    /// near them without a fight.
    pub(crate) fn is_feared(&self) -> bool {
        self.fights() && self.kind != Kind::Beetle || self.kind == Kind::FrostWalker
    }

    /// Width and height.
    pub fn size(&self) -> (f32, f32) {
        let (width, height) = self.kind.size();
        let size = (Vec2::new(width, height) * self.life.size(self.kind)).max(SMALLEST);
        (size.x, size.y)
    }

    /// Blocks per second, at most.
    pub(crate) fn speed(&self) -> f32 {
        self.kind.speed() * (BORN_SPEED + (1.0 - BORN_SPEED) * self.life.grown_up())
    }

    /// Whether it sleeps through winter in its mother's den.
    pub(crate) fn shares_den(&self) -> bool {
        self.kind == Kind::Bear && self.is_young()
    }

    /// Whether it needn't go to its mother, though it may be on its way closer to her.
    pub(crate) fn is_near_mother(&self) -> bool {
        self.is_within_of_mother(STAYS_CLOSE)
    }

    /// Whether its mother, if it has one, is at most so many blocks away.
    pub(crate) fn is_within_of_mother(&self, far: f32) -> bool {
        self.mother_at.is_none_or(|m| m.xz().distance(self.pos.xz()) <= far)
    }

    /// Where its mother is, if it's young and too far from her.
    pub(crate) fn strayed_from(&self) -> Option<Point> {
        let close = if self.following { COMES_CLOSE } else { STAYS_CLOSE };
        self.mother_at.filter(|m| self.is_young() && m.xz().distance(self.pos.xz()) > close)
    }
}

impl Sim {
    /// Where the young of a kind go to be with their mother. No way leads up to a bird in a tree, and it takes long to find
    /// that out, so they wait under her, if there's somewhere to.
    fn beside_mother(&self, kind: Kind, mother: Point) -> PlaceSet<IVec3> {
        let is_up = kind.flies() && self.world.is_aloft(mother);
        let at = if is_up { self.world.place_to_stand(mother) } else { Some(mother) };
        at.map(|at| self.world.cell_under(at)).into_iter().collect()
    }

    /// Go to its mother, if it's too far from her and can get closer: how it moves.
    pub(crate) fn follow(&self, animal: &mut Animal) -> Option<Vec3> {
        let mother = animal.strayed_from();
        animal.following = mother.is_some();
        let mother = mother?;
        let kind = animal.kind;
        let beside = || self.beside_mother(kind, mother);
        if self.finds_way(animal, Aim::Mother, (Through::Nothing, true), beside) != Some(true) {
            return None;
        }
        let far = mother.xz().distance(animal.pos.xz()) > STAYS_CLOSE + LAGS;
        let speed = if far { 0.6 * animal.speed() } else { 1.6 };
        Some(animal.walk(&self.world, speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::real::grows_at_most;
    use crate::{Block, made};

    #[test]
    fn the_fat_have_young_once_they_have_rested() {
        let every = Kind::Hare.species().young.every;
        for (food, rested, age, hibernating, has) in [
            (0.7, every, GROWN, false, true),
            (0.69, every, GROWN, false, false),
            (0.7, every - 0.01, GROWN, false, false),
            (0.7, every, GROWN - 0.01, false, false),
            (0.7, every, GROWN, true, false),
        ] {
            let mut hare = Animal::at(Kind::Hare, Vec3::ZERO);
            (hare.food, hare.hibernating, hare.life) = (food, hibernating, Life { age, rested, ..Life::default() });
            assert_eq!(hare.may_have_young(), has, "{food} {rested} {age} {hibernating}");
            if has {
                hare.had_young();
                assert!((hare.food - 0.35).abs() < 1e-6 && hare.life.rested == 0.0);
            }
        }
    }

    #[test]
    fn those_that_turn_up_do_not_all_have_young_at_once() {
        for kind in [Kind::Hare, Kind::Deer] {
            let every = kind.species().young.every;
            let rested: Vec<_> = (0..1000).map(|i| Life::grown(kind, Flat::new(i as f32 * 7.0, 3.0)).rested).collect();
            assert!(rested.iter().all(|r| (0.0..every).contains(r)), "{kind:?}");
            let soon = rested.iter().filter(|r| **r > 0.9 * every).count();
            assert!((60..140).contains(&soon), "{kind:?}: {soon}");
        }
    }

    /// How many times as many there are after a year, if all had enough to eat: near players, where those that were born
    /// then don't have young yet, and as numbers.
    #[test]
    fn a_year_makes_about_as_many_near_players_as_far_away() {
        // Perch would need more than one a day, and they can't eat that much. Dragons are no numbers.
        let kinds = Kind::ALL.into_iter().filter(|k| k.multiplies() && !matches!(k, Kind::Perch | Kind::IceDragon));
        for kind in kinds {
            let every = kind.species().young.every;
            let born = (0..).map(|i| (i as f32 + 0.5) * every).take_while(|day| *day < YEAR_DAYS);
            let near: f32 =
                1.0 + born.map(|day| kind.counts(&Life { age: YEAR_DAYS - day, ..Life::default() })).sum::<f32>();
            let far = (grows_at_most(kind) * YEAR_DAYS).exp();
            assert!((0.8..1.25).contains(&(near / far)), "{kind:?}: {near} near, {far} far");
        }
    }

    #[test]
    fn chicks_wait_under_a_mother_who_is_in_a_tree() {
        let mut sim = made::sim(1, 1);
        let ground = sim.world.prepare(8, 8).floor().as_ivec3();
        let top = ground + IVec3::Y * 12;
        sim.world.set(top - IVec3::Y, Block::SpruceLeaves);
        let beside = |kind, p| sim.beside_mother(kind, crate::paths::center(p)).into_iter().collect::<Vec<_>>();
        assert_eq!(beside(Kind::Robin, top), [ground]);
        assert_eq!(beside(Kind::Robin, ground), [ground]);
        assert_eq!(beside(Kind::Deer, top), [top], "one that walks got up there somehow");
    }
}
