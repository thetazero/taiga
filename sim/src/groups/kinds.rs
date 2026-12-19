//! What each kind of animal is like. How much it needs and how long it lasts without food follow from its weight: see
//! `Life::burns`. How many there are in a group and in the world are chosen, so that the world is fun to walk through.

/// What the land grows. All that eat something share it. Some of it is only for a few, so that there's a place for them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Food {
    Grass,
    Twigs,
    Bark,
    Buds,
    Berries,
    Honey,
    Nuts,
    Acorns,
    Seeds,
    SmallSeeds,
    Worms,
    Caterpillars,
    Flies,
    Insects,
    Roots,
    WaterPlants,
    WaterLife,
    SeaLife,
}

/// How many there are.
pub const FOODS: usize = 18;

impl Food {
    /// Each with what it's called, and about how much of it that can be eaten grows in a year where it grows best, in kcal per
    /// square meter.
    pub const ALL: [(Food, &'static str, f32); FOODS] = [
        (Food::Grass, "grass", 250.0),
        (Food::Twigs, "twigs", 100.0),
        (Food::Bark, "bark by water", 10.0),
        (Food::Buds, "buds", 8.0),
        (Food::Berries, "berries", 5.0),
        (Food::Honey, "honey", 0.3),
        (Food::Nuts, "nuts", 2.0),
        (Food::Acorns, "acorns", 0.5),
        (Food::Seeds, "seeds", 1.5),
        (Food::SmallSeeds, "small seeds", 0.3),
        (Food::Worms, "worms", 0.3),
        (Food::Caterpillars, "caterpillars", 0.3),
        (Food::Flies, "flying insects", 0.2),
        (Food::Insects, "insects", 0.15),
        (Food::Roots, "scraps and roots", 10.0),
        (Food::WaterPlants, "water plants", 16.0),
        (Food::WaterLife, "small water life", 2.7),
        (Food::SeaLife, "small sea life", 1.5),
    ];

    /// Whether snow covers it.
    pub fn is_low(self) -> bool {
        use Food::*;
        !matches!(self, Twigs | Bark | Buds | Honey | Nuts | Acorns | WaterPlants | WaterLife | SeaLife)
    }
}

/// Where a kind can go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Goes {
    Walks,
    Swims,
    /// Along water, and in it.
    Shores,
    Flies,
}

pub struct Life {
    pub name: &'static str,
    /// Without fat, in kg.
    pub lean: f32,
    /// How much fat it has at most, of that.
    pub fat: f32,
    pub goes: Goes,
    /// How far it gets in a step, and how far it sees or smells food, in chunks.
    pub speed: f32,
    pub finds: f32,
    pub eats: &'static [Food],
    pub hunts: &'static [&'static str],
    /// How much one hunts: how many it catches in a day for each that there is per chunk.
    pub catches: f32,
    /// What it burns when it freezes, of what it does else. Those with little of it sleep then.
    pub winter: f32,
    /// Whether it gets hurt above 0°C.
    pub melts: bool,
    /// Whether it has a lair, which it only leaves to hunt, and flees from a lost fight hurt instead of dying.
    pub lair: bool,
    /// How many there are in a group.
    pub group: (u32, u32),
    /// How many young that live on each female has in a year, and whether only one in a group has any.
    pub young: f32,
    pub one_mother: bool,
    /// In years.
    pub lives: f32,
    /// How many there are in a new world.
    pub many: u32,
}

/// For how many days a day counts: they'd starve too soon to be fun if it was as many as a year is short, which is 15.
const DAYS: f32 = 6.0;
/// What one burns in a day, by its weight to the power of 3/4, in kcal: twice what it does at rest.
const BURNS: f32 = 140.0;
/// How much there is in a kg of fat, and of the rest of an animal, for those who eat it.
pub const IN_FAT: f32 = 9000.0;
const IN_MEAT: f32 = 1400.0 * 0.6;

impl Life {
    /// What one needs in a day of the game, in kcal.
    pub fn burns(&self) -> f32 {
        BURNS * self.lean.powf(0.75) * DAYS * if self.is_cold_blooded() { 0.1 } else { 1.0 }
    }

    /// Fish are, and those that melt.
    fn is_cold_blooded(&self) -> bool {
        self.goes == Goes::Swims || self.melts
    }

    /// What there is in the fat of one that has all it can, in kcal.
    pub fn holds(&self) -> f32 {
        self.lean * self.fat * IN_FAT
    }

    /// What eating one gives, with this much of all the fat it can have.
    pub fn gives(&self, fat: f32) -> f32 {
        self.lean * IN_MEAT + self.holds() * fat
    }

    /// How many days it lasts without food.
    pub fn lasts(&self) -> f32 {
        self.holds() / self.burns()
    }

    pub fn sleeps(&self) -> bool {
        self.winter <= 0.25
    }
}

const PLAIN: Life = Life {
    name: "",
    lean: 1.0,
    fat: 0.1,
    goes: Goes::Walks,
    speed: 4.0,
    finds: 12.0,
    eats: &[],
    hunts: &[],
    catches: 0.0,
    winter: 1.0,
    melts: false,
    lair: false,
    group: (1, 1),
    young: 1.0,
    one_mother: false,
    lives: 3.0,
    many: 0,
};

const SONGBIRD: Life = Life {
    lean: 0.02,
    fat: 0.15,
    goes: Goes::Flies,
    speed: 12.0,
    finds: 24.0,
    group: (4, 16),
    young: 4.0,
    lives: 2.0,
    many: 8000,
    ..PLAIN
};

#[rustfmt::skip]
pub static KINDS: &[Life] = &[
    Life { name: "deer", lean: 80.0, fat: 0.2, speed: 14.0, finds: 40.0, eats: &[Food::Grass, Food::Twigs, Food::Berries],
        group: (15, 100), young: 0.8, lives: 10.0, many: 10_000, ..PLAIN },
    Life { name: "wolf", lean: 38.0, fat: 0.15, speed: 40.0, finds: 25.0, hunts: &["deer", "hare", "beaver"], catches: 40.0,
        group: (3, 8), young: 4.0, one_mother: true, lives: 7.0, many: 400, ..PLAIN },
    Life { name: "bear", lean: 200.0, fat: 0.5, speed: 16.0, finds: 40.0, eats: &[Food::Honey, Food::Berries], hunts: &["salmon", "deer", "beaver"], catches: 8.0,
        winter: 0.25, group: (1, 2), young: 0.8, lives: 20.0, many: 220, ..PLAIN },
    Life { name: "hare", lean: 3.0, fat: 0.08, speed: 4.0, eats: &[Food::Twigs, Food::Grass],
        group: (1, 6), young: 2.7, lives: 3.0, many: 22_000, ..PLAIN },
    Life { name: "rat", lean: 0.3, speed: 2.0, eats: &[Food::Roots, Food::Seeds, Food::Berries],
        group: (6, 24), young: 8.0, lives: 2.0, many: 40_000, ..PLAIN },
    Life { name: "chipmunk", lean: 0.1, fat: 0.25, speed: 2.0, eats: &[Food::Nuts, Food::Seeds],
        winter: 0.1, group: (1, 5), young: 4.0, lives: 3.0, many: 32_000, ..PLAIN },
    Life { name: "beaver", lean: 20.0, fat: 0.3, goes: Goes::Shores, speed: 4.0, finds: 16.0, eats: &[Food::Bark, Food::WaterPlants],
        winter: 0.5, group: (2, 6), young: 2.6, one_mother: true, lives: 10.0, many: 240, ..PLAIN },
    Life { name: "grouse", lean: 0.6, goes: Goes::Flies, speed: 5.0, eats: &[Food::Buds, Food::Berries],
        group: (3, 12), young: 3.6, lives: 3.0, many: 8_000, ..PLAIN },
    Life { name: "jay", eats: &[Food::Acorns, Food::Insects], lean: 0.08, speed: 12.0, group: (2, 6), young: 3.0, lives: 5.0, many: 22_000, ..SONGBIRD },
    Life { name: "owl", lean: 1.0, fat: 0.2, goes: Goes::Flies, speed: 30.0, finds: 8.0, hunts: &["rat", "chipmunk", "hare", "grouse", "jay", "great tit", "warbler", "chaffinch", "robin"], catches: 200.0,
        group: (1, 2), young: 2.0, lives: 10.0, many: 230, ..PLAIN },
    Life { name: "eagle", lean: 5.0, fat: 0.15, goes: Goes::Flies, speed: 60.0, finds: 25.0, hunts: &["hare", "rat", "chipmunk", "goose", "grouse", "perch", "salmon"], catches: 120.0,
        group: (1, 2), young: 1.0, lives: 20.0, many: 2_000, ..PLAIN },
    Life { name: "great tit", eats: &[Food::Caterpillars, Food::Insects], many: 15_000, ..SONGBIRD },
    Life { name: "warbler", eats: &[Food::Flies, Food::Insects], lean: 0.009, fat: 0.3, speed: 60.0, many: 110_000, ..SONGBIRD },
    Life { name: "chaffinch", eats: &[Food::SmallSeeds, Food::Insects], speed: 60.0, many: 26_000, ..SONGBIRD },
    Life { name: "robin", eats: &[Food::Worms, Food::Insects], speed: 60.0, group: (2, 6), many: 37_000, ..SONGBIRD },
    Life { name: "goose", lean: 3.5, fat: 0.25, goes: Goes::Flies, speed: 60.0, finds: 40.0, eats: &[Food::WaterPlants],
        group: (12, 80), young: 1.8, lives: 12.0, many: 10_000, ..PLAIN },
    Life { name: "perch", lean: 0.3, goes: Goes::Swims, speed: 5.0, eats: &[Food::WaterLife],
        winter: 0.3, group: (8, 50), young: 4.0, lives: 6.0, many: 200_000, ..PLAIN },
    Life { name: "pike", lean: 4.0, goes: Goes::Swims, speed: 6.0, finds: 8.0, hunts: &["perch"], catches: 1.5,
        winter: 0.3, group: (1, 2), young: 2.5, lives: 10.0, many: 500, ..PLAIN },
    Life { name: "salmon", lean: 6.0, fat: 0.2, goes: Goes::Swims, speed: 12.0, finds: 24.0, eats: &[Food::SeaLife, Food::WaterLife],
        winter: 0.3, group: (8, 40), young: 2.0, lives: 6.0, many: 85_000, ..PLAIN },
    Life { name: "ice dragon", lean: 3000.0, fat: 0.5, goes: Goes::Flies, speed: 120.0, finds: 40.0, hunts: &["deer", "bear", "wolf"], catches: 1500.0,
        melts: true, lair: true, group: (1, 1), young: 0.02, lives: 200.0, many: 18, ..PLAIN },
];

/// Which of `KINDS` is called that.
pub fn named(name: &str) -> usize {
    KINDS.iter().position(|k| k.name == name).expect("it's a kind")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bigger_and_fatter_the_longer_they_last() {
        let lasts = |name| KINDS[named(name)].lasts();
        assert!((3.0..4.5).contains(&lasts("goose")) && (3.5..4.5).contains(&lasts("wolf")));
        assert!((5.5..7.0).contains(&lasts("deer")), "it has to find food in winter");
        let bear = &KINDS[named("bear")];
        assert!(bear.lasts() > 15.0 && bear.lasts() / bear.winter > 60.0);
        assert!(KINDS.iter().all(|k| k.many > 0 && k.hunts.iter().all(|h| named(h) < KINDS.len())));
    }
}
