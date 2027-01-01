//! How animals grow up and get old. Their bodies are made of food: those that don't get enough stay small for longer.

use crate::animals::Kind;
use crate::climate::{self, AUTUMN, WINTER, YEAR};
use crate::dragons;
use crate::ecology::{HUNTS_FROM, TURNS_IN};
use crate::hash::HashMap;
use crate::noise::Random;
use crate::paths::{Aim, Through};
use crate::places::PlaceSet;
use crate::{Animal, DAY, EggOf, Flat, Item, PlayerId, Point, Setting, Turn};
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// How many days a year has.
const YEAR_DAYS: f32 = (YEAR / DAY) as f32;
/// How many days it takes to grow up.
pub(crate) const GROWN: f32 = YEAR_DAYS;
/// How big one that was just born is, of a grown one, and how fast.
const BORN_SIZE: f32 = 0.45;
const BORN_SPEED: f32 = 0.65;
/// It grows as long as it has at least this much food in it, or in autumn as much as it needs to hibernate.
const GROWS_FROM: f32 = 0.5;
/// How full mothers keep their young, if they have more in them than those. The young of hunters don't hunt, and chicks don't
/// leave the nest, so they also get what they grow by from her. Others find that themselves.
const NURSED: f32 = 0.5;
/// What those get is this much more than their young grow from, up to `NURSED_MOST`.
const GIVES_TO_GROW: f32 = 0.25;
const NURSED_MOST: f32 = 0.95;
/// How much more those that hibernate keep than they need for it, as they get hungry until winter starts.
const SPARE: f32 = 0.05;
/// For how many days before winter they see to that. Until then they have time to get fat again.
const FATTENS: f64 = 2.0;
/// How near she has to be for that, in blocks.
const NURSES: f32 = 32.0;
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
    /// For how many days it had too little food in it to grow.
    pub stunted: f32,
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
            stunted: 0.0,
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
    pub(crate) fn grown(kind: Kind, random: &mut Random) -> Self {
        let age = GROWN + (kind.species().lives * YEAR_DAYS - GROWN) * 0.6 * random.next();
        Self { age, rested: Self::rested(kind, random.next()), ..Self::default() }
    }

    /// How long ago one had young of which that isn't known. It's not the same for all, or they'd all have some at once: `luck` is 0 to 1.
    pub(crate) fn rested(kind: Kind, luck: f32) -> f32 {
        luck * kind.species().young.every
    }

    /// The same by where one is.
    pub(crate) fn rested_at(kind: Kind, at: Flat) -> f32 {
        Self::rested(kind, at.luck(0x4E57))
    }

    /// Of one that was just born, or hatched.
    pub(crate) fn born(mother: u32, tame: bool, owner: Option<PlayerId>) -> Self {
        Self { age: 0.0, mother, tame, owner, ..Self::default() }
    }

    pub fn is_young(&self) -> bool {
        self.grew_for() < GROWN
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

    /// How many days it has grown for.
    pub(crate) fn grew_for(&self) -> f32 {
        self.age - self.stunted
    }

    /// How many years it has grown for.
    pub fn years(&self) -> f32 {
        self.grew_for() / YEAR_DAYS
    }

    /// How big it is, of a grown one. Dragons never stop growing: of one that has just hatched.
    pub fn size(&self, kind: Kind) -> f32 {
        if kind == Kind::IceDragon {
            return dragons::size(self.years());
        }
        BORN_SIZE + (1.0 - BORN_SIZE) * self.grown_up()
    }

    /// How far it is from being born to grown, 0 to 1.
    pub(crate) fn grown_up(&self) -> f32 {
        (self.grew_for() / GROWN).clamp(0.0, 1.0)
    }

    /// How much health it has at most.
    pub fn health(&self, kind: Kind) -> f32 {
        let size = self.size(kind);
        kind.health() * if kind == Kind::IceDragon { dragons::toughness(size) } else { size }
    }
}

impl Kind {
    /// How full one is that was just born: of what that took of its mother, what isn't in its body.
    pub(crate) fn born_with(self) -> f32 {
        let (young, yields) = (&self.species().young, &self.species().yields);
        let body = self.worth(&Life::born(0, false, None)) / yields.body / self.takes_to_fill();
        (young.costs - body).max(0.0) * yields.young
    }

    /// What players get out of its nests, if it has any.
    pub(crate) fn egg(self) -> Option<Item> {
        let of = match self {
            Kind::Jay => EggOf::Jay,
            Kind::Grouse => EggOf::Grouse,
            Kind::Goose => EggOf::Goose,
            Kind::Owl => EggOf::Owl,
            Kind::Eagle => EggOf::Eagle,
            Kind::IceDragon => EggOf::Dragon,
            _ => EggOf::Songbird,
        };
        self.nests().map(|_| Item::Egg(of))
    }

    /// With how much food in it one is sure to be fat enough once winter starts, if it hibernates.
    fn sleeps_on(self) -> Option<f32> {
        self.species().hibernates.as_ref().map(|h| h.fat + SPARE)
    }

    /// How much food one that hibernates keeps when it's nearly winter, whatever its young need.
    pub(crate) fn keeps(self, time: f64) -> f32 {
        let soon = (WINTER - FATTENS * DAY..WINTER).contains(&time.rem_euclid(YEAR));
        self.sleeps_on().filter(|_| soon).unwrap_or(0.0)
    }

    /// With how much food in them the young grow. From autumn until all have turned in, those that hibernate stay fat
    /// enough for that.
    fn grows_from(self, time: f64) -> f32 {
        let soon = (AUTUMN..WINTER + TURNS_IN * DAY).contains(&time.rem_euclid(YEAR));
        self.sleeps_on().filter(|_| soon).unwrap_or(GROWS_FROM)
    }

    /// How much food, 0 to 1, it takes to grow for so many days.
    pub(crate) fn growing_takes(self, life: &Life, days: f32) -> f32 {
        let then = Life { age: life.age + days, ..*life };
        (self.worth(&then) - self.worth(life)) / self.species().yields.body / self.takes_to_fill()
    }
}

/// How much one gets from its mother, by how much food is in both. She shares what she has to keep it alive, until both are as
/// full. For the young of hunters, and chicks `in_nest`, to grow, she only gives what she has over what she needs herself: as
/// much as it takes to hibernate if she does, or for hunters, until they're so hungry that they hunt again. Other birds find
/// food all the time, and need no more than their chicks. When it's nearly winter, she always `keeps` some.
fn nursed(kind: Kind, mother: f32, young: f32, keeps: f32, in_nest: bool) -> f32 {
    let milk = kind.species().yields.milk;
    let spare = ((mother - keeps) * milk).max(0.0);
    let alive = ((mother - young) * milk / (1.0 + milk)).min(spare).clamp(0.0, (NURSED - young).max(0.0));
    let hunts = kind.species().hunts.is_some();
    if !hunts && !in_nest {
        return alive;
    }
    let sleeps_on = kind.species().hibernates.as_ref().map(|h| h.fat);
    let needs = sleeps_on.unwrap_or(if hunts { HUNTS_FROM } else { NURSED });
    let from = sleeps_on.unwrap_or(GROWS_FROM);
    let (mother, young) = (mother - alive / milk, young + alive);
    let most = (from + GIVES_TO_GROW).min(NURSED_MOST);
    alive + ((mother - needs.max(keeps)) * milk).min(most - young).max(0.0)
}

/// Mothers give their young some of what they ate. Hunters also share each catch with theirs: this is for the days in
/// between, as those that are full don't hunt. Those that hibernate give none, and nobody does while they doze at an hour when
/// they'd eat.
pub(crate) fn nurse(all: &mut [&mut Animal], time: f64) {
    let hour = climate::hour(time);
    let eats = |a: &Animal| !a.is_dead() && !a.hibernating && !a.misses_meals(hour);
    let is_nursed = |a: &Animal| a.is_young() && a.life.mother > 0 && eats(a);
    let young: Vec<_> = (0..all.len()).filter(|&i| is_nursed(all[i])).collect();
    if young.is_empty() {
        return;
    }
    let mothers: HashMap<u32, usize> =
        all.iter().enumerate().filter(|(_, a)| a.life.id > 0 && eats(a)).map(|(i, a)| (a.life.id, i)).collect();
    for i in young {
        let Some(&mother) = mothers.get(&all[i].life.mother) else { continue };
        if all[mother].pos.distance(all[i].pos) > NURSES {
            continue;
        }
        let kind = all[i].kind;
        let gets = nursed(kind, all[mother].food, all[i].food, kind.keeps(time), all[i].is_fed_in_nest());
        all[i].food += gets;
        all[mother].food -= gets / kind.species().yields.milk;
    }
}

impl Animal {
    /// It gets older, and grows if it has enough food in it for that, which takes some of it. Those that doze when
    /// they'd eat don't.
    pub(crate) fn grow(&mut self, days: f32, time: f64) {
        let before = self.life.health(self.kind);
        let takes = self.kind.growing_takes(&self.life, days);
        self.life.age += days;
        self.life.rested += days;
        if takes > 0.0 {
            let misses = self.misses_meals(climate::hour(time));
            if misses || self.hibernating || self.food - takes < self.kind.grows_from(time) {
                self.life.stunted += days;
            } else {
                self.food -= takes;
            }
        }
        self.health *= self.life.health(self.kind) / before;
    }

    /// Whether it has young now, or lays an egg: if it's fat enough, and hasn't had any for a while. Tame ones need a bed for
    /// it too.
    pub(crate) fn may_have_young(&self) -> bool {
        let young = &self.kind.species().young;
        // Only food limits how many eggs tame geese lay.
        let has_rested = self.life.rested >= young.every || (self.life.tame && self.kind == Kind::Goose);
        self.food >= young.fat
            && has_rested
            && self.life.may_breed(self.kind)
            && !self.hibernating
            && !self.is_dead()
            && !self.life.is_over(self.kind)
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

impl Setting {
    /// Where the young of a kind go to be with their mother. No way leads up to a bird in a tree, and it takes long to find
    /// that out, so they wait under her, if there's somewhere to.
    fn beside_mother(&self, kind: Kind, mother: Point) -> PlaceSet<IVec3> {
        let is_up = kind.flies() && self.world.is_aloft(mother);
        let at = if is_up { self.world.place_to_stand(mother) } else { Some(mother) };
        at.map(|at| self.world.cell_under(at)).into_iter().collect()
    }
}

impl Turn<'_> {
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
        let speed = if far { 0.6 * animal.speed() } else { animal.heads_on(&self.world) };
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
            let mut random = Random(1);
            let rested: Vec<_> = (0..1000).map(|_| Life::grown(kind, &mut random).rested).collect();
            assert!(rested.iter().all(|r| (0.0..every).contains(r)), "{kind:?}");
            let soon = rested.iter().filter(|r| **r > 0.9 * every).count();
            assert!((60..140).contains(&soon), "{kind:?}: {soon}");
        }
    }

    /// How many times as many there are after a year, if all had enough to eat: near players, where those that were born
    /// then don't have young yet, and as numbers.
    #[test]
    fn a_year_makes_about_as_many_near_players_as_far_away_but_fewer_birds() {
        // Perch would need more than one a day, and they can't eat that much. Dragons are no numbers.
        let kinds = Kind::ALL.into_iter().filter(|k| k.multiplies() && !matches!(k, Kind::Perch | Kind::IceDragon));
        for kind in kinds {
            let every = kind.species().young.every;
            let born = (0..).map(|i| (i as f32 + 0.5) * every).take_while(|day| *day < YEAR_DAYS);
            let near: f32 =
                1.0 + born.map(|day| kind.grown(&Life { age: YEAR_DAYS - day, ..Life::default() })).sum::<f32>();
            let far = (grows_at_most(kind) * YEAR_DAYS).exp();
            // Chicks count as little as other young, but birds don't lay more often for that.
            let least = if kind.nests().is_some() { 0.5 } else { 0.8 };
            assert!((least..1.25).contains(&(near / far)), "{kind:?}: {near} near, {far} far");
        }
    }

    /// How many kcal of food its mother and one itself eat, from when it's born until it's grown, to make its body.
    fn body_costs(kind: Kind) -> f32 {
        let step = 1.0 / 32.0;
        let mut young = Animal::at(kind, Vec3::ZERO);
        (young.life, young.food) = (Life::born(1, false, None), 1.0);
        let mut ate = kind.species().young.costs;
        while young.is_young() {
            young.food = 1.0;
            young.grow(step, 0.0);
            ate += 1.0 - young.food;
        }
        ate * kind.takes_to_fill()
    }

    #[test]
    fn a_body_costs_at_least_twice_its_calories() {
        for kind in Kind::ALL.into_iter().filter(|k| k.multiplies()) {
            let (body, costs) = (kind.worth(&Life::aged(1.0)), body_costs(kind));
            assert!(body > 0.0 && costs >= 1.99 * body, "{kind:?}: {costs} for {body}");
        }
    }

    #[test]
    fn nothing_yields_more_than_goes_into_it() {
        for kind in Kind::ALL {
            let y = &kind.species().yields;
            assert!([y.body, y.young, y.milk].iter().all(|share| (0.0..=1.0).contains(share)), "{kind:?}");
            assert!(kind.species().young.costs <= kind.species().young.fat, "{kind:?}");
        }
        for (kind, egg) in Kind::ALL.into_iter().filter_map(|k| Some((k, k.egg()?))) {
            let roast = egg.roasted().unwrap().feeds();
            let went_into_it = kind.kcal_in_egg();
            // It's a whole number, which matters for small ones.
            let about = 0.95 * went_into_it - 0.5..=went_into_it + 0.5;
            assert!(about.contains(&roast), "{kind:?}: {roast} of {went_into_it}");
        }
    }

    #[test]
    fn those_that_eat_too_little_get_older_but_do_not_grow() {
        let grown = |food: f32| {
            let mut fawn = Animal::at(Kind::Deer, Vec3::ZERO);
            fawn.life = Life::born(0, false, None);
            for _ in 0..GROWN as u32 {
                fawn.food = food;
                fawn.grow(1.0, 0.0);
            }
            assert_eq!(fawn.life.age, GROWN);
            (fawn.life.grown_up(), fawn.is_young(), fawn.food < food)
        };
        assert_eq!(grown(1.0), (1.0, false, true));
        assert_eq!(grown(GROWS_FROM), (0.0, true, false));
    }

    #[test]
    fn the_young_stay_fat_enough_to_hibernate_and_do_not_grow_while_they_doze() {
        let grew = |kind: Kind, food: f32, dozes: bool, time: f64| {
            let mut young = Animal::at(kind, Vec3::ZERO);
            (young.life, young.food, young.dozes) = (Life::born(0, false, None), food, dozes);
            (0..320).for_each(|_| young.grow(1.0 / 32.0, time));
            (young.life.grown_up() > 0.0, young.food)
        };
        for kind in [Kind::Bear, Kind::Chipmunk] {
            let fat = kind.species().hibernates.as_ref().unwrap().fat;
            let (grew, left) = grew(kind, 1.0, false, climate::AUTUMN + DAY / 2.0);
            assert!(grew && left >= fat, "{kind:?}: {left}");
        }
        assert!(grew(Kind::Deer, 1.0, false, DAY / 2.0).0);
        assert_eq!(grew(Kind::Deer, 1.0, true, DAY / 2.0), (false, 1.0));
    }

    #[test]
    fn mothers_feed_their_young_until_they_are_as_full() {
        let after_at = |time: f64, kind: Kind, foods: [f32; 2], far: f32, sleeps: bool| {
            let mut both = [(); 2].map(|_| Animal::at(kind, Vec3::ZERO));
            (both[0].food, both[1].food) = foods.into();
            both[0].life.id = 1;
            (both[1].life, both[1].pos) = (Life::born(1, false, None), (Vec3::X * far).into());
            both[0].hibernating = sleeps;
            nurse(&mut both.iter_mut().collect::<Vec<_>>(), time);
            both.map(|a| a.food)
        };
        let after = |kind: Kind, foods: [f32; 2], far: f32, sleeps: bool| after_at(0.0, kind, foods, far, sleeps);
        let [mother, fawn] = after(Kind::Deer, [0.9, 0.4], 2.0, false);
        assert!((fawn - NURSED).abs() < 1e-6 && (0.9 - mother - 0.1 / 0.8).abs() < 1e-6, "{mother} {fawn}");
        let [mother, cub] = after(Kind::Wolf, [0.6, 0.2], 2.0, false);
        assert!((mother - cub).abs() < 1e-6, "{mother} {cub}");
        let [mother, pup] = after(Kind::Wolf, [1.0, 0.5], 2.0, false);
        assert!(mother >= HUNTS_FROM - 1e-6 && pup > 0.6, "she needn't hunt after that: {mother} {pup}");
        assert_eq!(after(Kind::Deer, [0.3, 0.4], 2.0, false), [0.3, 0.4], "she has less");
        assert_eq!(after(Kind::Deer, [0.9, 0.4], NURSES + 1.0, false), [0.9, 0.4], "she's too far off");
        let autumn = WINTER - DAY / 2.0;
        assert_eq!(after_at(autumn, Kind::Bear, [0.9, 0.2], 2.0, false), [0.9, 0.2], "it's nearly winter");
        assert_eq!(after(Kind::Bear, [0.85, 0.6], 2.0, false), [0.85, 0.6], "she needs that to hibernate");
        assert_eq!(after(Kind::Bear, [0.9, 0.7], 2.0, true), [0.9, 0.7], "she hibernates");
    }

    #[test]
    fn chicks_in_a_nest_grow_until_they_can_fly_on_what_their_mother_brings() {
        let days = crate::ecology::DAYS;
        for kind in Kind::ALL.into_iter().filter(|k| k.is_chick(&Life::born(1, false, None))) {
            let mut both = [(); 2].map(|_| Animal::at(kind, Vec3::ZERO));
            both[0].life.id = 1;
            (both[1].life, both[1].food, both[1].in_nest) = (Life::born(1, false, None), kind.born_with(), true);
            while both[1].is_chick() {
                // As well fed as most.
                both[0].food = both[0].food.max(0.9);
                nurse(&mut both.iter_mut().collect::<Vec<_>>(), 0.0);
                both[1].food -= days / kind.species().endures;
                both[1].grow(days, 0.0);
                assert!(
                    both[1].food > 0.0 && both[1].life.age < 1.1 * crate::nests::FLEDGES,
                    "{kind:?} {:?}",
                    both[1].life
                );
            }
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
