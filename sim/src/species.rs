//! What each kind of animal eats, what it hunts and how it has young: one entry per kind, which those near the player
//! and those far away both go by. `taiga ecology` shows it.

use crate::animals::Kind;
use crate::climate::{self, YEAR};
use crate::digging::{Claws, Tier};
use crate::dragons;
use crate::forage::Plant;
use crate::nests::HATCHES;
use crate::young::Life;

pub mod report;

/// What something eats.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Food {
    /// Grass, shrubs and mushrooms: see `Plant`.
    Greens,
    Berries,
    Moss,
    /// Those in caves.
    Fungi,
    /// Insects that live on those, which aren't really there.
    Gnats,
    /// The bark and twigs of trees, if it's less well fed than this.
    Bark {
        below: f32,
    },
    /// What it stored in the water by its lodge. It's all it eats in winter, if it has a lodge.
    Branches,
    /// What the player sowed.
    Crops,
    /// Food that the player stored or dropped.
    Stores,
    /// What's on the hook of a fishing rod.
    Bait,
    /// The same, if it's meat.
    MeatBait,
    /// Seeds, insects and buds, which aren't really there. Snow doesn't keep anything from them.
    Tidbits,
    /// Small things in the water, which aren't really there.
    Morsels,
    /// It's always fed, from nothing.
    Plenty,
    /// An animal: how likely it gets away when it's found far from the player, and whether only its young are small enough.
    Prey {
        kind: Kind,
        escapes: f32,
        only_young: bool,
    },
    Player,
}

impl Food {
    /// Whether it isn't really in the world.
    pub fn is_fake(self) -> bool {
        matches!(self, Food::Tidbits | Food::Morsels | Food::Gnats | Food::Plenty)
    }

    /// Whether an animal goes and eats it itself when it's near the player, and it isn't an animal.
    fn is_foraged(self) -> bool {
        self.plants().next().is_some() || matches!(self, Food::Bark { .. })
    }

    /// Which plants it is, if it's any.
    pub(crate) fn plants(self) -> impl Iterator<Item = Plant> + Clone {
        Plant::ALL.into_iter().filter(move |p| Food::of(*p) == self)
    }

    pub(crate) fn of(plant: Plant) -> Self {
        match plant {
            Plant::Grass | Plant::Shrubs | Plant::Mushrooms => Food::Greens,
            Plant::Berries => Food::Berries,
            Plant::Moss => Food::Moss,
            Plant::Fungi => Food::Fungi,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Hours {
    All,
    Day,
    Night,
}

/// How it hunts.
pub struct Hunt {
    /// How likely it catches each animal around it in a step, far from the player.
    pub(crate) catches: f32,
    pub hours: Hours,
    /// Whether the whole pack eats what one caught, and not just it and its young.
    pub pack: bool,
}

/// Whether its young hatch from eggs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Eggs {
    None,
    /// They would, really.
    Faked,
    /// The player can take those.
    Nest(Site),
}

/// Where a bird or a dragon nests.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Site {
    /// Beside a shrub or a trunk.
    Ground,
    Shore,
    Branch,
    Treetop,
    /// Where a dragon lives, beside it.
    Lair,
}

/// How it has young: one grown animal, if it's fat enough, becomes one and a baby.
pub struct Young {
    /// How many it has in a day.
    pub a_day: f32,
    /// How fat it must be, and how much of that being born takes.
    pub fat: f32,
    pub costs: f32,
    /// Whether it has them in spring only, and not in summer too.
    pub spring_only: bool,
    pub eggs: Eggs,
    /// How many seconds those take to hatch.
    pub hatches: f64,
}

/// How it sleeps through winter.
pub struct Hibernation {
    /// How fat it must be when winter starts.
    pub(crate) fat: f32,
    /// How much of what it would need otherwise it uses up.
    pub(crate) uses: f32,
}

pub struct Species {
    /// What it likes best comes first.
    pub eats: &'static [Food],
    /// How much it needs to eat in a day, counted like `Item::feeds`.
    pub(crate) needs: f32,
    /// How many days it lives without eating.
    pub endures: f32,
    /// With how much fat on it it stops eating.
    pub(crate) full: f32,
    /// How cold it can be, in degrees, without hurting it: see `cold`.
    pub stands: f32,
    /// How many layers of snow keep it from all food on the ground.
    pub(crate) digs: f32,
    /// How it digs: see `digging`.
    pub(crate) claws: Claws,
    /// Whether it finds nothing but animals in winter.
    pub(crate) fasts: bool,
    /// Whether greens and moss only keep it going, and don't make it fat.
    pub lean: bool,
    pub hunts: Option<Hunt>,
    pub young: Young,
    /// How many years it gets to live, at most.
    pub lives: f32,
    pub hibernates: Option<Hibernation>,
    /// Whether it's only here in the warm part of the year.
    pub migrates: bool,
    /// What else about it is faked.
    pub fakes: &'static [&'static str],
}

impl Species {
    /// How easily it gets at food on the ground under so many layers of snow, of how it does without any, 0 to 1.
    pub(crate) fn finds_under(&self, snow: f32) -> f32 {
        (1.0 - snow / self.digs).max(0.0)
    }

    /// Whether it lives on animals alone.
    pub(crate) fn only_hunts(&self) -> bool {
        !self.eats.iter().any(|f| f.is_foraged() || f.is_fake())
    }
}

const BORN: Young = Young { a_day: 0.0, fat: 0.7, costs: 0.35, spring_only: false, eggs: Eggs::None, hatches: HATCHES };
const SPAWNED: Young = Young { eggs: Eggs::Faked, ..BORN };

const fn hatched(site: Site, a_day: f32) -> Young {
    Young { a_day, eggs: Eggs::Nest(site), ..BORN }
}

/// Through what's soft, this fast.
const fn digs_at(strength: f32) -> Claws {
    Claws { strength, tier: Tier::Soft, gnaws: false }
}

const USUAL: Species = Species {
    eats: &[],
    needs: 0.0,
    endures: 4.0,
    full: 0.97,
    stands: -25.0,
    digs: 6.5,
    claws: digs_at(0.05),
    fasts: false,
    lean: false,
    hunts: None,
    young: BORN,
    lives: 6.0,
    hibernates: None,
    migrates: false,
    fakes: &[],
};

const fn prey(kind: Kind) -> Food {
    quick(kind, 0.0)
}

/// Prey that mostly gets away.
const fn quick(kind: Kind, escapes: f32) -> Food {
    Food::Prey { kind, escapes, only_young: false }
}

/// Prey that's too big once it's grown.
const fn only_young(kind: Kind) -> Food {
    Food::Prey { kind, escapes: 0.0, only_young: true }
}

const HARE: Species = Species {
    eats: &[Food::Greens, Food::Moss, Food::Bark { below: 0.6 }, Food::Crops],
    needs: 26.0,
    endures: 5.5,
    young: Young { a_day: 0.75, ..BORN },
    claws: digs_at(0.1),
    ..USUAL
};

const RAT: Species = Species {
    eats: &[Food::Stores, Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    needs: 3.75,
    endures: 3.0,
    digs: 12.0,
    young: Young { a_day: 0.9, ..BORN },
    lives: 4.0,
    stands: -15.0,
    claws: digs_at(0.1),
    ..USUAL
};

const DEER: Species = Species {
    eats: &[Food::Greens, Food::Moss, Food::Bark { below: 0.6 }, Food::Crops],
    needs: 94.0,
    endures: 6.5,
    young: Young { a_day: 0.4, ..BORN },
    lives: 12.0,
    stands: -30.0,
    ..USUAL
};

const WOLF: Species = Species {
    // Others aren't worth it, or fly off.
    eats: &[prey(Kind::Deer), prey(Kind::Hare), quick(Kind::Beaver, 0.5), Food::Player],
    needs: 5.6,
    endures: 5.0,
    hunts: Some(Hunt { catches: 0.005, hours: Hours::All, pack: true }),
    young: Young { a_day: 0.15, spring_only: true, ..BORN },
    lives: 12.0,
    stands: -40.0,
    ..USUAL
};

const CHIPMUNK: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    needs: 3.75,
    endures: 3.0,
    young: Young { a_day: 0.8, ..BORN },
    hibernates: Some(Hibernation { fat: 0.7, uses: 0.06 }),
    fakes: &["needs less in autumn, as if it had a hoard"],
    stands: -15.0,
    claws: digs_at(0.1),
    ..USUAL
};

const GROUSE: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    needs: 5.6,
    young: hatched(Site::Ground, 0.7),
    ..USUAL
};

const JAY: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    needs: 3.75,
    // It hid some in trees.
    digs: 10.0,
    young: hatched(Site::Branch, 0.7),
    lives: 8.0,
    stands: -35.0,
    ..USUAL
};

const BEAR: Species = Species {
    // It doesn't bother with hares. Salmon it only gets at while they run.
    eats: &[Food::Berries, prey(Kind::Salmon), prey(Kind::Deer), Food::Greens, Food::Crops, Food::Player],
    needs: 56.0,
    endures: 6.0,
    claws: digs_at(0.1),
    fasts: true,
    lean: true,
    hunts: Some(Hunt { catches: 0.002, hours: Hours::All, pack: false }),
    young: Young { a_day: 0.04, fat: 0.6, costs: 0.1, ..BORN },
    lives: 25.0,
    // It comes out thin.
    hibernates: Some(Hibernation { fat: 0.75, uses: 0.32 }),
    stands: -40.0,
    ..USUAL
};

const PERCH: Species = Species {
    eats: &[Food::Bait, Food::Morsels],
    needs: 1.5,
    young: Young { a_day: 0.7, ..SPAWNED },
    lives: 8.0,
    ..USUAL
};

const BEAVER: Species = Species {
    eats: &[Food::Branches, Food::Bark { below: 0.8 }, Food::Greens, Food::Crops],
    needs: 19.0,
    // Fat, as there's less to eat by water.
    endures: 11.0,
    // It doesn't eat all the time, so that it gets to swim.
    full: 0.85,
    young: Young { a_day: 0.5, ..BORN },
    lives: 12.0,
    fakes: &["stores twigs from nowhere once no trees are left"],
    claws: Claws { gnaws: true, ..digs_at(0.1) },
    ..USUAL
};

/// Birds that owls and eagles hunt. Half of them get away.
const GROUSES: Food = quick(Kind::Grouse, 0.5);
const JAYS: Food = quick(Kind::Jay, 0.5);
const fn songbird(kind: Kind) -> Food {
    quick(kind, 0.5)
}

const OWL: Species = Species {
    eats: &[
        prey(Kind::Rat),
        prey(Kind::Chipmunk),
        quick(Kind::Hare, 0.75),
        GROUSES,
        JAYS,
        songbird(Kind::GreatTit),
        songbird(Kind::Warbler),
        songbird(Kind::Chaffinch),
        songbird(Kind::Robin),
    ],
    needs: 4.5,
    endures: 5.0,
    hunts: Some(Hunt { catches: 0.02, hours: Hours::Night, pack: false }),
    young: hatched(Site::Treetop, 0.2),
    lives: 12.0,
    stands: -35.0,
    ..USUAL
};

const EAGLE: Species = Species {
    eats: &[
        quick(Kind::Hare, 0.75),
        GROUSES,
        quick(Kind::Perch, 0.75),
        prey(Kind::Chipmunk),
        JAYS,
        songbird(Kind::GreatTit),
        songbird(Kind::Warbler),
        songbird(Kind::Chaffinch),
        songbird(Kind::Robin),
    ],
    needs: 4.0,
    endures: 6.0,
    hunts: Some(Hunt { catches: 0.005, hours: Hours::Day, pack: false }),
    young: hatched(Site::Treetop, 0.15),
    lives: 20.0,
    stands: -35.0,
    ..USUAL
};

const GREAT_TIT: Species =
    Species { eats: &[Food::Tidbits], needs: 3.75, stands: -35.0, young: hatched(Site::Branch, 0.7), ..USUAL };

/// Willow warblers, chaffinches and robins. What's different about them is where they live, and their songs: see `birds`.
const SUMMER_SONGBIRD: Species = Species { migrates: true, fakes: RETURN, stands: -15.0, ..GREAT_TIT };

const RETURN: &[&str] = &["as many as usual come back in spring, however many left"];

const GOOSE: Species = Species {
    // Only tame ones need any but the first.
    eats: &[Food::Plenty, Food::Greens],
    needs: 3.75,
    young: hatched(Site::Shore, 0.25),
    lives: 12.0,
    migrates: true,
    fakes: RETURN,
    stands: -15.0,
    ..USUAL
};

const PIKE: Species = Species {
    eats: &[prey(Kind::Perch), only_young(Kind::Salmon), Food::MeatBait],
    // It mostly lurks.
    needs: 1.6,
    endures: 8.0,
    hunts: Some(Hunt { catches: 0.005, hours: Hours::All, pack: false }),
    young: Young { a_day: 0.15, ..SPAWNED },
    lives: 12.0,
    ..USUAL
};

const SALMON: Species = Species {
    eats: &[Food::Bait, Food::Morsels],
    needs: 1.5,
    endures: 6.0,
    young: Young { a_day: 0.5, ..SPAWNED },
    lives: 8.0,
    ..USUAL
};

const ICE_DRAGON: Species = Species {
    // Only what's large.
    eats: &[prey(Kind::Deer), prey(Kind::Bear), prey(Kind::Wolf), Food::Player],
    needs: 17.0,
    endures: 20.0,
    hunts: Some(Hunt { catches: 0.03, hours: Hours::All, pack: false }),
    // About every other year, at most, as long as none of its young live with it.
    young: Young { fat: 0.8, costs: 0.4, hatches: YEAR, ..hatched(Site::Lair, 0.06) },
    lives: dragons::LIVES,
    stands: -120.0,
    fakes: &["finds game in land that you were never near, too"],
    claws: digs_at(1.0),
    ..USUAL
};

const CAVE_SPIDER: Species = Species {
    // Salamanders run from them, and bats are only caught in their webs, and mostly get loose again.
    eats: &[prey(Kind::Beetle), quick(Kind::Salamander, 0.8), quick(Kind::Bat, 0.7)],
    // It mostly sits and waits.
    needs: 0.25,
    endures: 80.0,
    hunts: Some(Hunt { catches: 0.001, hours: Hours::All, pack: false }),
    // They're born in the nest: see `depths`.
    young: Young { a_day: 0.004, ..BORN },
    lives: 150.0,
    claws: Claws { tier: Tier::Firm, ..digs_at(0.4) },
    ..IN_CAVES
};

/// What keeps caves from staying empty once all in them died, as nothing walks from one to another. See
/// `ecology::TURNS_UP`.
const TURN_UP: &[&str] = &["grown ones turn up from nowhere where fewer than usual live: 1.6% of those missing a day"];

/// As none of them is ever out in the cold.
const IN_CAVES: Species = Species { stands: -120.0, fakes: TURN_UP, ..USUAL };

const BAT: Species =
    Species { eats: &[Food::Gnats], needs: 3.75, young: Young { a_day: 0.3, ..BORN }, lives: 12.0, ..IN_CAVES };

const BEETLE: Species =
    Species { eats: &[Food::Fungi], needs: 10.5, endures: 8.0, young: Young { a_day: 0.5, ..BORN }, ..IN_CAVES };

const SALAMANDER: Species = Species {
    // A bat only when it gets hold of one that hangs low.
    eats: &[prey(Kind::Beetle), quick(Kind::Bat, 0.5)],
    // It hardly moves.
    needs: 0.95,
    endures: 14.0,
    hunts: Some(Hunt { catches: 0.0006, hours: Hours::All, pack: false }),
    young: Young { a_day: 0.04, ..BORN },
    lives: 20.0,
    ..IN_CAVES
};

/// It lives on nothing, for as long as it's cold: see `walker`.
const FROST_WALKER: Species =
    Species { endures: f32::INFINITY, stands: f32::NEG_INFINITY, lives: f32::INFINITY, ..USUAL };

impl Kind {
    pub fn species(self) -> &'static Species {
        match self {
            Kind::Hare => &HARE,
            Kind::Rat => &RAT,
            Kind::Deer => &DEER,
            Kind::Wolf => &WOLF,
            Kind::Chipmunk => &CHIPMUNK,
            Kind::Grouse => &GROUSE,
            Kind::Jay => &JAY,
            Kind::Bear => &BEAR,
            Kind::Perch => &PERCH,
            Kind::Beaver => &BEAVER,
            Kind::Owl => &OWL,
            Kind::Eagle => &EAGLE,
            Kind::GreatTit => &GREAT_TIT,
            Kind::Goose => &GOOSE,
            Kind::Pike => &PIKE,
            Kind::Salmon => &SALMON,
            Kind::Warbler | Kind::Chaffinch | Kind::Robin => &SUMMER_SONGBIRD,
            Kind::IceDragon => &ICE_DRAGON,
            Kind::CaveSpider => &CAVE_SPIDER,
            Kind::Bat => &BAT,
            Kind::Beetle => &BEETLE,
            Kind::Salamander => &SALAMANDER,
            Kind::FrostWalker => &FROST_WALKER,
        }
    }

    /// Whether it has young, and so lives on as populations far from players too.
    pub(crate) fn multiplies(self) -> bool {
        self.species().young.a_day > 0.0
    }

    pub(crate) fn eats(self, food: Food) -> bool {
        self.species().eats.contains(&food)
    }

    /// Whether it goes and eats plants or bark.
    pub(crate) fn forages(self) -> bool {
        self.species().eats.iter().any(|f| f.is_foraged())
    }

    /// Whether it would eat bark, with this much food in it.
    pub(crate) fn wants_bark(self, food: f32) -> bool {
        self.species().eats.iter().any(|f| matches!(f, Food::Bark { below } if food < *below))
    }

    /// What it likes best that it goes and eats itself.
    fn favorite(self) -> Option<Food> {
        self.species().eats.iter().copied().find(|f| f.is_foraged())
    }

    pub(crate) fn prefers_bark(self) -> bool {
        matches!(self.favorite(), Some(Food::Bark { .. }))
    }

    pub(crate) fn prefers_berries(self) -> bool {
        self.favorite() == Some(Food::Berries)
    }

    /// Whether it can get fat on some food, and not just live on it.
    pub(crate) fn fattens_on(self, food: Food) -> bool {
        !(self.species().lean && matches!(food, Food::Greens | Food::Moss))
    }

    /// If it hunts an animal: how likely that gets away.
    pub(crate) fn preys_on(self, prey: Kind, life: &Life) -> Option<f32> {
        self.species().eats.iter().find_map(|f| match *f {
            Food::Prey { kind, escapes, only_young } if kind == prey && (life.is_young() || !only_young) => {
                Some(escapes)
            }
            _ => None,
        })
    }

    /// Whether a predator hunts it, or just its young.
    pub(crate) fn is_hunted_by(self, hunter: Kind) -> bool {
        hunter.species().eats.iter().any(|f| matches!(f, Food::Prey { kind, .. } if *kind == self))
    }

    /// Whether any predator hunts it.
    pub(crate) fn is_hunted(self) -> bool {
        Self::ALL.into_iter().any(|hunter| self.is_hunted_by(hunter))
    }

    /// Whether it hunts at this time of day.
    pub(crate) fn is_out(self, time: f64) -> bool {
        self.species().hunts.as_ref().is_some_and(|hunt| match hunt.hours {
            Hours::All => true,
            Hours::Day => !climate::is_night(time),
            Hours::Night => climate::is_night(time),
        })
    }

    /// Whether another of its kind gets to eat what one caught.
    pub(crate) fn shares(self, catcher: &Life, other: &Life) -> bool {
        let its_young = catcher.id > 0 && other.is_young() && other.mother == catcher.id;
        self.hunts_in_packs() || other == catcher || its_young
    }

    pub(crate) fn hunts_in_packs(self) -> bool {
        self.species().hunts.as_ref().is_some_and(|h| h.pack)
    }

    pub(crate) fn hibernates(self) -> bool {
        self.species().hibernates.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deer_and_hares_dig_through_six_layers_of_snow() {
        for species in [&DEER, &HARE] {
            assert_eq!(species.finds_under(0.0), 1.0);
            assert!((1..=6).all(|n| species.finds_under(n as f32) < species.finds_under(n as f32 - 1.0)));
            assert!(species.finds_under(6.0) > 0.0);
            assert_eq!(species.finds_under(7.0), 0.0);
        }
    }

    #[test]
    fn everything_can_eat_and_have_young() {
        for kind in Kind::ALL.into_iter().filter(|&k| k != Kind::FrostWalker) {
            let species = kind.species();
            let hunts = species.eats.iter().any(|f| matches!(f, Food::Prey { .. }));
            assert_eq!(hunts, species.hunts.is_some(), "{kind:?}");
            assert!(species.needs > 0.0, "{kind:?}");
            let others = !species.only_hunts();
            assert!((hunts || others) && species.young.a_day > 0.0, "{kind:?}");
        }
    }
}
