//! What each kind of animal is like. How much it needs and how long it lasts without food follow from its weight: see
//! `Life::burns`. How many there are in a group and in the world are chosen, so that the world is fun to walk through.

/// Where what a kind eats grows. Each eats something else there: hares eat what deer leave.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grows {
    Meadows,
    Woods,
    /// On the ground, in woods and out: seeds, berries, worms.
    Ground,
    Water,
    /// Trees next to water.
    Banks,
}

impl Grows {
    pub fn name(self) -> &'static str {
        match self {
            Grows::Meadows => "meadows",
            Grows::Woods => "woods",
            Grows::Ground => "ground",
            Grows::Water => "water",
            Grows::Banks => "banks",
        }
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
    /// How far it gets in a step, in chunks, and how far it looks around. Hunters see or smell prey from that far.
    pub speed: f32,
    pub finds: f32,
    pub eats: Option<Grows>,
    pub hunts: &'static [&'static str],
    /// Whether it lives off cold instead.
    pub eats_cold: bool,
    /// How many form out of cold in a day, if all the world was as cold as they like. All other animals are only born.
    pub forms: f32,
    /// What it burns when it freezes, of what it does else. Those with little of it sleep then.
    pub winter: f32,
    /// How warm it may be, in °C.
    pub warmest: f32,
    /// Whether it leaves for warmer places when there's little to eat, and comes back when things grow at home.
    pub migrates: bool,
    /// Whether it has a lair, which it only leaves to hunt.
    pub lair: bool,
    /// How many there are in a group.
    pub group: (u32, u32),
    /// How many young that live on each female has in a year, and whether only one in a group has any.
    pub young: f32,
    pub one_mother: bool,
    /// In years.
    pub lives: f32,
    /// How far it stays from other groups of its kind, in chunks. Small groups need it to have young: see `keeps_territory`.
    pub apart: f32,
    /// How many there are in a new world. What grows in a year feeds `feeds` times that.
    pub many: u32,
    pub feeds: f32,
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

    fn is_cold_blooded(&self) -> bool {
        self.goes == Goes::Swims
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

    /// Whether it only has young where there are no others.
    pub fn keeps_territory(&self) -> bool {
        self.apart > 0.0 && self.group.1 <= 8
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
    eats: None,
    hunts: &[],
    eats_cold: false,
    forms: 0.0,
    winter: 1.0,
    warmest: 45.0,
    migrates: false,
    lair: false,
    group: (1, 1),
    young: 1.0,
    one_mother: false,
    lives: 3.0,
    apart: 0.0,
    many: 0,
    feeds: 2.0,
};

const SONGBIRD: Life = Life {
    lean: 0.02,
    fat: 0.15,
    goes: Goes::Flies,
    speed: 12.0,
    finds: 24.0,
    eats: Some(Grows::Ground),
    group: (4, 16),
    young: 4.0,
    lives: 2.0,
    many: 8000,
    ..PLAIN
};

#[rustfmt::skip]
pub static KINDS: &[Life] = &[
    Life { name: "deer", lean: 80.0, fat: 0.2, speed: 14.0, finds: 40.0, eats: Some(Grows::Meadows),
        migrates: true, group: (15, 100), young: 0.8, lives: 10.0, apart: 20.0, many: 15_000, ..PLAIN },
    Life { name: "wolf", lean: 38.0, fat: 0.15, speed: 40.0, finds: 25.0, hunts: &["deer", "hare", "beaver"],
        group: (3, 8), young: 4.0, one_mother: true, lives: 7.0, apart: 60.0, many: 350, ..PLAIN },
    Life { name: "bear", lean: 200.0, fat: 0.5, speed: 16.0, finds: 40.0, eats: Some(Grows::Ground), hunts: &["salmon"],
        winter: 0.25, group: (1, 2), young: 0.8, lives: 20.0, apart: 45.0, many: 300, ..PLAIN },
    Life { name: "hare", lean: 3.0, fat: 0.08, speed: 4.0, eats: Some(Grows::Meadows),
        group: (1, 6), young: 5.0, lives: 3.0, many: 20_000, ..PLAIN },
    Life { name: "rat", lean: 0.3, speed: 2.0, eats: Some(Grows::Ground),
        group: (6, 24), young: 8.0, lives: 2.0, many: 60_000, ..PLAIN },
    Life { name: "chipmunk", lean: 0.1, fat: 0.25, speed: 2.0, eats: Some(Grows::Ground),
        winter: 0.1, group: (1, 5), young: 4.0, lives: 3.0, many: 15_000, ..PLAIN },
    Life { name: "beaver", lean: 20.0, fat: 0.3, goes: Goes::Shores, speed: 4.0, finds: 16.0, eats: Some(Grows::Banks),
        winter: 0.5, group: (2, 6), young: 2.0, one_mother: true, lives: 10.0, apart: 16.0, many: 2_000, feeds: 30.0, ..PLAIN },
    Life { name: "grouse", lean: 0.6, goes: Goes::Flies, speed: 5.0, eats: Some(Grows::Woods),
        group: (3, 12), young: 3.0, lives: 3.0, many: 10_000, ..PLAIN },
    Life { name: "jay", lean: 0.08, speed: 12.0, group: (2, 6), young: 3.0, lives: 5.0, many: 5_000, ..SONGBIRD },
    Life { name: "owl", lean: 1.0, fat: 0.2, goes: Goes::Flies, speed: 30.0, finds: 8.0, hunts: &["rat", "chipmunk", "hare", "grouse"],
        group: (1, 2), young: 2.0, lives: 10.0, apart: 12.0, many: 600, ..PLAIN },
    Life { name: "eagle", lean: 5.0, fat: 0.15, goes: Goes::Flies, speed: 60.0, finds: 25.0, hunts: &["hare", "goose", "grouse", "perch", "salmon"],
        group: (1, 2), young: 1.0, lives: 20.0, apart: 40.0, many: 200, ..PLAIN },
    Life { name: "great tit", ..SONGBIRD },
    Life { name: "warbler", lean: 0.009, fat: 0.3, migrates: true, speed: 60.0, ..SONGBIRD },
    Life { name: "chaffinch", migrates: true, speed: 60.0, ..SONGBIRD },
    Life { name: "robin", migrates: true, speed: 60.0, group: (2, 6), ..SONGBIRD },
    Life { name: "goose", lean: 3.5, fat: 0.25, goes: Goes::Flies, speed: 60.0, finds: 40.0, eats: Some(Grows::Meadows),
        migrates: true, group: (12, 80), young: 1.0, lives: 12.0, apart: 20.0, many: 8_000, ..PLAIN },
    Life { name: "perch", lean: 0.3, goes: Goes::Swims, speed: 5.0, eats: Some(Grows::Water),
        winter: 0.3, group: (8, 50), young: 4.0, lives: 6.0, many: 50_000, ..PLAIN },
    Life { name: "pike", lean: 4.0, goes: Goes::Swims, speed: 6.0, finds: 6.0, hunts: &["perch"],
        winter: 0.3, group: (1, 2), young: 2.0, lives: 10.0, apart: 12.0, many: 2_500, ..PLAIN },
    Life { name: "salmon", lean: 6.0, fat: 0.2, goes: Goes::Swims, speed: 12.0, finds: 24.0, eats: Some(Grows::Water),
        winter: 0.3, group: (8, 40), young: 2.0, lives: 6.0, many: 10_000, ..PLAIN },
    Life { name: "frost walker", lean: 120.0, fat: 0.4, speed: 14.0, finds: 60.0, eats_cold: true, warmest: 0.0,
        forms: 60.0, group: (5, 20), young: 0.4, lives: 3.0, many: 5_000, ..PLAIN },
    Life { name: "ice dragon", lean: 3000.0, fat: 0.5, goes: Goes::Flies, speed: 120.0, finds: 40.0, hunts: &["deer", "bear", "wolf"],
        warmest: 0.0, lair: true, group: (1, 1), young: 0.1, lives: 200.0, apart: 60.0, many: 18, ..PLAIN },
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
