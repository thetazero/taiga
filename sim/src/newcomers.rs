//! How animals become numbers and numbers become animals, with as many calories in them before and after.
//!
//! Far away, there's only a number of each kind, and each 1 of it is worth the same at any time: `Kind::kcal_each`. As land
//! unloads, all that's in the animals there adds to that: their bodies and stomachs, their young and their eggs. As land
//! loads, animals are picked, one after another, until what the number was worth is used up: how old and how fat they are goes
//! by the time of year, and by how much there is to eat there. If there's too little left for the one that was picked, it's
//! a smaller one. What's too little for a newborn stays a number.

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
/// The least food in one that's picked.
const THINNEST: f32 = 0.1;

/// Which share of all is less than a year old, where there's just enough to eat. Where they starve there are none, and where
/// they do best twice as many.
const YOUNG: f32 = 0.3;
/// When those were born: from when, until when, and which share of them. Most are in spring, and few in winter.
const BIRTHS: [(f64, f64, f32); 4] =
    [(SPRING, YEAR, 0.6), (0.0, AUTUMN, 0.25), (AUTUMN, WINTER, 0.1), (WINTER, SPRING, 0.05)];

/// More than any animal is, as a number.
const MOST: f32 = 2.0;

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
    /// How many kcal each is worth far away, where there's only a number of them: as many as are in a grown one that's as
    /// well fed as most.
    pub(crate) fn kcal_each(self) -> f32 {
        self.kcal_with(&Life::default(), USUALLY_FED)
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

/// How much food those have in them that become real, and how much more or less some have. Those that hunt in caves live off
/// what they caught at some time: see `Kind::holds`.
fn fed(kind: Kind, place: &Place, hibernating: bool) -> (f32, f32) {
    if kind.lives_in_caves() && kind.species().hunts.is_some() {
        return ((PECKISH + kind.holds()) / 2.0, (kind.holds() - PECKISH) / 2.0);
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
        Self { life: Life::grown(kind, random), food: USUALLY_FED, hibernating: false }
    }

    /// Of one of those that would be somewhere.
    pub(crate) fn pick(kind: Kind, place: &Place, random: &mut Random) -> Self {
        let sleeps = kind.hibernates() && season(place.time) == Season::Winter;
        let hibernating = sleeps && random.next() < USUALLY_FAT;
        let (food, differs) = fed(kind, place, hibernating);
        let food = (food + random.between(-differs, differs)).clamp(THINNEST, kind.holds());
        let life = if random.next() < YOUNG * (1.0 + place.thrives) {
            let age = age_of_young(place.time, random);
            Life { age, rested: age, ..Life::default() }
        } else {
            Life::grown(kind, random)
        };
        Self { life, food, hibernating }
    }

    /// How much of a number it is.
    pub(crate) fn makes(&self, kind: Kind) -> f32 {
        kind.kcal_with(&self.life, self.food) / kind.kcal_each()
    }

    /// The same if there's only so much of a number for it: it's as fat, but younger, or if that isn't enough, a newborn
    /// that's thinner. There's none if even that takes more.
    fn within(self, kind: Kind, most: f32) -> Option<Self> {
        if self.makes(kind) <= most {
            return Some(self);
        }
        let kcal = most * kind.kcal_each();
        let body = kcal - self.food * kind.takes_to_fill();
        if body > 0.0 {
            let age = Life::default().age * body / kind.worth(&Life::default());
            return Some(Self { life: Life { age, rested: age, ..Life::default() }, ..self });
        }
        let food = kcal / kind.takes_to_fill();
        (food >= kind.born_with()).then(|| Self { life: Life::born(0, false, None), food, ..self })
    }
}

/// Animals out of what `there` is of a number, for about so much of it, and what's left of it then. On average it's just as
/// much, and never more than there is. If all of it is to be real, only what's too little for a newborn is left.
pub(crate) fn split(kind: Kind, there: f32, about: f32, place: &Place, random: &mut Random) -> (Vec<Body>, f32) {
    let (mut left, mut all) = (there, Vec::new());
    let pick = |random: &mut Random| {
        let can_come = |body: &Body| !place.from_afar || !kind.is_chick(&body.life);
        // All young are chicks for long, but not all are young.
        (0..100).map(|_| Body::pick(kind, place, random)).find(can_come)
    };
    // As if all were in a row, each as long as what it makes, and those that begin on this part of it were real. The part
    // begins somewhere on one, which is likelier to be a big one.
    let mut at = 0.0;
    while about < there && at == 0.0 {
        let Some(first) = pick(random).map(|body| body.makes(kind)) else { break };
        if random.next() * MOST < first {
            at = (first * random.next()).max(f32::MIN_POSITIVE);
        }
    }
    while at < about && left > 0.0 {
        let Some(body) = pick(random).and_then(|body| body.within(kind, left)) else { break };
        if place.from_afar && kind.is_chick(&body.life) {
            break;
        }
        let makes = body.makes(kind);
        (at, left) = (at + makes, (left - makes).max(0.0));
        all.push(body);
    }
    // So that the young find a mother that's there already.
    all.sort_by_key(|body| body.life.is_young());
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
        let mut random = Random(1);
        (0..2000).map(|_| Body::pick(kind, &Place { thrives, ..Place::usual(time) }, &mut random)).collect()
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
            let newborn = kind.born_with() * kind.takes_to_fill() / kind.kcal_each();
            for (time, there) in TIMES.into_iter().flat_map(|time| [0.01, 0.4, 1.0, 7.3, 60.0].map(|n| (time, n))) {
                let place = Place::usual(time);
                let (all, left) = split(kind, there, there, &place, &mut random);
                let makes = all.iter().map(|body| body.makes(kind)).sum::<f32>();
                assert!((makes + left - there).abs() < 1e-4 * there.max(1.0), "{kind:?}: {makes} {left} of {there}");
                assert!(left <= newborn && all.is_empty() == (there < newborn), "{kind:?}: {left} of {there}");
                assert!(all.iter().all(|body| body.food > 0.0 && body.food <= kind.holds()), "{kind:?}");
            }
        }
    }

    #[test]
    fn part_of_a_number_is_as_much_on_average_and_of_the_same_ages_as_all_of_it() {
        let (kind, place) = (Kind::Hare, Place::usual(SUMMER));
        let usual = mean(&picked(kind, SUMMER, 0.0), |body| f32::from(body.life.is_young()));
        let mut random = Random(1);
        for about in [0.1, 0.7, 4.0] {
            let all: Vec<_> = (0..8000).flat_map(|_| split(kind, 50.0, about, &place, &mut random).0).collect();
            let each = all.iter().map(|body| body.makes(kind)).sum::<f32>() / 8000.0;
            assert!((each / about - 1.0).abs() < 0.08, "{each} of {about}");
            let young = mean(&all, |body| f32::from(body.life.is_young()));
            assert!((young - usual).abs() < 0.05, "{about}: {young} {usual}");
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
        assert!((usual.0 - YOUNG).abs() < 0.05 && starve.1 > 0.5, "{usual:?} {starve:?}");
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
    fn no_chick_comes_from_afar() {
        let place = Place { thrives: 1.0, from_afar: true, ..Place::usual(YEAR - DAY) };
        let mut random = Random(1);
        for there in [0.3, 1.5, 40.0] {
            let (all, left) = split(Kind::Goose, there, there, &place, &mut random);
            let makes = all.iter().map(|body| body.makes(Kind::Goose)).sum::<f32>();
            assert!(all.iter().all(|body| !Kind::Goose.is_chick(&body.life)) && (makes + left - there).abs() < 1e-3);
        }
    }

    #[test]
    fn hardly_any_hunter_in_a_cave_that_loads_is_hungry() {
        for kind in [Kind::Salamander, Kind::CaveSpider] {
            let hungry = mean(&picked(kind, 0.0, 0.0), |body| f32::from(would_hunt(kind, body.food, 0.0)));
            assert!(hungry < 0.05, "{kind:?} {hungry}");
        }
    }
}
