//! What the land grows, and what each kind of animal is like. Ice dragons and frost walkers aren't among them: they don't
//! live on what the land grows.
//!
//! Only how heavy animals are and who eats what is from what they're like. The rest was chosen, so that they all live
//! together. One kind breaks even where how well it eats × how much there is per chunk is `dies` × `kcal` / `keeps`.

use std::sync::LazyLock;

/// What animals eat that aren't animals.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Food {
    Grass,
    Twigs,
    Bark,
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
    SeaLife,
}

pub const FOOD: usize = 18;

impl Food {
    pub const ALL: [Food; FOOD] = [
        Food::Grass,
        Food::Twigs,
        Food::Bark,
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
        Food::SeaLife,
    ];
}

/// Those by name, about how much of each grows in a year where it grows best, in kcal per square meter, and whether it's in
/// water. What's in caves is per cave.
pub const FOODS: [(&str, f32, bool); FOOD] = [
    ("grass", 620.0, false),
    ("twigs", 240.0, false),
    ("bark by water", 80.0, false),
    ("plants by water", 29.0, false),
    ("buds", 4.3, false),
    ("berries", 64.0, false),
    ("honey", 15.0, false),
    ("nuts", 0.98, false),
    ("acorns", 0.55, false),
    ("small seeds", 0.23, false),
    ("worms", 0.17, false),
    ("caterpillars", 0.17, false),
    ("flying insects", 0.049, false),
    ("scraps and roots", 4.7, false),
    ("fungi in caves", 8.0, false),
    ("gnats in caves", 1.7, false),
    ("small water life", 8.7, true),
    ("small sea life", 21.0, true),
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
    /// How many of all die in a day if there's no food.
    pub(super) dies: f32,
    /// What it eats, and which of `KINDS`, and how well. One eats this much in a day for each that there is per chunk.
    pub(super) eats: &'static [(Food, f32)],
    pub(super) hunts: &'static [(usize, f32)],
    /// How easily they go to a better region beside theirs: how many do in a day, for each chunk of the border, each that
    /// there is per chunk, and each 1 that it's better. Those in herds don't.
    pub(super) flows: f32,
    /// How many there are per chunk in a new world, where all that it eats grows as well as it can.
    pub(super) starts: f32,
}

impl Kind {
    /// All that it eats: which number of a region that is, and how well.
    pub(super) fn meals(&self) -> impl Iterator<Item = (usize, f32)> {
        self.eats.iter().map(|e| (e.0 as usize, e.1)).chain(self.hunts.iter().map(|h| (FOOD + h.0, h.1)))
    }
}

pub const DEER: usize = 0;
pub const HARE: usize = 1;
#[cfg(test)]
pub const WOLF: usize = 2;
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
pub const EAGLE: usize = 14;
pub const GOOSE: usize = 15;
pub const PERCH: usize = 16;
pub const SALMON: usize = 18;
pub const BAT: usize = 19;
pub const BEETLE: usize = 20;
pub const SALAMANDER: usize = 21;

#[rustfmt::skip]
pub static KINDS: [Kind; 23] = [
    Kind { name: "deer", goes: Goes::Walks, kcal: 140000.0, keeps: 0.5, dies: 0.04, eats: &[(Food::Grass, 0.76), (Food::Twigs, 0.63)], hunts: &[],
        flows: 0.0, starts: 0.0 },
    Kind { name: "hare", goes: Goes::Walks, kcal: 3600.0, keeps: 0.5, dies: 0.08, eats: &[(Food::Grass, 0.017), (Food::Twigs, 0.076)], hunts: &[],
        flows: 6.0, starts: 0.5 },
    Kind { name: "wolf", goes: Goes::Walks, kcal: 58000.0, keeps: 0.15, dies: 0.04, eats: &[], hunts: &[(DEER, 1.1), (HARE, 29.0), (BEAVER, 0.86)],
        flows: 20.0, starts: 0.01 },
    Kind { name: "bear", goes: Goes::Walks, kcal: 300000.0, keeps: 0.15, dies: 0.015, eats: &[(Food::Berries, 34.0), (Food::Honey, 36.0)], hunts: &[(SALMON, 11.0), (DEER, 0.43)],
        flows: 20.0, starts: 0.01 },
    Kind { name: "beaver", goes: Goes::Walks, kcal: 30000.0, keeps: 0.5, dies: 0.04, eats: &[(Food::Bark, 3.3), (Food::ShorePlants, 0.38)], hunts: &[],
        flows: 6.0, starts: 0.1 },
    Kind { name: "rat", goes: Goes::Walks, kcal: 390.0, keeps: 0.5, dies: 0.08, eats: &[(Food::Roots, 0.54), (Food::Berries, 0.0088)], hunts: &[],
        flows: 6.0, starts: 0.3 },
    Kind { name: "chipmunk", goes: Goes::Walks, kcal: 130.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Nuts, 0.65), (Food::Berries, 0.0022)], hunts: &[],
        flows: 6.0, starts: 0.25 },
    Kind { name: "grouse", goes: Goes::Flies, kcal: 800.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Buds, 0.81), (Food::Berries, 0.027)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "jay", goes: Goes::Flies, kcal: 110.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Acorns, 1.1)], hunts: &[],
        flows: 6.0, starts: 0.15 },
    Kind { name: "great tit", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Caterpillars, 0.83)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "warbler", goes: Goes::Flies, kcal: 12.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Flies, 0.82)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "chaffinch", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, eats: &[(Food::SmallSeeds, 0.82)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "robin", goes: Goes::Flies, kcal: 26.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Worms, 0.83)], hunts: &[],
        flows: 6.0, starts: 0.2 },
    Kind { name: "owl", goes: Goes::Flies, kcal: 1400.0, keeps: 0.15, dies: 0.04, eats: &[], hunts: &[(RAT, 5.6), (CHIPMUNK, 3.6), (HARE, 0.035), (GROUSE, 0.23), (JAY, 1.0), (GREAT_TIT, 1.4), (WARBLER, 3.1), (CHAFFINCH, 1.4), (ROBIN, 1.4)],
        flows: 20.0, starts: 0.01 },
    Kind { name: "eagle", goes: Goes::Flies, kcal: 7000.0, keeps: 0.25, dies: 0.02, eats: &[], hunts: &[(PERCH, 0.72), (SALMON, 0.21), (GOOSE, 0.49), (HARE, 0.78), (GROUSE, 2.8)],
        flows: 20.0, starts: 0.004 },
    Kind { name: "goose", goes: Goes::Flies, kcal: 4600.0, keeps: 0.5, dies: 0.04, eats: &[(Food::ShorePlants, 0.58)], hunts: &[],
        flows: 0.0, starts: 0.0 },
    Kind { name: "perch", goes: Goes::Swims, kcal: 390.0, keeps: 0.5, dies: 0.04, eats: &[(Food::WaterLife, 0.065)], hunts: &[],
        flows: 6.0, starts: 1.0 },
    Kind { name: "pike", goes: Goes::Swims, kcal: 5200.0, keeps: 0.3, dies: 0.02, eats: &[], hunts: &[(PERCH, 1.8)],
        flows: 10.0, starts: 0.02 },
    Kind { name: "salmon", goes: Goes::Swims, kcal: 8000.0, keeps: 0.5, dies: 0.04, eats: &[(Food::SeaLife, 0.55)], hunts: &[],
        flows: 0.0, starts: 0.0 },
    Kind { name: "bat", goes: Goes::Flies, kcal: 12.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Gnats, 2.0)], hunts: &[],
        flows: 6.0, starts: 8.0 },
    Kind { name: "beetle", goes: Goes::Walks, kcal: 30.0, keeps: 0.5, dies: 0.06, eats: &[(Food::Fungi, 1.1)], hunts: &[],
        flows: 6.0, starts: 15.0 },
    Kind { name: "salamander", goes: Goes::Walks, kcal: 60.0, keeps: 0.4, dies: 0.02, eats: &[], hunts: &[(BEETLE, 1.6), (BAT, 1.2)],
        flows: 6.0, starts: 2.0 },
    Kind { name: "cave spider", goes: Goes::Walks, kcal: 100.0, keeps: 0.4, dies: 0.01, eats: &[], hunts: &[(BEETLE, 1.0), (BAT, 1.6), (SALAMANDER, 0.42)],
        flows: 6.0, starts: 0.5 },
];

/// Who hunts each of them, and how well.
pub(super) static HUNTERS: LazyLock<Vec<Vec<(usize, f32)>>> = LazyLock::new(|| {
    let hunts = |hunter: usize, prey: usize| KINDS[hunter].hunts.iter().find(|h| h.0 == prey).map(|h| (hunter, h.1));
    (0..KINDS.len()).map(|prey| (0..KINDS.len()).filter_map(|hunter| hunts(hunter, prey)).collect()).collect()
});
