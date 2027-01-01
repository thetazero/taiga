//! How animals become numbers and numbers become animals, with as many calories in them before and after.
//!
//! Far away, there's only a number of each kind, and each 1 of it is worth the same at any time: `Kind::kcal_each`. As land
//! unloads, all that's in the animals there adds to that: their bodies and stomachs, their young and their eggs. As land
//! loads, animals are picked, one after another, until what the number was worth is used up. Some have a young one with them.
//! How many do, how big those are and how fat all are goes by the time of year, and by how much there is to eat there. If
//! there's too little left for the last one, it's a thinner one, and what's too little even for that stays a number.

use crate::animals::{Animal, Kind};
use crate::climate::{AUTUMN, SPRING, Season, WINTER, YEAR, season};
use crate::ecology::{PECKISH, usual_fat};
use crate::noise::Random;
use crate::young::Life;
use crate::{DAY, Flat};

/// How well fed most are where there's just enough for as many as there are. More where they become more, and less where they
/// starve, by up to this much; and how much more or less some of them are.
const USUALLY_FED: f32 = 0.8;
const FEASTING: f32 = 0.1;
const STARVING: f32 = 0.2;
const MORE_OR_LESS: f32 = 0.2;
/// How much more or less those are that hibernate, or soon will: thinner ones wouldn't.
const SLEEPERS_DIFFER: f32 = 0.1;
/// How many of those that hibernate were fat enough for that.
const USUALLY_FAT: f32 = 0.9;
/// The least food in one, and in the last one if there's too little left for it otherwise.
const THINNEST: f32 = 0.1;
const LAST: f32 = 0.4;

/// How many have a young one with them, where there's just enough to eat: 1 in 3. Where they starve none do, and where they do
/// best twice as many.
const WITH_YOUNG: f32 = 1.0 / 3.0;
/// When those were born: from when, until when, and which share of them. Most are in spring, and few in winter.
const BIRTHS: [(f64, f64, f32); 4] =
    [(SPRING, YEAR, 0.6), (0.0, AUTUMN, 0.25), (AUTUMN, WINTER, 0.1), (WINTER, SPRING, 0.05)];

/// More than any animal and its young are, as a number.
const MOST: f32 = 3.0;

/// How one is that becomes real.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Body {
    pub life: Life,
    pub food: f32,
    pub hibernating: bool,
}

/// Where and when some become real.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub time: f64,
    /// How well their kind does there: from -1, where they find nothing, over 0, where they stay as many, to 1, where they
    /// become more as fast as they can.
    pub thrives: f32,
    /// Whether they come from elsewhere, which chicks can't.
    pub from_afar: bool,
}

impl Place {
    /// Where nothing is known of how they do.
    pub fn usual(time: f64) -> Self {
        Self { time, thrives: 0.0, from_afar: false }
    }
}

impl Kind {
    /// How much food most have in them. Those that hunt in caves live off what they caught at some time: see `Kind::holds`.
    fn usually_fed(self) -> f32 {
        let hoards = self.lives_in_caves() && self.species().hunts.is_some();
        if hoards { (PECKISH + self.holds()) / 2.0 } else { USUALLY_FED }
    }

    /// How many kcal each is worth far away, where there's only a number of them: as many as are in a grown one that's as
    /// well fed as most.
    pub(crate) fn kcal_each(self) -> f32 {
        self.kcal_with(&Life::default(), self.usually_fed())
    }

    /// How much of a number an egg is.
    pub(crate) fn egg_makes(self) -> f32 {
        self.kcal_in_egg() / self.kcal_each()
    }
}

impl Animal {
    /// How much of a number it is, by all the calories in it: a starved deer is 0.7.
    #[cfg(test)]
    pub(crate) fn makes(&self) -> f32 {
        self.body_now().makes(self.kind)
    }

    /// How it is now, apart from where.
    pub(crate) fn body_now(&self) -> Body {
        Body { life: self.life, food: self.food, hibernating: self.hibernating }
    }
}

/// How much food those have in them that become real, and how much more or less some have.
fn fed(kind: Kind, place: &Place, hibernating: bool) -> (f32, f32) {
    if kind.lives_in_caves() && kind.species().hunts.is_some() {
        return (kind.usually_fed(), kind.usually_fed() - PECKISH);
    }
    let season = season(place.time);
    let by_place = USUALLY_FED + place.thrives * if place.thrives > 0.0 { FEASTING } else { STARVING };
    let food = match kind {
        Kind::Bear if hibernating || season != Season::Winter => usual_fat(place.time),
        _ if hibernating => kind.species().hibernates.as_ref().map_or(1.0, |h| h.fat),
        // They were as fat as it takes to hibernate, however little there is by now.
        _ if kind.hibernates() && season == Season::Autumn => USUALLY_FED.max(by_place),
        _ => by_place,
    };
    let soon = kind.hibernates() && season == Season::Autumn;
    (food, if hibernating || soon { SLEEPERS_DIFFER } else { MORE_OR_LESS })
}

/// How many days old one is that was born within a year before a time.
fn age_of_young(time: f64, random: &mut Random) -> f32 {
    let mut left = random.next();
    let born_in = BIRTHS.iter().find(|(.., share)| {
        left -= share;
        left < 0.0
    });
    let (from, to, _) = born_in.unwrap_or(&BIRTHS[0]);
    let born = from + (to - from) * f64::from(random.next());
    ((time - born).rem_euclid(YEAR) / DAY) as f32
}

impl Body {
    /// Of a grown one that's as well fed as most, which is just 1.
    pub fn usual(kind: Kind, random: &mut Random) -> Self {
        Self { life: Life::grown(kind, random), food: kind.usually_fed(), hibernating: false }
    }

    /// Of one of those that would be somewhere, living like this.
    fn living(kind: Kind, life: Life, hibernating: bool, place: &Place, random: &mut Random) -> Self {
        let (food, differs) = fed(kind, place, hibernating);
        let food = (food + random.between(-differs, differs)).clamp(THINNEST, kind.holds());
        Self { life, food, hibernating }
    }

    /// Of a grown one of those that would be somewhere.
    pub(crate) fn pick(kind: Kind, place: &Place, random: &mut Random) -> Self {
        let sleeps = kind.hibernates() && season(place.time) == Season::Winter;
        let hibernating = sleeps && random.next() < USUALLY_FAT;
        Self::living(kind, Life::grown(kind, random), hibernating, place, random)
    }

    /// How much of a number it is.
    pub(crate) fn makes(&self, kind: Kind) -> f32 {
        kind.kcal_with(&self.life, self.food) / kind.kcal_each()
    }

    /// The same if there's only so much of a number for it: it may be thinner, but not by too much.
    fn within(self, kind: Kind, most: f32) -> Option<Self> {
        if self.makes(kind) <= most {
            return Some(self);
        }
        let food = (most * kind.kcal_each() - kind.worth(&self.life)) / kind.takes_to_fill();
        (food >= LAST).then_some(Self { food, ..self })
    }
}

/// One that would be somewhere, and its young, if it has one with it. That hibernates if its mother does, or nobody would feed
/// it.
fn pick_family(kind: Kind, place: &Place, random: &mut Random) -> Vec<Body> {
    let mother = Body::pick(kind, place, random);
    let mut all = vec![mother];
    if random.next() < WITH_YOUNG * (1.0 + place.thrives) {
        let age = age_of_young(place.time, random);
        let life = Life { age, rested: age, ..Life::default() };
        let can_come = !place.from_afar || !kind.is_chick(&life);
        all.extend(can_come.then(|| Body::living(kind, life, mother.hibernating, place, random)));
    }
    all
}

/// Animals out of what `there` is of a number, for about so much of it, and what's left of it then: each with its young after
/// it. On average it's just as much, and never more than there is. If all of it is to be real, only what's too little for one
/// is left.
pub(crate) fn split(kind: Kind, there: f32, about: f32, place: &Place, random: &mut Random) -> (Vec<Vec<Body>>, f32) {
    let make = |family: &[Body]| family.iter().map(|body| body.makes(kind)).sum::<f32>();
    let (mut left, mut all) = (there, Vec::new());
    // As if all were in a row, each as long as what it makes, and those that begin on this part of it were real. The part
    // begins somewhere on one, which is likelier to be a big one.
    let mut at = 0.0;
    while about > 0.0 && about < there && at == 0.0 {
        let first = make(&pick_family(kind, place, random));
        if random.next() * MOST < first {
            at = (first * random.next()).max(f32::MIN_POSITIVE);
        }
    }
    while at < about && left > 0.0 {
        let mut family = pick_family(kind, place, random);
        if make(&family) > left {
            family.truncate(1);
            let Some(last) = family[0].within(kind, left) else { break };
            family[0] = last;
        }
        let makes = make(&family);
        (at, left) = (at + makes, (left - makes).max(0.0));
        all.push(family);
    }
    (all, left)
}

/// One that turns up somewhere.
pub(crate) fn newcomer(kind: Kind, body: &Body, at: Flat) -> Animal {
    let Body { life, food, hibernating } = *body;
    let mut new = Animal::at(kind, at.with_y(0.0));
    (new.life, new.food, new.hibernating, new.health) = (life, food, hibernating, life.health(kind));
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecology::would_hunt;
    use crate::regions::real::number;

    const SUMMER: f64 = 2.0 * DAY;
    const TIMES: [f64; 4] = [SUMMER, AUTUMN + DAY, WINTER + DAY, SPRING + DAY];

    fn numbers() -> impl Iterator<Item = Kind> {
        Kind::ALL.into_iter().filter(|kind| number(*kind).is_some())
    }

    fn picked(kind: Kind, time: f64, thrives: f32) -> Vec<Body> {
        let (mut random, place) = (Random(1), Place { thrives, ..Place::usual(time) });
        (0..2000).flat_map(|_| pick_family(kind, &place, &mut random)).collect()
    }

    fn mean(all: &[Body], of: impl Fn(&Body) -> f32) -> f32 {
        all.iter().map(of).sum::<f32>() / all.len() as f32
    }

    #[test]
    fn a_number_is_worth_all_the_calories_in_an_animal() {
        let deer = |age: f32, food: f32| Body { life: Life::aged(age), food, hibernating: false }.makes(Kind::Deer);
        assert!((deer(1.0, USUALLY_FED) - 1.0).abs() < 1e-6 && deer(1.0, 1.0) > 1.0);
        assert!((deer(1.0, 0.0) - 0.7).abs() < 0.02, "it starves");
        assert!((deer(0.5, 0.0) - 0.35).abs() < 0.01, "it's half grown");
        for kind in numbers() {
            // Laying makes nothing.
            let costs = kind.species().young.costs;
            let [before, after] =
                [1.0, 1.0 - costs].map(|food| Body { food, ..Body::usual(kind, &mut Random(1)) }.makes(kind));
            assert!(kind.nests().is_none() || after + kind.egg_makes() < before, "{kind:?}");
        }
    }

    #[test]
    fn animals_have_as_many_calories_as_the_number_they_were_made_of() {
        let mut random = Random(1);
        for kind in numbers() {
            let least = Body { food: LAST, ..Body::usual(kind, &mut random) }.makes(kind);
            for (time, there) in TIMES.into_iter().flat_map(|time| [0.01, 0.4, 1.0, 7.3, 60.0].map(|n| (time, n))) {
                let (all, left) = split(kind, there, there, &Place::usual(time), &mut random);
                let makes = all.iter().flatten().map(|body| body.makes(kind)).sum::<f32>();
                assert!((makes + left - there).abs() < 1e-4 * there.max(1.0), "{kind:?}: {makes} {left} of {there}");
                assert!(left < least + 1e-4 && all.is_empty() == (there < least), "{kind:?}: {left} of {there}");
                assert!(all.iter().flatten().all(|body| body.food > 0.0 && body.food <= kind.holds()), "{kind:?}");
                assert!(all.iter().all(|family| !family[0].life.is_young()), "{kind:?}: no young one is alone");
            }
        }
    }

    #[test]
    fn part_of_a_number_is_as_much_on_average_and_of_the_same_ages_as_all_of_it() {
        let (kind, place) = (Kind::Hare, Place::usual(SUMMER));
        let are_young = |all: &[Body]| mean(all, |body| f32::from(body.life.is_young()));
        let usual = are_young(&picked(kind, SUMMER, 0.0));
        let mut random = Random(1);
        for about in [0.1, 0.7, 4.0] {
            let all = (0..8000).flat_map(|_| split(kind, 50.0, about, &place, &mut random).0);
            let all: Vec<_> = all.flatten().collect();
            let each = all.iter().map(|body| body.makes(kind)).sum::<f32>() / 8000.0;
            assert!((each / about - 1.0).abs() < 0.08, "{each} of {about}");
            assert!((are_young(&all) - usual).abs() < 0.05, "{about}: {} {usual}", are_young(&all));
        }
    }

    #[test]
    fn the_young_are_small_in_spring_and_nearly_grown_in_winter_and_there_are_most_where_they_thrive() {
        let small = |time: f64| {
            let all = picked(Kind::Deer, time, 0.0);
            mean(&all, |body| f32::from(body.life.grown_up() < 0.4))
        };
        assert!(small(YEAR - DAY) > 2.0 * small(SPRING - DAY), "{} {}", small(YEAR - DAY), small(SPRING - DAY));
        let [starve, usual, thrive] = [-1.0, 0.0, 1.0].map(|thrives| {
            let all = picked(Kind::Deer, SUMMER, thrives);
            (mean(&all, |body| f32::from(body.life.is_young())), mean(&all, |body| body.food))
        });
        assert!(starve.0 == 0.0 && usual.0 < thrive.0 && starve.1 < usual.1 && usual.1 < thrive.1);
        assert!((usual.0 - 0.25).abs() < 0.03 && starve.1 > 0.5, "{usual:?} {starve:?}");
    }

    #[test]
    fn those_that_turn_up_late_in_autumn_are_fat_enough_to_hibernate_and_do_in_winter() {
        for kind in [Kind::Chipmunk, Kind::Bear] {
            let fat = kind.species().hibernates.as_ref().unwrap().fat;
            assert!(picked(kind, WINTER - 0.1 * DAY, -1.0).iter().all(|body| body.food >= fat - 1e-6), "{kind:?}");
            let asleep = mean(&picked(kind, WINTER + DAY, 0.0), |body| f32::from(body.hibernating));
            assert!((asleep - USUALLY_FAT).abs() < 0.05, "{kind:?} {asleep}");
        }
    }

    #[test]
    fn cubs_hibernate_if_their_mother_does() {
        let (place, mut random) = (Place { thrives: 1.0, ..Place::usual(WINTER + DAY) }, Random(1));
        let families: Vec<_> = (0..500).map(|_| pick_family(Kind::Bear, &place, &mut random)).collect();
        assert!(families.iter().any(|family| family.len() == 2 && !family[0].hibernating));
        assert!(families.iter().all(|family| family.iter().all(|body| body.hibernating == family[0].hibernating)));
    }

    #[test]
    fn no_chick_comes_from_afar() {
        let place = Place { thrives: 1.0, from_afar: true, ..Place::usual(YEAR - DAY) };
        let mut random = Random(1);
        for there in [0.3, 1.5, 40.0] {
            let (all, left) = split(Kind::Goose, there, there, &place, &mut random);
            let makes = all.iter().flatten().map(|body| body.makes(Kind::Goose)).sum::<f32>();
            assert!(
                all.iter().flatten().all(|body| !Kind::Goose.is_chick(&body.life))
                    && (makes + left - there).abs() < 1e-3
            );
        }
    }

    #[test]
    fn hardly_any_hunter_in_a_cave_that_loads_is_hungry() {
        for kind in [Kind::Salamander, Kind::CaveSpider] {
            let hungry = mean(&picked(kind, 0.0, 0.0), |body| f32::from(would_hunt(kind, body.food, false, 0.0)));
            assert!(hungry < 0.05, "{kind:?} {hungry}");
        }
    }
}
