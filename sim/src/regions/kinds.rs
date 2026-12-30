//! What the land grows, and what each kind of animal is like. Ice dragons and frost walkers aren't among them: they don't
//! live on what the land grows.
//!
//! Only how heavy animals are and who eats what is from what they're like. The rest was chosen, so that they all live
//! together: `tools/region-numbers.py` works the numbers out and writes them here, so change them there. One kind breaks
//! even where how well it eats × how much there is per chunk is `dies` × `kcal` / `keeps`, and more in the cold: see `cold`.
//! Of what isn't an animal, it has to be more: see `GETS`.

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

    /// Whether it isn't seen, but there's more or less of it the more trees there are.
    pub fn is_by_woods(self) -> bool {
        matches!(self, Food::Buds | Food::Nuts | Food::Acorns | Food::Caterpillars | Food::SmallSeeds)
    }

    /// Whether how much there can be of it is known where someone looked at the ground and the trees.
    pub fn is_learned(self) -> bool {
        self.is_seen() || self.is_by_woods()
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

/// How many kcal animals get out of each in what they eat that isn't an animal. The less that is, the fewer live on the same
/// land, of all kinds: hunters go by how many there are of the others. `tools/region-numbers.py` goes by it too.
pub const GETS: f32 = 0.5;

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

    /// How much of what it needs it gets from hunting only this, where there are as many as in a new world: up to 1. What
    /// lives in herds is always enough, as `starts` is for a whole one.
    pub(super) fn lives_on(&self, (prey, well): &(usize, f32)) -> f32 {
        let prey_kind = &KINDS[*prey];
        (well * prey_kind.starts * prey_kind.kcal * self.keeps / (self.kcal * self.dies)).min(1.0)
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
pub const SHEEP: usize = 24;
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
    Kind { name: "deer", goes: Goes::Walks, kcal: 140000.0, keeps: 0.5, dies: 0.01, grows: 0.03, eats: &[(Food::Grass, 1.3), (Food::Twigs, 0.28)], hunts: &[],
        flows: 0.0, starts: 65.0 },
    Kind { name: "hare", goes: Goes::Walks, kcal: 3600.0, keeps: 0.5, dies: 0.04, grows: 0.07, eats: &[(Food::Grass, 0.015), (Food::Twigs, 0.25)], hunts: &[],
        flows: 1.5, starts: 1.05 },
    Kind { name: "wolf", goes: Goes::Walks, kcal: 58000.0, keeps: 0.12, dies: 0.02, grows: 0.03, eats: &[], hunts: &[(DEER, 0.76), (HARE, 13.0), (BEAVER, 1.2), (SHEEP, 1.3), (MOOSE, 0.16)],
        flows: 12.0, starts: 0.008 },
    Kind { name: "bear", goes: Goes::Walks, kcal: 300000.0, keeps: 0.45, dies: 0.015, grows: 0.03, eats: &[(Food::Berries, 270.0), (Food::Honey, 22.0), (Food::Cones, 12.0), (Food::Grass, 0.28)], hunts: &[(DEER, 1.6), (SALMON, 16.0), (MOOSE, 0.16)],
        flows: 5.0, starts: 0.017 },
    Kind { name: "beaver", goes: Goes::Walks, kcal: 30000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::Trees, 6.6), (Food::ShorePlants, 1.3)], hunts: &[],
        flows: 1.5, starts: 0.17 },
    Kind { name: "rat", goes: Goes::Walks, kcal: 390.0, keeps: 0.5, dies: 0.08, grows: 0.07, eats: &[(Food::Roots, 1.1), (Food::Berries, 0.0061)], hunts: &[],
        flows: 1.5, starts: 0.355 },
    Kind { name: "chipmunk", goes: Goes::Walks, kcal: 390.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Nuts, 1.3), (Food::Berries, 0.0046)], hunts: &[],
        flows: 1.5, starts: 0.375 },
    Kind { name: "grouse", goes: Goes::Flies, kcal: 1000.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Buds, 2.7), (Food::Berries, 0.011)], hunts: &[],
        flows: 1.5, starts: 0.185 },
    Kind { name: "jay", goes: Goes::Flies, kcal: 110.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Acorns, 2.2)], hunts: &[],
        flows: 1.5, starts: 0.3 },
    Kind { name: "great tit", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Caterpillars, 1.6)], hunts: &[],
        flows: 1.5, starts: 0.37 },
    Kind { name: "warbler", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Flies, 1.7)], hunts: &[],
        flows: 1.5, starts: 0.225 },
    Kind { name: "chaffinch", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::SmallSeeds, 1.6)], hunts: &[],
        flows: 1.5, starts: 0.55 },
    Kind { name: "robin", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Worms, 1.6)], hunts: &[],
        flows: 1.5, starts: 0.38 },
    Kind { name: "owl", goes: Goes::Flies, kcal: 1400.0, keeps: 0.08, dies: 0.04, grows: 0.05, eats: &[], hunts: &[(RAT, 23.0), (CHIPMUNK, 4.9), (HARE, 0.14), (GROUSE, 0.76), (JAY, 4.2), (GREAT_TIT, 5.9), (WARBLER, 5.9), (CHAFFINCH, 5.9), (ROBIN, 5.9)],
        flows: 12.0, starts: 0.00425 },
    Kind { name: "eagle", goes: Goes::Flies, kcal: 7000.0, keeps: 0.1, dies: 0.02, grows: 0.03, eats: &[], hunts: &[(PERCH, 7.7), (SALMON, 1.2), (GOOSE, 2.5), (HARE, 1.3), (GROUSE, 9.8), (SQUIRREL, 0.92)],
        flows: 4.0, starts: 0.01 },
    Kind { name: "goose", goes: Goes::Flies, kcal: 5000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::ShorePlants, 2.2)], hunts: &[],
        flows: 0.0, starts: 43.0 },
    Kind { name: "perch", goes: Goes::Swims, kcal: 1000.0, keeps: 0.5, dies: 0.04, grows: 0.15, eats: &[(Food::WaterLife, 0.13)], hunts: &[],
        flows: 6.0, starts: 1.35 },
    Kind { name: "pike", goes: Goes::Swims, kcal: 10000.0, keeps: 0.3, dies: 0.0078, grows: 0.026, eats: &[], hunts: &[(PERCH, 0.84)],
        flows: 10.0, starts: 0.0275 },
    Kind { name: "salmon", goes: Goes::Swims, kcal: 8000.0, keeps: 0.5, dies: 0.04, grows: 0.05, eats: &[(Food::Shrimp, 1.1)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "bat", goes: Goes::Flies, kcal: 40.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Gnats, 0.11)], hunts: &[],
        flows: 0.0, starts: 1.1 },
    Kind { name: "beetle", goes: Goes::Walks, kcal: 10000.0, keeps: 0.5, dies: 0.002, grows: 0.03, eats: &[(Food::Fungi, 0.056)], hunts: &[],
        flows: 0.0, starts: 1.2 },
    Kind { name: "salamander", goes: Goes::Walks, kcal: 4000.0, keeps: 0.4, dies: 0.002, grows: 0.02, eats: &[], hunts: &[(BEETLE, 0.0031), (BAT, 0.029)],
        flows: 0.0, starts: 0.45 },
    Kind { name: "cave spider", goes: Goes::Walks, kcal: 24000.0, keeps: 0.4, dies: 0.0008, grows: 0.01, eats: &[], hunts: &[(BEETLE, 0.0057), (BAT, 0.069), (SALAMANDER, 0.0035)],
        flows: 0.0, starts: 0.15 },
    Kind { name: "squirrel", goes: Goes::Walks, kcal: 500.0, keeps: 0.5, dies: 0.06, grows: 0.07, eats: &[(Food::Cones, 0.48)], hunts: &[],
        flows: 1.5, starts: 0.3 },
    Kind { name: "sheep", goes: Goes::Walks, kcal: 50000.0, keeps: 0.5, dies: 0.015, grows: 0.03, eats: &[(Food::Grass, 0.42)], hunts: &[],
        flows: 0.0, starts: 12.0 },
    Kind { name: "moose", goes: Goes::Walks, kcal: 560000.0, keeps: 0.5, dies: 0.01, grows: 0.02, eats: &[(Food::Grass, 1.2), (Food::Twigs, 4.2)], hunts: &[],
        flows: 5.0, starts: 0.012 },
];

/// Who hunts each of them, and how well.
pub(super) static HUNTERS: LazyLock<Vec<Vec<(usize, f32)>>> = LazyLock::new(|| {
    let hunts = |hunter: usize, prey: usize| KINDS[hunter].hunts.iter().find(|h| h.0 == prey).map(|h| (hunter, h.1));
    (0..KINDS.len()).map(|prey| (0..KINDS.len()).filter_map(|hunter| hunts(hunter, prey)).collect()).collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_moose_are_not_enough_for_a_hunter_to_live_on() {
        let on = |hunter: usize, prey: usize| {
            KINDS[hunter].lives_on(KINDS[hunter].hunts.iter().find(|h| h.0 == prey).expect("it hunts them"))
        };
        assert_eq!([on(WOLF, HARE), on(WOLF, DEER), on(WOLF, SHEEP), on(EAGLE, GOOSE)], [1.0; 4]);
        assert!(on(BEAR, MOOSE) < 0.3 && on(WOLF, MOOSE) < 0.3);
    }
}
