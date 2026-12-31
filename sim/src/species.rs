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
    /// On trees, and what squirrels hoarded.
    Cones,
    /// What's in the nests of bees, and in hives that players built.
    Honey,
    Moss,
    /// Those in caves.
    Fungi,
    /// Insects that live on those, which aren't really there.
    Gnats,
    /// The bark and twigs of trees, if it's less well fed than this.
    Bark {
        below: f32,
    },
    /// What it stored in the water by its lodge, for when it finds too little else.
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
    /// What grows by the water, which isn't really there.
    ShorePlants,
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
        matches!(self, Food::Tidbits | Food::Morsels | Food::Gnats | Food::ShorePlants)
    }

    /// Whether an animal goes and eats it itself when it's near the player, and it isn't an animal.
    fn is_foraged(self) -> bool {
        self.plants().next().is_some() || matches!(self, Food::Bark { .. } | Food::Honey)
    }

    /// Which plants it is, if it's any.
    pub(crate) fn plants(self) -> impl Iterator<Item = Plant> + Clone {
        Plant::ALL.into_iter().filter(move |p| Food::of(*p) == self)
    }

    pub(crate) fn of(plant: Plant) -> Self {
        match plant {
            Plant::Grass | Plant::Shrubs | Plant::Mushrooms => Food::Greens,
            Plant::Berries => Food::Berries,
            Plant::Cones => Food::Cones,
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
    /// How many days it takes until it can have another. 0 if it never has any. Near players, about as long as makes as many
    /// in a year as numbers become far away, if they have enough to eat, but fewer birds.
    pub every: f32,
    /// How fat it must be, and how much of that being born takes.
    pub fat: f32,
    pub costs: f32,
    pub eggs: Eggs,
    /// How many seconds those take to hatch.
    pub hatches: f64,
}

/// How much of the food that goes into something is in it then, 0 to 1: never more than all of it.
pub struct Yields {
    /// Its body, as it grows up.
    pub body: f32,
    /// What a newborn has in it, or an egg.
    pub young: f32,
    /// Milk, and whatever else its young get from it.
    pub milk: f32,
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
    /// How many kcal it gets from each that's in the plants, bait and other food that it eats, but for what it catches: of
    /// that, it gets all. How many it needs in a day: see `regions::real::needs`.
    pub(crate) efficiency: f32,
    /// How many days it lives without eating.
    pub endures: f32,
    /// With how much fat on it it stops eating.
    pub(crate) full: f32,
    /// How cold it can be, in degrees, without hurting it: see `cold`.
    pub stands: f32,
    /// How many layers of snow keep it from all food on the ground. None do if it's infinite, nor do they slow it.
    pub(crate) digs: f32,
    /// How it digs: see `digging`.
    pub(crate) claws: Claws,
    /// Whether it finds nothing but animals in winter.
    pub(crate) fasts: bool,
    /// Whether greens and moss only keep it going, and don't make it fat.
    pub lean: bool,
    pub hunts: Option<Hunt>,
    pub young: Young,
    pub yields: Yields,
    /// How many years it gets to live, at most.
    pub lives: f32,
    pub hibernates: Option<Hibernation>,
    /// What else about it is faked.
    pub fakes: &'static [&'static str],
}

impl Species {
    /// How easily it gets at food on the ground under so many layers of snow, of how it does without any, 0 to 1.
    pub(crate) fn finds_under(&self, snow: f32) -> f32 {
        (1.0 - snow / self.digs).max(0.0)
    }
}

const YIELDS: Yields = Yields { body: 0.5, young: 0.5, milk: 0.8 };
/// Of those that lay eggs.
const LAYS: Yields = Yields { young: 0.8, ..YIELDS };

const BORN: Young = Young { every: 0.0, fat: 0.7, costs: 0.35, eggs: Eggs::None, hatches: HATCHES };
const SPAWNED: Young = Young { eggs: Eggs::Faked, ..BORN };

const fn hatched(site: Site, every: f32) -> Young {
    Young { every, eggs: Eggs::Nest(site), ..BORN }
}

/// Through what's soft, this fast.
const fn digs_at(strength: f32) -> Claws {
    Claws { strength, tier: Tier::Soft, gnaws: false }
}

const USUAL: Species = Species {
    eats: &[],
    efficiency: 1.0,
    endures: 4.0,
    full: 0.97,
    stands: -25.0,
    digs: 6.5,
    claws: digs_at(0.05),
    fasts: false,
    lean: false,
    hunts: None,
    young: BORN,
    yields: YIELDS,
    lives: 6.0,
    hibernates: None,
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
    efficiency: 0.37,
    endures: 5.5,
    young: Young { every: 3.0, ..BORN },
    claws: digs_at(0.1),
    ..USUAL
};

const RAT: Species = Species {
    eats: &[Food::Stores, Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    efficiency: 0.28,
    endures: 3.0,
    digs: 12.0,
    young: Young { every: 3.0, ..BORN },
    lives: 4.0,
    stands: -15.0,
    claws: digs_at(0.1),
    ..USUAL
};

const DEER: Species = Species {
    eats: &[Food::Greens, Food::Moss, Food::Bark { below: 0.6 }, Food::Crops],
    endures: 13.0,
    // As far away, where the depth of snow isn't counted.
    digs: f32::INFINITY,
    young: Young { every: 11.0, ..BORN },
    lives: 12.0,
    stands: -35.0,
    ..USUAL
};

/// High in the mountains there are no trees, so it doesn't know bark, and winters are long: with its fleece it stands
/// more cold than any other, it scrapes away much snow, and where that's too deep, it lives off its fat until spring.
const SHEEP: Species = Species {
    eats: &[Food::Greens, Food::Moss, Food::Crops],
    endures: 26.0,
    digs: 15.5,
    young: Young { every: 11.0, ..BORN },
    lives: 10.0,
    stands: -45.0,
    ..USUAL
};

/// It eats what deer do, but four times as much.
const MOOSE: Species = Species {
    young: Young { every: 20.0, ..BORN },
    lives: 15.0,
    // Unlike deer, it gets at nothing under deeper snow, and lives on bark then.
    digs: 9.0,
    stands: -40.0,
    ..DEER
};

const WOLF: Species = Species {
    // Others aren't worth it, or fly off.
    eats: &[
        prey(Kind::Deer),
        prey(Kind::Sheep),
        prey(Kind::Hare),
        quick(Kind::Beaver, 0.5),
        quick(Kind::Moose, 0.5),
        Food::Player,
    ],
    endures: 5.0,
    hunts: Some(Hunt { hours: Hours::All, pack: true }),
    young: Young { every: 11.0, ..BORN },
    lives: 12.0,
    stands: -40.0,
    ..USUAL
};

const CHIPMUNK: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    efficiency: 0.42,
    endures: 3.0,
    young: Young { every: 3.0, ..BORN },
    hibernates: Some(Hibernation { fat: 0.7, uses: 0.06 }),
    fakes: &["needs less in autumn, as if it had a hoard"],
    stands: -15.0,
    claws: digs_at(0.1),
    ..USUAL
};

const SQUIRREL: Species = Species {
    eats: &[Food::Cones],
    efficiency: 0.4,
    young: Young { every: 3.0, ..BORN },
    // In its thick winter coat.
    stands: -35.0,
    ..USUAL
};

const GROUSE: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    efficiency: 0.36,
    young: hatched(Site::Ground, 3.0),
    yields: LAYS,
    ..USUAL
};

const JAY: Species = Species {
    eats: &[Food::Greens, Food::Berries, Food::Crops, Food::Tidbits],
    efficiency: 0.059,
    // It hid some in trees.
    digs: 10.0,
    young: hatched(Site::Branch, 3.0),
    yields: LAYS,
    lives: 8.0,
    stands: -35.0,
    ..USUAL
};

const BEAR: Species = Species {
    // It doesn't bother with hares. Salmon it only gets at in shallow water.
    eats: &[
        Food::Honey,
        Food::Berries,
        Food::Cones,
        prey(Kind::Salmon),
        prey(Kind::Deer),
        quick(Kind::Moose, 0.5),
        Food::Greens,
        Food::Crops,
        Food::Player,
    ],
    efficiency: 3.0,
    endures: 6.0,
    claws: digs_at(0.1),
    fasts: true,
    lean: true,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 11.0, fat: 0.6, costs: 0.1, ..BORN },
    lives: 25.0,
    // It comes out thin. That's enough for a whole winter, even out in the open.
    hibernates: Some(Hibernation { fat: 0.85, uses: 0.32 }),
    stands: -40.0,
    ..USUAL
};

const PERCH: Species = Species {
    eats: &[Food::Bait, Food::Morsels],
    efficiency: 0.9,
    young: Young { every: 1.5, ..SPAWNED },
    lives: 8.0,
    ..USUAL
};

const BEAVER: Species = Species {
    eats: &[Food::Branches, Food::Bark { below: 0.8 }, Food::Greens, Food::Crops],
    efficiency: 2.1,
    // Fat, as there's less to eat by water.
    endures: 11.0,
    // It doesn't eat all the time, so that it gets to swim.
    full: 0.85,
    young: Young { every: 5.0, ..BORN },
    lives: 12.0,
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
    endures: 5.0,
    hunts: Some(Hunt { hours: Hours::Night, pack: false }),
    young: hatched(Site::Treetop, 5.0),
    yields: LAYS,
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
        quick(Kind::Squirrel, 0.5),
        JAYS,
        songbird(Kind::GreatTit),
        songbird(Kind::Warbler),
        songbird(Kind::Chaffinch),
        songbird(Kind::Robin),
    ],
    endures: 6.0,
    hunts: Some(Hunt { hours: Hours::Day, pack: false }),
    young: hatched(Site::Treetop, 11.5),
    yields: LAYS,
    lives: 20.0,
    stands: -35.0,
    ..USUAL
};

/// What's different about them is where they live, and their songs: see `birds`.
const SONGBIRD: Species =
    Species { eats: &[Food::Tidbits], stands: -35.0, young: hatched(Site::Branch, 3.0), yields: LAYS, ..USUAL };

/// It finds as much as the others, but gets less out of it: see `regions::kinds::Kind::gets`.
const ROBIN: Species = Species { efficiency: 2.0, ..SONGBIRD };

const GOOSE: Species = Species {
    eats: &[Food::ShorePlants, Food::Greens],
    efficiency: 1.78,
    young: hatched(Site::Shore, 5.0),
    yields: LAYS,
    lives: 12.0,
    ..USUAL
};

const PIKE: Species = Species {
    eats: &[prey(Kind::Perch), only_young(Kind::Salmon), Food::MeatBait],
    // It mostly lurks.
    efficiency: 2.7,
    endures: 8.0,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 14.0, ..SPAWNED },
    lives: 12.0,
    ..USUAL
};

const SALMON: Species = Species {
    eats: &[Food::Bait, Food::Morsels],
    efficiency: 7.1,
    endures: 6.0,
    young: Young { every: 5.0, ..SPAWNED },
    lives: 8.0,
    ..USUAL
};

const ICE_DRAGON: Species = Species {
    // Only what's large.
    eats: &[prey(Kind::Deer), prey(Kind::Moose), prey(Kind::Bear), prey(Kind::Wolf), prey(Kind::Sheep), Food::Player],
    endures: 20.0,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    // This is from egg to egg: a year until it hatches, five that the young lives with it, and about six more.
    young: Young { fat: 0.8, costs: 0.4, hatches: YEAR, ..hatched(Site::Lair, 287.0) },
    yields: LAYS,
    lives: dragons::LIVES,
    // It's made of ice.
    stands: f32::NEG_INFINITY,
    claws: digs_at(1.0),
    ..USUAL
};

const CAVE_SPIDER: Species = Species {
    // Salamanders run from them, and bats are only caught in their webs, and mostly get loose again.
    eats: &[prey(Kind::Beetle), quick(Kind::Salamander, 0.8), quick(Kind::Bat, 0.7)],
    endures: 150.0,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 44.0, ..BORN },
    lives: 150.0,
    claws: Claws { tier: Tier::Firm, ..digs_at(0.4) },
    ..IN_CAVES
};

/// Caves are never cold. At night they may cross cold land to another cave, and that doesn't hurt them: only the sun does.
const IN_CAVES: Species = Species { stands: -120.0, ..USUAL };

const BAT: Species = Species { eats: &[Food::Gnats], young: Young { every: 3.0, ..BORN }, lives: 12.0, ..IN_CAVES };

const BEETLE: Species = Species {
    eats: &[Food::Fungi],
    efficiency: 0.046,
    endures: 30.0,
    young: Young { every: 11.0, ..BORN },
    ..IN_CAVES
};

const SALAMANDER: Species = Species {
    // A bat only when it gets hold of one that hangs low.
    eats: &[prey(Kind::Beetle), quick(Kind::Bat, 0.5)],
    endures: 100.0,
    hunts: Some(Hunt { hours: Hours::All, pack: false }),
    young: Young { every: 20.0, ..BORN },
    lives: 20.0,
    ..IN_CAVES
};

/// Neither eats, freezes or gets old.
const UNDEAD: Species = Species { endures: f32::INFINITY, stands: f32::NEG_INFINITY, lives: f32::INFINITY, ..USUAL };

/// It has a pickaxe, and is as fast with it as someone with one of stone.
const SKELETON: Species = Species { claws: Claws { tier: Tier::Stone, ..digs_at(1.0) }, ..UNDEAD };

impl Kind {
    pub fn species(self) -> &'static Species {
        match self {
            Kind::Hare => &HARE,
            Kind::Rat => &RAT,
            Kind::Deer => &DEER,
            Kind::Sheep => &SHEEP,
            Kind::Moose => &MOOSE,
            Kind::Wolf => &WOLF,
            Kind::Chipmunk => &CHIPMUNK,
            Kind::Squirrel => &SQUIRREL,
            Kind::Grouse => &GROUSE,
            Kind::Jay => &JAY,
            Kind::Bear => &BEAR,
            Kind::Perch => &PERCH,
            Kind::Beaver => &BEAVER,
            Kind::Owl => &OWL,
            Kind::Eagle => &EAGLE,
            Kind::Goose => &GOOSE,
            Kind::Pike => &PIKE,
            Kind::Salmon => &SALMON,
            Kind::GreatTit | Kind::Warbler | Kind::Chaffinch => &SONGBIRD,
            Kind::Robin => &ROBIN,
            Kind::IceDragon => &ICE_DRAGON,
            Kind::CaveSpider => &CAVE_SPIDER,
            Kind::Bat => &BAT,
            Kind::Beetle => &BEETLE,
            Kind::Salamander => &SALAMANDER,
            // It lasts for as long as it's cold: see `walker`.
            Kind::FrostWalker => &UNDEAD,
            Kind::Skeleton => &SKELETON,
        }
    }

    /// Whether it has young, and so lives on as populations far from players too.
    pub(crate) fn multiplies(self) -> bool {
        self.species().young.every > 0.0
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

    /// The berries, honey and cones that it likes better than all else, the best first. It goes far for those.
    pub(crate) fn goes_far_for(self) -> impl Iterator<Item = Food> {
        self.species().eats.iter().copied().take_while(|f| matches!(f, Food::Berries | Food::Honey | Food::Cones))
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
    fn hares_dig_through_six_layers_of_snow_and_nothing_slows_deer() {
        assert_eq!(HARE.finds_under(0.0), 1.0);
        assert!((1..=6).all(|n| HARE.finds_under(n as f32) < HARE.finds_under(n as f32 - 1.0)));
        assert!(HARE.finds_under(6.0) > 0.0);
        assert_eq!(HARE.finds_under(7.0), 0.0);
        assert!([0.0, 6.0, 7.0, 255.0].iter().all(|n| DEER.finds_under(*n) == 1.0));
    }

    #[test]
    fn everything_can_eat_and_have_young() {
        for kind in Kind::ALL.into_iter().filter(|&k| k.lives()) {
            let species = kind.species();
            let hunts = species.eats.iter().any(|f| matches!(f, Food::Prey { .. }));
            assert_eq!(hunts, species.hunts.is_some(), "{kind:?}");
            let only_hunts = species.eats.iter().all(|f| matches!(f, Food::Prey { .. } | Food::Player));
            assert!(species.efficiency > 0.0 && (!only_hunts || species.efficiency == 1.0), "{kind:?}");
            let others = species.eats.iter().any(|f| f.is_foraged() || f.is_fake());
            assert!((hunts || others) && species.young.every > 0.0, "{kind:?}");
        }
    }
}
