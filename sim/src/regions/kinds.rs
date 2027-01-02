//! What the land grows, and what animals are like far from players. That's all worked out from what's in `species`, by these
//! rules: real animals and these go by the same lists. Ice dragons and frost walkers aren't among them: they don't live on
//! what the land grows.
//!
//! In caves, a chunk is 256 blocks of dark floor, however many chunks those are in.

use super::real::{REAL, number};
use super::{SUMMER, most};
use crate::animals::Kind;
use crate::chunk::SIZE;
use crate::species::{Away, Food as Eaten, Grazes, Much, Numbers};
use std::sync::LazyLock;

/// Where something lives or grows. Each chunk can have some of all of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Land,
    Water,
    Caves,
}

impl Layer {
    pub const ALL: [Layer; 3] = [Layer::Land, Layer::Water, Layer::Caves];
}

/// What animals eat that aren't animals.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Food {
    Grass,
    Twigs,
    /// Only beavers eat these: each one that's eaten is felled.
    Trees,
    ShorePlants,
    Buds,
    Berries,
    Honey,
    Nuts,
    Acorns,
    SmallSeeds,
    Worms,
    Caterpillars,
    Flies,
    Roots,
    Fungi,
    Gnats,
    WaterLife,
    Shrimp,
    Cones,
}

pub const FOOD: usize = 19;

impl Food {
    pub const ALL: [Food; FOOD] = [
        Food::Grass,
        Food::Twigs,
        Food::Trees,
        Food::ShorePlants,
        Food::Buds,
        Food::Berries,
        Food::Honey,
        Food::Nuts,
        Food::Acorns,
        Food::SmallSeeds,
        Food::Worms,
        Food::Caterpillars,
        Food::Flies,
        Food::Roots,
        Food::Fungi,
        Food::Gnats,
        Food::WaterLife,
        Food::Shrimp,
        Food::Cones,
    ];

    pub fn layer(self) -> Layer {
        match self {
            Food::Fungi | Food::Gnats => Layer::Caves,
            _ if PLANTS[self as usize].in_water => Layer::Water,
            _ => Layer::Land,
        }
    }

    /// Whether plants of it, or bees' nests, are really there on loaded land, so that those tell how much there is: see
    /// `reading`. None of those are in water.
    pub fn is_seen(self) -> bool {
        matches!(
            self,
            Food::Grass | Food::Twigs | Food::Trees | Food::Berries | Food::Honey | Food::Fungi | Food::Cones
        )
    }
}

/// What's known of a food, whoever eats it.
struct Plants {
    name: &'static str,
    in_water: bool,
    /// How much of it grows in a year where it grows best, in kcal per square meter, if it's really there: see
    /// `Food::is_seen`. That's as much as what world generation puts there is worth, see `lie`, whoever eats it. Of the
    /// others, as much grows as those that eat it need.
    worth: Option<f32>,
    /// How well it grows on good land, of how well it does where it's best. All caves are as good.
    good: f32,
    /// How much of what those that eat it would need it feeds. They find it just as easily.
    feeds: f32,
}

const fn seen(name: &'static str, worth: f32, good: f32) -> Plants {
    Plants { name, in_water: false, worth: Some(worth), good, feeds: 1.0 }
}

const fn unseen(name: &'static str, good: f32) -> Plants {
    Plants { name, in_water: false, worth: None, good, feeds: 1.0 }
}

/// In the order of `Food`.
const PLANTS: [Plants; FOOD] = [
    seen("grass", 70.0, 0.3),
    seen("twigs", 12.2, 0.4),
    seen("trees by water", 6.2, 0.15),
    unseen("plants by water", 0.4),
    unseen("buds", 0.4),
    Plants { feeds: 0.25, ..seen("berries", 3.8, 0.2) },
    seen("honey", 1.2, 0.2),
    unseen("nuts", 0.4),
    unseen("acorns", 0.4),
    unseen("small seeds", 0.3),
    unseen("worms", 0.4),
    unseen("caterpillars", 0.4),
    unseen("flying insects", 0.65),
    unseen("scraps and roots", 0.4),
    seen("fungi in caves", 1.94, 1.0),
    unseen("gnats in caves", 1.0),
    Plants { in_water: true, ..unseen("small water life", 1.0) },
    Plants { in_water: true, ..unseen("shrimp", 1.0) },
    seen("cones", 1.44, 0.4),
];

/// How well things grow over a year outside of caves, where they do best.
const IN_A_YEAR: f64 = 0.7;

/// Each food by name, about how much of it grows in a year where it grows best, in kcal per square meter, and whether it's in
/// water. Of food that's really there, this only tells how much animals like a place, and how many a new world has there.
pub static FOODS: LazyLock<[(&'static str, f32, bool); FOOD]> = LazyLock::new(|| {
    Food::ALL.map(|food| {
        let plants = &PLANTS[food as usize];
        (plants.name, plants.worth.unwrap_or_else(|| rounded(feeds_all(food))), plants.in_water)
    })
});

/// How much of a food has to grow, in kcal per square meter and year where it's best, for as many as it should support of
/// all that eat it.
fn feeds_all(food: Food) -> f64 {
    let warm = if food.layer() == Layer::Caves { 1.0 } else { IN_A_YEAR };
    let grows = f64::from((SIZE * SIZE) as f32 / SUMMER) * f64::from(PLANTS[food as usize].good) * warm;
    let eaten = |kind: &&Numbers, real: Kind| {
        let part = real.species().eats.iter().find_map(|f| match f {
            Eaten::Wild(eaten, much) if *eaten == food => Some(f64::from(much.part)),
            _ => None,
        })?;
        let Grazes { supports, scarce } = kind.grazes.as_ref()?;
        Some(
            part * f64::from(*supports) * kind.needs_in_cold()
                / f64::from(kind.gets)
                / (grows * f64::from(1.0 - scarce)),
        )
    };
    KINDS.iter().zip(REAL).filter_map(|(kind, real)| eaten(kind, real)).sum()
}

/// To two digits: none of this is known any better. What's halfway goes up, even if that's a bit less as an `f32`.
fn rounded(number: f64) -> f32 {
    format!("{:.1e}", number * (1.0 + 1e-6)).parse().expect("it's a number")
}

impl Numbers {
    /// How much one eats in a day at most, in kcal, if it uses up this many times as much food as where it's warm.
    pub(super) fn eats_at_most(&self, burns: f32) -> f32 {
        (self.grows + self.dies * burns) * self.kcal / self.keeps
    }

    /// How much one needs in a day, in kcal, on average over a year.
    fn needs_in_cold(&self) -> f64 {
        f64::from(self.dies) * f64::from(self.burns) * f64::from(self.kcal) / f64::from(self.keeps)
    }

    /// How well it finds a food.
    fn finds(&self, food: Food, much: &Much) -> f32 {
        let scarce = self.grazes.as_ref().map_or(1.0, |g| g.scarce);
        let usual = || most(food as usize) / PLANTS[food as usize].feeds * PLANTS[food as usize].good * scarce;
        let there = much.there.unwrap_or_else(usual);
        rounded(f64::from(much.part) * self.needs_in_cold() / f64::from(self.gets) / f64::from(there))
    }

    /// How well it catches another.
    fn catches(&self, prey: &Numbers, much: &Much) -> f32 {
        let there = much.there.expect("only dragons go by another rule");
        rounded(f64::from(much.part) * self.needs_in_cold() / (f64::from(there) * f64::from(prey.kcal)))
    }
}

/// What one of `KINDS` eats, and how well. One eats this much in a day for each that there is per chunk.
struct Diet {
    eats: Vec<(Food, f32)>,
    /// Which of `KINDS`.
    hunts: Vec<(usize, f32)>,
}

/// Of each kind, what real ones eat too: it's all from `Species::eats`.
static DIETS: LazyLock<Vec<Diet>> = LazyLock::new(|| {
    let of = |(kind, real): (&&Numbers, Kind)| {
        let mut diet = Diet { eats: Vec::new(), hunts: Vec::new() };
        for food in real.species().eats {
            match food {
                Eaten::Wild(food, much) => diet.eats.push((*food, kind.finds(*food, much))),
                Eaten::Prey(prey, much) => {
                    diet.hunts.extend(number(*prey).map(|prey| (prey, kind.catches(KINDS[prey], much))));
                }
                _ => {}
            }
        }
        diet
    };
    KINDS.iter().zip(REAL).map(of).collect()
});

/// What a kind eats that isn't an animal.
pub(crate) fn eats(kind: usize) -> &'static [(Food, f32)] {
    &DIETS[kind].eats
}

/// Which others it eats.
pub(crate) fn hunts(kind: usize) -> &'static [(usize, f32)] {
    &DIETS[kind].hunts
}

/// All that it eats: which number of a region that is, and how well.
pub(super) fn meals(kind: usize) -> impl Iterator<Item = (usize, f32)> {
    eats(kind).iter().map(|e| (e.0 as usize, e.1)).chain(hunts(kind).iter().map(|h| (FOOD + h.0, h.1)))
}

/// How much of what it needs a kind gets from hunting only this, where there are as many as in a new world: up to 1. What
/// lives in herds is always enough, as `starts` is for a whole one.
pub(super) fn lives_on(hunter: usize, (prey, well): &(usize, f32)) -> f32 {
    let (hunter, prey) = (&KINDS[hunter], &KINDS[*prey]);
    (well * prey.starts * prey.kcal * hunter.keeps / (hunter.kcal * hunter.dies)).min(1.0)
}

/// Which of `KINDS` one is that's surely among them.
const fn known(kind: Kind) -> usize {
    match number(kind) {
        Some(number) => number,
        None => panic!("it isn't a number"),
    }
}

pub const DEER: usize = known(Kind::Deer);
#[cfg(test)]
pub const HARE: usize = known(Kind::Hare);
#[cfg(test)]
pub const WOLF: usize = known(Kind::Wolf);
#[cfg(test)]
pub const BEAR: usize = known(Kind::Bear);
pub const BEAVER: usize = known(Kind::Beaver);
#[cfg(test)]
pub const RAT: usize = known(Kind::Rat);
#[cfg(test)]
pub const CHIPMUNK: usize = known(Kind::Chipmunk);
#[cfg(test)]
pub const OWL: usize = known(Kind::Owl);
#[cfg(test)]
pub const EAGLE: usize = known(Kind::Eagle);
pub const GOOSE: usize = known(Kind::Goose);
pub const PERCH: usize = known(Kind::Perch);
pub const SALMON: usize = known(Kind::Salmon);
#[cfg(test)]
pub const BAT: usize = known(Kind::Bat);
pub const BEETLE: usize = known(Kind::Beetle);
#[cfg(test)]
pub const SALAMANDER: usize = known(Kind::Salamander);
#[cfg(test)]
pub const CAVE_SPIDER: usize = known(Kind::CaveSpider);
#[cfg(test)]
pub const SQUIRREL: usize = known(Kind::Squirrel);
#[cfg(test)]
pub const SHEEP: usize = known(Kind::Sheep);
#[cfg(test)]
pub const MOOSE: usize = known(Kind::Moose);

/// Where one of a kind lives.
pub(super) fn layer_of(kind: usize) -> Layer {
    match REAL[kind] {
        real if real.lives_in_caves() => Layer::Caves,
        real if real.swims() => Layer::Water,
        _ => Layer::Land,
    }
}

/// What each of `REAL` is far from players.
pub(crate) static KINDS: [&Numbers; REAL.len()] = {
    let Away::Numbers(first) = &REAL[0].species().away else { panic!("it isn't a number") };
    let mut all = [first; REAL.len()];
    let mut i = 0;
    while i < all.len() {
        if let Away::Numbers(numbers) = &REAL[i].species().away {
            all[i] = numbers;
        }
        i += 1;
    }
    all
};

/// Who hunts each of them, and how well.
pub(super) static HUNTERS: LazyLock<Vec<Vec<(usize, f32)>>> = LazyLock::new(|| {
    let eats = |hunter: usize, prey: usize| hunts(hunter).iter().find(|h| h.0 == prey).map(|h| (hunter, h.1));
    (0..KINDS.len()).map(|prey| (0..KINDS.len()).filter_map(|hunter| eats(hunter, prey)).collect()).collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_moose_are_not_enough_for_a_hunter_to_live_on() {
        let on = |hunter: usize, prey: usize| {
            lives_on(hunter, hunts(hunter).iter().find(|h| h.0 == prey).expect("it hunts them"))
        };
        assert_eq!([on(WOLF, HARE), on(WOLF, DEER), on(WOLF, SHEEP), on(EAGLE, GOOSE)], [1.0; 4]);
        assert!(on(BEAR, MOOSE) < 0.3 && on(WOLF, MOOSE) < 0.3);
    }
}
