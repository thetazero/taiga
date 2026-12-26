//! How animals grow up and get old.

use crate::animals::Kind;
use crate::climate::YEAR;
use crate::dragons;
use crate::noise::hash01;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::{Animal, DAY, Flat, Point, Sim};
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
/// How much bigger or smaller than others of its kind and age one looks, at most, as a share. Most are far closer.
const VARIES: f32 = 0.15;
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
    /// Whether someone fed it, or its mother.
    pub tame: bool,
    /// How much milk it has to give, of the most it can: see `milk`.
    pub milk: f32,
    /// How big it looks among its kind, -1 to 1, for as long as it lives. 0 until it's told apart from others.
    pub build: f32,
}

impl Default for Life {
    fn default() -> Self {
        Self { age: GROWN, id: 0, mother: 0, tame: false, milk: 0.0, build: 0.0 }
    }
}

impl Life {
    /// Of a grown animal that turned up here. They aren't all the same age.
    pub(crate) fn grown(kind: Kind, at: Flat) -> Self {
        let share = at.luck(0xA6E);
        let age = GROWN + (kind.species().lives * YEAR_DAYS - GROWN) * 0.6 * share;
        Self { age, ..Self::default() }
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
        BORN_SIZE + (1.0 - BORN_SIZE) * self.grown_up()
    }

    /// How big it's drawn, of a grown one that's as big as most. Nothing else may go by this: it's only looks. How big a
    /// dragon is says how strong it is, and frost walkers aren't born, so those are drawn as they are.
    pub fn looks(&self, kind: Kind) -> f32 {
        let varies = if matches!(kind, Kind::IceDragon | Kind::FrostWalker) { 0.0 } else { VARIES };
        self.size(kind) * (1.0 + varies * self.build)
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

/// The `Life::build` of one with this tag. The sum of two is mostly near the middle, as in nature.
pub(crate) fn build(tag: u32) -> f32 {
    [0, 1].map(|n| hash01(0xB01D, tag as i32, n)).iter().sum::<f32>() - 1.0
}

impl Animal {
    /// Whether it's fat enough to have young, and old enough.
    pub(crate) fn may_have_young(&self) -> bool {
        let is_fat = self.food >= self.kind.species().young.fat;
        is_fat && self.life.may_breed(self.kind) && !self.hibernating && !self.is_dead()
    }

    /// Whether it would have a tame young, not as an egg, if there's a bed for that. It needs one itself first.
    pub(crate) fn expects_tame(&self) -> bool {
        self.life.tame && self.bed.is_some() && self.kind.nests().is_none() && self.may_have_young()
    }

    pub fn is_young(&self) -> bool {
        self.life.is_young()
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
    use crate::{Block, made};

    #[test]
    fn those_of_a_kind_differ_a_bit_and_only_in_looks() {
        let deer = |tag| Life { build: build(tag), ..Life::default() };
        let looks: Vec<_> = (1..=1000).map(|tag| deer(tag).looks(Kind::Deer)).collect();
        assert!(looks.iter().all(|l| (l - 1.0).abs() <= VARIES));
        let share = |is: fn(f32) -> bool| looks.iter().filter(|l| is(**l)).count() as f32 / looks.len() as f32;
        assert!((0.1..0.3).contains(&share(|l| l < 0.93)) && (0.1..0.3).contains(&share(|l| l > 1.07)));
        // Its real size is the same, and a dragon's is what's seen.
        assert!((1..100).map(deer).all(|life| life.size(Kind::Deer) == 1.0));
        assert!((1..100).map(deer).all(|life| life.looks(Kind::IceDragon) == life.size(Kind::IceDragon)));
    }

    #[test]
    fn one_keeps_its_build_when_it_gets_another_tag() {
        let (mut deer, mut tags) = (Animal::at(Kind::Deer, Vec3::ZERO), 0);
        deer.tag_from(&mut tags);
        let was = deer.life.build;
        assert_ne!(was, 0.0);
        // As when a world is loaded.
        (deer.tag, tags) = (0, 70);
        deer.tag_from(&mut tags);
        assert_eq!((deer.tag, deer.life.build), (71, was));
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
