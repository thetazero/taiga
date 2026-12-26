//! What the land grows, and what each kind of animal is like. Ice dragons and frost walkers aren't among them: they don't
//! live on what the land grows.
//!
//! Only how heavy animals are and who eats what is from what they're like. The rest was chosen, so that they all live
//! together: `tools/region-numbers.py` works the numbers out and writes them here, so change them there. One kind breaks
//! even where how well it eats × how much there is per chunk is `dies` × `kcal` / `keeps`, and more in the cold: see `cold`.

use super::real::REAL;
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
    ("grass", 420.0, false),
    ("twigs", 110.0, false),
    ("trees by water", 56.0, false),
    ("plants by water", 18.0, false),
    ("buds", 4.6, false),
    ("berries", 17.0, false),
    ("honey", 11.0, false),
    ("nuts", 3.9, false),
    ("acorns", 0.63, false),
    ("small seeds", 0.26, false),
    ("worms", 0.2, false),
    ("caterpillars", 0.2, false),
    ("flying insects", 0.12, false),
    ("scraps and roots", 6.2, false),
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
    /// How many of the calories that it eats become animals, 0 to 1.
    pub(super) keeps: f32,
    /// How many of all die in a day if there's no food, where it's warm.
    pub(super) dies: f32,
    /// By how much they grow in a day at most, however much food there is, for each there is.
    pub(super) grows: f32,
    /// What it eats, and which of `KINDS`, and how well. One eats this much in a day for each that there is per chunk.
    pub(super) eats: &'static [(Food, f32)],
    pub(super) hunts: &'static [(usize, f32)],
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

    /// All that it eats: which number of a region that is, and how well.
    pub(super) fn meals(&self) -> impl Iterator<Item = (usize, f32)> {
        self.eats.iter().map(|e| (e.0 as usize, e.1)).chain(self.hunts.iter().map(|h| (FOOD + h.0, h.1)))
    }
}

pub const DEER: usize = 0;
pub const HARE: usize = 1;
#[cfg(test)]
pub const WOLF: usize = 2;
#[cfg(test)]
pub const BEAR: usize = 3;
pub const BEAVER: usize = 4;
pub const RAT: usize = 5;
pub const CHIPMUNK: usize = 6;
pub const GROUSE: usize = 7;
pub const JAY: usize = 8;
pub const GREAT_TIT: usize = 9;
pub const WARBLER: usize = 10;
pub const CHAFFINCH: usize = 11;
pub const ROBIN: usize = 12;
#[cfg(test)]
pub const OWL: usize = 13;
#[cfg(test)]
pub const EAGLE: usize = 14;
pub const GOOSE: usize = 15;
pub const PERCH: usize = 16;
pub const SALMON: usize = 18;
pub const BAT: usize = 19;
pub const BEETLE: usize = 20;
pub const SALAMANDER: usize = 21;
#[cfg(test)]
pub const CAVE_SPIDER: usize = 22;
pub const SQUIRREL: usize = 23;

/// Where one of a kind lives.
pub(super) fn layer_of(kind: usize) -> Layer {
    match KINDS[kind].goes {
        _ if REAL[kind].lives_in_caves() => Layer::Caves,
        Goes::Swims => Layer::Water,
        _ => Layer::Land,
    }
}

#[rustfmt::skip]
pub static KINDS: [Kind; 24] = [
    Kind { name: "deer", goes: Goes::Walks, kcal: 140000.0, keeps: 0.5, dies: 0.01, grows: 0.03, eats: &[(Food::Grass, 0.65), (Food::Twigs, 0.14)], hunts: &[],
        flows: 0.0, starts: 130.0 },
    Kind { name: "hare", goes: Goes::Walks, kcal: 3600.0, keeps: 0.5, dies: 0.04, grows: 0.07, eats: &[(Food::Grass, 0.0073), (Food::Twigs, 0.13)], hunts: &[],
        flows: 1.5, starts: 2.1 },
    Kind { name: "wolf", goes: Goes::Walks, kcal: 58000.0, keeps: 0.12, dies: 0.02, grows: 0.03, eats: &[], hunts: &[(DEER, 0.38), (HARE, 6.6), (BEAVER, 0.59)],
        flows: 12.0, starts: 0.016 },
    Kind { name: "bear", goes: Goes::Walks, kcal: 300000.0, keeps: 0.45, dies: 0.015, grows: 0.03, eats: &[(Food::Berries, 130.0), (Food::Honey, 11.0), (Food::Cones, 5.8), (Food::Grass, 0.14)], hunts: &[(DEER, 0.79), (SALMON, 8.2)],
        flows: 5.0, starts: 0.034 },
    Kind { name: "beaver", goes: Goes::Walks, kcal: 30000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::Trees, 3.3), (Food::ShorePlants, 0.64)], hunts: &[],
        flows: 1.5, starts: 0.34 },
    Kind { name: "rat", goes: Goes::Walks, kcal: 390.0, keeps: 0.5, dies: 0.08, grows: 0.07, eats: &[(Food::Roots, 0.54), (Food::Berries, 0.003)], hunts: &[],
        flows: 1.5, starts: 0.71 },
    Kind { name: "chipmunk", goes: Goes::Walks, kcal: 390.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Nuts, 0.65), (Food::Berries, 0.0023)], hunts: &[],
        flows: 1.5, starts: 0.75 },
    Kind { name: "grouse", goes: Goes::Flies, kcal: 1000.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Buds, 1.4), (Food::Berries, 0.0057)], hunts: &[],
        flows: 1.5, starts: 0.37 },
    Kind { name: "jay", goes: Goes::Flies, kcal: 110.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Acorns, 1.1)], hunts: &[],
        flows: 1.5, starts: 0.6 },
    Kind { name: "great tit", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Caterpillars, 0.81)], hunts: &[],
        flows: 1.5, starts: 0.74 },
    Kind { name: "warbler", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Flies, 0.83)], hunts: &[],
        flows: 1.5, starts: 0.45 },
    Kind { name: "chaffinch", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::SmallSeeds, 0.81)], hunts: &[],
        flows: 1.5, starts: 1.1 },
    Kind { name: "robin", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Worms, 0.79)], hunts: &[],
        flows: 1.5, starts: 0.76 },
    Kind { name: "owl", goes: Goes::Flies, kcal: 1400.0, keeps: 0.08, dies: 0.04, grows: 0.05, eats: &[], hunts: &[(RAT, 11.0), (CHIPMUNK, 2.4), (HARE, 0.071), (GROUSE, 0.38), (JAY, 2.1), (GREAT_TIT, 2.9), (WARBLER, 2.9), (CHAFFINCH, 2.9), (ROBIN, 2.9)],
        flows: 12.0, starts: 0.0085 },
    Kind { name: "eagle", goes: Goes::Flies, kcal: 7000.0, keeps: 0.1, dies: 0.02, grows: 0.03, eats: &[], hunts: &[(PERCH, 3.9), (SALMON, 0.58), (GOOSE, 1.2), (HARE, 0.64), (GROUSE, 4.9), (SQUIRREL, 0.46)],
        flows: 4.0, starts: 0.02 },
    Kind { name: "goose", goes: Goes::Flies, kcal: 5000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::ShorePlants, 1.1)], hunts: &[],
        flows: 0.0, starts: 86.0 },
    Kind { name: "perch", goes: Goes::Swims, kcal: 1000.0, keeps: 0.5, dies: 0.04, grows: 0.15, eats: &[(Food::WaterLife, 0.065)], hunts: &[],
        flows: 6.0, starts: 2.7 },
    Kind { name: "pike", goes: Goes::Swims, kcal: 10000.0, keeps: 0.3, dies: 0.0078, grows: 0.026, eats: &[], hunts: &[(PERCH, 0.42)],
        flows: 10.0, starts: 0.055 },
    Kind { name: "salmon", goes: Goes::Swims, kcal: 8000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::Shrimp, 0.56)], hunts: &[],
        flows: 6.0, starts: 0.4 },
    Kind { name: "bat", goes: Goes::Flies, kcal: 40.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Gnats, 0.054)], hunts: &[],
        flows: 0.0, starts: 2.2 },
    Kind { name: "beetle", goes: Goes::Walks, kcal: 10000.0, keeps: 0.5, dies: 0.002, grows: 0.03, eats: &[(Food::Fungi, 0.028)], hunts: &[],
        flows: 0.0, starts: 2.4 },
    Kind { name: "salamander", goes: Goes::Walks, kcal: 4000.0, keeps: 0.4, dies: 0.002, grows: 0.02, eats: &[], hunts: &[(BEETLE, 0.0016), (BAT, 0.014)],
        flows: 0.0, starts: 0.9 },
    Kind { name: "cave spider", goes: Goes::Walks, kcal: 24000.0, keeps: 0.4, dies: 0.0008, grows: 0.01, eats: &[], hunts: &[(BEETLE, 0.0029), (BAT, 0.035), (SALAMANDER, 0.0017)],
        flows: 0.0, starts: 0.3 },
    Kind { name: "squirrel", goes: Goes::Walks, kcal: 500.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Cones, 0.24)], hunts: &[],
        flows: 1.5, starts: 0.6 },
];

/// Who hunts each of them, and how well.
pub(super) static HUNTERS: LazyLock<Vec<Vec<(usize, f32)>>> = LazyLock::new(|| {
    let hunts = |hunter: usize, prey: usize| KINDS[hunter].hunts.iter().find(|h| h.0 == prey).map(|h| (hunter, h.1));
    (0..KINDS.len()).map(|prey| (0..KINDS.len()).filter_map(|hunter| hunts(hunter, prey)).collect()).collect()
});
