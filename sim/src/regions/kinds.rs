//! What the land grows, and what each kind of animal is like. Ice dragons and frost walkers aren't among them: they don't
//! live on what the land grows.
//!
//! Who eats what, and how well, is in `species`: real animals and these go by the same list. Only that and how heavy they
//! are is from what they're like. The rest was chosen, so that they all live together: `tools/region-numbers.py` works the
//! numbers out and writes them here and there, so change them in that. One kind breaks even where how well it eats × how
//! much there is per chunk is `dies` × `kcal` / `keeps`, and more in the cold: see `cold`. Of what isn't an animal, it has
//! to be more: see `Kind::gets`.

use super::real::{REAL, number};
use crate::species::Food as Eaten;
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
            _ if FOODS[self as usize].2 => Layer::Water,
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

/// Those by name, about how much of each grows in a year where it grows best, in kcal per square meter, and whether it's in
/// water. Of food that's really there, see `Food::is_seen`, there's as much as that is
/// worth: see `lie`. For that, the number here only tells how much animals like a place, and how many a new world has there.
pub const FOODS: [(&str, f32, bool); FOOD] = [
    ("grass", 630.0, false),
    ("twigs", 110.0, false),
    ("trees by water", 56.0, false),
    ("plants by water", 13.0, false),
    ("buds", 4.4, false),
    ("berries", 34.0, false),
    ("honey", 11.0, false),
    ("nuts", 3.7, false),
    ("acorns", 0.58, false),
    ("small seeds", 0.26, false),
    ("worms", 0.2, false),
    ("caterpillars", 0.2, false),
    ("flying insects", 0.12, false),
    ("scraps and roots", 5.9, false),
    ("fungi in caves", 17.5, false),
    ("gnats in caves", 1.1, false),
    ("small water life", 24.0, true),
    ("shrimp", 21.0, true),
    ("cones", 13.0, false),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goes {
    Walks,
    Swims,
    /// It lives on land, but gets over water.
    Flies,
}

pub struct Kind {
    pub name: &'static str,
    pub goes: Goes,
    /// How much is in one, in kcal.
    pub(super) kcal: f32,
    /// How many kcal it gets out of each in what it eats that isn't an animal. The less that is, the fewer live on the same
    /// land, and the fewer of those that hunt them.
    pub(crate) gets: f32,
    /// How many of the calories that it gets become animals, 0 to 1.
    pub(super) keeps: f32,
    /// How many of all die in a day if there's no food, where it's warm.
    pub(super) dies: f32,
    /// By how much they grow in a day at most, however much food there is, for each there is.
    pub(super) grows: f32,
    /// How easily they go to a better region beside theirs: how many do in a day, for each chunk of the border, each that
    /// there is per chunk, and each 1 that it's better. Those in herds don't.
    pub(super) flows: f32,
    /// How many there are per chunk in a new world, where all that it eats grows as well as it can, or in each herd.
    /// Those with 0 aren't in the world yet.
    pub(super) starts: f32,
}

impl Kind {
    /// How much one eats in a day at most, in kcal, if it uses up this many times as much food as where it's warm.
    pub(super) fn eats_at_most(&self, burns: f32) -> f32 {
        (self.grows + self.dies * burns) * self.kcal / self.keeps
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
    let of = |real: &crate::animals::Kind| {
        let all = || real.species().eats.iter();
        let grown = |food: &Eaten| if let Eaten::Wild(food, well) = food { Some((*food, *well)) } else { None };
        let prey = |food: &Eaten| if let Eaten::Prey(kind, well) = food { Some((number(*kind)?, *well)) } else { None };
        Diet { eats: all().filter_map(grown).collect(), hunts: all().filter_map(prey).collect() }
    };
    REAL.iter().map(of).collect()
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

pub const DEER: usize = 0;
#[cfg(test)]
pub const HARE: usize = 1;
#[cfg(test)]
pub const WOLF: usize = 2;
#[cfg(test)]
pub const BEAR: usize = 3;
pub const BEAVER: usize = 4;
#[cfg(test)]
pub const RAT: usize = 5;
#[cfg(test)]
pub const CHIPMUNK: usize = 6;
#[cfg(test)]
pub const JAY: usize = 8;
#[cfg(test)]
pub const GREAT_TIT: usize = 9;
#[cfg(test)]
pub const WARBLER: usize = 10;
#[cfg(test)]
pub const CHAFFINCH: usize = 11;
#[cfg(test)]
pub const ROBIN: usize = 12;
#[cfg(test)]
pub const OWL: usize = 13;
#[cfg(test)]
pub const EAGLE: usize = 14;
pub const GOOSE: usize = 15;
pub const PERCH: usize = 16;
pub const SALMON: usize = 18;
#[cfg(test)]
pub const BAT: usize = 19;
pub const BEETLE: usize = 20;
#[cfg(test)]
pub const SALAMANDER: usize = 21;
#[cfg(test)]
pub const CAVE_SPIDER: usize = 22;
#[cfg(test)]
pub const SQUIRREL: usize = 23;
pub const SHEEP: usize = 24;
#[cfg(test)]
pub const MOOSE: usize = 25;

/// Where one of a kind lives.
pub(super) fn layer_of(kind: usize) -> Layer {
    match KINDS[kind].goes {
        _ if REAL[kind].lives_in_caves() => Layer::Caves,
        Goes::Swims => Layer::Water,
        _ => Layer::Land,
    }
}

#[rustfmt::skip]
pub static KINDS: [Kind; 26] = [
    Kind { name: "deer", goes: Goes::Walks, kcal: 140000.0, gets: 0.5, keeps: 0.5, dies: 0.01, grows: 0.03,
        flows: 0.0, starts: 65.0 },
    Kind { name: "hare", goes: Goes::Walks, kcal: 7200.0, gets: 0.5, keeps: 0.5, dies: 0.04, grows: 0.07,
        flows: 1.5, starts: 0.525 },
    Kind { name: "wolf", goes: Goes::Walks, kcal: 58000.0, gets: 0.5, keeps: 0.12, dies: 0.02, grows: 0.03,
        flows: 12.0, starts: 0.008 },
    Kind { name: "bear", goes: Goes::Walks, kcal: 300000.0, gets: 0.5, keeps: 0.45, dies: 0.015, grows: 0.03,
        flows: 5.0, starts: 0.017 },
    Kind { name: "beaver", goes: Goes::Walks, kcal: 30000.0, gets: 0.5, keeps: 0.5, dies: 0.04, grows: 0.05,
        flows: 1.5, starts: 0.17 },
    Kind { name: "rat", goes: Goes::Walks, kcal: 390.0, gets: 0.5, keeps: 0.5, dies: 0.08, grows: 0.07,
        flows: 1.5, starts: 0.355 },
    Kind { name: "chipmunk", goes: Goes::Walks, kcal: 390.0, gets: 0.25, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.1875 },
    Kind { name: "grouse", goes: Goes::Flies, kcal: 1000.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.185 },
    Kind { name: "jay", goes: Goes::Flies, kcal: 110.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.3 },
    Kind { name: "great tit", goes: Goes::Flies, kcal: 26.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.37 },
    Kind { name: "warbler", goes: Goes::Flies, kcal: 26.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.225 },
    Kind { name: "chaffinch", goes: Goes::Flies, kcal: 26.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.55 },
    Kind { name: "robin", goes: Goes::Flies, kcal: 26.0, gets: 0.25, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.19 },
    Kind { name: "owl", goes: Goes::Flies, kcal: 1400.0, gets: 0.5, keeps: 0.08, dies: 0.04, grows: 0.05,
        flows: 12.0, starts: 0.00425 },
    Kind { name: "eagle", goes: Goes::Flies, kcal: 7000.0, gets: 0.5, keeps: 0.1, dies: 0.02, grows: 0.03,
        flows: 4.0, starts: 0.01 },
    Kind { name: "goose", goes: Goes::Flies, kcal: 5000.0, gets: 0.5, keeps: 0.5, dies: 0.04, grows: 0.05,
        flows: 0.0, starts: 43.0 },
    Kind { name: "perch", goes: Goes::Swims, kcal: 1000.0, gets: 0.5, keeps: 0.5, dies: 0.04, grows: 0.15,
        flows: 6.0, starts: 1.35 },
    Kind { name: "pike", goes: Goes::Swims, kcal: 10000.0, gets: 0.5, keeps: 0.3, dies: 0.0078, grows: 0.026,
        flows: 10.0, starts: 0.0275 },
    Kind { name: "salmon", goes: Goes::Swims, kcal: 8000.0, gets: 0.5, keeps: 0.5, dies: 0.04, grows: 0.05,
        flows: 6.0, starts: 0.2 },
    Kind { name: "bat", goes: Goes::Flies, kcal: 40.0, gets: 0.5, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 0.0, starts: 1.1 },
    Kind { name: "beetle", goes: Goes::Walks, kcal: 10000.0, gets: 0.5, keeps: 0.5, dies: 0.002, grows: 0.03,
        flows: 0.0, starts: 1.2 },
    Kind { name: "salamander", goes: Goes::Walks, kcal: 4000.0, gets: 0.5, keeps: 0.4, dies: 0.002, grows: 0.02,
        flows: 0.0, starts: 0.45 },
    Kind { name: "cave spider", goes: Goes::Walks, kcal: 24000.0, gets: 0.5, keeps: 0.4, dies: 0.0008, grows: 0.01,
        flows: 0.0, starts: 0.15 },
    Kind { name: "squirrel", goes: Goes::Walks, kcal: 500.0, gets: 0.25, keeps: 0.5, dies: 0.06, grows: 0.07,
        flows: 1.5, starts: 0.15 },
    Kind { name: "sheep", goes: Goes::Walks, kcal: 50000.0, gets: 0.5, keeps: 0.5, dies: 0.015, grows: 0.03,
        flows: 0.0, starts: 12.0 },
    Kind { name: "moose", goes: Goes::Walks, kcal: 560000.0, gets: 0.5, keeps: 0.5, dies: 0.01, grows: 0.02,
        flows: 5.0, starts: 0.012 },
];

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
