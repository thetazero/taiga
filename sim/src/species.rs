//! What each kind of animal is: one file per kind, with what's special of it as named values. The rest is as usual: see
//! `Species::DEFAULT`. What they mean is here, and rules go by them wherever they're for. Those near the player and those
//! far away both go by what's in them. `taiga ecology` shows some of it.
//!
//! Far away, a kind breaks even where how well it eats × how much there is per chunk is what one needs in a day: `dies` ×
//! `kcal` / `keeps`, and more in the cold: see `Numbers::burns`. Of what isn't an animal it has to eat more, as it only
//! `gets` a part of that. So how well it eats comes from how little there may be for it to break even: see `Much`. How much
//! grows comes from how many animals should live on it: see `Grazes`. Both are worked out in `regions::kinds`. To see what a
//! change does, run `taiga regions FOLDER`, then `tools/plot-regions.py FOLDER`.

use crate::climate::{self, YEAR};
use crate::digging::{Claws, Tier};
use crate::forage::Plant;
use crate::nests::HATCHES;
use crate::regions::herds::Habits;
use crate::regions::kinds::Food as Wild;
use crate::regions::real::grows_as;
use crate::young::Life;
use crate::{Block, EggOf, Item, Material, Sound};

mod bat;
mod bear;
mod beaver;
mod beetle;
mod cave_spider;
mod chaffinch;
mod chipmunk;
mod deer;
mod eagle;
mod frost_walker;
mod goose;
mod great_tit;
mod grouse;
mod hare;
mod ice_dragon;
mod jay;
mod moose;
mod owl;
mod perch;
mod pike;
mod rat;
pub mod report;
mod robin;
mod salamander;
mod salmon;
mod sheep;
mod skvader;
mod squirrel;
mod warbler;
mod wolf;

/// Each kind, and the file that it's in. Nothing may hang on where one is in the list but what a client is told, so that
/// others can be added.
macro_rules! kinds {
    ($($(#[$doc:meta])* $kind:ident = $file:ident;)*) => {
        $(const _: () = $file::SPECIES.check();)*

        /// What an animal is: see `species`.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
        pub enum Kind {
            $($(#[$doc])* $kind,)*
        }

        impl Kind {
            pub const ALL: [Kind; [$(stringify!($file)),*].len()] = [$(Kind::$kind),*];

            pub const fn species(self) -> &'static Species {
                match self { $(Kind::$kind => &$file::SPECIES,)* }
            }
        }
    };
}

kinds! {
    #[default]
    Hare = hare;
    Rat = rat;
    Deer = deer;
    Wolf = wolf;
    Chipmunk = chipmunk;
    Grouse = grouse;
    Jay = jay;
    Bear = bear;
    Perch = perch;
    Beaver = beaver;
    Owl = owl;
    Eagle = eagle;
    GreatTit = great_tit;
    Goose = goose;
    Pike = pike;
    Salmon = salmon;
    Warbler = warbler;
    Chaffinch = chaffinch;
    Robin = robin;
    IceDragon = ice_dragon;
    CaveSpider = cave_spider;
    Bat = bat;
    Beetle = beetle;
    Salamander = salamander;
    FrostWalker = frost_walker;
    Squirrel = squirrel;
    Sheep = sheep;
    Moose = moose;
    Skvader = skvader;
}

/// How cold those that live in caves stand it: it never gets that cold there.
const NEVER_COLD: f32 = -120.0;
/// How fast one that gets two blocks up jumps.
const TWO_BLOCKS: f32 = 11.0;
/// How those that dig burrows and dens dig.
const DIGGERS: Claws = Claws { strength: 0.1, tier: Tier::Soft, gnaws: false };

/// What something eats.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Food {
    /// What the land grows. Near players, it goes and eats the plants that count as this, see `grows_as`, or just gets it if
    /// it's invisible, see `Wild::is_seen`.
    Wild(Wild, Much),
    /// An animal.
    Prey(Kind, Much),
    // The rest is only near players.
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
    Player,
}

/// How much of something one gets to eat far from players. It breaks even there if the parts add up to 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Much {
    /// How much of what it needs that is when there's only so little of it.
    pub(crate) part: f32,
    /// How much there is per chunk then: how many of an animal, or how many kcal. If that's not given, it goes by
    /// `Grazes::scarce`.
    pub(crate) there: Option<f32>,
}

/// What the land grows, which is this part of what it needs where that's as scarce as `Grazes::scarce`.
const fn grows(food: Wild, part: f32) -> Food {
    Food::Wild(food, Much { part, there: None })
}

/// What's in patches that it goes from one to the next of, where there are so many kcal per chunk.
const fn in_patches(food: Wild, part: f32, there: f32) -> Food {
    Food::Wild(food, Much { part, there: Some(there) })
}

/// An animal, where there are so many per chunk.
const fn prey(kind: Kind, part: f32, there: f32) -> Food {
    Food::Prey(kind, Much { part, there: Some(there) })
}

/// What dragons hunt. Far from players they go by a rule of their own: see `dragons::away`.
const fn game(kind: Kind) -> Food {
    Food::Prey(kind, Much { part: 0.0, there: None })
}

impl Food {
    /// Whether it's invisible: it isn't really in the world.
    pub fn is_fake(self) -> bool {
        matches!(self, Food::Wild(food, _) if !food.is_seen())
    }

    /// What it is that the land grows, if an animal goes and eats it itself when it's near the player.
    fn foraged(self) -> Option<Wild> {
        match self {
            Food::Wild(food, _) if food.is_seen() => Some(food),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Hours {
    All,
    Day,
    Night,
}

impl Hours {
    pub(crate) fn has(self, time: f64) -> bool {
        match self {
            Hours::All => true,
            Hours::Day => !climate::is_night(time),
            Hours::Night => climate::is_night(time),
        }
    }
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
    /// The player can take those, and that's what they are then.
    Nest(Site, EggOf),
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

impl Young {
    const DEFAULT: Young = Young { every: 0.0, fat: 0.7, costs: 0.35, eggs: Eggs::None, hatches: HATCHES };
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

impl Yields {
    /// Of those that lay eggs.
    const WITH_EGGS: Yields = Yields { young: 0.8, ..Species::DEFAULT.yields };
}

/// How it sleeps through winter.
pub struct Hibernation {
    /// How fat it must be when winter starts.
    pub(crate) fat: f32,
    /// How much of what it would need otherwise it uses up.
    pub(crate) uses: f32,
}

/// What can be hit of it: about where it's drawn, which is longer than what of it bumps into things.
#[derive(Clone, Copy)]
pub(crate) enum Hitboxes {
    /// What bumps into things. It's as long as it's wide, or has its own boxes.
    AsItBumps,
    Long(Long),
    /// It's another when it flies.
    ByFlight {
        stands: Long,
        flies: Long,
    },
}

/// A grown animal that's longer than it's wide, in sixteenths of a block. It looks along -z. A test compares it with how it's
/// drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Long {
    /// From where to where along it its body is.
    pub body: [f32; 2],
    /// How high that is while it's asleep.
    pub asleep: f32,
    /// What sticks out of that: heads and tails, but not antlers or wings.
    pub out: &'static [Out],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Out {
    /// From its middle to its side.
    pub half: f32,
    pub up: [f32; 2],
    pub along: [f32; 2],
    /// Up to where it is from the ground while it's asleep.
    pub asleep: f32,
}

/// How it gets about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Moves {
    Walks,
    /// As birds do.
    Flies {
        wings: Wings,
    },
    /// It only lives in water. That's how fast it swims when it isn't after or away from something, in blocks per second.
    Swims {
        cruises: f32,
    },
}

/// When its wings are heard as it sets off.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Wings {
    Silent,
    InAHurry,
    Loud,
}

/// What water is to one that walks or flies.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum InWater {
    /// It likes it there, and floats.
    Floats,
    /// It goes around it where it can.
    Minds,
    /// It never goes in by itself: it'd be swept off.
    SweptOff,
    /// It minds only how much slower it is, but doesn't go in where it would be swept off.
    Wades,
}

/// When it sleeps.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Sleeps {
    AtNight,
    ByDay,
    Never,
}

/// Where it is when it sleeps, or when it's too cold for it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Home {
    /// Wherever it is, or in a tree, or in the nest it was born in.
    Open,
    /// Under deep snow, if it's cold.
    Snow,
    /// It fits within a block.
    Burrow(Hole),
    /// One that it digs for the winter.
    Den(Hole),
    Lodge,
    /// It lives in caves, and only there.
    Cave,
}

/// A hole that it digs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Hole {
    /// How many blocks high it is.
    pub headroom: i32,
    /// How many blocks of what it dug are heaped up by the entrance. The rest is strewn around it.
    pub heaps: usize,
    /// How many share one.
    pub family: usize,
}

/// Whether it fights back, once it's grown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Fights {
    Never,
    /// Only whoever hurt it, so others don't keep away from it.
    WhenHurt,
    Always,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Bite {
    /// How much health it takes, whoever it bites.
    pub hurts: f32,
    /// How far it reaches a player, from its middle, in blocks.
    pub reach: f32,
}

impl Bite {
    const DEFAULT: Bite = Bite { hurts: 16.0, reach: 1.15 };
}

/// What it's heard calling now and then.
pub(crate) struct Call {
    pub sound: Sound,
    /// Seconds between two: the least and the most.
    pub every: (f32, f32),
    pub hours: Hours,
}

/// What it says now and then when nothing scares it, and about how many seconds pass between those.
pub(crate) struct Talk {
    pub usually: (Sound, f32),
    pub in_autumn: (Sound, f32),
    /// What warns its herd, if it has one.
    pub alarm: Option<Sound>,
}

/// A songbird's song: see `songs`.
pub(crate) struct Sings {
    /// The leaves of the trees that it lives among. That's what decides which ones are heard where.
    pub among: &'static [Block],
    /// About how long it is, in seconds.
    pub lasts: f32,
    /// How many tunes one knows, the least and the most.
    pub tunes: (u32, u32),
    /// How many hours after sunrise it starts to sing, and after sunset it stops. Those with bigger eyes are first.
    pub from_sunrise: f32,
    pub from_sunset: f32,
    /// How much it sings in autumn, of what it does in spring.
    pub in_autumn: f32,
}

/// What it is far from players.
#[derive(Clone, Copy)]
pub(crate) enum Away {
    Numbers(Numbers),
    /// None of them are numbers: they come in some other way. How many kcal are in one, and it needs in a day.
    AsTheyAre {
        kcal: f32,
        needs: f32,
    },
}

/// One of `regions::KINDS`. Players need 2,000 kcal a day, and all else is in proportion to that. So animals have about a
/// ninth of what real ones do.
#[derive(Clone, Copy)]
pub(crate) struct Numbers {
    /// What it's called in saves. Never change it.
    pub saved_as: &'static str,
    /// How much is in one, in kcal.
    pub kcal: f32,
    /// How many kcal it gets out of each in what it eats that isn't an animal. The less that is, the fewer live on the same
    /// land, and the fewer of those that hunt them.
    pub gets: f32,
    /// How many of the calories that it gets become animals, 0 to 1.
    pub keeps: f32,
    /// How many of all die in a day if there's no food, where it's warm.
    pub dies: f32,
    /// By how much they grow in a day at most, however much food there is, for each there is.
    pub grows: f32,
    /// How easily they go to a better region beside theirs: how many do in a day, for each chunk of the border, each that
    /// there is per chunk, and each 1 that it's better. Those in herds don't, and those in caves go by `regions::caves`.
    pub flows: f32,
    /// How many there are per chunk in a new world, where all that it eats grows as well as it can, or in each herd.
    /// Those with 0 aren't in the world yet.
    pub starts: f32,
    /// How many times as much food it needs as where it's warm, on average over a year and all that there are: see `burns`
    /// in `cold`. `taiga regions FOLDER 1 2` measures it, in year 1 of `burns.csv`: copy it from there if the climate,
    /// `SHIVERS`, what it `stands` or its `home` changes. Within 0.02 is close enough.
    pub burns: f32,
    /// Whether as many come to a world saved before there were any as are in a new one. Every save has the others, or they
    /// come as whole herds: see `Regions::add_new_herds`.
    pub joins_old_worlds: bool,
    /// If it eats what the land grows.
    pub grazes: Option<Grazes>,
}

impl Numbers {
    /// See `Species::DEFAULT`.
    const DEFAULT: Numbers = Numbers {
        saved_as: "",
        kcal: f32::NAN,
        gets: 0.5,
        keeps: 0.5,
        dies: f32::NAN,
        grows: f32::NAN,
        flows: f32::NAN,
        starts: f32::NAN,
        burns: f32::NAN,
        joins_old_worlds: false,
        grazes: None,
    };
}

/// How much the land grows for those that eat that.
#[derive(Clone, Copy)]
pub(crate) struct Grazes {
    /// How many should live on good land, per chunk, if nothing hunts them. The food grows to be enough for that.
    pub supports: f32,
    /// It breaks even when there's only so much of all that there can be.
    pub scarce: f32,
}

impl Grazes {
    const DEFAULT: Grazes = Grazes { supports: f32::NAN, scarce: 0.35 };
}

/// How much fat there is on a grown one: `least`, and `if_fat` more if it's as well fed as it can be.
#[derive(Clone, Copy)]
pub(crate) struct Fat {
    pub least: u32,
    pub if_fat: f32,
}

/// How it is once it's tame: see `tame`.
pub(crate) struct Tame {
    /// How many hearts it has, which are all full once it's tame: see `taming`.
    pub hearts: u8,
    pub likes: Likes,
    /// How far ahead of its middle its nose is at most, when it's grown, in blocks.
    pub nose: f32,
    /// What it sleeps in, if it needs a bed: see `beds`.
    pub bed: Option<Bed>,
}

impl Tame {
    const DEFAULT: Tame = Tame { hearts: 1, likes: Likes::Hay, nose: 1.2, bed: None };
}

/// What it can be fed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Likes {
    Meat,
    /// Fiber is hay. Also grain and berries.
    Hay,
    /// Mushrooms and bark, too.
    HayAndBrowse,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Bed {
    /// Without eggs in it.
    Small,
    /// A small one, which it lays its eggs in.
    Nest,
    Large,
}

/// All that's known of a kind.
pub struct Species {
    pub(crate) name: &'static str,
    /// What's random by kind comes from this, not from where it is in the list, so that adding others doesn't change it.
    /// Never change one: a new kind gets the next number.
    pub(crate) seed: u32,
    /// Width and height. Small ones are taller than they look, so that they can be hit, also on top of snow.
    pub(crate) size: (f32, f32),
    pub(crate) hitboxes: Hitboxes,
    pub(crate) health: f32,
    /// Of a grown one, and of a dragon that has just hatched: about a tenth of what they weigh in kg, as a player does.
    pub(crate) weight: f32,
    /// How much of a push it gets, 0 to 1: heavy ones hardly budge.
    pub(crate) budges: f32,
    /// The heat it gives off, per second. See `heat::PLAYER_HEAT`.
    pub(crate) heat: f32,
    pub(crate) moves: Moves,
    /// Whether it flies short ways from what scares it, though it lives on the ground: see `flutter`.
    pub(crate) flutters: bool,
    /// Blocks per second, at most: birds in the air, and fish in water. The player runs at 7.
    pub(crate) speed: f32,
    /// How fast it strolls, in blocks per second: long legs take long strides.
    pub(crate) strolls: f32,
    /// How fast it leaves the ground when it jumps, in blocks per second: 8.6 is a block up, but not over a fence, and 11
    /// two blocks.
    pub(crate) jumps: f32,
    /// How much each layer of loose snow slows it down.
    pub(crate) slowed_by_snow: f32,
    pub(crate) in_water: InWater,
    /// Whether it can go on by itself in the ticks in which it doesn't decide: see `Animal::goes_on`.
    pub(crate) goes_on: bool,
    /// How far off others scare it, of what they do a deer.
    pub(crate) wary: f32,
    /// How far off it notices those it hunts, fights or warns others of, on the same scale. It's the same number for those
    /// that only mind what scares them, or feel steps, or go to warmth.
    pub(crate) keen: f32,
    pub(crate) sleeps: Sleeps,
    /// Whether it may stay where it is while all players sleep: see `doze`. Not those that are out to get someone, or warm or
    /// cool what's around them.
    pub(crate) dozes: bool,
    pub(crate) home: Home,
    /// How it goes in herds or flocks, if it does.
    pub(crate) herds: Option<Habits>,
    pub(crate) fights: Fights,
    pub(crate) bite: Option<Bite>,
    /// What's heard as it's hurt.
    pub(crate) cries: Option<Sound>,
    pub(crate) calls: Option<Call>,
    pub(crate) talks: Option<Talk>,
    /// Whether it's a songbird, and how it sings.
    pub(crate) sings: Option<Sings>,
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
    /// With how much food in it a hungry one still strips bark off trees, if it eats twigs or trees.
    pub(crate) strips: f32,
    /// Whether grass and moss only keep it going, and don't make it fat.
    pub lean: bool,
    pub hunts: Option<Hunt>,
    pub young: Young,
    pub yields: Yields,
    /// How many years it gets to live, at most.
    pub lives: f32,
    pub hibernates: Option<Hibernation>,
    pub(crate) away: Away,
    /// Whether there are any in the world, and not only those that `/spawn` makes.
    pub(crate) in_world: bool,
    pub(crate) bones: u32,
    pub(crate) fat: Fat,
    /// Its skin, and how many it gives: fur, of those that have the thickest.
    pub(crate) skin: Option<(Item, u32)>,
    pub(crate) feathers: u32,
    /// If it gets tame when it's fed often enough.
    pub(crate) tame: Option<Tame>,
    /// What else about it is faked.
    pub fakes: &'static [&'static str],
}

impl Species {
    /// What's usual. A file names what's special of its kind, and ends in `..Species::DEFAULT` for the rest. What nothing is
    /// usual for, like a name or what it eats, isn't really in here: without that, a file doesn't compile, see `check`.
    pub(crate) const DEFAULT: Species = Species {
        name: "",
        seed: u32::MAX,
        size: (f32::NAN, f32::NAN),
        hitboxes: Hitboxes::AsItBumps,
        health: f32::NAN,
        weight: f32::NAN,
        budges: 1.0,
        heat: f32::NAN,
        moves: Moves::Walks,
        flutters: false,
        speed: f32::NAN,
        strolls: 1.2,
        jumps: 8.6,
        slowed_by_snow: 0.02,
        in_water: InWater::Minds,
        goes_on: true,
        wary: f32::NAN,
        keen: f32::NAN,
        sleeps: Sleeps::AtNight,
        dozes: true,
        home: Home::Open,
        herds: None,
        fights: Fights::Never,
        bite: None,
        cries: None,
        calls: None,
        talks: None,
        sings: None,
        eats: &[],
        efficiency: 1.0,
        endures: 4.0,
        full: 0.97,
        stands: -25.0,
        digs: 6.5,
        claws: Claws { strength: 0.05, tier: Tier::Soft, gnaws: false },
        fasts: false,
        strips: 0.6,
        lean: false,
        hunts: None,
        young: Young::DEFAULT,
        yields: Yields { body: 0.5, young: 0.5, milk: 0.8 },
        lives: 6.0,
        hibernates: None,
        away: Away::Numbers(Numbers::DEFAULT),
        in_world: true,
        bones: 1,
        fat: Fat { least: 0, if_fat: 0.0 },
        skin: None,
        feathers: 0,
        tame: None,
        fakes: &[],
    };

    /// Fails to compile if a file leaves out what nothing is usual for.
    const fn check(&self) {
        assert!(!self.name.is_empty(), "it has no `name`");
        assert!(self.seed != u32::MAX, "it has no `seed`");
        assert!(!self.size.0.is_nan() && !self.size.1.is_nan(), "it has no `size`");
        assert!(!self.health.is_nan(), "it has no `health`");
        assert!(!self.weight.is_nan(), "it has no `weight`");
        assert!(!self.heat.is_nan(), "it has no `heat`");
        assert!(!self.speed.is_nan(), "it has no `speed`");
        assert!(!self.wary.is_nan(), "it isn't said how `wary` it is");
        assert!(!self.keen.is_nan(), "it isn't said how `keen` it is");
        assert!(!self.eats.is_empty() || self.endures == f32::INFINITY, "it isn't said what it `eats`");
        let bites = self.hunts.is_some() || !matches!(self.fights, Fights::Never);
        assert!(!bites || self.bite.is_some(), "it hunts or fights, but has no `bite`");
        if let Away::Numbers(away) = &self.away {
            assert!(!away.saved_as.is_empty(), "it has no `saved_as`");
            assert!(!away.kcal.is_nan(), "it has no `kcal`");
            assert!(!away.dies.is_nan(), "it isn't said how many `dies`");
            assert!(!away.grows.is_nan(), "it isn't said how much it `grows`");
            assert!(!away.flows.is_nan(), "it isn't said how it `flows`");
            assert!(!away.starts.is_nan(), "it isn't said how many it `starts` with");
            assert!(!away.burns.is_nan(), "it isn't said how much it `burns`");
            if let Some(grazes) = &away.grazes {
                assert!(!grazes.supports.is_nan(), "it isn't said how many the land `supports`");
            }
        }
    }

    /// How easily it gets at food on the ground under so many layers of snow, of how it does without any, 0 to 1.
    pub(crate) fn finds_under(&self, snow: f32) -> f32 {
        (1.0 - snow / self.digs).max(0.0)
    }
}

impl Kind {
    pub const fn name(self) -> &'static str {
        self.species().name
    }

    /// See `Species::seed`.
    pub fn seed(self) -> u32 {
        self.species().seed
    }

    pub fn size(self) -> (f32, f32) {
        self.species().size
    }

    pub fn health(self) -> f32 {
        self.species().health
    }

    /// See `Species::heat`.
    pub fn heat(self) -> f32 {
        self.species().heat
    }

    pub(crate) fn speed(self) -> f32 {
        self.species().speed
    }

    /// Whether it has young, and so lives on as populations far from players too.
    pub(crate) fn multiplies(self) -> bool {
        self.species().young.every > 0.0
    }

    /// Whether it gets hungry, heals and grows old. Frost walkers don't.
    pub(crate) fn lives_on_food(self) -> bool {
        !self.species().eats.is_empty()
    }

    pub(crate) fn eats(self, food: Food) -> bool {
        self.species().eats.contains(&food)
    }

    /// The plants and the like that it goes and eats itself, what it likes best first.
    fn foraged(self) -> impl Iterator<Item = Wild> {
        self.species().eats.iter().filter_map(|f| f.foraged())
    }

    /// Whether it goes and eats something that the land grows.
    pub(crate) fn finds(self, food: Wild) -> bool {
        self.foraged().any(|f| f == food)
    }

    pub(crate) fn grazes_on(self, plant: Plant) -> bool {
        if plant == Plant::Crops { self.eats(Food::Crops) } else { self.finds(grows_as(Some(plant))) }
    }

    /// Whether it goes and eats plants or bark.
    pub(crate) fn forages(self) -> bool {
        self.foraged().next().is_some()
    }

    /// Whether it would eat bark, with this much food in it.
    pub(crate) fn wants_bark(self, food: f32) -> bool {
        food < self.species().strips && [Wild::Twigs, Wild::Trees].into_iter().any(|bark| self.finds(bark))
    }

    pub(crate) fn prefers_bark(self) -> bool {
        matches!(self.foraged().next(), Some(Wild::Twigs | Wild::Trees))
    }

    /// The berries, honey and cones that it likes better than all else, the best first. It goes far for those.
    pub(crate) fn goes_far_for(self) -> impl Iterator<Item = Wild> {
        self.species().eats.iter().map_while(|f| match f {
            Food::Wild(food @ (Wild::Berries | Wild::Honey | Wild::Cones), _) => Some(*food),
            _ => None,
        })
    }

    /// Whether it can get fat on a plant, and not just live on it.
    pub(crate) fn fattens_on(self, plant: Plant) -> bool {
        !self.species().lean || plant == Plant::Crops || grows_as(Some(plant)) != Wild::Grass
    }

    /// The invisible food that it eats, if it does: it gets that wherever it is. No kind eats more than one.
    pub(crate) fn unseen(self) -> Option<Wild> {
        self.species().eats.iter().find_map(|f| match f {
            Food::Wild(food, _) if !food.is_seen() => Some(*food),
            _ => None,
        })
    }

    /// Whether a predator hunts it.
    pub(crate) fn is_hunted_by(self, hunter: Kind) -> bool {
        hunter.species().eats.iter().any(|f| matches!(f, Food::Prey(kind, _) if *kind == self))
    }

    /// Whether any predator hunts it.
    pub(crate) fn is_hunted(self) -> bool {
        Self::ALL.into_iter().any(|hunter| self.is_hunted_by(hunter))
    }

    /// Whether it hunts at this time of day.
    pub(crate) fn is_out(self, time: f64) -> bool {
        self.species().hunts.as_ref().is_some_and(|hunt| hunt.hours.has(time))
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
    use crate::regions::kinds::{eats, hunts};
    use crate::regions::real::{REAL, number};

    #[test]
    fn hares_dig_through_six_layers_of_snow_and_nothing_slows_deer() {
        assert_eq!(Kind::Hare.species().finds_under(0.0), 1.0);
        assert!(
            (1..=6)
                .all(|n| Kind::Hare.species().finds_under(n as f32) < Kind::Hare.species().finds_under(n as f32 - 1.0))
        );
        assert!(Kind::Hare.species().finds_under(6.0) > 0.0);
        assert_eq!(Kind::Hare.species().finds_under(7.0), 0.0);
        assert!([0.0, 6.0, 7.0, 255.0].iter().all(|n| Kind::Deer.species().finds_under(*n) == 1.0));
    }

    #[test]
    fn each_finds_whatever_it_eats_far_away_too() {
        for kind in Kind::ALL.into_iter().filter(|&k| number(k).is_some()) {
            for food in kind.species().eats {
                if let Food::Wild(_, much) | Food::Prey(_, much) = food {
                    assert!(much.part > 0.0, "{kind:?} {food:?}");
                }
            }
            let unseen = kind.species().eats.iter().filter(|f| f.is_fake()).count();
            assert!(unseen <= 1, "{kind:?}");
        }
    }

    #[test]
    fn what_is_eaten_near_players_is_what_is_eaten_far_away() {
        for (k, kind) in REAL.into_iter().enumerate() {
            for other in Kind::ALL {
                let far = number(other).is_some_and(|prey| hunts(k).iter().any(|h| h.0 == prey));
                assert_eq!(other.is_hunted_by(kind), far, "{kind:?} {other:?}");
            }
            for food in Wild::ALL {
                let near = kind.finds(food) || kind.unseen() == Some(food);
                assert_eq!(near, eats(k).iter().any(|e| e.0 == food), "{kind:?} {food:?}");
            }
        }
    }

    #[test]
    fn eagles_eat_songbirds_geese_and_salmon_and_pike_eat_no_salmon() {
        let eaten = [Kind::Chipmunk, Kind::Jay, Kind::Goose, Kind::Salmon].into_iter().chain(Kind::songbirds());
        assert!(eaten.into_iter().all(|kind| kind.is_hunted_by(Kind::Eagle)));
        assert!(!Kind::Salmon.is_hunted_by(Kind::Pike) && Kind::Perch.is_hunted_by(Kind::Pike));
    }

    #[test]
    fn everything_can_eat_and_have_young() {
        for kind in Kind::ALL.into_iter().filter(|&k| k != Kind::FrostWalker && k.species().in_world) {
            let species = kind.species();
            let hunts = species.eats.iter().any(|f| matches!(f, Food::Prey(..)));
            assert_eq!(hunts, species.hunts.is_some(), "{kind:?}");
            let only_hunts = species.eats.iter().all(|f| matches!(f, Food::Prey(..) | Food::Player));
            assert!(species.efficiency > 0.0 && (!only_hunts || species.efficiency == 1.0), "{kind:?}");
            let others = species.eats.iter().any(|f| matches!(f, Food::Wild(..)));
            assert!((hunts || others) && species.young.every > 0.0, "{kind:?}");
        }
    }
}
