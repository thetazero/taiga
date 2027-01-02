//! Animals near the player: deer and hares to hunt, rats, chipmunks, birds, fish, beavers, wolves that hunt deer, hares and
//! the player, owls and eagles, pike that hunt perch, and bears that hunt deer and don't like company. `ecology` has those
//! farther away.

use crate::FLAT_SIDES;
use crate::birds::{Alarm, Flight, UNTIL_CALL, UNTIL_FLIGHT};
use crate::body::{
    Body, GAP, InSnow, Kept, STEP, Surroundings, WADES, broken_fall, eighths_up, plunges, slowed, step_up,
};
use crate::burrows::{Burrows, toward};
use crate::cave_life;
use crate::climate::{Season, season};
use crate::damage::{Actor, Harm};
use crate::death::Death;
use crate::dragons::{self, Attack, Rival, Strike};
use crate::eating::{Larder, Mouthful, eat_prey, eat_unseen};
use crate::ecology::{Around, Ecology, HUNGRY, HUNTS_FROM, Newborn, appetite, feast};
use crate::falling::{GRAVITY, height_for};
use crate::feeding::TREE;
use crate::fires::Fire;
use crate::food::Holder;
use crate::forage::{Plant, eaten_at_once};
use crate::geese::{Flock, Plan, Raft};
use crate::hands::march;
use crate::hash::{HashMap, HashSet};
use crate::herding::{Gathering, Headway};
use crate::hindsight::flown_since;
use crate::item::Item;
use crate::jobs::Job;
use crate::kills::{Grip, Kill};
use crate::lairs::Lair;
use crate::lodges::Den;
use crate::meat::{Cure, Meat, Piece};
use crate::metal::Tool;
use crate::noise::{Random, place_hash01, smoothstep};
use crate::openings::Footing;
use crate::paths::{self, AIMS, Aim, BEYOND_UP, FEARS_FIRE, LOOKS, LOOKS_FOR_WAY_OUT, LOOKS_QUICKLY, Route, Through};
use crate::places::{PlaceSet, Places, same};
use crate::players::{PlayerId, Someone};
use crate::ranks::Sorts;
use crate::regions::kinds::Food as Wild;
use crate::regions::real;
use crate::rest::Rest;
use crate::senses::{Creature, Foe, Who};
use crate::skeletons;
use crate::songs::{Singer, Sung, Warning};
use crate::species::Food;
use crate::spiders::{self, Crawl};
use crate::squirrels::Climb;
use crate::standoff::{self, CUB_CLOSE, LEAVES, Warned};
use crate::tally::Why;
use crate::torus::near;
use crate::vitals::COMFORTABLE;
use crate::walker::{self, Source};
use crate::wire::{Expect, Rows};
use crate::young::Life;
use crate::{
    Block, Boat, ChunkPos, Drop, Entity, Flat, Land, Material, Point, Setting, Sim, Sled, Sound, TICK, Turn, World,
    eases, fish, heading, is_entity, load,
};
use glam::{IVec3, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// How much lower than its size an animal is for what it bumps into, so that it fits where `paths` has it go.
const DUCKS: f32 = 0.01;
/// How high a moose has to have it, of how tall it is, to get through somewhere: it stoops, under boughs above all.
const STOOPS: f32 = 0.8;
/// How long a wolf or bear backs off after a bite, in seconds.
pub(crate) const BACK_OFF: f32 = 1.3;
/// How far it bites prey, from middle to middle.
pub(crate) const PREY_REACH: f32 = 1.5;
/// How close it comes to whom it attacks.
const BESIDE: f32 = 0.8;
/// Below this much health, a wolf gives up, and a bear.
const WOLF_GIVES_UP: f32 = 18.0;
const BEAR_GIVES_UP: f32 = 25.0;
/// A bear that isn't hunting warns someone dangerous that it notices this close, as in `standoff`. Even closer, any bear
/// goes for them at once. In blocks.
const BEAR_WARNS: f32 = 12.0;
const BEAR_CHARGES: f32 = 5.0;
/// The same for a wolf.
const WOLF_CHARGES: f32 = 4.0;
/// How near a frost walker that they notice wolves and bears run from it, in blocks, which they can't fight.
const FEARS_WALKERS: f32 = 12.0;
/// How many seconds they're angry for then, and after they were hurt.
const ANGRY: f32 = 5.0;
const HURT_ANGRY: f32 = 20.0;
/// For how many seconds most run from what hurt them.
const HURT_RUNS: f32 = 6.0;
/// How near wolves keep away from who's dangerous, in blocks.
const SHUNS: f32 = 30.0;
/// How near to where its foe was last noticed an animal gives up, in blocks.
const LOOKED: f32 = 2.0;
/// Within how far of its prey the pack eats what it kills, in blocks.
const SHARES: f32 = 16.0;
/// But they don't turn up closer than this.
pub(crate) const TURNS_UP: f32 = 24.0;
/// How well fed animals are if nothing else is known.
const FED: f32 = 0.45;
/// About how long it takes to eat a plant that's under no snow, and the bark of a tree, in seconds.
pub(crate) const EATS_PLANT: f32 = 2.5;
const EATS_BARK: f32 = 8.0;
/// The same for a comb of honey.
const EATS_COMB: f32 = 5.0;
/// How far over where it stands a grown bear gets at bees' nests, on its hind legs, in blocks.
const REACHES_NESTS: f32 = 3.0;
/// How long it takes to get up on those, and down again, in seconds.
const GETS_UP: f32 = 0.7;
/// Through how much of the snow that it can dig through it goes for plants before bark, which is less work than those
/// deeper down.
const DIGS_GLADLY: f32 = 0.5;
/// How far an animal gets at least between looks at whether it goes on to its meal, in blocks, or it's stuck.
const GETS_ON: f32 = 0.3;
/// Slower than this, in blocks per second, an animal stands still.
const STILL: f32 = 0.02;
/// Every how many ticks prey that keeps still listens, and goes on with what it does. `CHOOSES` is a multiple of it.
const LISTENS: u32 = 10;
/// Every how many ticks prey looks whether something matters more than what it does.
const CHOOSES: u32 = 30;
/// Ticks between those in which an animal decides what to do. It moves in all of them.
pub(crate) const DECIDES: u32 = 3;
/// Ticks after it ate until it looks for more.
const SWALLOWS: u32 = 90;
/// How long until it looks again where there was nothing to eat, at least, in ticks.
pub(crate) const FINDS_NOTHING: f32 = 30.0 * crate::TICK_RATE;
/// Seconds between looking for a better way to flee.
const FLEEING_TURNS: f32 = 0.3;
/// The same if the way that it's on still leads off.
const FLEES_ON: f32 = 1.0;
/// How far it goes at a time with nothing to do, in blocks, and how many seconds it may stay there.
const STROLLS: (f32, f32) = (3.0, 8.0);
const RESTS: (f32, f32) = (5.0, 20.0);
/// The same for those that look for food, for prey or for somewhere else to live, and those that go in and out of the water, if
/// they stay at all.
const HALTS: (f32, f32) = (2.2, 5.0);
/// How much faster it walks to somewhere it knows than it strolls.
const HEADS_ON: f32 = 4.0 / 3.0;
/// How fast a calm beaver swims, in blocks per second: faster than it waddles, or rivers would carry it off.
const PADDLES: f32 = 1.2;
/// Ticks until it gives up on getting there, as when it fell into a hole on the way.
const STROLL_TICKS: u32 = 40 * crate::TICK_RATE as u32;
/// How far from the player those that can't get to them wait.
const PROWLS: f32 = 6.0;
/// Seconds that prey can run before it tires.
const STAMINA: f32 = 6.0;
/// How fast it runs once it's tired, in blocks per second, and birds that are on foot.
const TIRED: f32 = 4.6;
/// A wolf this close to whom it's after growls; farther off, it howls.
const GROWLS: f32 = 18.0;
/// Seconds between growls of a wolf, and between howls: the least and the most.
const GROWL_INTERVAL: (f32, f32) = (2.5, 6.0);
const HOWL_INTERVAL: (f32, f32) = (12.0, 30.0);
/// About how many seconds pass between huffs of a bear, grunts of a deer, its calls in autumn, and bleats of a sheep.
const HUFFS: f32 = 15.0;
const GRUNTS: f32 = 40.0;
const BELLOWS: f32 = 45.0;
const BLEATS: f32 = 50.0;
/// How far a wolf gets with a step that's heard, in blocks.
const WOLF_STRIDE: f32 = 1.5;
/// An animal with less food in it than this is too hungry to sleep.
pub(crate) const RESTLESS: f32 = 0.25;
/// How much of what it would hear wakes an animal that's asleep, and one that's in its burrow or lodge.
const ASLEEP_HEARS: f32 = 0.5;
const BURROW_HEARS: f32 = 0.25;
/// How far off rats smell food that's stored or lies around, in blocks.
pub(crate) const SMELLS_FOOD: f32 = 20.0;
/// About how long one takes to eat a piece, in seconds, and from how far off it eats.
const EATS_FOOD: f32 = 6.0;
const FOOD_REACH: f32 = 0.8;
/// How far off rats get at food in a sled or a boat, from beside it.
const REACHES_IN: f32 = 1.3;
/// How fast they go to it, in blocks per second.
pub(crate) const RAIDS: f32 = 2.0;
/// How fast animals swim that aren't made for it, of how fast they walk.
pub(crate) const SWIMS: f32 = 0.35;
/// How deep they're in the water then, in blocks, and how much of a small one is at most.
const DEEP: f32 = 0.3;
const SUBMERGED: f32 = 0.4;
/// How far ahead of it a fence is in its way in water, in blocks.
const LOOKS_FOR_FENCES: f32 = 0.3;
/// How far over its feet the water is that carries an animal along, in blocks.
const AT_FEET: f32 = 0.15;
/// How much of one that floats in loose snow is in it: all but its head.
const HEAD_OUT: f32 = 0.8;
/// After how many seconds out of the water one is heard as it goes in: not each time that it bobs up at the shore.
const DRIES: f32 = 1.0;

/// Each kind, with what else is known of it. Nothing may hang on where one is in the list but what a client is told, so that
/// others can be added.
macro_rules! kinds {
    ($($(#[$doc:meta])* $kind:ident = $seed:literal, $name:literal, $size:expr, $health:expr, $heat:expr, $speed:expr,
        $wary:expr, $slowed:expr, $bones:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
        pub enum Kind {
            $($(#[$doc])* $kind,)*
        }

        impl Kind {
            pub const ALL: [Kind; [$($name),*].len()] = [$(Kind::$kind),*];

            pub fn name(self) -> &'static str {
                match self { $(Kind::$kind => $name,)* }
            }

            /// What's random by kind comes from this, not from where it is in the list, so that adding others doesn't
            /// change it. Never change one: a new kind gets the next number.
            pub fn seed(self) -> u32 {
                match self { $(Kind::$kind => $seed,)* }
            }

            /// Width and height. Small ones are taller than they look, so that they can be hit, also on top of snow.
            pub fn size(self) -> (f32, f32) {
                match self { $(Kind::$kind => $size,)* }
            }

            pub fn health(self) -> f32 {
                match self { $(Kind::$kind => $health,)* }
            }

            /// The heat it gives off, per second. See `heat::PLAYER_HEAT`.
            pub fn heat(self) -> f32 {
                match self { $(Kind::$kind => $heat,)* }
            }

            /// Blocks per second, at most: birds in the air, and fish in water. The player runs at 7.
            pub(crate) fn speed(self) -> f32 {
                match self { $(Kind::$kind => $speed,)* }
            }

            /// How far off others scare it, of what they do a deer.
            pub(crate) fn wary(self) -> f32 {
                match self { $(Kind::$kind => $wary,)* }
            }

            /// How much each layer of loose snow slows it down.
            fn slowed(self) -> f32 {
                match self { $(Kind::$kind => $slowed,)* }
            }

            fn bones(self) -> u32 {
                match self { $(Kind::$kind => $bones,)* }
            }
        }
    };
}

kinds! {
    // Seed, name, size, health, heat, speed, how wary it is, how much snow slows it, and bones.
    #[default]
    Hare = 0, "hare",                  (0.4, 0.5), 8.0, 3.0, 8.5, 0.7, 0.02, 1;
    Rat = 1, "rat",                    (0.4, 0.5), 4.0, 0.6, 6.5, 0.4, 0.02, 1;
    Deer = 2, "deer",                  (0.8, 1.5), 45.0, 40.0, 8.0, 1.0, 0.06, 4;
    Wolf = 3, "wolf",                  (0.6, 0.9), 50.0, 20.0, 7.6, 1.0, 0.035, 3;
    Chipmunk = 4, "chipmunk",          (0.4, 0.5), 4.0, 0.3, 7.0, 0.4, 0.02, 1;
    // Grouse sit tight.
    Grouse = 5, "grouse",              (0.4, 0.6), 6.0, 1.5, 11.0, 0.4, 0.02, 1;
    Jay = 6, "jay",                    (0.4, 0.5), 4.0, 0.3, 9.0, 0.7, 0.02, 1;
    // It can be run from, but not in snow.
    Bear = 7, "bear",                  (0.9, 1.4), 120.0, 65.0, 6.8, 1.0, 0.025, 6;
    // Fish are as cold as the water, and who wades in with a spear gets close enough.
    Perch = 8, "perch",                (0.4, 0.4), 4.0, 0.0, 4.5, 0.3, 0.02, 1;
    // Slow on land: it gets away in water.
    Beaver = 9, "beaver",              (0.5, 0.8), 18.0, 10.0, 4.5, 0.7, 0.04, 2;
    // These two are faster than what they hunt.
    Owl = 10, "owl",                   (0.5, 0.8), 10.0, 2.0, 11.0, 0.7, 0.02, 1;
    Eagle = 11, "eagle",               (0.6, 0.9), 14.0, 3.0, 13.0, 1.0, 0.02, 1;
    GreatTit = 12, "great tit",        (0.3, 0.4), 2.0, 0.1, 8.0, 0.4, 0.02, 1;
    Goose = 13, "goose",               (0.6, 0.9), 10.0, 3.0, 12.0, 0.7, 0.02, 2;
    // Fast enough to catch perch.
    Pike = 14, "pike",                 (0.8, 0.5), 18.0, 0.0, 6.0, 0.3, 0.02, 2;
    Salmon = 15, "salmon",             (0.7, 0.5), 10.0, 0.0, 5.5, 0.3, 0.02, 1;
    Warbler = 16, "willow warbler",    (0.3, 0.4), 2.0, 0.1, 8.0, 0.4, 0.02, 1;
    Chaffinch = 17, "chaffinch",       (0.3, 0.4), 2.0, 0.1, 8.0, 0.4, 0.02, 1;
    Robin = 18, "robin",               (0.3, 0.4), 2.0, 0.1, 8.0, 0.4, 0.02, 1;
    // One that has just hatched. It grows: see `dragons`. It's as cold as what's around it, as are all in caves but bats.
    IceDragon = 19, "ice dragon",      (1.0, 1.3), 120.0, 0.0, dragons::FLIES, 1.0, 0.01, 8;
    // All but its legs. It fits in a cell, whichever side of that it holds on to.
    CaveSpider = 20, "cave spider",    (0.9, 0.7), 175.0, 0.0, spiders::RUNS, 1.0, 0.01, 0;
    // Those that hardly see aren't wary. The next two can be walked away from.
    Bat = 21, "bat",                   (0.4, 0.5), 3.0, 0.3, 7.5, 0.5, 0.02, 1;
    // Its shell is as good as a bone.
    Beetle = 22, "giant beetle",       (0.8, 0.6), 30.0, 0.0, 3.2, 0.5, 0.05, 1;
    Salamander = 23, "salamander",     (0.6, 0.4), 24.0, 0.0, 4.0, 0.5, 0.05, 1;
    // Stooping, as it does to get through somewhere. What heat it takes, it radiates: see `Animal::radiates_cold`.
    FrostWalker = 24, "frost walker",  (walker::WIDTH, walker::STOOPS), 120.0, 0.0, walker::SPEED, 1.0, 0.0, 0;
    /// A red one: see `squirrels`.
    Squirrel = 25, "squirrel",         (0.4, 0.5), 4.0, 0.6, 7.0, 0.7, 0.02, 1;
    // Slower than a wolf, and than a player who runs.
    Sheep = 26, "sheep",               (0.7, 1.0), 32.0, 25.0, 6.8, 1.0, 0.05, 3;
    // Its long legs step right through snow.
    Moose = 27, "moose",               (0.95, 2.45), 110.0, 100.0, 9.5, 0.8, 0.012, 10;
    // Undead: see `skeletons`.
    Skeleton = 28, "skeleton miner", skeletons::SIZE, 150.0, 0.0, skeletons::SPEED, 1.0, 0.04, 4;
}

is_entity!(Animal);

impl Kind {
    pub const SONGBIRDS: [Kind; 4] = [Kind::GreatTit, Kind::Warbler, Kind::Chaffinch, Kind::Robin];

    /// Whether it eats a plant now that isn't a cone: it gets at those in another way. For `grazed`, see `Animal`.
    fn wants_plant(self, plant: Plant, grazed: f32) -> bool {
        self.grazes_on(plant) && plant != Plant::Cones && (grazed <= 0.0 || self.fattens_on(plant))
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// How fast it strolls, in blocks per second: long legs take long strides, and beavers waddle.
    fn strolls(self) -> f32 {
        match self {
            Kind::Moose => 2.2,
            Kind::Wolf => 1.8,
            Kind::Bear => 1.5,
            Kind::Beaver => 0.8,
            // Herds of deer and sheep that go any faster leave some behind at corners.
            _ => 1.2,
        }
    }

    /// Its meat, by how many calories are in it. Those that aren't grown have as much less as they're smaller.
    pub(crate) fn meat(self, life: &Life) -> (Item, u32) {
        let (piece, count) = Piece::cut_from(real::kcal_in(self) * self.grown(life));
        let meat = if self.swims() { Meat::Fish(piece) } else { Meat::Game(piece) };
        (Item::Meat(meat, Cure::Raw), count)
    }

    /// Whether the player gets any off a grown one.
    pub(crate) fn has_meat(self) -> bool {
        self.meat(&Life::default()).1 > 0
    }

    /// Given how fat it is. Those that are small or lean have none worth taking.
    fn fat(self, food: f32) -> u32 {
        match self {
            Kind::Goose | Kind::Salmon | Kind::Wolf => 1,
            Kind::Beaver => 2,
            Kind::Deer | Kind::Sheep => (food * 2.0).round() as u32,
            Kind::Moose => (food * 5.0).round() as u32,
            Kind::Bear => 1 + (food * 6.0).round() as u32,
            _ => 0,
        }
    }

    /// Its skin, and how many it gives: fur, of those that have the thickest. Of a spider, it's what it spins.
    fn skin(self) -> (Item, u32) {
        match self {
            // Its fleece is only of use shorn off: see `wool`.
            Kind::Hare | Kind::Wolf | Kind::Sheep => (Item::Hide, 1),
            Kind::Deer => (Item::Hide, 2),
            Kind::IceDragon => (Item::Hide, 4),
            Kind::Moose => (Item::Hide, 5),
            Kind::CaveSpider => (Item::Fiber, 5),
            Kind::Beaver => (Item::Fur, 1),
            Kind::Bear => (Item::Fur, 5),
            _ => (Item::Hide, 0),
        }
    }

    fn feathers(self) -> (Item, u32) {
        let count = match self {
            Kind::Goose => 4,
            Kind::Grouse | Kind::Owl | Kind::Eagle => 3,
            Kind::Jay => 2,
            Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 1,
            _ => 0,
        };
        (Item::Feather, count)
    }

    /// How much health its bite takes, whoever it bites.
    pub(crate) fn bite(self) -> f32 {
        match self {
            Kind::Bear => 25.0,
            Kind::Beetle => cave_life::BEETLE_BITE,
            Kind::CaveSpider => spiders::BITE,
            Kind::Skeleton => skeletons::PICK,
            _ => 16.0,
        }
    }

    /// How far it reaches a player with that, from its middle, in blocks.
    pub(crate) fn bite_reach(self) -> f32 {
        match self {
            Kind::Bear => 1.4,
            Kind::Beetle => 1.2,
            Kind::Skeleton => skeletons::REACH,
            _ => 1.15,
        }
    }

    /// Whether it reaches a player whose feet are this far over its middle, from as close as it comes.
    fn bites_up(self, up: f32) -> bool {
        up.max(0.0).hypot(BESIDE) < self.bite_reach()
    }

    /// Whether it fights back.
    pub(crate) fn fights(self) -> bool {
        matches!(self, Kind::Wolf | Kind::Bear | Kind::IceDragon | Kind::CaveSpider | Kind::Beetle | Kind::Skeleton)
    }

    /// Whether it sleeps at this hour. `habit` is how late it does everything, 0 to 1.
    pub(crate) fn sleeps(self, hour: f32, habit: f32) -> bool {
        let hour = hour - habit * 1.5;
        match self {
            Kind::Rat | Kind::Wolf | Kind::Owl | Kind::Bat => (7.0..17.0).contains(&hour),
            // It's always dark where they are.
            Kind::Beetle | Kind::Salamander => false,
            Kind::FrostWalker | Kind::Skeleton => false,
            _ => !(5.0..21.0).contains(&hour),
        }
    }

    /// How far off it notices those it hunts, fights or warns others of, on the same scale as `wary`.
    pub(crate) fn keen(self) -> f32 {
        match self {
            Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 1.2,
            Kind::Pike | Kind::Beetle | Kind::Salamander => 1.5,
            Kind::Jay | Kind::Skeleton => 2.1,
            Kind::Wolf | Kind::Bear => 3.0,
            // They find prey from high up.
            Kind::Owl | Kind::Eagle => 4.5,
            Kind::IceDragon => 6.0,
            // The others only mind what scares them, or feel steps, or go to warmth.
            _ => self.wary(),
        }
    }
}

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Animal {
    pub entity: Entity,
    pub kind: Kind,
    /// The `Herd::tag` of its herd, if it's in one.
    pub(crate) herd: Option<u32>,
    /// Whether there was nothing to eat around when it last looked.
    pub(crate) finds_nothing: bool,
    /// How far it has walked, for moving its legs.
    pub walked: f32,
    /// How long ago it was hit, in seconds.
    pub since_hit: f32,
    /// How scared that gets it, and the tick when it was: from its first turn after that.
    #[serde(skip)]
    pub(crate) scare: Option<(u32, f32)>,
    /// How long it has been dead, in seconds, if it is.
    pub dead_for: f32,
    /// How well fed it is, 0 to 1. At 0 it starves.
    pub food: f32,
    pub asleep: bool,
    /// Whether it stays where it is because all players sleep: see `doze`.
    pub(crate) dozes: bool,
    /// Whether it's asleep until spring, unless it's woken.
    pub hibernating: bool,
    pub life: Life,
    /// How much weight it feels of the sled that it's harnessed to, if it is.
    pub(crate) pull: Option<f32>,
    /// Where its mother is, if she's near too.
    pub(crate) mother_at: Option<Point>,
    /// How much food fits in all its young that it brings what it catches to: see `share_catch`.
    #[serde(skip)]
    pub(crate) young_room: f32,
    /// Whether it's on its way to her.
    pub(crate) following: bool,
    /// Its mother's burrow, if she's near and has one.
    pub(crate) mother_home: Option<IVec3>,
    /// The start of its burrow. If it's asleep and has one, it's in there.
    pub(crate) home: Option<IVec3>,
    /// Seconds until it looks for a burrow.
    pub(crate) until_home: f32,
    /// Whether it couldn't get to a cave.
    pub(crate) shuns_caves: bool,
    /// How late in the day it does everything, 0 to 1.
    pub(crate) habit: f32,
    /// Whether it's too cold outside for it, and it has somewhere to go.
    pub(crate) keeps_in: bool,
    /// Whether its bed is too cold for it, and it would rather be in a burrow: see `cold`.
    #[serde(skip)]
    pub(crate) shuns_bed: bool,
    /// What it was wounded to death by, and what the player who did that is called, until others are told.
    #[serde(skip)]
    pub(crate) died_of: Option<(Death, Option<String>)>,
    /// How warm it feels where it is: see `cold`.
    #[serde(skip)]
    pub(crate) feels: f32,
    /// The bed that a tame one sleeps in: see `beds`. A client only knows whether there's one.
    pub(crate) bed: Option<IVec3>,
    /// The tick that it last dug in.
    pub(crate) dug_at: Option<u32>,
    /// Where a bird is flying.
    pub(crate) flight: Option<Flight>,
    /// Seconds that it's been in the air, and until a bird flies somewhere else.
    pub airborne: f32,
    /// How far it fell before it landed in this tick, in blocks.
    #[serde(skip)]
    pub(crate) fell: f32,
    pub(crate) until_flight: f32,
    /// A bird's nest, if it has to see to it, or a chick is from there, and seconds until it goes there.
    pub(crate) nest: Option<IVec3>,
    pub(crate) until_nest: f32,
    /// Whether it sits in it.
    pub in_nest: bool,
    /// Whether it has chicks that walk after it, as their nest is gone.
    pub(crate) leads_chicks: bool,
    /// How long a salmon has been leaping out of the water, in seconds, if it is, and how long until it does.
    pub leap: Option<f32>,
    pub(crate) until_leap: f32,
    /// Seconds until a jay screams again if it sees a predator, the player, and an owl or eagle that sits.
    pub(crate) until_scream: [f32; 3],
    /// Whether a predator killed it, and left nothing.
    pub(crate) eaten: bool,
    /// How far it's cut up, 0 to 1, if it's dead.
    pub cut: f32,
    /// Whether something was in its way last tick.
    pub(crate) blocked: bool,
    /// Where it's going, if it isn't after or away from something.
    pub(crate) heading: f32,
    /// Where it's going to live, if it's on its way to a better region.
    pub(crate) bound: Option<Flat>,
    /// Seconds until it goes another way.
    pub(crate) until_turn: f32,
    /// Seconds that it keeps running away, or for a wolf or bear, backs off.
    pub(crate) fear: f32,
    /// Whose fishing rod has the bait that a fish is biting at, if it is.
    pub(crate) bites: Option<PlayerId>,
    /// What a jay's scream warned it of, while it runs from that.
    pub(crate) warned_of: Option<Point>,
    /// Where what it last ran from was.
    pub(crate) flees_from: Point,
    /// Whom a wolf, bear or dragon is angry at, or a moose is out to kick.
    pub(crate) foe: Option<Foe>,
    /// Whom a predator is hunting. See `Animal::tracks`.
    #[serde(skip)]
    pub(crate) hunts: Option<Who>,
    /// How a bear is warning someone, if it is.
    #[serde(skip)]
    warned: Option<Warned>,
    /// Whom a bear is leaving alone: where they were when it last noticed them, and for how many more seconds it runs.
    #[serde(skip)]
    leaves: Option<(Point, f32)>,
    pub(crate) stamina: f32,
    /// What it does, if it lives like prey, once it has chosen.
    #[serde(skip)]
    pub(crate) doing: Option<Doing>,
    /// Whether it kept still in the last tick, with nothing to fear, and how many ticks it has done nothing in since.
    #[serde(skip)]
    pub(crate) is_idle: bool,
    #[serde(skip)]
    pub(crate) skipped: u32,
    /// The tick when it last did that.
    #[serde(skip)]
    pub(crate) did_at: u32,
    /// How it goes on until it decides again, if it can, and how many ticks it has since it last did.
    #[serde(skip)]
    pub(crate) goes_on: Option<GoesOn>,
    #[serde(skip)]
    went_on: u32,
    /// Which way it turns meanwhile, if it stands.
    #[serde(skip)]
    faces: Option<Vec3>,
    /// What it's about to eat, and where it was when it last made sure of that.
    meal: Option<(IVec3, Meal)>,
    #[serde(skip)]
    checked_at: Option<Point>,
    /// How many of the kinds of food that it goes for it has looked for in vain, while it waits for its turn to look on, and
    /// the tick when it last had to wait.
    #[serde(skip)]
    pub(crate) looked_for: (usize, u32),
    /// Whether it hasn't yet found out whether it's stuck on a ledge since it last found nothing that grows.
    #[serde(skip)]
    may_be_stuck: bool,
    /// Where it has looked for food in vain, if it's stuck on a ledge: see `paths::ledges`.
    #[serde(skip)]
    pub(crate) searched: Vec<Point>,
    /// The bees' nest that a bear is eating from, or just was.
    #[serde(skip)]
    raids: Option<Raid>,
    /// How much more of what doesn't make it fat it ate than it has used up since.
    pub(crate) grazed: f32,
    /// Whether a hunter was quite hungry, and what it caught since wasn't enough. Then it goes on: see `would_hunt`.
    #[serde(skip)]
    pub(crate) unsated: bool,
    /// Seconds until a bird of prey hunts again.
    pub(crate) until_meal: f32,
    /// The way it's on; for each `Aim` that it can't get to, until which tick it knows that; and whether it has to
    /// jump next.
    pub(crate) route: Option<Route>,
    pub(crate) looked: [u32; AIMS],
    pub(crate) hops: bool,
    /// Where it was last as it dug its way out of where it's shut in, until its tunnel is to close.
    #[serde(skip)]
    digs_out: Option<IVec3>,
    /// The crate that a tame one that's very hungry is on its way to from far off.
    #[serde(skip)]
    pub(crate) store: Option<IVec3>,
    /// Until which tick it doesn't look for one far off again, as it gets to none.
    #[serde(skip)]
    pub(crate) no_store_until: u32,
    /// Where food is that a rat didn't get to, and until which tick it leaves that alone.
    #[serde(skip)]
    out_of_reach: Places<IVec3, u32>,
    /// How high it keeps to in loose snow in the next step, if it's on its way through that, and whether it goes down.
    #[serde(skip)]
    pub(crate) level: Option<f32>,
    #[serde(skip)]
    rest: Rest,
    #[serde(skip)]
    around: Kept,
    /// Seconds that it's been out of the water since it last swam.
    #[serde(skip)]
    ashore: f32,
    /// Where a beaver is in its lodge, if it is.
    pub(crate) den: Option<Den>,
    /// The `middle` of the lodge that it fells trees for, or brings a log to.
    pub(crate) works_on: Option<IVec3>,
    /// The tree that it's felling, and seconds until it looks for one.
    pub(crate) felling: Option<IVec3>,
    pub(crate) until_fell: f32,
    /// Seconds that it does something else first, as there was no room for its log.
    pub(crate) keeps_log: f32,
    /// The trunk that a squirrel is on, if it is.
    pub(crate) climb: Option<Climb>,
    /// Seconds until a squirrel goes up a tree again, though nothing scares it.
    pub(crate) until_errand: f32,
    /// The log that a beaver has in its mouth, or the cone that a squirrel has, on the way to its pile.
    pub carries: Option<Block>,
    /// Seconds until a wolf howls or growls, or a bird calls.
    pub(crate) until_voice: f32,
    /// What a songbird sings.
    pub(crate) singer: Singer,
    /// Whether it has been heard since it was scared.
    alarmed: bool,
    /// Where a dragon lives.
    pub(crate) lair: Option<Lair>,
    /// Where a dragon is off to hunt.
    pub(crate) hunts_at: Option<Flat>,
    /// The nest that a dragon is off to, to drive out who lives there, and for how many more seconds it keeps out of the way
    /// of others: see `dragons::territory`.
    #[serde(skip)]
    pub(crate) drives_out: Option<Lair>,
    #[serde(skip)]
    pub(crate) gives_way: f32,
    /// Whether it gave way to one that came to drive it out of its nest.
    #[serde(skip)]
    pub(crate) gives_up_nest: bool,
    /// What it has in its claws where no player sees it. Otherwise, that's `kill`.
    pub(crate) carcass: Option<Box<Animal>>,
    /// Whether it's melting.
    pub too_warm: bool,
    /// What a dragon killed and hasn't eaten yet.
    pub kill: Option<Kill>,
    /// What it attacks with now, and seconds until it does again.
    pub attack: Option<Attack>,
    pub(crate) until_attack: f32,
    pub(crate) footing: Footing,
    /// Whether it fights up close, rather than from the air.
    pub(crate) closes_in: bool,
    /// How a spider gets about.
    pub crawl: Crawl,
    /// How tall a frost walker stands, in blocks: less where it has to stoop. A skeleton does as it rises.
    pub stands: f32,
    /// Whether a skeleton just became a heap of bones, and is gone.
    #[serde(skip)]
    pub(crate) fell_apart: bool,
}

/// For how many seconds after a hit it can be seen.
pub(crate) const LOOKS_HIT: f32 = 5.0;

/// About how many seconds a hare that's well fed stands around between leaps for joy, grown and young, and how fast it goes up, in
/// blocks per second: over half a block high, so over no fence.
const JOY: (f32, f32) = (20.0, 8.0);
const JUMPS_FOR_JOY: f32 = 6.0;
/// At least how fast they jump out of water, in blocks per second: onto a bank a block over it.
const JUMPS_OUT: f32 = 9.35;
/// How much less high they count on getting than a jump takes them, in blocks.
const ROOM: f32 = 0.1;

/// How far to a side one strays that's going somewhere, in radians.
const STRAYS: f32 = 0.7;

/// How many numbers a client elsewhere is told of one. How exact those are, a part of 1, and of a second: a tick is a whole
/// number of the latter.
pub(crate) const ANIMAL: usize = 44;
const STEPS: f32 = 256.0;
const TIME_STEPS: f32 = 960.0;

/// What prey does. It goes on with it until that's over, or something matters more.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Doing {
    /// To its lodge, or to the pile there with a log.
    GoesToLodge,
    FellsTree,
    /// To a hoard.
    BringsCone,
    EatsFromHoard,
    RunsUpTree,
    /// To one that was made for it.
    GoesToBed,
    /// Also on its way to its burrow.
    Sleeps,
    LeavesBurrow,
    Flees,
    GoesToFeeder,
    /// Or looks for food on the rest of it first.
    LeavesLedge,
    /// Its mother.
    Follows,
    KeepsToHerd,
    /// What players stored.
    Raids,
    EatsFodder,
    /// What grows, crops too.
    Eats,
    /// Of where it's shut in.
    GetsOut,
    Strolls,
}

impl Doing {
    /// What one of a kind may do, from what matters the most. It can always do the last.
    fn all(kind: Kind, afraid: bool) -> impl Iterator<Item = Self> {
        use Doing::*;
        let own: &[Self] = match (kind, afraid) {
            (Kind::Beaver, false) => &[GoesToLodge, FellsTree],
            (Kind::Beaver, true) => &[GoesToLodge],
            (Kind::Squirrel, false) => &[BringsCone, EatsFromHoard, RunsUpTree],
            (Kind::Squirrel, true) => &[RunsUpTree],
            _ => &[],
        };
        let shared: &[Self] = if afraid {
            &[LeavesBurrow, Flees]
        } else {
            &[
                GoesToBed,
                Sleeps,
                LeavesBurrow,
                GoesToFeeder,
                LeavesLedge,
                Follows,
                KeepsToHerd,
                Raids,
                EatsFodder,
                Eats,
                GetsOut,
                Strolls,
            ]
        };
        own.iter().chain(shared).copied()
    }

    /// Whether one of a kind looks for what matters the most now, rather than go on with this. Each does so in another tick.
    fn chooses(self, (kind, habit): (Kind, f32), afraid: bool, ticks: u32) -> bool {
        !Self::all(kind, afraid).any(|doing| doing == self) || is_turn(habit, ticks, CHOOSES)
    }
}

/// Whether an animal decides what to do in this tick, rather than go on as it does. That's a lot of work, and nobody sees a
/// difference. All else that they do every so many ticks is in one of these.
fn decides(habit: f32, ticks: u32) -> bool {
    is_turn(habit, ticks, DECIDES)
}

/// What an animal goes on with until it decides again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum GoesOn {
    /// With the horizontal velocity it wants, whether it may jump, and `Animal::level`.
    Walks(Vec3, bool, Option<f32>),
    /// With the velocity it wants.
    Swims(Vec3),
    /// To a side of the trunk that it's on, and a height, this fast.
    Climbs(f32, f32, f32),
}

/// Whether it's the tick for something that an animal does every so many ticks. They don't all do it at once.
fn is_turn(habit: f32, ticks: u32, every: u32) -> bool {
    (ticks + (habit * CHOOSES as f32) as u32).is_multiple_of(every)
}

/// What a wolf does. It looks at what matters the most whenever it `decides`, but for when it sleeps.
enum WolfDoes {
    /// From a fire, or a frost walker.
    Flees(Point),
    Sleeps,
    Fights,
    Hunts(Quarry),
    /// From who hurt it, or is too close, if it doesn't fight them.
    BacksOff(Point),
    Roams,
    /// It's tame, and moves like this to who holds out meat, or to some that lies there or is in a crate.
    GetsFed(Vec3),
}

/// What a bear does.
enum BearDoes {
    /// From what scares it, or who hurt it badly.
    RunsAway(Point),
    Fights,
    /// Whom it has warned, for so many more seconds.
    Leaves(Point, f32),
    Hunts(Quarry),
    /// Who's too close.
    Warns(Creature),
    /// Like prey that fears nothing: see `Doing`.
    GoesAbout,
}

/// What's going on around an animal, for what it does.
#[derive(Clone, Copy)]
struct Scene<'a> {
    threats: &'a [Creature],
    /// The trees that beavers are felling.
    felling: &'a [IVec3],
    /// How it stood at a nest of bees until now.
    was_up: Option<Raid>,
}

/// What an animal goes to eat.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(crate) enum Meal {
    /// Wild or sown.
    #[serde(alias = "Crop")]
    Plant,
    /// The bark and twigs of one.
    Tree,
    /// The honey in a nest of bees or a beehive.
    Nest,
    /// On a tree or in a squirrel's hoard.
    Cones,
}

impl World {
    /// Where one gets at a nest or cones if it reaches so far up, with nothing solid in between: from beside it, and also from
    /// right below cones.
    pub(crate) fn below(&self, meal: Meal, p: IVec3, reach: i32) -> Vec<IVec3> {
        let is_open = |p: &IVec3| self.at(*p).is_some_and(|b| !b.is_solid());
        let down =
            |(side, first): (IVec3, i32)| (first..=reach).map(move |y| p + side - IVec3::Y * y).take_while(is_open);
        let right_below = (meal == Meal::Cones).then_some((IVec3::ZERO, 1));
        // Or from a step up.
        let up = FLAT_SIDES.map(|side| p + side + IVec3::Y);
        FLAT_SIDES.map(|side| (side, 0)).into_iter().chain(right_below).flat_map(down).chain(up).collect()
    }

    /// Whether one that stands in a cell gets at a nest or cones.
    pub(crate) fn gets_at(&self, meal: Meal, p: IVec3, from: IVec3, reach: i32) -> bool {
        self.below(meal, p, reach).into_iter().any(|cell| same(cell, from))
    }
}

impl Meal {
    /// How close to it an animal has to be to eat, in blocks.
    fn reach(self) -> f32 {
        match self {
            Meal::Plant => 0.8,
            Meal::Tree | Meal::Nest | Meal::Cones => 1.4,
        }
    }

    /// What it's on its way to then.
    fn aim(self) -> Aim {
        match self {
            Meal::Nest => Aim::Honey,
            Meal::Cones => Aim::Cones,
            Meal::Plant | Meal::Tree => Aim::Meal,
        }
    }

    /// Whether it doesn't look for more of it for a while if it got to none, though it looks for other food. There's often
    /// some that's too high up, and it takes long to find out that no way leads there.
    fn is_given_up(self) -> bool {
        self.aim() != Aim::Meal
    }
}

/// Whether an animal that went so many blocks since the last look goes on to its meal. It stands still to eat.
fn gets_on(eats: bool, went: f32) -> bool {
    eats || went >= GETS_ON
}

/// How many kinds of food an animal needn't look for again that looked for so many in vain until a tick. If that was a while
/// ago, it did something else since, and may be elsewhere.
fn looks_on((looked_for, at): (usize, u32), ticks: u32) -> usize {
    if ticks.saturating_sub(at) <= 2 * CHOOSES { looked_for } else { 0 }
}

/// A bear at a nest of bees.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Raid {
    nest: IVec3,
    /// Whether it's eating. Otherwise, it's getting down.
    eats: bool,
    /// For how many seconds it has been, or how many it's still getting down for.
    time: f32,
}

impl Raid {
    /// What becomes of it in a tick, given the nest that's eaten from, if any is.
    fn next(raid: Option<Self>, nest: Option<IVec3>) -> Option<Self> {
        let time = raid.map_or(0.0, |r| if r.eats && nest.is_some() { r.time } else { r.time.min(GETS_UP) });
        match nest {
            Some(nest) => Some(Self { nest, eats: true, time: time + TICK }),
            None => raid.map(|r| Self { eats: false, time: time - TICK, ..r }).filter(|r| r.time > 0.0),
        }
    }

    /// How far up it is, 0 to 1, `t` (0 to 1) of the way from the last tick to this one.
    fn up(&self, t: f32) -> f32 {
        let since = TICK * (1.0 - t);
        smoothstep(0.0, GETS_UP, if self.eats { self.time - since } else { self.time + since })
    }
}

impl Animal {
    /// A young one where its mother is.
    pub(crate) fn beside(mother: &Self, life: Life) -> Self {
        let mut young = Self { life, ..Self::at(mother.kind, mother.pos) };
        (young.den, young.crawl, young.heading) = (mother.den, mother.crawl.clone(), mother.heading);
        young.herd = mother.herd;
        young.home = mother.home.filter(|_| young.shares_den());
        young
    }

    /// Only what's seen of it, and no more exactly than that, for those to whom each byte takes a while. As a row, as in
    /// `Rows`.
    pub(crate) fn row(&self) -> [i32; ANIMAL] {
        let Self { kind, asleep, hibernating, in_nest, life, leap, home, carries, attack, .. } = *self;
        let fine = |v: f32| (v * STEPS).round() as i32;
        let time = |v: f32| (v * TIME_STEPS).round() as i32;
        let [p, before, v] = [self.pos.raw(), self.previous_pos.raw(), self.velocity].map(|v| v.to_array().map(fine));
        let home_at = home.unwrap_or_default().to_array();
        let is = [asleep, hibernating, in_nest, life.tame, leap.is_some(), home.is_some(), self.eaten];
        let grips = [Grip::Held, Grip::Eaten].map(|grip| self.has_in_grip(grip));
        let is = is
            .iter()
            .chain(&grips)
            .chain(&[self.bed.is_some(), self.too_warm, self.raids.is_some(), self.raids.is_some_and(|r| r.eats)])
            .chain(&[life.saddled])
            .enumerate()
            .map(|(i, is)| i32::from(*is) << i)
            .sum();
        // It's alive as long as there's any health left.
        let health = (self.health * STEPS).ceil() as i32;
        let since_hit = if self.since_hit < LOOKS_HIT { time(self.since_hit) } else { i32::MAX };
        let row = [
            [kind as i32, self.id as i32, is],
            [0, 1, 2].map(|i| p[i].wrapping_sub(before[i])),
            p,
            v,
            [fine(self.yaw), fine(self.walked), time(self.airborne)],
            [since_hit, time(self.dead_for), time(leap.unwrap_or(0.0))],
            [health, fine(self.food), fine(life.milk)],
            // They're only told how far it has grown.
            [fine(life.grew_for()), life.id as i32, life.mother as i32],
            home_at,
            // Nobody carries air.
            [
                carries.unwrap_or(Block::Air) as i32,
                attack.map_or(0, |a| a.strike as i32 + 1),
                attack.map_or(0, |a| time(a.time)),
            ],
            attack.map_or([0; 3], |a| a.way.to_array().map(fine)),
            self.crawl.up.to_array().map(fine),
        ];
        let raid = self.raids.map_or([0; 4], |r| [r.nest.x, r.nest.y, r.nest.z, time(r.time)]);
        let mut all = [0; ANIMAL];
        all[..36].copy_from_slice(row.as_flattened());
        (all[36], all[37]) = (fine(self.cut), fine(self.stands));
        all[38..42].copy_from_slice(&raid);
        all[42] = fine(life.shorn);
        all[43] = fine(life.hearts);
        all
    }

    /// None if there's no such animal.
    pub(crate) fn of_row(row: &[i32; ANIMAL]) -> Option<Self> {
        let fine = |v: i32| v as f32 / STEPS;
        let time = |v: i32| v as f32 / TIME_STEPS;
        let (row, &[cut, stands, nest_x, nest_y, nest_z, raids_for, shorn, hearts]) = row.split_first_chunk::<36>()?
        else {
            return None;
        };
        let (parts, []) = row.as_chunks::<3>() else { return None };
        let [[kind, its_id, is], by, p, v, [yaw, walked, airborne], rest @ ..] = parts else { return None };
        let [[since_hit, dead_for, leap], [health, food, milk], [age, id, mother], home, rest @ ..] = rest else {
            return None;
        };
        let [[carries, strike, attacks], way, up] = rest else { return None };
        let carries = *Block::ALL.get(usize::try_from(*carries).ok()?)?;
        let strike = usize::try_from(*strike).ok()?.checked_sub(1).map(|i| Strike::ALL.get(i).copied());
        let (attacks, way) = (time(*attacks), Vec3::from_array(way.map(fine)));
        let is = |i: i32| is >> i & 1 == 1;
        let before = [0, 1, 2].map(|i| p[i].wrapping_sub(by[i]));
        Some(Self {
            entity: Entity {
                id: *its_id as u32,
                pos: Vec3::from_array(p.map(fine)).into(),
                previous_pos: Vec3::from_array(before.map(fine)).into(),
                velocity: Vec3::from_array(v.map(fine)),
                yaw: fine(*yaw),
                on_ground: false,
                health: fine(*health),
            },
            walked: fine(*walked),
            airborne: time(*airborne),
            since_hit: if *since_hit == i32::MAX { f32::MAX } else { time(*since_hit) },
            dead_for: time(*dead_for),
            food: fine(*food),
            life: Life {
                age: fine(*age),
                stunted: 0.0,
                id: *id as u32,
                mother: *mother as u32,
                tame: is(3),
                // Players aren't told.
                owner: None,
                hearts: fine(hearts),
                milk: fine(*milk),
                shorn: fine(shorn),
                saddled: is(13),
                // Players can't see it.
                rested: 0.0,
            },
            asleep: is(0),
            hibernating: is(1),
            in_nest: is(2),
            leap: is(4).then(|| time(*leap)),
            home: is(5).then(|| IVec3::from_array(*home)),
            bed: is(9).then_some(IVec3::ZERO),
            too_warm: is(10),
            eaten: is(6),
            kill: [(7, Grip::Held), (8, Grip::Eaten)].into_iter().find(|g| is(g.0)).map(|g| Kill::seen(g.1)),
            cut: fine(cut),
            carries: (carries != Block::Air).then_some(carries),
            attack: match strike {
                Some(strike) => Some(Attack { strike: strike?, time: attacks, way }),
                None => None,
            },
            crawl: Crawl::held(Vec3::from_array(up.map(fine))),
            stands: fine(stands),
            raids: is(11).then(|| Raid {
                nest: IVec3::new(nest_x, nest_y, nest_z),
                eats: is(12),
                time: time(raids_for),
            }),
            ..Self::at(*Kind::ALL.get(usize::try_from(*kind).ok()?)?, Vec3::ZERO)
        })
    }

    /// For the rows of many, which are known by their kind and `id`.
    pub(crate) fn rows() -> Rows<ANIMAL> {
        Rows::new(2, Self::expected())
    }

    /// What each number of a row does if it goes on as before.
    pub(crate) fn expected() -> [Expect; ANIMAL] {
        let mut expect = [Expect::Same; ANIMAL];
        (0..3).for_each(|i| expect[6 + i] = Expect::By(3 + i));
        // It walks on, and time goes by.
        (13..18).for_each(|i| expect[i] = Expect::Step);
        expect[29] = Expect::Step;
        expect[41] = Expect::Step;
        expect
    }

    pub fn at(kind: Kind, pos: impl Into<Point>) -> Self {
        let pos = pos.into();
        let pos = pos + Vec3::Y * GAP;
        Self {
            kind,
            entity: Entity { health: kind.health(), ..Entity::at(pos) },
            since_hit: f32::MAX,
            food: FED,
            feels: COMFORTABLE,
            habit: pos.xz().luck(0x51EE),
            until_flight: UNTIL_FLIGHT * pos.xz().luck(0xB12D),
            until_nest: UNTIL_FLIGHT * pos.xz().luck(0x2E57),
            until_leap: fish::LEAPS.1 * pos.xz().luck(0x1EA9),
            flees_from: pos,
            stamina: STAMINA,
            until_errand: 60.0 * pos.xz().luck(0x5C1),
            // Birds don't all call at once.
            until_voice: if kind.flies() { UNTIL_CALL * pos.xz().luck(0xCA11) } else { 0.0 },
            stands: walker::TALL,
            ..Self::default()
        }
    }

    /// What it's cut up into when it's dead: its meat, its fat, its bones, its skin, its feathers and trophies. The young give
    /// little, but dragons give by their size at any age.
    pub fn gives(&self) -> [(Item, u32); 7] {
        let (kind, (skin, skins), (feather, feathers)) = (self.kind, self.kind.skin(), self.kind.feathers());
        let (fat, bones) = (kind.fat(self.food), kind.bones());
        let (fat, bones, skins, feathers) = if kind == Kind::IceDragon {
            let size = self.life.size(kind);
            (fat, dragons::yields(bones, size, 3), dragons::yields(skins, size, 2), feathers)
        } else if self.is_young() {
            (fat / 4, bones.div_ceil(4), skins / 4, feathers / 3)
        } else {
            (fat, bones, skins, feathers)
        };
        let antlers = (Item::Block(Block::Antlers), u32::from(kind == Kind::Moose && !self.is_young()));
        let teeth = if kind == Kind::IceDragon { dragons::yields(1, self.life.size(kind), 1) } else { 0 };
        let teeth = (Item::Block(Block::DragonTooth), teeth);
        let [meat, fat, bones] = [kind.meat(&self.life), (Item::Fat, fat), (Item::Bone, bones)];
        [meat, fat, bones, (skin, skins), (feather, feathers), antlers, teeth]
    }

    /// Whether predators hunt it. Those in burrows are safe.
    fn is_prey(&self) -> bool {
        self.kind.is_hunted() && !self.is_underground()
    }

    /// Whether it's in its lodge or burrow, where nobody gets at it.
    pub(crate) fn is_underground(&self) -> bool {
        self.asleep && self.home.is_some() || self.den.is_some()
    }

    /// Whether others look out for its kind, or go by where it is: only a few are.
    fn is_noted(&self) -> bool {
        let kind = self.kind;
        self.fights()
            || self.is_feared()
            || self.felling.is_some()
            || kind.is_raptor()
            || kind.swims()
            || matches!(kind, Kind::Goose | Kind::CaveSpider)
    }

    /// How low it gets, to get through somewhere. The size of a frost walker is that already.
    pub(crate) fn stooped(&self) -> f32 {
        match self.kind {
            Kind::Moose => self.size().1 * STOOPS,
            // It rises only as far as there's room.
            Kind::Skeleton => self.tall(),
            _ => self.size().1,
        }
    }

    /// How tall it stands now.
    fn tall(&self) -> f32 {
        match self.kind {
            Kind::FrostWalker => self.stands * self.formed(),
            // Its bones can be hit before it rises.
            Kind::Skeleton => self.stands.clamp(skeletons::LIES, skeletons::TALL),
            _ => self.size().1,
        }
    }

    /// What of it bumps into things: it stoops where it has to.
    pub(crate) fn body(&self) -> Body {
        let in_snow = InSnow::Swims(self.floats_deep());
        let (width, height) = (self.size().0, self.stooped() - DUCKS);
        Body { pos: self.pos, width, height, in_snow, fits_flaps: self.fits_flaps() }
    }

    /// The same, as tall as others see it.
    pub(crate) fn upright(&self) -> Body {
        Body { height: self.tall(), ..self.body() }
    }

    /// How far under the top of loose snow its feet are when it floats in it.
    pub(crate) fn floats_deep(&self) -> f32 {
        HEAD_OUT * self.size().1
    }

    /// How far off it notices things, of what it does while it's awake.
    pub(crate) fn hears(&self) -> f32 {
        match self.asleep {
            _ if self.den.is_some() => BURROW_HEARS,
            true if self.home.is_some() => BURROW_HEARS,
            true => ASLEEP_HEARS,
            false => 1.0,
        }
    }

    /// Which side it falls onto when it dies: 1 is its right, and -1 its left.
    pub fn falls_to(&self) -> f32 {
        if self.id.is_multiple_of(2) { 1.0 } else { -1.0 }
    }

    pub(crate) fn middle(&self) -> Point {
        self.pos + Vec3::Y * self.size().1 / 2.0
    }

    /// Move for a tick, with the horizontal velocity it wants.
    pub(crate) fn step(&mut self, world: &World, wanted: Vec3, may_jump: bool) {
        let wanted = if self.staggers() { Vec3::ZERO } else { wanted };
        self.hold_still();
        self.since_hit += TICK;
        self.regain_footing();
        self.goes_on = Some(GoesOn::Walks(wanted, may_jump, self.level));
        let stays = wanted == Vec3::ZERO && self.level.is_none();
        if stays && self.rest.goes_on(world, self) {
            (self.blocked, self.hops, self.airborne) = (false, false, 0.0);
            return;
        }
        let before = (self.pos, self.velocity, self.on_ground);
        self.move_by(world, wanted, may_jump);
        let is_still = stays && self.on_ground && (self.pos, self.velocity, self.on_ground) == before;
        self.rest = if is_still { Rest::of(world, self) } else { Rest::default() };
    }

    #[cfg(test)]
    pub(crate) fn rest(&self) -> &Rest {
        &self.rest
    }

    /// Whether it's so deep in water that it swims.
    pub(crate) fn is_deep_in(&self, world: &World) -> bool {
        world.is_in_water(self.pos + Vec3::Y * DEEP.min(SUBMERGED * self.size().1))
    }

    /// Whether a fence that it can't leap on land is in its way. It doesn't jump at those in water either: that lifts it, and
    /// it would get over.
    fn is_fenced_in(&self, world: &World, wanted: Vec3) -> bool {
        let half = Vec3::new(self.size().0 / 2.0, 0.0, self.size().0 / 2.0);
        let ahead = wanted.with_y(0.0).normalize_or_zero() * LOOKS_FOR_FENCES;
        let lo = (self.pos + (ahead.min(Vec3::ZERO) - half)).floor().as_ivec3();
        let hi = (self.pos + (half + ahead.max(Vec3::ZERO))).floor().as_ivec3() + IVec3::Y;
        let is_fence = |p: IVec3| world.at(p).is_some_and(|b| b.is_fence() && self.leaps() < b.standing_height());
        crate::body::cells_between(lo, hi).any(is_fence)
    }

    /// Whether it went into the water in this tick, so that it's heard.
    fn goes_in(&mut self, world: &World) -> bool {
        // One that has done nothing is still where it was, so if it was ashore, it still is.
        if self.skipped > 0 && !self.is_dead() {
            self.ashore += if self.ashore > 0.0 { TICK } else { 0.0 };
            return false;
        }
        // Fish live there, and beavers swim out of their lodge underwater. Where it isn't loaded, nobody knows.
        if self.kind.swims() || self.den.is_some() || world.at(self.pos.floor().as_ivec3()).is_none() {
            self.ashore = 0.0;
            return false;
        }
        let (wet, deep) = (world.is_in_water(self.pos), self.is_deep_in(world));
        plops(&mut self.ashore, wet, deep)
    }

    fn move_by(&mut self, world: &World, wanted: Vec3, may_jump: bool) {
        let cell = (self.pos + Vec3::Y * 0.3).floor().as_ivec3();
        // Where it isn't loaded yet, it waits.
        if world.at(cell).is_none() {
            return;
        }
        let around = self.look_around(world, wanted);
        let level = self.level.take();
        let deep = if around.has_loose_snow { self.body().deep_in_snow(&world.chunks) } else { 0.0 };
        let under = (deep - self.floats_deep()).max(0.0);
        let is_held = around.has_web && self.kind != Kind::CaveSpider && world.is_webbed(&self.body());
        let (wanted, may_jump) = if is_held { (wanted * spiders::HELD, false) } else { (wanted, may_jump) };
        let swimming = around.has_water && self.is_deep_in(world);
        let near_feet = if around.has_loose_snow { &[0.0, -0.1][..] } else { &[] };
        let layers = near_feet
            .iter()
            .find_map(|&up| world.snow_at((self.pos + Vec3::Y * up).floor().as_ivec3()).filter(|s| !s.1))
            .map_or(0.0, |s| f32::from(s.0));
        let floats = swimming && matches!(self.kind, Kind::Beaver | Kind::Goose) && !self.is_dead();
        let slow = if floats {
            1.0
        } else if swimming {
            SWIMS
        } else {
            slowed(1.0 - self.kind.slowed() * layers, under / self.size().1)
        };
        let slow = slow * self.pull.map_or(1.0, |pull| load::hauling_speed(self.strength(), pull));
        let blend = 1.0 - (-TICK * if self.on_ground || under > 0.0 { 12.0 } else { 6.0 }).exp();
        let current = if around.has_water { world.current(self.pos + Vec3::Y * AT_FEET) } else { Vec3::ZERO };
        let change = (wanted * slow + current - self.velocity) * blend;
        self.velocity += change.with_y(0.0);
        let plunges = plunges(self.velocity.y) && !swimming;
        if self.blocked && may_jump && (self.on_ground || swimming) && !(swimming && self.is_fenced_in(world, wanted)) {
            self.velocity.y = if swimming { self.jump_out_speed() } else { self.jump_speed() };
        } else if floats {
            self.velocity.y = self.float(world, cell);
        } else if swimming {
            self.velocity.y += (1.5 - self.velocity.y) * eases(8.0);
        } else {
            let fastest = if self.kind.flies() && !self.is_dead() { 3.0 } else { 50.0 };
            // It still jumps out.
            if deep > 0.0 && !plunges && self.velocity.y <= WADES {
                // To where it floats in loose snow, or lower if it means to, or until it stands.
                let up = deep - self.floats_deep();
                let up = level.map_or(up, |level| up.min(level + GAP - self.pos.y));
                self.velocity.y = (up / TICK).clamp(-WADES, WADES);
            } else if !plunges || deep <= 0.0 {
                self.fall(TICK, fastest);
            }
        }

        let moving = self.velocity * TICK;
        // Snow holds it as well as the ground does.
        self.on_ground = deep > 0.0 && !plunges && moving.y.abs() <= WADES * TICK;
        self.blocked = false;
        self.hops = false;
        for axis in [1, 0, 2] {
            let mut free = around.free_distance(&world.chunks, &self.body(), axis, moving[axis]);
            if axis != 1 && free != moving[axis] && (self.on_ground || swimming) {
                let body = self.body();
                let from = |pos, axis, distance| Body { pos, ..body }.free_distance(&world.chunks, axis, distance);
                free = step_up(&mut self.pos, (axis, moving[axis]), free, STEP, from);
            }
            self.pos.go(axis, free);
            if axis == 1 && plunges {
                self.velocity.y = broken_fall(self.velocity.y, self.body().deep_in_snow(&world.chunks) - deep, false);
            }
            if free != moving[axis] {
                if axis == 1 && moving.y < 0.0 {
                    self.on_ground = true;
                    // Those with wings come down as softly as they like.
                    let has_wings = !self.is_dead() && (self.kind.flies() || self.kind == Kind::IceDragon);
                    self.fell = if has_wings { 0.0 } else { height_for(self.velocity.y) };
                }
                // Not for brushing along something.
                self.blocked |= axis != 1 && wanted[axis].abs() > 0.4 * wanted.length();
                self.velocity[axis] = 0.0;
            }
        }
        self.around.put(around);
        self.airborne = if self.on_ground || swimming { 0.0 } else { self.airborne + TICK };
        let moved = self.moved().with_y(0.0);
        self.walked += moved.length();
        if wanted.length() > 0.1 {
            self.turn_to(wanted);
        }
    }

    /// What's around it as it moves for a tick, once it got out of what it was stuck in.
    fn look_around(&mut self, world: &World, wanted: Vec3) -> Surroundings {
        // Mostly it goes no faster than it did or wants to. If it does, that's looked up again.
        let (goes, falls) = (self.velocity * TICK, Vec3::NEG_Y * GRAVITY * TICK * TICK);
        let low = Vec3::ZERO.min(goes + falls).min(wanted * TICK);
        let high = (Vec3::Y * AT_FEET).max(goes).max(wanted * TICK);
        let body = self.body();
        let around = self.around.take(&world.chunks, &body, low, high);
        if around.touches(&self.body()) == Some(false) {
            return around;
        }
        self.climb_out(world);
        Surroundings::new(&world.chunks, &self.body(), low, high)
    }

    /// Whether its middle is in something without air that it can't get out of, as `Player::is_smothered`. Dens aren't made
    /// of blocks.
    pub(crate) fn is_smothered(&self, world: &World) -> bool {
        let is_in = |animal: &Self| world.has_no_air(animal.middle(), &animal.body());
        if self.is_underground() || self.in_nest || !is_in(self) {
            return false;
        }
        let mut out = self.clone();
        out.climb_out(world);
        is_in(&out)
    }

    /// Out of snow that fell on it, or anything else it ended up in.
    pub(crate) fn climb_out(&mut self, world: &World) {
        let start = self.pos.y;
        for i in 0..=24 {
            if i > 0 {
                self.pos.y = eighths_up(start, i);
            }
            if self.body().touched(&world.chunks).is_empty() {
                return;
            }
        }
        self.pos.y = start;
    }

    /// The same, and all the way out of the loose snow that it's in, at once, as when it takes off.
    pub(crate) fn get_on_top(&mut self, world: &World) {
        self.climb_out(world);
        while let up = self.body().deep_in_snow(&world.chunks)
            && up > GAP
        {
            let up = self.body().free_distance(&world.chunks, 1, up);
            if up <= 0.0 {
                break;
            }
            self.pos.y += up;
        }
    }

    pub(crate) fn turn_to(&mut self, direction: Vec3) {
        self.faces = Some(direction);
        self.yaw += heading::angle(heading::yaw(direction) - self.yaw) * eases(10.0);
    }

    /// How far up a bear is to eat from a nest of bees, 0 to 1, if it is, and where the middle of that is from its feet.
    /// `t` is as in `Raid::up`.
    pub fn reaches(&self, t: f32) -> Option<(f32, Vec3)> {
        let raid = self.raids.filter(|_| !self.is_dead())?;
        Some((raid.up(t), paths::center(raid.nest) + Vec3::Y * 0.5 - self.drawn_at(t)))
    }

    /// How far over where it stands it gets at bees' nests, in blocks. Cubs are too small for most.
    fn reaches_nests(&self) -> i32 {
        (REACHES_NESTS * self.life.size(self.kind)) as i32
    }

    /// How fast it strolls where it is, in blocks per second.
    pub(crate) fn strolls(&self, world: &World) -> f32 {
        if self.kind == Kind::Beaver && world.is_swimming(self.pos) { PADDLES } else { self.kind.strolls() }
    }

    /// The same when it's on its way to somewhere it knows, like its herd, its mother or its bed.
    pub(crate) fn heads_on(&self, world: &World) -> f32 {
        HEADS_ON * self.strolls(world)
    }

    /// Go about, now this way, now that, and rest in between.
    pub(crate) fn wander(&mut self, world: &World, ticks: u32, speed: f32, random: &mut Random) -> Vec3 {
        // In harness, it stands and waits.
        if self.pull.is_some() { Vec3::ZERO } else { self.wander_off(world, ticks, speed, random) }
    }

    /// The same, but also in harness.
    pub(crate) fn wander_off(&mut self, world: &World, ticks: u32, speed: f32, random: &mut Random) -> Vec3 {
        if self.kind == Kind::Beaver {
            return self.wander_by_water(world, ticks, speed, random);
        }
        if self.sets_off(ticks) {
            self.heading = self.way_on(1.5, random);
            self.stroll(world, ticks, random);
        }
        self.walk(world, speed)
    }

    /// Which way it goes next: about where it's bound, or else as before, but for so much.
    pub(crate) fn way_on(&self, turns: f32, random: &mut Random) -> f32 {
        match self.bound {
            Some(to) => {
                let way = to - self.pos.xz();
                heading::yaw(Vec3::new(way.x, 0.0, way.y)) + random.between(-STRAYS, STRAYS)
            }
            None => self.heading + random.between(-turns, turns),
        }
    }

    /// How likely it is to leap for joy within so many seconds, which are few. Hares do, wild and tame, if they're well fed.
    fn enjoys(&self, seconds: f32) -> f32 {
        if self.kind != Kind::Hare || self.food < self.kind.species().young.fat {
            return 0.0;
        }
        seconds / if self.is_young() { JOY.1 } else { JOY.0 }
    }

    /// Leap up on the spot, also from sleep, if it's a hare that's on something, and not in its burrow.
    pub(crate) fn jump_for_joy(&mut self, world: &World) {
        let over = (self.pos + Vec3::Y * 1.1).floor().as_ivec3();
        let has_room = (0..2).all(|y| world.at(over + IVec3::Y * y).is_some_and(|b| !b.is_solid()));
        if self.kind == Kind::Hare && self.on_ground && has_room && !self.is_dead() {
            (self.velocity.y, self.is_idle, self.asleep) = (JUMPS_FOR_JOY, false, false);
        }
    }

    /// Those that fight get two blocks up, but for beetles; others one, but not over a fence. Sheep climb where hardly
    /// anything else gets, but tame ones don't bother to, so a fence keeps them.
    pub(crate) fn jump_speed(&self) -> f32 {
        let climbs = self.kind == Kind::Sheep && !self.life.tame;
        if climbs || self.kind.fights() && self.kind != Kind::Beetle { 11.0 } else { 8.6 }
    }

    /// How high it gets with that, with some room, in blocks.
    pub(crate) fn leaps(&self) -> f32 {
        height_for(self.jump_speed()) - ROOM
    }

    fn jump_out_speed(&self) -> f32 {
        self.jump_speed().max(JUMPS_OUT)
    }

    /// How high it gets out of water with that, from where it swims.
    pub(crate) fn leaps_out(&self) -> f32 {
        height_for(self.jump_out_speed()) - ROOM
    }

    /// Whether it's in the air from a leap for joy, by how fast it must have left the ground, and doesn't only drop off something.
    pub fn leaps_for_joy(&self) -> bool {
        let left = self.velocity.y + GRAVITY * self.airborne;
        self.kind == Kind::Hare && self.airborne > 0.0 && (left - JUMPS_FOR_JOY).abs() < 1.0
    }

    /// Whether it goes on doing nothing in this tick.
    pub(crate) fn stays_idle(&self, ticks: u32) -> bool {
        self.is_idle && self.fear <= 0.0 && !is_turn(self.habit, ticks, LISTENS)
    }

    /// Whether it hasn't moved from there in this tick, or by so little that nobody sees it: it only ever slows down.
    pub(crate) fn is_still_since(&self, before: Point) -> bool {
        self.pos.distance(before) < 1e-3 && self.velocity.length() < STILL
    }

    /// Do nothing for a tick.
    pub(crate) fn idle(&mut self) {
        self.skipped += 1;
        self.hold_still();
        self.since_hit += TICK;
        self.regain_footing();
    }

    /// Seconds since the last tick in which it did something.
    pub(crate) fn since_it_did(&self) -> f32 {
        TICK * (self.skipped + self.went_on + 1) as f32
    }

    /// For how many ticks it went on since it last decided.
    pub(crate) fn went_on(&self) -> u32 {
        self.went_on
    }

    /// Seconds that what it decides now is for, as it went on by itself before that.
    pub(crate) fn since_it_decided(&self) -> f32 {
        TICK * (self.went_on + 1) as f32
    }

    /// How it goes on in this tick, unless it has to decide. Only those that walk do, and not while they do something that's
    /// timed to the tick, or rest, which is cheaper still.
    fn goes_on(&self, ticks: u32) -> Option<GoesOn> {
        let walks =
            matches!(self.kind, Kind::Hare | Kind::Rat | Kind::Chipmunk | Kind::Wolf | Kind::Bear | Kind::Moose);
        let walks = walks || self.kind.walks_in_herds();
        // To fly along a way that's planned takes no deciding.
        let sits = self.kind.flies() && self.kind != Kind::Bat && self.flight.is_none() && self.airborne == 0.0;
        // Wild geese do what their flock plans for that very tick.
        let sits = sits && (self.kind != Kind::Goose || self.life.tame);
        // It holds on to trees that it falls past.
        let climbs = self.kind == Kind::Squirrel && (self.climb.is_some() || self.on_ground);
        let swims = self.kind.swims() && self.leap.is_none() || self.kind == Kind::Beaver;
        let moves = walks || sits || climbs || swims;
        let is_timed = self.raids.is_some() || self.warned.is_some() || self.bites.is_some();
        self.goes_on.filter(|_| moves && !is_timed && !self.is_idle && !self.is_dead() && !decides(self.habit, ticks))
    }

    /// How it moves so that it isn't right in others of its pack. It may have been somewhere else itself when they were
    /// looked at.
    pub(crate) fn keeps_apart(&self, pack: &[(u32, Point)]) -> Vec3 {
        let others = pack.iter().filter(|(id, _)| *id != self.id);
        let apart = others.map(|(_, at)| (self.pos - *at).with_y(0.0)).filter(|apart| apart.length() < 0.9);
        apart.map(|apart| apart.normalize_or_zero() * 2.0).sum()
    }

    /// Go on for a tick.
    fn go_on(&mut self, world: &World, on: GoesOn, ticks: u32) {
        self.went_on += 1;
        // It's still at what it did, if it was.
        if ticks.saturating_sub(self.did_at) <= 1 {
            self.did_at = ticks;
        }
        match on {
            GoesOn::Walks(wanted, may_jump, level) => {
                self.level = level;
                if let Some(faces) = self.faces.filter(|_| wanted.length() <= 0.1) {
                    self.turn_to(faces);
                }
                self.step(world, wanted, may_jump);
            }
            GoesOn::Swims(wanted) => {
                self.swim(world, wanted);
            }
            GoesOn::Climbs(side, up, speed) => self.climb_on(world, side, up, speed),
        }
    }

    /// Have this many more seconds of breath, or fewer.
    pub(crate) fn breathe(&mut self, by: f32) {
        self.stamina = (self.stamina + by).clamp(0.0, STAMINA);
    }

    /// It's done with its meal, and looks for the next from this tick on.
    pub(crate) fn finish_meal(&mut self, next: u32) {
        self.meal = None;
        self.looked[Aim::Meal as usize] = next;
    }

    /// Give up on whatever it was doing by itself, as someone else says where it goes.
    pub(crate) fn be_led(&mut self) {
        (self.doing, self.raids, self.route, self.level) = (None, None, None, None);
        (self.asleep, self.is_idle, self.skipped, self.went_on, self.fear) = (false, false, 0, 0, 0.0);
    }

    /// Whether it has something to do where it is for which it needn't move, and nothing goes on with it otherwise.
    fn may_idle(&self) -> bool {
        let stays = match self.doing {
            // Before that, it may be digging.
            Some(Doing::Sleeps) => self.asleep,
            doing => matches!(doing, Some(Doing::Eats | Doing::Strolls)),
        };
        stays
            && self.on_ground
            && self.fear <= 0.0
            && self.raids.is_none()
            && self.pull.is_none()
            && self.climb.is_none()
    }

    /// Whether it's on its way somewhere, and still has time for that, of so many ticks. Ticks start over when a world is
    /// loaded.
    pub(crate) fn is_on_time(&self, aim: Aim, ticks: u32, of: u32) -> bool {
        let on_time = ticks + 1..=ticks + of;
        self.is_under_way(aim) && self.route.as_ref().is_some_and(|r| on_time.contains(&r.until))
    }

    /// Whether it has been where it went for long enough, or where it gave up on getting there.
    pub(crate) fn sets_off(&mut self, ticks: u32) -> bool {
        if self.is_under_way(Aim::Anywhere) {
            if self.is_on_time(Aim::Anywhere, ticks, STROLL_TICKS) {
                return false;
            }
            self.route = None;
        }
        self.until_turn -= self.since_it_did();
        self.until_turn <= 0.0
    }

    /// For how many ticks it doesn't look again for food that it didn't get to. Not all look again at once.
    fn gives_up_for(&self) -> u32 {
        ((1.0 + self.habit) * FINDS_NOTHING) as u32
    }

    /// Whether it's on its way somewhere since it got up, or was until just now, when it has to look again.
    fn knows_way(&self, ticks: u32) -> bool {
        let goes = |r: &Route| {
            matches!(r.aim, Aim::Anywhere | Aim::Meal | Aim::Honey | Aim::Cones | Aim::Mother | Aim::Out | Aim::Ledge)
                && r.next().is_some()
        };
        let is_new = |r: &Route| ticks < r.until.saturating_add(LOOKS_QUICKLY);
        self.route.as_ref().is_some_and(|r| goes(r) && is_new(r))
    }

    /// Set off about the way it's heading.
    pub(crate) fn stroll(&mut self, world: &World, ticks: u32, random: &mut Random) {
        let far = random.between(STROLLS.0, STROLLS.1);
        let (from, ahead) = (self.pos, heading::ahead(self.heading));
        // Of water, those that don't mind it have seen to that.
        let dreads = !matches!(self.kind, Kind::Beaver | Kind::Goose);
        let stays_in = self.kind.lives_in_caves() && self.bound.is_none();
        self.amble(world, from + ahead * far, ticks + STROLL_TICKS, |p| {
            !(dreads && world.has_water(p) || stays_in && world.sees_sky(p))
        });
        if let Some(end) = self.route.as_ref().and_then(|r| r.end()) {
            let to = paths::center(end) - self.pos;
            self.heading = heading::yaw(to);
        }
        let swims = matches!(self.kind, Kind::Beaver | Kind::Goose);
        self.until_turn = match self.bound.is_some() || self.finds_nothing || self.fights() || swims {
            true if random.next() < 0.5 => 0.0,
            true => random.between(HALTS.0, HALTS.1),
            false => random.between(RESTS.0, RESTS.1),
        };
    }

    /// It was bitten before its turn in a tick, and was only this scared `before`. It still bites back in
    /// that turn, or whichever comes first of two would win.
    pub(crate) fn put_off_scare(&mut self, before: f32, ticks: u32) {
        if self.fear > before {
            let scared = self.scare.map_or(self.fear, |(_, scared)| scared.max(self.fear));
            (self.fear, self.scare) = (before, Some((ticks, scared)));
        }
    }

    fn get_scared(&mut self, ticks: u32) {
        if let Some((_, scared)) = self.scare.take_if(|(tick, _)| *tick != ticks) {
            self.fear = self.fear.max(scared);
        }
    }

    /// It was hurt from here: it fights who did it, if someone did, or runs. A tame one never
    /// bites a player.
    pub(crate) fn blame(&mut self, who: Option<Who>, at: Point) {
        self.since_hit = 0.0;
        self.warned_of = None;
        self.flees_from = at;
        if matches!(who, Some(Who::Player(_))) {
            self.life.hearts = 0.0;
        }
        if let Some(who) = who.filter(|_| self.fights()) {
            let spares = self.life.tame && matches!(who, Who::Player(_));
            self.anger_at(who, at, if spares { HURT_RUNS } else { HURT_ANGRY });
        }
        self.fear = match self.kind {
            _ if self.is_young() => HURT_RUNS,
            // It doesn't bite again any sooner for it.
            Kind::Wolf => self.fear.max(0.4),
            Kind::Bear | Kind::IceDragon | Kind::CaveSpider | Kind::Beetle | Kind::Skeleton => self.fear,
            _ => HURT_RUNS,
        };
    }

    /// Run from a point, to the best place around. See `run_from` for those that don't look for one.
    fn flee(&mut self, world: &World, from: Point, speed: f32, random: &mut Random) -> Vec3 {
        if self.kind == Kind::Beaver {
            return self.flee_to_water(world, self.pos - from, speed, random);
        }
        self.until_turn -= self.since_it_decided();
        let way = self.next_to(Aim::Away).zip(self.route.as_ref().and_then(|r| r.end()));
        let leads_off = way.map(|(next, end)| leads_off(from, self.pos, paths::center(next), paths::center(end)));
        if leads_off.is_none_or(|leads_off| !flees_on(leads_off, FLEEING_TURNS - self.until_turn)) {
            let gait = self.gait().fleeing(from, self.pos);
            let score = |p: IVec3, way: f32| paths::center(p).xz().distance(from.xz()) - 0.3 * way;
            self.pick(world, &gait, Aim::Away, u32::MAX, score);
            // In the air, it can't look, and does so once it lands.
            if !self.is_in_the_air() {
                self.until_turn = FLEEING_TURNS;
            }
        }
        self.walk(world, speed)
    }
}

/// Those that lists of prey are made for, in this order.
const HUNTERS: [Kind; 7] =
    [Kind::Wolf, Kind::Bear, Kind::Owl, Kind::Eagle, Kind::Pike, Kind::IceDragon, Kind::Salamander];

/// What the animals have to know of each other, and of what they all look out for. Going over all of them takes long, so
/// it's only looked at again once any of them could have decided since, or if there are others now: see `Sim::looks_again`.
#[derive(Default)]
pub(crate) struct Others {
    /// How all animals were, in their order.
    were: Vec<Known>,
    /// Where each wolf is, by its `id`.
    wolves: Vec<(u32, Point)>,
    /// Wolves, and bears and the like that are up.
    fighters: Vec<Creature>,
    /// Raptors that are up, and not young: those that sit, and those that fly.
    sitting: Vec<Creature>,
    flying: Vec<Creature>,
    /// What jays scream at.
    hunters: Vec<Creature>,
    fish: Vec<Creature>,
    fishers: Vec<Creature>,
    /// Where cave spiders are.
    spiders: PlaceSet<IVec3>,
    /// The trees that beavers are at.
    felling: Vec<IVec3>,
    dragons: Vec<Rival>,
    /// What draws frost walkers, and what wolves and bears fear.
    warm: Vec<Source>,
    fires: Vec<Point>,
    /// What each of the `HUNTERS` could go after.
    prey: [Vec<Creature>; HUNTERS.len()],
    /// Where they and their homes are, by who they are.
    mothers: HashMap<u32, (Point, Option<IVec3>)>,
    /// How much food fits in all the young of each mother that hunts, by who she is.
    young_room: HashMap<u32, f32>,
    /// Where the cubs of bears are, and who their mothers are.
    cubs: Vec<(u32, Point)>,
    for_spiders: Vec<Creature>,
    for_beetles: Vec<Creature>,
    /// What skeletons go for, if there are any.
    living: Vec<Creature>,
    /// Where skeletons are, by their tags.
    undead: Vec<(u32, Point)>,
}

/// Who an animal is, whether it's dead, and whether it's one to fear that sleeps. If any of that changes, others have to know
/// at once: whoever is bitten by a bear that just woke up is angry at it.
#[derive(PartialEq)]
struct Known(u32, bool, bool);

impl Known {
    fn of(animal: &Animal) -> Self {
        Self(animal.id, animal.is_dead(), animal.asleep && animal.is_feared())
    }
}

impl Others {
    /// One that `is_noted`.
    fn note(&mut self, animal: &Animal) {
        let (kind, it) = (animal.kind, Creature::animal(animal));
        if kind == Kind::Wolf && animal.fights() {
            self.wolves.push((animal.id, animal.pos));
        }
        if kind == Kind::Skeleton {
            self.undead.push((animal.id, animal.pos));
        }
        if animal.is_feared() && (kind == Kind::Wolf || !animal.asleep) {
            self.fighters.push(it);
        }
        if animal.is_feared() && !animal.asleep {
            self.hunters.push(it);
        }
        if kind.is_raptor() && !animal.asleep && !animal.is_young() {
            if animal.airborne > 0.0 { &mut self.flying } else { &mut self.sitting }.push(it);
        }
        if kind.swims() {
            self.fish.push(it);
        }
        if fish::hunts_fish(animal) {
            self.fishers.push(it);
        }
        if kind == Kind::CaveSpider {
            self.spiders.insert(animal.middle().floor().as_ivec3());
        }
        if kind == Kind::IceDragon {
            self.dragons.push(Rival::of(animal));
        }
        self.felling.extend(animal.felling);
    }

    /// Whether these are still the same animals, in the same order, and none has died, or is one to fear that woke up.
    fn are(&self, all: &[Animal]) -> bool {
        self.were.len() == all.len() && self.were.iter().zip(all).all(|(was, a)| *was == Known::of(a))
    }
}

/// Who bit someone.
#[derive(Clone, PartialEq)]
pub(crate) struct Biter {
    pub kind: Kind,
    pub life: Life,
    pub who: Who,
    pub at: Point,
    /// Whether it's in a fight, and doesn't hunt. Skeletons never hunt to eat.
    pub fights: bool,
}

impl Biter {
    /// What it sounds like when it hurts someone.
    pub fn sound(&self) -> Sound {
        if matches!(self.kind, Kind::Moose | Kind::Skeleton) { Sound::Strike } else { Sound::Bite }
    }

    pub fn of(animal: &Animal) -> Self {
        Self {
            kind: animal.kind,
            life: animal.life,
            who: Who::Animal(animal.id),
            at: animal.pos,
            fights: animal.foe.is_some() || animal.kind == Kind::Skeleton,
        }
    }
}

/// How much of something with so many kcal these are, 0 to 1.
fn part_of(kcal: f32, whole: f32) -> f32 {
    if whole > 0.0 { (kcal / whole).min(1.0) } else { 0.0 }
}

pub struct Animals {
    /// Whether there are others than these, and they live as populations.
    pub spawning: bool,
    pub ecology: Ecology,
    pub burrows: Burrows,
    /// Geese that fly high up.
    pub flocks: Vec<Flock>,
    /// Those that are down, the last `id` that one was given, and what each goose has to know of its own, by its `id`.
    pub(crate) rafts: Vec<Raft>,
    pub(crate) raft_ids: u32,
    pub(crate) plans: HashMap<u32, Plan>,
    others: Others,
    pub(crate) random: Random,
    /// For sounds, so that they change nothing else.
    pub(crate) voices: Random,
    /// Where each herd that's here goes, by its tag.
    pub(crate) herds: HashMap<u32, Gathering>,
    /// And how it gets on.
    pub(crate) headways: HashMap<u32, Headway>,
    /// The herds that settled as they were stuck, and the tick when they did.
    pub(crate) settled: HashMap<u32, u32>,
    /// The screams of jays, and what herds were warned of, in this tick.
    pub(crate) alarms: Vec<Alarm>,
    /// What songbirds sing right now, and what they just warned of.
    pub(crate) sung: Vec<Sung>,
    pub(crate) warnings: Vec<Warning>,
    /// How many cells were looked at for ways in this tick.
    pub(crate) looks: Cell<usize>,
    /// What animals are digging through, and how far they are, 0 to 1.
    pub(crate) dug: Places<IVec3, (Block, f32)>,
}

impl Animals {
    pub(crate) fn new(land: Arc<Land>) -> Self {
        Self {
            spawning: true,
            ecology: Ecology::on(land),
            burrows: Burrows::default(),
            flocks: Vec::new(),
            rafts: Vec::new(),
            raft_ids: 0,
            plans: HashMap::default(),
            others: Others::default(),
            random: Random(0),
            voices: Random(0),
            herds: HashMap::default(),
            headways: HashMap::default(),
            settled: HashMap::default(),
            alarms: Vec::new(),
            sung: Vec::new(),
            warnings: Vec::new(),
            looks: Cell::default(),
            dug: Places::default(),
        }
    }

    /// Take a goose that was between two points so many ticks ago out of its flock, to be hit like any other.
    pub(crate) fn single_out(&mut self, world: &World, from: Point, to: Point, ago: u32) -> Option<Animal> {
        let (direction, far) = ((to - from).normalize_or_zero(), from.distance(to));
        let hit = |g: &Animal| g.hit(world, from + flown_since(g.velocity, ago), direction);
        let is_hit = |g: &Animal| hit(g).is_some_and(|d| d <= far);
        for flock in &mut self.flocks {
            if let Some(i) = flock.geese.iter().position(is_hit) {
                return Some(flock.geese.remove(i));
            }
        }
        None
    }
}

/// What a hunter has of an animal that it just hurt.
pub(crate) enum Catch {
    Nothing,
    /// It ate it, there.
    Eaten(Mouthful, Point),
    /// It brings it home.
    Brought(Kill),
}

/// An animal that another one just hurt is eaten, if that killed it, and it's what the other one hunts.
pub(crate) fn catch(prey: &mut Animal, hunter: Kind) -> Catch {
    // What it's hunting itself doesn't scare it until it's badly hurt.
    let is_kick = hunter == Kind::Moose;
    if !is_kick && hunter.is_hunted_by(prey.kind) && prey.health > prey.kind.health() / 2.0 {
        prey.fear = 0.0;
    }
    // It only eats what it hunts, and leaves who just fought it.
    if !prey.is_dead() || !prey.kind.is_hunted_by(hunter) {
        return Catch::Nothing;
    }
    // Dragons eat at home.
    if hunter == Kind::IceDragon { Catch::Brought(Kill::of(prey)) } else { Catch::Eaten(eat_prey(prey), prey.middle()) }
}

/// Give what was caught to whoever it's for, of all animals.
pub(crate) fn feed<'a>(mut all: impl Iterator<Item = &'a mut Animal>, by: &Biter, caught: Catch) {
    match caught {
        Catch::Nothing => {}
        Catch::Eaten(eaten, pos) => share_catch(all, (by.kind, &by.life), eaten, pos),
        Catch::Brought(kill) => {
            let dragon = all.find(|a| by.who == Who::Animal(a.id) && !a.is_dead());
            if let Some(dragon) = dragon.filter(|d| d.kill.is_none()) {
                dragon.kill = Some(kill);
            }
        }
    }
}

/// Feed a hunter, and those that it shares with, with what was eaten of what it caught somewhere.
pub(crate) fn share_catch<'a>(
    all: impl Iterator<Item = &'a mut Animal>,
    (hunter, life): (Kind, &Life),
    eaten: Mouthful,
    pos: Point,
) {
    let pack = |a: &&mut Animal| {
        let close = a.pos.distance(pos) < SHARES;
        // Others than packs take it to their young.
        let shares = hunter.shares(life, &a.life) && (close || !hunter.hunts_in_packs());
        a.kind == hunter && !a.is_dead() && shares
    };
    let mut pack: Vec<_> = all.filter(pack).collect();
    // Those who need it most first.
    pack.sort_by_rank(|a| a.food);
    feast(hunter, eaten, pack.into_iter());
}

/// Whether nothing solid is between two points.
pub(crate) fn is_clear(world: &World, from: Point, to: Point) -> bool {
    let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
    let mut cells = march(from, direction, distance);
    !cells.any(|s| world.at(s.pos).is_none_or(Block::is_solid)) && world.ice_between(from, to).is_none()
}

/// The same for whoever bites, as animals and whom they're after are in the loose snow that they float in.
pub(crate) fn bites_through(world: &World, from: Point, to: Point) -> bool {
    let (direction, distance) = ((to - from).normalize_or_zero(), from.distance(to));
    let is_solid = |p: IVec3| world.at(p).is_none_or(Block::is_solid) && !world.is_loose_snow(p);
    !march(from, direction, distance).any(|s| is_solid(s.pos)) && world.ice_between(from, to).is_none()
}

/// How much a hit hurts, and how far it reaches.
fn hit_with(weapon: Option<Item>) -> (f32, f32) {
    let (damage, reach) = match weapon.and_then(Item::tool) {
        Some(Tool::Spear) => (20.0, 4.0),
        Some(Tool::Axe) => (14.0, 3.0),
        // 36 of copper.
        Some(Tool::Sword) => (25.0, 3.0),
        Some(Tool::Knife) => (8.0, 3.0),
        _ => (5.0, 3.0),
    };
    (damage * weapon.map_or(1.0, Item::sharpness), reach)
}

/// How many hits with a weapon a grown animal that's well takes.
#[cfg(test)]
pub(crate) fn hits_to_kill(kind: Kind, weapon: Item) -> u32 {
    (kind.health() / hit_with(Some(weapon)).0).ceil() as u32
}

/// How much more it hurts with a knife in the other hand too.
fn second_hurts(knife: Item) -> f32 {
    3.0 * knife.sharpness()
}

/// Whom one attacks.
pub(crate) struct Quarry {
    /// Nobody, if it only knows where they were.
    who: Option<Who>,
    aim: Aim,
    at: Point,
    /// What it sees of them.
    seen_at: Point,
}

impl Quarry {
    /// Prey, whose middle is here.
    pub fn prey(id: u32, middle: Point) -> Self {
        Self { who: Some(Who::Animal(id)), aim: Aim::Prey, at: middle, seen_at: middle }
    }

    /// Someone that `hunter` noticed, or what they ride, if they're too high up on it to be bitten.
    fn noticed(hunter: &Animal, c: &Creature, aim: Aim) -> Self {
        let half = hunter.middle().y - hunter.pos.y;
        match c.mount.filter(|m| !hunter.kind.bites_up(c.pos.y - m.pos.y - half)) {
            Some(m) => Self { who: Some(Who::Animal(m.id)), aim, at: m.pos, seen_at: m.middle },
            None => Self { who: Some(c.who), aim, at: c.pos, seen_at: c.seen_at },
        }
    }
}

impl Animal {
    /// Whether it's out to hunt players now, like any other prey. It only is once it's quite hungry. Tame ones never are, and
    /// the young don't hunt.
    pub(crate) fn is_after_players(&self, time: f64) -> bool {
        let is_bear = self.kind == Kind::Bear;
        let gives_up = self.health < if is_bear { BEAR_GIVES_UP } else { WOLF_GIVES_UP };
        // Hungry wolves don't sleep.
        let rests = is_bear && (self.hibernating || self.is_tired(crate::climate::hour(time)));
        let may = self.kind.eats(Food::Player) && !self.life.tame && !self.is_young();
        may && !gives_up && !rests && self.food < HUNTS_FROM && self.would_hunt(time)
    }
}

impl Setting {
    /// Whether the wind keeps an animal from calling this time: the harder it blows, the likelier.
    pub(crate) fn is_hushed(&mut self, animal: &Animal) -> bool {
        let wind = self.weather().at(animal.pos).wind;
        self.animals.voices.next() < wind
    }
}

impl Sim {
    /// The bottoms of the fires and torches that wolves and bears fear.
    pub(crate) fn burning(&self) -> impl Iterator<Item = Point> {
        self.all_fires().filter(Fire::scares).map(|fire| fire.bottom)
    }
}

impl Turn<'_> {
    pub(crate) fn burning(&self) -> impl Iterator<Item = Point> {
        self.all_fires().filter(Fire::scares).map(|fire| fire.bottom)
    }
}

impl Setting {
    /// What a wolf or a bear runs from, however angry or hungry it is: a fire, or a frost walker.
    fn scared_by(&self, animal: &Animal, fire: Option<Point>, others: &[Creature]) -> Option<Point> {
        let is_near = |c: &Creature| c.pos.distance(animal.pos) < FEARS_WALKERS;
        let walker = animal.nearest(others, |c| c.kind == Some(Kind::FrostWalker) && is_near(c) && animal.notices(c));
        walker.map(|c| c.pos).or(fire.filter(|f| f.distance(animal.pos) < FEARS_FIRE))
    }
}

impl Sim {
    /// Whether to look at all animals again: once in as many ticks as each takes to decide, or if they aren't the same
    /// anymore. So whoever decides knows how it was at most `DECIDES` - 1 ticks ago, and nobody finds another one, or a dead
    /// one, where someone was.
    fn looks_again(&self) -> bool {
        self.ticks.is_multiple_of(DECIDES) || !self.animals.others.are(&self.entities.animals)
    }

    /// Everything that others have to know of the animals that live.
    fn look_around(&self) -> Others {
        let mut around = Others {
            were: self.entities.animals.iter().map(Known::of).collect(),
            warm: self.draws_walkers(),
            fires: self.burning().collect(),
            ..Others::default()
        };
        let has_undead = self.entities.living().any(|a| a.kind == Kind::Skeleton);
        // Those in the water aren't in reach.
        let swims = |a: &Animal| self.world.is_swimming(a.pos);
        for animal in self.entities.living() {
            let kind = animal.kind;
            if animal.is_noted() {
                around.note(animal);
            }
            if has_undead && animal.is_hunted_by_undead() {
                around.living.push(Creature::animal(animal));
            }
            if animal.life.id > 0 {
                around.mothers.insert(animal.life.id, (animal.pos, animal.home));
            }
            if animal.is_young() && animal.life.mother > 0 && kind.species().hunts.is_some() {
                *around.young_room.entry(animal.life.mother).or_default() += animal.room();
            }
            if kind == Kind::Bear && animal.is_young() && animal.life.mother > 0 {
                around.cubs.push((animal.life.mother, animal.pos));
            }
            if self.world.spiders_get(animal) {
                around.for_spiders.push(Creature::animal(animal));
            }
            if Kind::Beetle.is_hunted_by(kind) {
                around.for_beetles.push(Creature::animal(animal));
            }
            if !animal.is_prey() || kind.has_lodge() && swims(animal) {
                continue;
            }
            let at = animal.middle();
            for (hunter, prey) in HUNTERS.into_iter().zip(&mut around.prey) {
                let in_reach = || hunter.swims() || !kind.swims() || self.world.is_in_shallows(at);
                if kind.is_hunted_by(hunter) && in_reach() {
                    prey.push(Creature::animal(animal));
                }
            }
        }
        around
    }

    pub(crate) fn tick_animals(&mut self) {
        self.world.look_for_dark();
        self.world.look_for_footing();
        if self.animals.spawning {
            if !self.entities.are_aside() {
                self.tick_numbers();
            }
            self.tick_populations();
            self.raise_walkers();
        }
        self.tick_flocks();
        if self.is_due(Job::Burrows) {
            self.tick_burrows();
        }
        if self.is_due(Job::Nests) {
            self.tick_nests();
        }
        if self.is_due(Job::Lodges) {
            self.tick_lodges();
        }
        self.animals.looks.set(0);
        self.find_bed_for_young();
        self.claim_beds();
        let looks = self.looks_again();
        if looks {
            self.gather_herds();
            self.move_herds_on();
        }
        self.settle_animals();
        let mounted = |p: Someone| Creature { mount: self.mount_seen(p.id), ..Creature::player(p) };
        let players: Vec<_> = self.those_up().map(mounted).collect();
        if looks {
            self.wake_bones(&players);
        }
        let mut known = if looks { self.look_around() } else { std::mem::take(&mut self.animals.others) };
        let mut felling = std::mem::take(&mut known.felling);
        let Others { wolves, fighters, sitting, flying, hunters, fish, fishers, .. } = &known;
        let Others { spiders, dragons, warm, fires, living, undead, .. } = &known;
        let feared: Vec<_> = players.iter().chain(fighters).copied().collect();
        let hunters: Vec<_> = hunters.iter().chain(flying).copied().collect();
        let [game, for_bears, for_owls, for_eagles, for_pike, for_dragons, for_salamanders] = &known.prey;
        let fought_by_beetles: Vec<_> = players.iter().chain(&known.for_beetles).copied().collect();
        let feared_by_small: Vec<_> = feared.iter().chain(flying).copied().collect();
        let mut ridden: Vec<_> = self.everyone().filter_map(|p| p.player.rides).collect();
        ridden.extend(self.drive_teams(&ridden));
        self.forget_dug();
        self.tick_rafts(&feared);
        for i in 0..self.entities.animals.len() {
            let (animal, mut turn) = self.turn_of(i);
            animal.get_scared(turn.ticks);
            turn.endanger(animal);
            turn.chill_animal(animal);
            // They all get here once they're dead, before they're gone.
            if let Some(why) = Why::died(animal) {
                turn.note_death(animal, why);
                turn.shed_saddle(animal);
            }
            animal.kick_on();
            let walked = animal.walked;
            if animal.kind.swims() && !animal.is_dead() {
                turn.startle(animal);
            }
            if let Some(on) = animal.goes_on(turn.ticks) {
                animal.go_on(&turn.world, on, turn.ticks);
                turn.hear_paws(animal, walked);
                if animal.goes_in(&turn.world) {
                    turn.make_noise(Sound::Leap, animal.pos);
                }
                continue;
            }
            (animal.goes_on, animal.faces, animal.in_nest) = (None, None, false);
            let mother = known.mothers.get(&animal.life.mother);
            animal.mother_at = mother.map(|m| m.0);
            animal.mother_home = mother.and_then(|m| m.1);
            animal.young_room = known.young_room.get(&animal.life.id).copied().unwrap_or(0.0);
            if animal.is_dead() {
                animal.dead_for += TICK;
                turn.drop_log(animal);
                if !turn.hangs(animal) {
                    animal.bites = None;
                    // It slides to a stop.
                    animal.step(&turn.world, Vec3::ZERO, false);
                }
            } else if ridden.contains(&animal.life.id) {
                // It went on already: see `riding` and `teams`.
                if let Some(foe) = turn.to_kick(animal, &feared) {
                    turn.kick(animal, &foe);
                }
            } else if let Some(back) = turn.keeps_up(animal) {
                animal.be_led();
                animal.step(&turn.world, back, true);
                turn.hear_paws(animal, walked);
                if let Some(foe) = turn.to_kick(animal, &feared) {
                    turn.kick(animal, &foe);
                }
            } else if let Some(foe) = turn.to_kick(animal, &feared) {
                turn.tick_kicks(animal, &foe);
            } else if animal.kind == Kind::CaveSpider {
                let bitten = turn.tick_spider(animal, &players, &known.for_spiders, spiders);
                turn.bites(animal, bitten);
            } else if animal.kind == Kind::Beetle && !animal.fights() {
                let small = animal.kind.is_hunted_by(Kind::Eagle);
                turn.tick_shy(animal, if small { &feared_by_small } else { &feared });
            } else if animal.kind == Kind::Beetle {
                let bitten = turn.tick_beetle(animal, &fought_by_beetles);
                turn.bites(animal, bitten);
            } else if animal.kind == Kind::Salamander {
                let bitten = turn.tick_salamander(animal, &feared, for_salamanders);
                turn.bites(animal, bitten);
            } else if animal.kind == Kind::Bat {
                turn.tick_bat(animal, &feared);
            } else if animal.kind == Kind::FrostWalker {
                turn.tick_walker(animal, warm);
            } else if animal.kind == Kind::Skeleton {
                turn.tick_skeleton(animal, &players, living, undead);
                turn.hear_paws(animal, walked);
            } else if animal.fights() {
                if animal.kind == Kind::IceDragon {
                    turn.tick_dragon(animal, &feared, for_dragons, dragons);
                } else if animal.kind == Kind::Bear {
                    let is_hers = |c: &(u32, Point)| c.0 == animal.life.id && c.1.distance(animal.pos) < CUB_CLOSE;
                    let has_cub = known.cubs.iter().any(is_hers);
                    let raids = animal.raids;
                    let bitten = turn.tick_bear(animal, has_cub, fires, &feared, for_bears);
                    // It did something else than go about its day.
                    if animal.raids == raids {
                        animal.raids = Raid::next(raids, None);
                    }
                    turn.bites(animal, bitten);
                } else {
                    let bitten = turn.tick_wolf(animal, fires, &feared, wolves, game);
                    turn.bites(animal, bitten);
                }
                turn.hear_paws(animal, walked);
            } else if turn.stays_in_nest(animal) {
            } else if animal.is_chick() && animal.kind != Kind::Goose {
                animal.flight = None;
                turn.tick_prey(animal, &feared);
            } else if animal.kind == Kind::Goose {
                turn.tick_goose(animal, &feared);
            } else if animal.kind.is_raptor() {
                let prey = if animal.kind == Kind::Owl { for_owls } else { for_eagles };
                let bitten = turn.tick_raptor(animal, &feared, prey);
                turn.bites(animal, bitten);
            } else if animal.kind.flies() {
                if animal.kind == Kind::Jay {
                    turn.keep_watch(animal, &hunters, &players, sitting);
                } else if animal.kind.is_songbird() {
                    turn.watch_out(animal, &feared, flying, sitting);
                }
                turn.tick_bird(animal, &feared);
            } else if animal.kind.has_lodge() {
                let fells = animal.felling;
                turn.tick_beaver(animal, &feared, &felling);
                // So that no other picks the same tree before they're all looked at again.
                felling.extend(animal.felling.filter(|_| animal.felling != fells));
            } else if animal.kind == Kind::Squirrel {
                turn.tick_squirrel(animal, &feared_by_small);
            } else if animal.kind.swims() {
                let bitten = turn.tick_fish(animal, &players, fish, fishers, for_pike);
                turn.bites(animal, bitten);
            } else {
                let small = animal.kind.is_hunted_by(Kind::Eagle);
                turn.tick_prey(animal, if small { &feared_by_small } else { &feared });
            }
            animal.went_on = 0;
            if animal.goes_in(&turn.world) {
                turn.make_noise(Sound::Leap, animal.pos);
            }
        }
        let mut warned = HashSet::default();
        for alarm in std::mem::take(&mut self.animals.alarms) {
            self.entities.animals.iter_mut().for_each(|a| a.hear_alarm(&self.around.world, &alarm));
            // Many of a herd may notice the same at once.
            if alarm.herd.is_some_and(|tag| warned.insert(tag)) {
                self.leave_danger(&alarm);
            }
        }
        self.around.hear_songs(&mut self.entities.animals);
        self.around.noises.append(&mut self.around.fights);
        let (crowd, sees_dragons) = (self.entities.me.whereabouts(), self.sees_dragons());
        let all = &mut self.entities.animals;
        self.around.tend_kills(all);
        let is_gone = |a: &Animal| a.is_dead() && a.gone_in() <= 0.0;
        let crumbled: Vec<_> = all.extract_if(|a| a.kind == Kind::Skeleton && is_gone(a)).collect();
        all.retain(|a| !is_gone(a) && !a.fell_apart);
        crumbled.iter().for_each(|miner| self.leave(miner));
        let all = &mut self.entities.animals;
        if self.around.animals.spawning {
            let left = |a: &mut Animal| {
                a.kind == Kind::IceDragon && !a.is_dead() && crowd.distance(a.pos.xz()) >= sees_dragons
            };
            let left: Vec<_> = all.extract_if(left).collect();
            left.into_iter().for_each(|dragon| self.around.dragon_leaves(all, dragon));
        }
        known.felling = felling;
        self.animals.others = known;
    }
}

impl Setting {
    /// Those that fight are heard as they walk, from how far they had when the tick began.
    fn hear_paws(&mut self, animal: &Animal, walked: f32) {
        if animal.fights() {
            self.hear_steps_of(animal, walked);
        }
    }

    /// The same for an animal of any kind, such as one that's ridden.
    pub(crate) fn hear_steps_of(&mut self, animal: &Animal, walked: f32) {
        if (walked / WOLF_STRIDE).floor() != (animal.walked / WOLF_STRIDE).floor()
            && let Some(material) = Material::underfoot(&self.world, animal.pos)
        {
            self.make_noise(Sound::Paw(material), animal.pos);
        }
    }
}

impl Turn<'_> {
    /// An animal bites another one, if it did.
    fn bites(&mut self, animal: &mut Animal, bitten: Option<u32>) {
        if let Some(id) = bitten {
            let bite = Harm::bite(animal.kind.bite(), Vec3::ZERO);
            self.hurt(Actor::Animal(animal), Who::Animal(id), bite);
        }
    }

    pub(crate) fn tick_prey(&mut self, animal: &mut Animal, threats: &[Creature]) {
        self.tick_among(animal, threats, &[]);
    }

    /// The same, where beavers are `felling` these trees.
    pub(crate) fn tick_among(&mut self, animal: &mut Animal, threats: &[Creature], felling: &[IVec3]) {
        // What it did before it was up to something else, such as flying, is over.
        if self.ticks.saturating_sub(animal.did_at) > 1 {
            (animal.doing, animal.is_idle, animal.skipped) = (None, false, 0);
        }
        animal.did_at = self.ticks;
        if animal.stays_idle(self.ticks) {
            return animal.idle();
        }
        let was_up = animal.raids;
        animal.raids = Raid::next(was_up, None);
        let before = animal.pos;
        let faced = animal.yaw;
        let threat = animal.hears_any(threats);
        if let Some(threat) = threat {
            animal.fear = animal.fear.max(3.0);
            animal.flees_from = threat.pos;
        }
        if animal.kind.walks_in_herds() {
            if let Some(threat) = threat.filter(|_| !animal.alarmed) {
                self.animals.alarms.extend(animal.warns(threat.pos));
            }
            // Those that it warned run without a sound.
            let warned = animal.warned_of.is_some() && threat.is_none();
            self.alarm(animal, if animal.kind == Kind::Sheep { Sound::Bleat } else { Sound::Bark }, !warned);
        }
        animal.fear -= animal.since_it_decided();
        let afraid = animal.fear > 0.0;
        // It runs from what it notices itself.
        if threat.is_some() || !afraid {
            animal.warned_of = None;
        }
        let scene = Scene { threats, felling, was_up };
        let goes_on = animal.doing.filter(|&doing| !doing.chooses((animal.kind, animal.habit), afraid, self.ticks));
        let mut now = goes_on.and_then(|doing| Some((doing, self.does(animal, doing, scene)?)));
        for doing in Doing::all(animal.kind, afraid) {
            now = now.or_else(|| Some((doing, self.does(animal, doing, scene)?)));
        }
        animal.doing = now.map(|n| n.0);
        if !afraid {
            // Those in harness rest in `drive_teams`.
            if animal.pull.is_none() {
                animal.stamina = (animal.stamina + 0.3 * animal.since_it_did()).min(STAMINA);
            }
            let speaks = animal.kind.walks_in_herds() || animal.kind == Kind::Moose;
            if speaks && !matches!(animal.doing, Some(Doing::GoesToBed | Doing::Sleeps)) {
                let (sound, every) = match (animal.kind, season(self.time)) {
                    (Kind::Sheep, _) => (Sound::Bleat, BLEATS),
                    (_, Season::Autumn) => (Sound::Bellow, BELLOWS),
                    _ => (Sound::Grunt, GRUNTS),
                };
                self.speak_idly(animal, sound, every * TICK / animal.since_it_did());
            }
        }
        // Not if it just got hold of a trunk.
        let wanted = now.map_or(Vec3::ZERO, |n| n.1);
        if animal.climb.is_none() {
            animal.step(&self.world, wanted, animal.hops);
        }
        // Not on its way somewhere, or it would stray from that.
        let at_ease = matches!(animal.doing, Some(Doing::Strolls | Doing::GoesToFeeder)) && wanted == Vec3::ZERO;
        let enjoys = if at_ease { animal.enjoys(animal.since_it_did()) } else { 0.0 };
        if enjoys > 0.0 && self.animals.random.next() < enjoys {
            animal.jump_for_joy(&self.world);
        }
        animal.is_idle = animal.may_idle() && animal.is_still_since(before) && (animal.yaw - faced).abs() < 1e-3;
        if animal.is_idle {
            animal.velocity = Vec3::ZERO;
        }
        animal.skipped = 0;
    }

    /// Prey does something for a tick: how it moves, or nothing if that's over, or it can't.
    fn does(&mut self, animal: &mut Animal, doing: Doing, scene: Scene) -> Option<Vec3> {
        let Scene { threats, felling, was_up } = scene;
        animal.asleep &= matches!(doing, Doing::GoesToBed | Doing::Sleeps);
        let is_hungry = animal.food < appetite(animal.kind, &animal.life, self.time);
        match doing {
            Doing::GoesToLodge => self.go_home(animal),
            Doing::FellsTree => self.fell_for(animal, felling),
            Doing::BringsCone => self.bring_cone(animal),
            Doing::EatsFromHoard => self.eat_from_hoard(animal),
            Doing::RunsUpTree => self.run_up_tree(animal),
            Doing::GoesToBed => self.come_home(animal, threats),
            Doing::Sleeps => {
                let sleeps = animal.hibernating || animal.is_tired(self.hour());
                sleeps.then(|| self.turn_in(animal))
            }
            Doing::LeavesBurrow => {
                let afraid = animal.fear > 0.0;
                // Its way may go through its burrow, and it isn't to be sent back then.
                let knows_way = !afraid && animal.knows_way(self.ticks);
                let speed = if afraid { animal.speed() } else { 1.5 };
                if knows_way { None } else { self.turn_out(animal, speed) }
            }
            Doing::Flees => {
                animal.stamina = (animal.stamina - animal.since_it_decided()).max(0.0);
                let speed = flees_at(animal.kind, animal.speed(), animal.stamina);
                let from = animal.warned_of.unwrap_or(animal.flees_from);
                Some(match animal.kind {
                    // Whole herds run at once, and it would take too long if each looked for a way.
                    kind if kind.walks_in_herds() => animal.run_from(&self.world, from, speed),
                    _ => animal.flee(&self.around.world, from, speed, &mut self.around.animals.random),
                })
            }
            Doing::GoesToFeeder => self.follow_feeder(animal, threats),
            Doing::LeavesLedge => {
                let was_off = animal.route.as_ref().is_some_and(|r| r.aim == Aim::Ledge);
                let goes_on = self.leave_ledge(animal);
                if goes_on.is_some() || !was_off {
                    return goes_on;
                }
                // It's there, and looks for food before its mother or herd calls it back.
                animal.looked = [0; AIMS];
                self.does(animal, Doing::Eats, scene).or_else(|| self.leave_if_stuck(animal))
            }
            Doing::Follows => self.follow(animal),
            Doing::KeepsToHerd => self.keep_to_herd(animal),
            Doing::Raids if is_hungry && animal.kind.eats(Food::Stores) => {
                if self.goes_for_what_grows(animal, doing, |rat| self.nearest_store(rat)) {
                    None
                } else {
                    self.raid(animal)
                }
            }
            Doing::EatsFodder if animal.life.tame => {
                if self.goes_for_what_grows(animal, doing, |a| self.nearest_fodder(a)) {
                    None
                } else {
                    self.eat_fodder(animal)
                }
            }
            Doing::Raids | Doing::EatsFodder => None,
            Doing::Eats => {
                let full = match animal.kind {
                    // In winter, nothing that it eats is left, but for crops in heated rooms, which it leaves alone.
                    kind if kind.species().fasts && season(self.time) == Season::Winter => 0.0,
                    // It climbs for its food: see `squirrels`.
                    Kind::Squirrel => 0.0,
                    kind if !kind.forages() => 0.0,
                    // In harness, it doesn't go off to eat until it has to.
                    _ if animal.pull.is_some() => HUNGRY,
                    kind => appetite(kind, &animal.life, self.time),
                };
                // Then it has tried what's stored, too.
                let gave_up = self.gave_up_on_what_grows(animal);
                let meal = if animal.food < full { self.find_meal(animal) } else { None };
                // It may have found out just now that it's stuck.
                let Some(meal) = meal else {
                    return if gave_up { self.leave_if_stuck(animal) } else { self.leave_ledge(animal) };
                };
                // It stays where it is until it's down.
                let gets_down = was_up.is_some_and(|r| r.nest != meal.0);
                Some(if gets_down { Vec3::ZERO } else { self.go_and_eat(animal, meal, was_up) })
            }
            Doing::GetsOut if was_up.is_none() && animal.kind.eats(Food::Stores) => self.dig_out_of_pen(animal),
            Doing::GetsOut => None,
            Doing::Strolls if was_up.is_some() => Some(Vec3::ZERO),
            Doing::Strolls => Some(animal.wander(
                &self.around.world,
                self.ticks,
                animal.strolls(&self.world),
                &mut self.around.animals.random,
            )),
        }
    }
}

impl Setting {
    /// An animal that found nothing to eat finds out whether it's stuck on a ledge, and leaves that: how it moves.
    fn leave_if_stuck(&self, animal: &mut Animal) -> Option<Vec3> {
        if !self.has_to_wait(animal) && std::mem::take(&mut animal.may_be_stuck) {
            self.look_off_ledge(animal);
        }
        self.leave_ledge(animal)
    }

    /// An animal goes to its meal, and eats it once it's there: how it moves.
    fn go_and_eat(&mut self, animal: &mut Animal, (p, meal): (IVec3, Meal), was_up: Option<Raid>) -> Vec3 {
        if !self.gets_at(animal, (p, meal)) {
            return animal.walk(&self.world, animal.strolls(&self.world));
        }
        let chews = self.part_of_bite(animal.kind, (p, meal));
        let time = match meal {
            Meal::Tree => EATS_BARK,
            Meal::Nest => EATS_COMB,
            // Snow may have fallen since it was found.
            Meal::Plant | Meal::Cones => {
                chews * EATS_PLANT / animal.kind.species().finds_under(f32::from(self.world.snow_hiding(p)))
            }
        };
        animal.turn_to(toward(animal, p));
        // It gets up for what's over it.
        if meal == Meal::Nest || (meal == Meal::Cones && p.y as f32 > animal.pos.y + 1.0) {
            animal.raids = Raid::next(was_up, Some(p));
        }
        if self.animals.random.next() < animal.since_it_did() / time {
            let eaten = self.eat_meal(animal, (p, meal));
            animal.eats(eaten);
            // It takes the next comb right away, if there's one, and goes on with a tree until it's bare.
            let goes_on = match meal {
                Meal::Nest => true,
                Meal::Tree => animal.kind.wants_bark(animal.food),
                Meal::Plant | Meal::Cones => false,
            };
            if !goes_on || !self.has_meal_left(animal, (p, meal)) {
                animal.finish_meal(self.ticks + (chews * SWALLOWS as f32) as u32);
            }
        }
        Vec3::ZERO
    }

    /// How much of a whole bite a meal is, 0 to 1. A small plant is less than that for a big animal, which is done with it
    /// that much sooner.
    fn part_of_bite(&self, kind: Kind, (p, meal): (IVec3, Meal)) -> f32 {
        match meal {
            Meal::Plant | Meal::Cones => {
                part_of(eaten_at_once(self.world.at(p).unwrap_or_default()), kind.bite_of_plants())
            }
            Meal::Tree | Meal::Nest => 1.0,
        }
    }

    /// An animal takes a bite of its meal, if others weren't there first: at most the whole plant.
    fn eat_meal(&mut self, animal: &mut Animal, (p, meal): (IVec3, Meal)) -> Mouthful {
        if meal == Meal::Nest {
            self.make_noise(Sound::Eat, animal.middle());
            return self.eat_comb(p);
        }
        let kind = animal.kind;
        let bite = kind.bite_of_plants();
        if meal == Meal::Tree {
            let used_up = self.animals.random.next() < kind.uses_up() * part_of(bite, TREE);
            return self.world.eat_bark(p, used_up).up_to(bite);
        }
        let plant = self.world.plant_at(p);
        let used_up = self.animals.random.next()
            < kind.uses_up() * part_of(bite, eaten_at_once(self.world.at(p).unwrap_or_default()));
        let eaten = self.world.eat_plant(p, used_up).up_to(bite);
        if !kind.fattens_on(plant) {
            animal.grazed += eaten.kcal();
        }
        eaten
    }

    /// Whether an animal found just now that it gets to nothing that grows here.
    fn gave_up_on_what_grows(&self, animal: &Animal) -> bool {
        animal.finds_nothing && self.ticks < animal.looked[Aim::Meal as usize]
    }

    /// How far off the nearest is that grows here and that an animal eats, sown or wild, in a straight line.
    fn nearest_growing(&self, animal: &Animal) -> Option<f32> {
        let (kind, pos) = (animal.kind, animal.pos);
        let deepest = kind.species().digs * DIGS_GLADLY;
        let mut all = self.plants_near(pos, deepest, |plant| kind.wants_plant(plant, animal.grazed));
        if kind.wants_bark(animal.food) {
            all.extend(self.world.bark_near(pos, false));
        }
        all.into_iter().map(|p| pos.distance(paths::center(p))).min_by(f32::total_cmp)
    }

    /// Whether an animal goes for something that grows rather than for what players stored: for whichever is nearer in a
    /// straight line. It goes on with what it chose until it ate, and if it gets to nothing that grows, it tries what's stored.
    fn goes_for_what_grows(&self, animal: &Animal, stored: Doing, nearest: impl Fn(&Animal) -> Option<f32>) -> bool {
        if animal.doing == Some(stored) && animal.route.as_ref().is_some_and(|r| r.aim == Aim::Store) {
            return false;
        }
        if animal.doing == Some(Doing::Eats) && animal.meal.is_some() {
            return true;
        }
        if self.gave_up_on_what_grows(animal) || !animal.kind.forages() {
            return false;
        }
        let Some(stored) = nearest(animal) else { return false };
        self.nearest_growing(animal).is_some_and(|growing| growing < stored)
    }

    /// Whether an animal is close enough to a meal to eat it.
    fn gets_at(&self, animal: &Animal, (p, meal): (IVec3, Meal)) -> bool {
        // It may pass under a nest on its way up to it.
        let is_there = || match meal {
            Meal::Nest | Meal::Cones => {
                self.world.gets_at(meal, p, self.world.cell_under(animal.pos), animal.reaches_nests())
            }
            Meal::Plant | Meal::Tree => true,
        };
        toward(animal, p).length() <= meal.reach() && is_there()
    }

    /// Whether an animal goes on with the meal that it chose, rather than look for the best again.
    fn keeps_meal(&self, animal: &Animal, (p, meal): (IVec3, Meal)) -> bool {
        let went = animal.checked_at.map_or(0.0, |from| from.distance(animal.pos));
        gets_on(self.gets_at(animal, (p, meal)), went) && self.has_meal_left(animal, (p, meal))
    }

    fn has_meal_left(&self, animal: &Animal, (p, meal): (IVec3, Meal)) -> bool {
        match meal {
            Meal::Plant | Meal::Cones => self.world.has_plant(p, animal.kind.species().digs),
            Meal::Tree => self.world.has_bark_left(p),
            Meal::Nest => self.world.at(p).and_then(Block::combs).is_some_and(|n| n > 0),
        }
    }

    /// Where an animal gets at some of the same kind of meal.
    fn cells_for(&self, animal: &Animal, meal: Meal, found: &[IVec3]) -> PlaceSet<IVec3> {
        let reaches = animal.reaches_nests();
        match meal {
            Meal::Plant => paths::columns(found.iter().copied(), 1, 1),
            Meal::Tree => found.iter().flat_map(|p| paths::beside(*p)).collect(),
            Meal::Nest | Meal::Cones => found.iter().flat_map(|p| self.world.below(meal, *p, reaches)).collect(),
        }
    }
}

impl Turn<'_> {
    /// Set an animal on the rest of the way to its meal, if that's so far that it only planned some of it. Returns
    /// whether it still gets there.
    fn finds_rest_of_way(&self, animal: &mut Animal, (p, meal): (IVec3, Meal)) -> bool {
        let goals = self.cells_for(animal, meal, &[p]);
        let aim = meal.aim();
        let gets_there = self.finds_way(animal, aim, (Through::Nothing, false), || goals) != Some(false);
        if !gets_there {
            // It may still get to something else.
            animal.looked[aim as usize] = 0;
        }
        gets_there
    }
}

impl Setting {
    /// The plant like this that an animal went to last, if it still gets at that from where it is.
    fn plant_it_went_to(&self, animal: &Animal, suits: impl Fn(&IVec3) -> bool) -> Option<IVec3> {
        let goal = animal.route.as_ref().filter(|r| r.aim == Aim::Meal)?.goal()?;
        let is_level = (goal.y - self.world.cell_under(animal.pos).y).abs() <= 1;
        let mut there = [0, 1, -1].into_iter().filter(|_| is_level).map(|y| goal + IVec3::Y * y);
        there.find(|p| self.gets_at(animal, (*p, Meal::Plant)) && suits(p))
    }
}

impl Turn<'_> {
    /// What an animal goes to eat, if it gets to anything. Once it has chosen, it goes there and eats, unless that's gone, or
    /// it's stuck on the way.
    pub(crate) fn find_meal(&self, animal: &mut Animal) -> Option<(IVec3, Meal)> {
        let route = animal.route.as_ref().filter(|r| matches!(r.aim, Aim::Meal | Aim::Honey | Aim::Cones));
        let is_bound = route.is_some();
        let is_through = route.is_some_and(|r| r.is_through_a_part());
        let is_partway = route.is_some_and(|r| r.ends_partway());
        if animal.meal.is_some() && !is_through && route.is_some_and(|r| self.ticks < r.until) {
            return animal.meal;
        }
        if let Some(meal) = animal.meal.filter(|_| is_bound)
            // Where a part of the way ends, it isn't stuck.
            && (is_through && self.has_meal_left(animal, meal) || self.keeps_meal(animal, meal))
            && (!is_partway || self.finds_rest_of_way(animal, meal))
        {
            if !is_partway {
                animal.go_on_until(self.ticks + LOOKS);
            }
            // Not while it waits for its turn to look.
            if animal.route.as_ref().is_some_and(|r| self.ticks < r.until && !r.is_through_a_part()) {
                animal.checked_at = Some(animal.pos);
            }
            return animal.meal;
        }
        animal.meal = None;
        if self.ticks < animal.looked[Aim::Meal as usize] {
            return None;
        }
        let (world, kind, pos) = (&self.world, animal.kind, animal.pos);
        let deepest = kind.species().digs;
        let grazed = animal.grazed;
        let wants = |plant: Plant| kind.wants_plant(plant, grazed);
        let by_water = |p: &IVec3| kind != Kind::Beaver || world.is_by_water(*p);
        let wants_bark = kind.wants_bark(animal.food);
        // Small ones leave most of a plant. That saves looking at all others, and for a way to one.
        let likes_better = kind.goes_far_for().next().is_some() || kind.prefers_bark() && wants_bark;
        let is_left =
            |p: &IVec3| world.has_plant(*p, deepest * DIGS_GLADLY) && wants(world.plant_at(*p)) && by_water(p);
        let left = if likes_better { None } else { self.plant_it_went_to(animal, is_left) };
        if let Some(p) = left {
            (animal.meal, animal.checked_at, animal.finds_nothing) = (Some((p, Meal::Plant)), Some(pos), false);
            return animal.meal;
        }
        let plants = || self.plants_near(pos, deepest * DIGS_GLADLY, wants);
        let deep_plants = || self.plants_near(pos, deepest, wants);
        let berries = || world.berries_near(pos, deepest);
        let cones = || world.cones_near(pos, deepest);
        let bark = || world.bark_near(pos, false);
        let best_bark = || world.bark_near(pos, true);
        let nests = || self.combs_near(pos);
        let reaches = animal.reaches_nests();
        type Search<'a> = &'a dyn Fn() -> Vec<IVec3>;
        // What it likes best comes first.
        let far = kind.goes_far_for().map(|food| -> (bool, Meal, Search) {
            match food {
                Wild::Honey => (true, Meal::Nest, &nests),
                Wild::Cones => (true, Meal::Cones, &cones),
                _ => (true, Meal::Plant, &berries),
            }
        });
        let choices: [(bool, Meal, Search); 4] = [
            (kind.prefers_bark() && wants_bark, Meal::Tree, &best_bark),
            (true, Meal::Plant, &plants),
            (wants_bark, Meal::Tree, &bark),
            // Unless those were all of them.
            (deepest.is_finite(), Meal::Plant, &deep_plants),
        ];
        let gives_up = self.ticks + animal.gives_up_for();
        // It looks on where it was when it had to wait, or it would never get to the last of them, and so never give up.
        let looked_for = looks_on(std::mem::take(&mut animal.looked_for), self.ticks);
        for (i, (_, meal, find)) in far.chain(choices).enumerate().skip(looked_for).filter(|(_, c)| c.0) {
            let aim = meal.aim();
            if meal.is_given_up() && self.ticks < animal.looked[aim as usize] {
                continue;
            }
            animal.looked[aim as usize] = 0;
            // Before it looks for food, as that takes long, and it would do so again each tick until it's its turn.
            if self.has_to_wait(animal) {
                animal.looked_for = (i, self.ticks);
                return None;
            }
            let found: Vec<_> = find().into_iter().filter(by_water).collect();
            let goals = self.cells_for(animal, meal, &found);
            let gets_there = self.finds_way(animal, aim, (Through::Nothing, false), || goals);
            // The search for a way takes long if there's none, and others have to look for theirs too.
            if meal.is_given_up() && gets_there == Some(false) {
                animal.looked[aim as usize] = gives_up;
            }
            if gets_there? {
                let end = animal.route.as_ref()?.goal()?;
                let is_beside =
                    |p: &IVec3, far: i32| (p.xz() - end.xz()).abs().element_sum() == far && (p.y - end.y).abs() <= 1;
                let is_there = |p: &&IVec3| match meal {
                    Meal::Plant => is_beside(p, 0),
                    Meal::Tree => is_beside(p, 1),
                    Meal::Nest | Meal::Cones => world.gets_at(meal, **p, end, reaches),
                };
                animal.meal = found.iter().find(is_there).map(|p| (*p, meal));
                animal.checked_at = Some(animal.pos);
                animal.finds_nothing = false;
                animal.searched.clear();
                return animal.meal;
            }
        }
        animal.finds_nothing = true;
        animal.looked[Aim::Meal as usize] = gives_up;
        animal.may_be_stuck = true;
        None
    }

    /// How far off the nearest food is that a rat would get out of where it's stored.
    fn nearest_store(&self, rat: &Animal) -> Option<f32> {
        let stores = self.stores_near(rat.pos, &rat.out_of_reach);
        stores.into_iter().map(|p| rat.pos.distance(paths::center(p))).min_by(f32::total_cmp)
    }

    /// The food around a rat, but for what it leaves alone.
    fn stores_near(&self, rat: Point, out_of_reach: &Places<IVec3, u32>) -> PlaceSet<IVec3> {
        let leaves = |p: &IVec3| out_of_reach.get(p).is_some_and(|until| self.ticks < *until);
        let smells = |p: &IVec3| rat.distance(p.as_vec3() + 0.5) < SMELLS_FOOD && !leaves(p);
        let stores = self.crates.keys().copied().filter(|p| smells(p) && self.stored_feeds_rats(*p).is_some());
        let chests = self.chests.keys().copied().filter(|p| smells(p) && self.chest_feeds_rats(*p).is_some());
        let tables = self.tables.iter().filter(|(_, laid)| laid.food().is_some()).map(|(p, _)| *p);
        let lying = self.entities.drops.iter().filter(|d| d.is_food()).map(Drop::cell);
        let sleds = self.entities.sleds.iter().filter(|s| s.food().is_some()).map(Sled::cell);
        let boats = self.entities.boats.iter().filter_map(|b| Some(b.room_cell(b.food()?)));
        let all = stores.chain(chests).chain(tables).chain(lying).chain(sleds).chain(boats);
        let here = rat.floor().as_ivec3();
        all.filter(smells).map(|p| near(p, here)).collect()
    }

    /// Get to food and eat it, if there's a way: how a rat moves. It digs through what's soft.
    fn raid(&mut self, rat: &mut Animal) -> Option<Vec3> {
        let at = rat.pos;
        let mut out_of_reach = std::mem::take(&mut rat.out_of_reach);
        out_of_reach.retain(|_, until| self.ticks < *until);
        // Empty if it doesn't look now.
        let mut wanted = PlaceSet::default();
        let goals = || {
            wanted = self.stores_near(at, &out_of_reach);
            wanted.clone()
        };
        let found = self.finds_way(rat, Aim::Store, (Through::Soft, false), goals);
        if found == Some(false) {
            wanted.drain().for_each(|p| _ = out_of_reach.insert(p, self.ticks + rat.gives_up_for()));
        }
        rat.out_of_reach = out_of_reach;
        if found != Some(true) {
            return None;
        }
        let next = rat.route.as_ref().and_then(|r| r.next().or(r.end()));
        let here = (rat.pos + Vec3::Y * 0.1).floor().as_ivec3();
        let in_reach = |d: &Drop| d.is_food() && (same(d.cell(), here) || next.is_some_and(|p| same(p, d.cell())));
        if let Some(i) = self.entities.drops.iter().position(in_reach) {
            let to = (self.entities.drops[i].pos - rat.pos).with_y(0.0);
            if to.length() > FOOD_REACH {
                return Some(to.normalize_or_zero() * RAIDS);
            }
            rat.turn_to(to);
            self.nibble(rat, Larder::Lying(i));
            return Some(Vec3::ZERO);
        }
        let pos = rat.pos;
        // The next cell may be many blocks ahead.
        let in_reach = |p: IVec3, at: Point| {
            same(p, here) || next.is_some_and(|next| same(p, next)) && (at - pos).with_y(0.0).length() < REACHES_IN
        };
        let on_sled = |s: &Sled| {
            let n = s.food()?;
            Some((Holder::Sled(s.id, n), s.pos)).filter(|_| in_reach(s.cell(), s.pos))
        };
        let in_boat = |b: &Boat| {
            let (s, n) = b.food()?;
            let at = b.place(b.room_at(s, n));
            Some((Holder::Boat(b.id, s, n), at)).filter(|_| in_reach(b.room_cell((s, n)), at))
        };
        let on_sled = self.entities.sleds.iter().find_map(on_sled);
        if let Some((holder, at)) = on_sled.or_else(|| self.entities.boats.iter().find_map(in_boat)) {
            rat.turn_to((at - rat.pos).with_y(0.0));
            if self.nibble(rat, Larder::Stored(holder)) {
                self.block_noise(Sound::Dig, Block::Crate, here);
            }
            return Some(Vec3::ZERO);
        }
        let next = next?;
        let stored = if self.stored_feeds_rats(next).is_some() {
            Some((Larder::Stored(Holder::Block(next)), Block::Crate))
        } else if self.chest_feeds_rats(next).is_some() {
            Some((Larder::Chest(next), Block::Chest))
        } else {
            self.piece_in(Larder::Table(next)).map(|_| (Larder::Table(next), Block::Table))
        };
        if let Some((larder, block)) = stored {
            rat.turn_to(toward(rat, next));
            if self.nibble(rat, larder) {
                self.block_noise(Sound::Dig, block, next);
            }
            return Some(Vec3::ZERO);
        }
        Some(self.dig_on(rat, next))
    }

    /// A rat goes to the next cell on its way, and digs through what's in between: how it moves.
    fn dig_on(&mut self, rat: &mut Animal, next: IVec3) -> Vec3 {
        if let Some(p) = self.obstacle(rat, next)
            && !self.tunnel(rat, p)
        {
            return Vec3::ZERO;
        }
        rat.walk(&self.world, RAIDS)
    }

    /// A rat that's shut in somewhere small, like a fenced garden, digs its way out, if it can: how it moves. Those that dig
    /// their way in would be stuck there once that caves in.
    fn dig_out_of_pen(&mut self, rat: &mut Animal) -> Option<Vec3> {
        // One that has to wait goes on as it does.
        if rat.looks_again(Aim::Out, self.ticks) && !self.has_to_wait(rat) {
            let gait = rat.gait();
            let (pen, looked) = self.world.paths().pen_around(&gait, rat.pos);
            self.animals.looks.set(self.animals.looks.get() + looked);
            let next_look = self.ticks + LOOKS_FOR_WAY_OUT;
            if let Some(pen) = pen {
                let at = rat.pos;
                let goals = || {
                    let (goals, looked) = self.world.paths().beyond(&gait, at, &pen, BEYOND_UP);
                    self.animals.looks.set(self.animals.looks.get() + looked);
                    goals
                };
                match self.finds_way(rat, Aim::Out, (Through::Soft, false), goals) {
                    Some(true) => rat.digs_out = Some(at.floor().as_ivec3()),
                    Some(false) => rat.looked[Aim::Out as usize] = next_look,
                    None => {}
                }
            } else if let Some(tunnel) = rat.digs_out.take() {
                self.close_tunnel(rat.kind, tunnel);
                // It's through, and only has to walk the rest. Not for longer, as something may get in its way.
                if rat.is_under_way(Aim::Out) {
                    rat.go_on_until(self.ticks + 3 * LOOKS);
                }
            } else {
                if rat.is_under_way(Aim::Out) {
                    rat.route = None;
                }
                rat.looked[Aim::Out as usize] = next_look;
            }
        }
        let next = rat.next_to(Aim::Out)?;
        Some(self.dig_on(rat, next))
    }

    /// A rat takes a bite of a piece of food, which takes a while. Returns whether the piece is gone now. One that's too big is as
    /// likely gone as much of it was eaten.
    fn nibble(&mut self, rat: &mut Animal, larder: Larder) -> bool {
        if !self.finishes(rat, EATS_FOOD) {
            return false;
        }
        let Some(item) = self.piece_in(larder) else { return false };
        let bite = rat.kind.bite_of_plants();
        let gone = self.animals.random.next() < part_of(bite, item.feeds());
        rat.eats(self.eat_piece(larder, gone).up_to(bite));
        // It looks for what's nearest again.
        rat.route = None;
        gone
    }
}

impl Setting {
    /// Whether an animal is done with a piece of food that takes it about so many seconds to eat.
    pub(crate) fn finishes(&mut self, animal: &Animal, seconds: f32) -> bool {
        self.animals.random.next() < animal.since_it_decided() / seconds
    }
}

impl Turn<'_> {
    /// Returns which animal it bit, if it did.
    pub(crate) fn tick_wolf(
        &mut self,
        wolf: &mut Animal,
        fires: &[Point],
        others: &[Creature],
        pack: &[(u32, Point)],
        prey: &[Creature],
    ) -> Option<u32> {
        if wolf.asleep && wolf.foe.is_none() && wolf.stays_idle(self.ticks) {
            wolf.idle();
            return None;
        }
        wolf.is_idle = false;
        let (speed, was_at) = (wolf.speed(), wolf.pos);
        wolf.fear -= wolf.since_it_decided();
        let fire = nearest(fires, wolf.pos).filter(|_| wolf.fears_fires());
        let scary = self.scared_by(wolf, fire, others);
        let is_within = |c: &Creature, far: f32| c.pos.distance(wolf.pos) < far * wolf.shyness_of(c);
        // Players that it's out for are prey, not a danger.
        let is_prey = |c: &Creature| c.as_player().is_some() && wolf.is_after_players(self.time);
        let danger = wolf.nearest(others, |c| is_within(c, SHUNS) && wolf.notices(c) && !is_prey(c));
        // Even by day, or when they're fed, those that were just hurt or cornered fight back.
        if let Some(close) = danger.filter(|c| scary.is_none() && is_within(c, WOLF_CHARGES)) {
            wolf.anger_at(close.who, close.pos, wolf.since_it_decided() + TICK * DECIDES as f32);
        }
        let foe = self.watch_foe(wolf, others);
        // One that wakes up to hunt notices prey right away.
        wolf.asleep = false;
        let is_calm = scary.is_none() && wolf.foe.is_none();
        let led = if is_calm { self.follow_feeder(wolf, others) } else { None };
        let led = led.or_else(|| if is_calm && wolf.life.tame { self.eat_fodder(wolf) } else { None });
        let does = match led {
            Some(wanted) => WolfDoes::GetsFed(wanted),
            None => self.wolf_does(wolf, (scary, danger), others, prey),
        };
        if matches!(does, WolfDoes::Fights | WolfDoes::Hunts(_)) {
            wolf.skipped = 0;
        }
        let in_vain = matches!(does, WolfDoes::Roams) && (wolf.life.tame || wolf.would_hunt(self.time));
        let off_ledge = if in_vain {
            self.hunts_in_vain(wolf)
        } else {
            // It may have eaten on its way off.
            wolf.route.take_if(|r| r.aim == Aim::Ledge);
            None
        };
        let random = &mut self.around.animals.random;
        let wanted = match does {
            WolfDoes::Fights => return self.fight(wolf, foe, fire, pack),
            WolfDoes::Hunts(quarry) => return self.go_for(wolf, quarry, fire, pack),
            WolfDoes::Flees(from) => wolf.flee(&self.around.world, from, speed, random),
            WolfDoes::BacksOff(from) => wolf.flee(&self.around.world, from, speed * 0.8, random),
            // There may be something to hunt elsewhere.
            WolfDoes::Roams => {
                let looks = if wolf.life.tame { wolf.food < HUNGRY } else { wolf.would_hunt(self.around.time) };
                match off_ledge {
                    Some(wanted) => wanted,
                    None => wolf.wander(
                        &self.around.world,
                        self.around.ticks,
                        if looks { 3.0 } else { wolf.strolls(&self.around.world) },
                        random,
                    ),
                }
            }
            WolfDoes::Sleeps => self.turn_in(wolf),
            WolfDoes::GetsFed(wanted) => wanted,
        };
        wolf.step(&self.world, wanted, wolf.hops);
        wolf.is_idle = wolf.asleep && wolf.on_ground && wolf.is_still_since(was_at);
        wolf.skipped = 0;
        None
    }

    /// What matters the most to a wolf now, by what scares it, and who is too close.
    fn wolf_does(
        &self,
        wolf: &mut Animal,
        (scary, danger): (Option<Point>, Option<Creature>),
        others: &[Creature],
        prey: &[Creature],
    ) -> WolfDoes {
        if let Some(from) = scary {
            return WolfDoes::Flees(from);
        }
        // It never bites players once it's tame, even if they hit it.
        let spares = wolf.life.tame && wolf.foe.is_some_and(|f| matches!(f.who, Who::Player(_)));
        let gives_up = wolf.health < WOLF_GIVES_UP || spares;
        let is_fed = if wolf.life.tame { wolf.food >= HUNGRY } else { !wolf.would_hunt(self.time) };
        let tired = is_fed && wolf.kind.sleeps(self.hour(), wolf.habit);
        if tired && danger.is_none() && !gives_up && wolf.foe.is_none() {
            return WolfDoes::Sleeps;
        }
        if !gives_up && wolf.foe.is_some() {
            return WolfDoes::Fights;
        }
        let hunts = if wolf.life.tame { self.ticks < wolf.no_store_until } else { wolf.would_hunt(self.time) };
        if !gives_up && hunts {
            let players = if wolf.is_after_players(self.time) { others } else { &[] };
            if let Some(quarry) = self.quarry_of(wolf, prey, players) {
                return WolfDoes::Hunts(quarry);
            }
        }
        // It may not keep an eye on who hurt it, as on a moose that kicked it.
        let hurt_from = (gives_up && wolf.since_hit < ANGRY).then_some(wolf.flees_from);
        let from = wolf.foe.map(|f| f.at).or(danger.map(|c| c.pos)).or(hurt_from);
        from.map_or(WolfDoes::Roams, WolfDoes::BacksOff)
    }

    /// Go for a foe, or if it isn't noticed, to where it was. Returns which animal it bit, if it did.
    pub(crate) fn fight(
        &mut self,
        animal: &mut Animal,
        foe: Option<Creature>,
        fire: Option<Point>,
        pack: &[(u32, Point)],
    ) -> Option<u32> {
        let at = foe.map(|f| f.pos).or(animal.foe.map(|f| f.at))?;
        // It isn't here any more, or out of reach.
        if foe.is_none() && (at - animal.pos).with_y(0.0).length() < LOOKED {
            animal.foe = None;
        }
        let unseen = Quarry { who: None, aim: Aim::Foe, at, seen_at: at };
        let quarry = foe.map_or(unseen, |f| Quarry::noticed(animal, &f, Aim::Foe));
        self.go_for(animal, quarry, fire, pack)
    }
}

impl Setting {
    /// Wait around someone it can't get to: how it moves.
    fn prowl(&self, animal: &mut Animal, around: Point) -> Vec3 {
        if !animal.is_under_way(Aim::Around) {
            let (gait, seed) = (animal.gait(), self.ticks);
            animal.pick(&self.world, &gait, Aim::Around, u32::MAX, |p, _| {
                let apart = (paths::center(p) - around).with_y(0.0).length();
                6.0 * place_hash01(seed, p.x, p.z) - (apart - PROWLS).abs()
            });
        }
        animal.walk(&self.world, 2.5)
    }
}

impl Turn<'_> {
    /// The prey that a predator is after, of what it notices and gets to, or at least closer to.
    pub(crate) fn prey_in_reach(&self, hunter: &mut Animal, prey: &[Creature]) -> Option<(u32, Point)> {
        let c = self.creature_in_reach(hunter, prey)?;
        Some((c.who.as_animal()?, c.seen_at))
    }

    /// The same, where some may be players.
    fn creature_in_reach(&self, hunter: &mut Animal, prey: &[Creature]) -> Option<Creature> {
        let hunted = hunter.hunts.take();
        // Tame ones leave each other alone.
        let hunts = |p: &&Creature| !(hunter.life.tame && p.tame) && hunter.has_room_for(p) && hunter.tracks(p, hunted);
        let mut near: Vec<_> = prey.iter().filter(hunts).collect();
        // Those by a fire are safe, but for those under water.
        let swims = hunter.kind.swims();
        if !swims && !near.is_empty() {
            let fires: Vec<_> = self.burning().collect();
            near.retain(|p| fires.iter().all(|f| f.distance(p.seen_at) >= FEARS_FIRE));
        }
        if near.is_empty() {
            return None;
        }
        let cell = |at: Point| if swims { at.floor().as_ivec3() } else { self.world.cell_under(at) };
        // Players are seen by their eyes, which are too high up to be where they stand.
        let stands = |p: &Creature| if p.as_player().is_some() { p.mount.map_or(p.pos, |m| m.pos) } else { p.seen_at };
        let noticed: Vec<_> = match hunter.looks_again(Aim::Prey, self.ticks) {
            true => near.iter().map(|p| cell(stands(p))).collect(),
            false => Vec::new(),
        };
        let goals = || noticed.into_iter().collect();
        // On land, it may only see from up close where to dig.
        let way = if swims { (Through::Nothing, false) } else { (Through::Soft, true) };
        if self.finds_way(hunter, Aim::Prey, way, goals) != Some(true) {
            return None;
        }
        // It has moved on a bit since.
        let end = paths::center(hunter.route.as_ref()?.goal()?);
        let nearest = near.into_iter().min_by(|a, b| stands(a).distance(end).total_cmp(&stands(b).distance(end)))?;
        hunter.hunts = Some(nearest.who);
        Some(*nearest)
    }

    /// Whom a predator is after, of some prey and `players`, who are prey like any other.
    fn quarry_of(&self, hunter: &mut Animal, prey: &[Creature], players: &[Creature]) -> Option<Quarry> {
        let players = players.iter().filter(|c| c.as_player().is_some());
        let all: Vec<_> = prey.iter().chain(players).copied().collect();
        let c = self.creature_in_reach(hunter, &all)?;
        Some(match c.who.as_animal() {
            Some(i) => Quarry::prey(i, c.seen_at),
            None => Quarry::noticed(hunter, &c, Aim::Prey),
        })
    }

    /// Returns which animal it bit, if it did.
    fn tick_bear(
        &mut self,
        bear: &mut Animal,
        has_cub: bool,
        fires: &[Point],
        others: &[Creature],
        game: &[Creature],
    ) -> Option<u32> {
        let is_calm = bear.foe.is_none() && bear.warned.is_none() && bear.leaves.is_none();
        if is_calm && bear.stays_idle(self.ticks) {
            bear.did_at = self.ticks;
            bear.idle();
            return None;
        }
        bear.is_idle = false;
        let speed = bear.speed();
        bear.fear -= bear.since_it_decided();
        // It starts over once it did anything else.
        let warned = bear.warned.take();
        let fire = nearest(fires, bear.pos);
        let scary = self.scared_by(bear, fire, others);
        // Fires don't wake it.
        let flees_walker = self.scared_by(bear, None, others).is_some();
        bear.asleep &= !flees_walker;
        if bear.asleep
            && let Some(heard) = bear.hears_any(others)
        {
            bear.anger_at(heard.who, heard.pos, ANGRY);
        }
        // Not while it jumps, or it would stop in front of what it jumps onto, over and over.
        let is_prey = |c: &Creature| c.as_player().is_some() && bear.is_after_players(self.time);
        let is_near = |c: &Creature| c.pos.distance(bear.pos) < BEAR_WARNS && bear.notices(c) && !is_prey(c);
        let close = if bear.asleep || bear.is_in_the_air() { None } else { bear.nearest(others, is_near) };
        if let Some(close) = close.filter(|c| !flees_walker && c.pos.distance(bear.pos) < BEAR_CHARGES) {
            bear.anger_at(close.who, close.pos, ANGRY);
        }
        bear.asleep &= bear.foe.is_none();
        let foe = self.watch_foe(bear, others);
        let does = self.bear_does(bear, (scary, close), others, game);
        if !matches!(does, BearDoes::Leaves(..) | BearDoes::RunsAway(_)) && !bear.asleep {
            bear.leaves = None;
        }
        match does {
            BearDoes::RunsAway(from) => self.run_from(bear, from, speed),
            BearDoes::Fights => return self.fight(bear, foe, fire, &[]),
            BearDoes::Leaves(from, left) => {
                bear.leaves = Some((from, left - bear.since_it_decided()));
                self.run_from(bear, from, speed);
            }
            BearDoes::Hunts(quarry) => {
                // It may have woken up in its den.
                let far = quarry.seen_at.distance(bear.pos) > BEAR_WARNS;
                if let Some(wanted) = far.then(|| self.turn_out(bear, speed)).flatten() {
                    bear.step(&self.world, wanted, bear.hops);
                    return None;
                }
                return self.go_for(bear, quarry, fire, &[]);
            }
            BearDoes::Warns(close) => {
                let far = close.pos.distance(bear.pos);
                bear.warned = Warned::go_on(warned, far);
                if bear.warned.is_none() {
                    if standoff::attacks(has_cub, self.animals.random.next()) {
                        bear.anger_at(close.who, close.pos, ANGRY);
                    } else {
                        bear.leaves = Some((close.pos, LEAVES));
                    }
                } else if warned.is_none() {
                    // It growls right away.
                    bear.until_voice = 0.0;
                }
                self.speak(bear, far);
                bear.turn_to(close.pos - bear.pos);
                bear.step(&self.world, Vec3::ZERO, false);
            }
            BearDoes::GoesAbout => {
                if !bear.asleep && !bear.hibernating {
                    self.speak_idly(bear, Sound::Huff, HUFFS * TICK / bear.since_it_did());
                }
                bear.fear = 0.0;
                self.tick_prey(bear, &[]);
            }
        }
        None
    }

    /// What matters the most to a bear now, by what scares it, and who is close.
    fn bear_does(
        &self,
        bear: &mut Animal,
        (scary, close): (Option<Point>, Option<Creature>),
        others: &[Creature],
        game: &[Creature],
    ) -> BearDoes {
        if bear.asleep {
            return BearDoes::GoesAbout;
        }
        let gives_up = bear.health < BEAR_GIVES_UP;
        let hurt_by = || bear.foe.map(|f| f.at).or(close.map(|c| c.pos)).filter(|_| gives_up);
        if let Some(from) = scary.or_else(hurt_by) {
            return BearDoes::RunsAway(from);
        }
        if bear.foe.is_some_and(|f| f.at.distance(bear.pos) < SHUNS) {
            return BearDoes::Fights;
        }
        if let Some((from, left)) = bear.leaves.filter(|l| l.1 > 0.0) {
            return BearDoes::Leaves(close.map_or(from, |c| c.pos), left);
        }
        let hungry = !bear.hibernating && !gives_up && bear.would_hunt(self.time);
        let hunts = hungry && !bear.is_tired(self.hour());
        let players = if bear.is_after_players(self.time) { others } else { &[] };
        if let Some(quarry) = hunts.then(|| self.quarry_of(bear, game, players)).flatten() {
            return BearDoes::Hunts(quarry);
        }
        // When it's starving, it has no time to.
        let warns = close.filter(|_| !bear.hibernating && bear.food > RESTLESS);
        warns.map_or(BearDoes::GoesAbout, BearDoes::Warns)
    }

    /// Run from a point, out of its den first.
    fn run_from(&mut self, bear: &mut Animal, from: Point, speed: f32) {
        let leaving = self.turn_out(bear, speed);
        let wanted =
            leaving.unwrap_or_else(|| bear.flee(&self.around.world, from, speed, &mut self.around.animals.random));
        bear.step(&self.world, wanted, bear.hops);
    }

    /// Go for someone, whoever it is, around the nearest fire, and bite them. Returns which animal it bit, if it did.
    pub(crate) fn go_for(
        &mut self,
        hunter: &mut Animal,
        quarry: Quarry,
        fire: Option<Point>,
        pack: &[(u32, Point)],
    ) -> Option<u32> {
        let Quarry { who, aim, at, seen_at } = quarry;
        let is_prey = aim == Aim::Prey;
        let bites_back = !is_prey || matches!(who, Some(Who::Player(_)));
        if who.is_some() {
            self.speak(hunter, at.distance(hunter.pos));
        }
        let from = hunter.middle();
        let is_close = from.distance(seen_at) < PREY_REACH && bites_through(&self.world, from, seen_at);
        let bitten = who.filter(|_| hunter.fear <= 0.0).filter(|who| match who {
            Who::Animal(_) => is_close,
            Who::Player(id) => self.bite(hunter, *id),
        });
        if bitten.is_some() {
            hunter.fear = BACK_OFF;
        }
        // The way to prey is what it was picked by.
        let goal = || PlaceSet::from_iter([self.world.cell_under(at)]);
        let gets_there = is_prey || self.finds_way(hunter, aim, (Through::Soft, true), goal) == Some(true);

        let speed = hunter.speed();
        let to = (at - hunter.pos).with_y(0.0);
        let direction = to.normalize_or_zero();
        let is_level = hunter.rise_to_someone(&self.world, at).abs() < 1.0;
        let mut wanted = if hunter.fear > 0.0 && bites_back {
            let around = Vec3::new(-direction.z, 0.0, direction.x);
            let around = if hunter.heading.sin() > 0.0 { around } else { -around };
            (around - direction * 0.8) * speed * 0.6
        } else if who.is_some() && is_level && to.length() < BESIDE {
            hunter.turn_to(to);
            Vec3::ZERO
        } else if who.is_some() && is_level && is_close {
            direction * speed
        } else if let Some(wanted) = self.work_along(hunter, aim, at, speed) {
            wanted
        } else if gets_there {
            // All the way to them, not the middle of where they stand.
            direction * speed
        } else {
            // It can't get there, so it prowls around, waiting.
            self.prowl(hunter, at)
        };
        wanted += hunter.keeps_apart(pack);
        // Along the edge of where a fire scares it, but not in.
        if let Some(fire) = fire.filter(|f| f.distance(hunter.pos) < FEARS_FIRE + 0.5) {
            let inward = (fire - hunter.pos).with_y(0.0).normalize_or_zero();
            wanted -= inward * wanted.dot(inward).max(0.0);
        }
        hunter.step(&self.world, wanted, hunter.hops);
        bitten?.as_animal()
    }

    /// Go on with the way it's on to someone, who's at `after`, and dig through what's in it: how it moves. Nothing if it's
    /// at the end.
    pub(crate) fn work_along(&mut self, animal: &mut Animal, aim: Aim, after: Point, speed: f32) -> Option<Vec3> {
        let next = animal.next_to(aim)?;
        let obstacle = self.obstacle(animal, next);
        if let Some(p) = obstacle.filter(|p| animal.middle().distance(p.as_vec3() + 0.5) < 1.9) {
            self.dig_through(animal, p);
            if let Some(route) = &mut animal.route {
                route.keep_digging(after, self.ticks);
            }
        }
        let wanted = animal.walk(&self.world, speed);
        let to = (paths::center(next) - animal.pos).with_y(0.0);
        let is_up = animal.rise_to(&self.world, next) > 0.9;
        animal.hops &= obstacle.is_none() || is_up;
        // Right up.
        animal.blocked |= to.length() < 0.5 && is_up;
        Some(wanted)
    }
}

impl Setting {
    /// Now and then, at whom it's after, this far away.
    fn speak(&mut self, wolf: &mut Animal, distance: f32) {
        wolf.until_voice -= wolf.since_it_decided();
        if wolf.until_voice > 0.0 {
            return;
        }
        let (sound, (least, most)) = match wolf.kind {
            Kind::Bear => (Sound::BearGrowl, GROWL_INTERVAL),
            Kind::Beetle => (Sound::Hiss, GROWL_INTERVAL),
            Kind::Wolf if distance < GROWLS => (Sound::Growl, GROWL_INTERVAL),
            Kind::Wolf => (Sound::Howl, HOWL_INTERVAL),
            _ => return,
        };
        wolf.until_voice = self.animals.voices.between(least, most);
        self.make_noise(sound, wolf.middle());
    }

    /// Now and then, apart from when it's after someone.
    pub(crate) fn speak_idly(&mut self, animal: &Animal, sound: Sound, every: f32) {
        if self.animals.voices.next() < TICK / every && !self.is_hushed(animal) {
            self.make_noise(sound, animal.middle());
        }
    }

    /// Once each time it's scared, as soon as it can.
    pub(crate) fn alarm(&mut self, animal: &mut Animal, sound: Sound, can: bool) {
        if animal.fear > 0.0 && can && !animal.alarmed {
            self.make_noise(sound, animal.middle());
            animal.alarmed = true;
        }
        animal.alarmed &= animal.fear > 0.0;
    }
}

impl Turn<'_> {
    /// Bite a player, if they're in reach. Returns whether they were.
    fn bite(&mut self, wolf: &mut Animal, id: PlayerId) -> bool {
        let from = wolf.middle();
        let Some(nearest) = self.entities.me.someone(id).map(|p| p.nearest(from)) else { return false };
        if from.distance(nearest) > wolf.kind.bite_reach() || !bites_through(&self.world, from, nearest) {
            return false;
        }
        let bite = Harm::bite(wolf.kind.bite(), Vec3::ZERO);
        self.hurt(Actor::Animal(wolf), Who::Player(id), bite);
        true
    }
}

impl Sim {
    /// How far the player can hit, in blocks.
    pub(crate) fn weapon_reach(&self) -> f32 {
        hit_with(self.entities.me.inventory.weapon()).1
    }

    /// Hit someone.
    pub(crate) fn strike(&mut self, victim: Who) {
        let weapon = self.entities.me.inventory.weapon();
        let (mut damage, _) = hit_with(weapon);
        let second = self.entities.me.inventory.second_knife();
        if let Some(weapon) = weapon {
            self.wear_tool(weapon, 1);
        }
        if let Some(knife) = second {
            damage += second_hurts(knife);
            // What's worn is the one in the main hand, if they're the same.
            self.entities.me.inventory.swap_hands();
            self.wear_tool(knife, 1);
            self.entities.me.inventory.swap_hands();
        }
        let player = &self.entities.me.player;
        let harm = Harm::weapon(damage, player.pos, player.look_direction());
        let actor = Actor::Player(self.entities.me.id);
        self.turn().hurt(actor, victim, harm);
    }
}

impl Setting {
    /// As it's hurt.
    pub(crate) fn cry_out(&mut self, kind: Kind, at: Point) {
        match kind {
            Kind::Wolf => self.make_noise(Sound::Yelp, at),
            Kind::Bear | Kind::IceDragon => self.make_noise(Sound::BearGrowl, at),
            Kind::FrostWalker | Kind::Skeleton => self.make_noise(Sound::Creak(Material::Stone), at),
            _ => {}
        }
    }
}

impl Sim {
    /// Let animals live on, and those dragons come that a player could see.
    pub(crate) fn tick_populations(&mut self) {
        let crowd = self.entities.me.whereabouts();
        if self.animals.ecology.is_due(self.time) && !self.entities.are_aside() {
            let now = self.time;
            self.around.animals.ecology.begin(&self.entities.animals, now);
            let mut born = Vec::new();
            while let Some(time) = self.animals.ecology.next_step(now) {
                self.with_ecology(|ecology, all, around| ecology.live(all, around, time));
                self.waste_away();
                born.extend(self.with_ecology(|ecology, all, around| ecology.multiply(all, around, time)));
            }
            born.iter().for_each(|new| self.bear(new));
            self.contend_for_lairs(crate::ecology::DAYS);
            // It's long done by now, unless time was changed.
            self.read_land_on(true);
            self.around.populations.begin_reading(&self.around.world, &crowd);
        }
        // What's loaded first needs it right away.
        self.read_land_on(self.world.forage.shares.is_empty());
        if self.is_due(Job::Squares) {
            self.find_squares();
        }
        if self.is_due(Job::Dragons) {
            self.tick_dragons(&crowd);
            self.plan_hunts(Job::Dragons.seconds());
        }
        self.look_at_squares();
    }

    /// Do something with the ecology, all animals, and what's around them.
    fn with_ecology<T>(&mut self, what: impl FnOnce(&mut Ecology, &mut [Animal], &Around) -> T) -> T {
        let up = self.entities.me.positions_up();
        let (all, Animals { ecology, .. }) = (&mut self.entities.animals, &mut self.around.animals);
        // Eating changes these while the others look at them.
        let (world, populations) = (RefCell::new(&mut self.around.world), RefCell::new(&mut self.around.populations));
        let is_loaded =
            |p: Flat| world.borrow().chunks.is_loaded(&ChunkPos::of_block(p.x.floor() as i32, p.z.floor() as i32));
        let eat = |at: Flat, kind: Kind, wanted: f32| eat_unseen(&mut populations.borrow_mut(), kind, at, wanted);
        let nest_place = |kind: Kind, at: Flat, others: &[IVec3], random: &mut Random| {
            world.borrow().place_for_nest(kind, at, others, &up, crate::nests::Keeps::Away, random)
        };
        what(ecology, all, &Around { is_loaded: &is_loaded, eat: &eat, nest_place: &nest_place })
    }

    /// Those die that starved, or are too old.
    pub(crate) fn waste_away(&mut self) {
        for i in 0..self.entities.animals.len() {
            let (animal, mut turn) = self.turn_of(i);
            if let Some(hazard) = animal.wastes_away() {
                turn.drain(hazard, animal, animal.health);
            }
        }
    }

    fn read_land_on(&mut self, all: bool) {
        if let Some(shares) =
            self.around.populations.read_on(&self.around.world, &self.around.hives, &self.around.searched, all)
        {
            self.world.forage.shares = shares;
        }
    }

    /// Put one that was just born into its nest, or by its mother.
    pub(crate) fn bear(&mut self, new: &Newborn) {
        let Newborn { kind, pos, life, bed } = *new;
        let is_mother = |a: &&Animal| a.life.id > 0 && a.life.id == life.mother && !a.is_dead();
        let mother = self.entities.animals.iter().find(is_mother);
        let mut young = if let Some(at) = self.in_nest(new) {
            let mut young = Animal::at(kind, at);
            // It knows its nest at once, or it would walk out of it.
            young.nest = Some(at.floor().as_ivec3());
            young.herd = mother.and_then(|m| m.herd);
            young
        } else if self.around.animals.ecology.bear_away(new) {
            return;
        } else if let Some(mother) = mother {
            Animal::beside(mother, life)
        } else {
            let Some(at) = self.world.place_to_stand(pos.with_y(0.0)) else {
                if !life.tame {
                    // It still counts, as its egg did.
                    let young = Animal { life, food: kind.born_with(), ..Animal::at(kind, pos.with_y(0.0)) };
                    self.populations.leave(&young);
                    let tally = &mut self.animals.ecology.tally;
                    [Why::Hatched, Why::Left].into_iter().for_each(|why| tally.note(kind, why));
                }
                return;
            };
            Animal::at(kind, at)
        };
        (young.yaw, young.bed) = (self.animals.random.between(0.0, std::f32::consts::TAU), bed);
        (young.food, young.health, young.life) = (kind.born_with(), life.health(kind), life);
        young.leave_herd_if_tame();
        if !life.tame {
            let why = if kind.nests().is_some() { Why::Hatched } else { Why::Born };
            self.animals.ecology.tally.note(kind, why);
        }
        self.entities.animals.push(young);
    }

    /// An animal as it is about this place, if there's room.
    pub(crate) fn give_place(&mut self, r: &Animal, at: Flat) -> Option<Animal> {
        let heading = self.animals.random.between(0.0, std::f32::consts::TAU);
        let place = match r.kind.swims() {
            true => self.around.world.place_to_swim(at, &mut self.around.animals.random),
            false => self.world.place_to_stand(at.with_y(0.0)).or_else(|| match r.kind {
                Kind::Beaver | Kind::Goose => self.world.place_to_float(at),
                _ => None,
            }),
        };
        let Some(pos) = place else { return None };
        let random = &mut self.around.animals.random;
        let pos = match r.kind {
            // Only where there are old trees.
            Kind::Owl if !r.is_chick() => match self.around.world.roost(Kind::Owl, pos, random) {
                Some(roost) => roost,
                None => return None,
            },
            Kind::Goose => pos,
            // Chicks can't have got up there.
            kind if kind.flies() && !kind.is_chick(&r.life) => {
                self.around.world.landing(kind, pos, None, true, random).unwrap_or(pos)
            }
            _ => pos,
        };
        let until_voice = self.animals.voices.between(0.0, HOWL_INTERVAL.1);
        let Animal { kind, food, hibernating, life, .. } = *r;
        let new = Animal::at(kind, pos);
        let mut animal = Animal { heading, until_voice, food, hibernating, life, ..new };
        (animal.yaw, animal.health) = (heading, r.health);
        // Big ones don't fit everywhere.
        if !kind.swims() && !kind.flies() && !animal.body().touched(&self.world.chunks).is_empty() {
            return None;
        }
        // Nor do any get into a fenced garden, or out of it, that walk.
        if !kind.swims() && !kind.flies() && self.world.paths().may_be_shut_in(&animal.gait(), pos) {
            return None;
        }
        // It's been in its burrow for a while.
        animal.keeps_in = self.is_too_cold_out(kind, pos);
        let tired = animal.is_tired(self.hour());
        if kind.sleeps_in_burrow(hibernating)
            && (hibernating || tired)
            && let Some((home, bed)) = self.settle(kind, pos)
        {
            let bed = bed + Vec3::Y * GAP;
            (animal.home, animal.pos, animal.previous_pos, animal.asleep) = (Some(home), bed, bed, true);
        }
        let people = self.entities.me.positions_up();
        if kind.flies()
            && tired
            && self.sleeps_in_snow(&animal)
            && let Some(top) = self.around.world.snow_bed_near(pos, &people, &mut self.around.animals.random)
        {
            animal.dive(top);
            animal.hold_still();
        }
        if kind.has_lodge()
            && let Some((den, bed)) = self.in_lodge(&animal)
        {
            (animal.den, animal.pos, animal.previous_pos) = (Some(den), bed, bed);
        }
        Some(animal)
    }
}

impl World {
    /// Somewhere natural for an animal to be, in a column.
    pub(crate) fn place_to_stand(&self, at: Point) -> Option<Point> {
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let ground = self.ground(x, z)?;
        let free = |y: i32| self.block(x, y, z).is_some_and(|b| !b.is_solid() && !b.is_water());
        let y = (ground + 1..ground + 8).find(|&y| free(y) && free(y + 1))?;
        let on = self.block(x, y - 1, z)?;
        let under = IVec3::new(x, y - 1, z);
        let natural = on.is_snow() || on.is_ice() || on.is_dug_out() || self.is_ground(under);
        let height = self.standing_height(x, y, z);
        natural.then(|| Vec3::new(x as f32 + 0.5, y as f32 + height, z as f32 + 0.5)).map(Point::from)
    }
}

fn nearest(places: &[Point], to: Point) -> Option<Point> {
    places.iter().copied().min_by(|a, b| a.distance(to).total_cmp(&b.distance(to)))
}

/// Whether an animal that's been out of the water for this long is heard going in, by whether its feet are in water, and
/// whether it's so deep that it swims.
fn plops(ashore: &mut f32, wet: bool, deep: bool) -> bool {
    if deep {
        return std::mem::take(ashore) >= DRIES;
    }
    if !wet {
        *ashore += TICK;
    }
    false
}

/// Whether an animal at a point gets farther `from` another one by the end of its way, and doesn't go toward it now.
fn leads_off(from: Point, at: Point, next: Point, end: Point) -> bool {
    let gains = end.xz().distance(from.xz()) - at.xz().distance(from.xz());
    gains > 1.0 && (next - at).with_y(0.0).dot(at - from) >= 0.0
}

/// Whether it keeps to the way that it has fled on for so many seconds, rather than look for a better one. What it runs from
/// may have moved since.
fn flees_on(leads_off: bool, seconds: f32) -> bool {
    seconds < if leads_off { FLEES_ON } else { FLEEING_TURNS }
}

/// How fast what's this fast flees, with so many seconds left until it's tired.
pub(crate) fn flees_at(kind: Kind, speed: f32, stamina: f32) -> f32 {
    if stamina > 0.0 && !kind.flies() { speed } else { speed.min(TIRED) }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{DAY, Input, Metal, made};

    /// With no other animals, and the top of the ground in the middle.
    fn at_noon() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
        let top = sim.world.prepare(0, 0).floor().as_ivec3();
        (sim, top)
    }

    #[test]
    fn a_hare_that_drops_off_something_does_not_leap_for_joy() {
        let sim = made::sim(1, 1);
        let mut hare = Animal::at(Kind::Hare, sim.entities.me.player.pos);
        hare.on_ground = true;
        hare.jump_for_joy(&sim.world);
        let mut leaps = 0;
        for _ in 0..60 {
            hare.step(&sim.world, Vec3::ZERO, false);
            assert_eq!(hare.leaps_for_joy(), hare.airborne > 0.0);
            leaps += u32::from(hare.airborne > 0.0);
        }
        assert!(leaps > 10);
        hare.pos.y += 1.0;
        let mut falls = 0;
        for _ in 0..60 {
            hare.step(&sim.world, Vec3::ZERO, false);
            assert!(!hare.leaps_for_joy());
            falls += u32::from(hare.airborne > 0.0);
        }
        assert!(falls > 5);
    }

    #[test]
    fn only_hares_that_are_well_fed_leap_for_joy_and_the_young_more_often() {
        let enjoys = |kind, food, age| {
            let mut animal = Animal::at(kind, Vec3::ZERO);
            (animal.food, animal.life.age) = (food, age);
            animal.enjoys(0.1)
        };
        let [grown, young] = [1000.0, 1.0].map(|age| enjoys(Kind::Hare, 0.9, age));
        assert!(0.0 < grown && grown < young, "{grown} {young}");
        assert_eq!([enjoys(Kind::Hare, 0.5, 1.0), enjoys(Kind::Deer, 0.9, 1.0)], [0.0; 2]);
        // It stays within a fence.
        assert!(height_for(JUMPS_FOR_JOY) < 0.8);
    }

    #[test]
    fn a_bear_that_sleeps_at_night_does_nothing_most_of_the_time() {
        let mut sim = crate::made::sim(1, 1);
        // In winter.
        sim.time = 10.0 * crate::DAY;
        let mut bear = Animal::at(Kind::Bear, sim.entities.me.player.pos);
        (bear.food, bear.asleep) = (0.9, true);
        let skips = (0..LISTENS).filter(|tick| {
            sim.ticks = *tick;
            bear.is_idle = true;
            let before = bear.skipped;
            sim.turn().tick_bear(&mut bear, false, &[], &[], &[]);
            bear.skipped > before
        });
        assert_eq!(skips.count(), LISTENS as usize - 1);
    }

    #[test]
    fn a_wolf_bites_through_armor_and_the_loose_snow_it_floats_in_but_not_through_walls() {
        let mut sim = made::sim(1, 1);
        let foot = sim.world.prepare(0, 0).floor().as_ivec3();
        let there = foot + IVec3::X;
        for p in [foot, foot + IVec3::Y, there, there + IVec3::Y] {
            sim.world.set(p, Block::Snow);
        }
        let mut wolf = Animal::at(Kind::Wolf, paths::center(foot));
        wolf.pos.y += 2.0 - wolf.floats_deep();
        let mut hurts = |sim: &mut Sim| {
            sim.entities.me.player.pos = paths::center(there) + Vec3::Y * 2.0;
            sim.entities.me.player.health = 100.0;
            let me = sim.entities.me.id;
            assert!(sim.turn().bite(&mut wolf, me));
            100.0 - sim.entities.me.player.health
        };
        let bare = hurts(&mut sim);
        sim.entities.me.inventory.add(Item::Armor(Metal::Copper), 1);
        sim.entities.me.inventory.send_across(0);
        let armored = hurts(&mut sim);
        assert!((bare / armored - 1.44).abs() < 0.01, "{bare} {armored}");
        assert!(sim.entities.me.inventory.condition_in(crate::ARMOR) < Some(1.0));
        for block in [Block::PackedSnow, Block::Planks] {
            sim.world.set(there + IVec3::Y, block);
            let me = sim.entities.me.id;
            assert!(!sim.turn().bite(&mut wolf, me), "{block:?}");
        }
    }

    #[test]
    fn a_bear_gets_up_to_a_nest_and_down_again() {
        let nest = Some(IVec3::ZERO);
        let after =
            |raid, nest, seconds: f32| (0..(seconds / TICK) as u32).fold(raid, |raid, _| Raid::next(raid, nest));
        let up = after(None, nest, 5.0);
        assert_eq!(up.unwrap().up(0.0), 1.0);
        let down = after(up, None, GETS_UP / 2.0);
        assert!((0.2..0.8).contains(&down.unwrap().up(1.0)));
        assert!(Raid::next(down, nest).unwrap().up(1.0) < 0.9, "it goes on from there");
        assert_eq!(after(up, None, GETS_UP + 0.1), None);
    }

    #[test]
    fn each_kind_has_its_own_seed() {
        let seeds: HashSet<_> = Kind::ALL.into_iter().map(Kind::seed).collect();
        assert_eq!(seeds.len(), Kind::ALL.len());
    }

    #[test]
    fn animals_give_meat_by_their_calories() {
        let gives = |kind: Kind| kind.meat(&Life::default());
        let game = |piece, count| (Item::Meat(Meat::Game(piece), Cure::Raw), count);
        assert_eq!([Kind::Bat, Kind::Robin].map(gives), [game(Piece::Tiny, 4), game(Piece::Small, 4)]);
        assert_eq!([Kind::Jay, Kind::Rat].map(gives), [game(Piece::Small, 1), game(Piece::Medium, 1)]);
        assert_eq!([Kind::Salamander, Kind::Hare].map(gives), [4, 9].map(|count| game(Piece::Medium, count)));
        let large = [Kind::Beetle, Kind::Beaver, Kind::Deer].map(gives);
        assert_eq!(large, [1, 3, 14].map(|count| game(Piece::Large, count)));
        assert_eq!(gives(Kind::Chipmunk).0, game(Piece::Small, 1).0);
        assert_eq!(gives(Kind::Salmon), (Item::Meat(Meat::Fish(Piece::Medium), Cure::Raw), 8));
        assert!(Kind::ALL.into_iter().all(|kind| kind.has_meat() == kind.lives()));
    }

    #[test]
    fn bears_give_a_lot_of_fur_and_the_fatter_the_more_fat() {
        let gives = |kind, food, item| {
            let all = Animal { food, ..Animal::at(kind, Vec3::ZERO) }.gives();
            all.iter().filter(|g| g.0 == item).map(|g| g.1).sum::<u32>()
        };
        let skins = |kind| [Item::Fur, Item::Hide].map(|item| gives(kind, 0.5, item));
        assert_eq!([Kind::Bear, Kind::Beaver].map(skins), [[5, 0], [1, 0]]);
        assert!(gives(Kind::Bear, 1.0, Item::Fat) >= 2 * gives(Kind::Bear, 0.2, Item::Fat));
    }

    #[test]
    fn the_young_give_as_much_less_meat_as_they_are_smaller() {
        for kind in Kind::ALL.into_iter().filter(|&kind| kind.lives() && kind != Kind::IceDragon) {
            let kcal = |age| {
                let (item, count) = kind.meat(&Life { age, ..Life::default() });
                item.kcal().expect("it's food") * count as f32
            };
            let grown = Life::default().age;
            let ages = [0.0, 0.3, 0.6, 1.0].map(|share| kcal(share * grown));
            assert!(ages[0] == 0.0 && ages.is_sorted_by(|a, b| a < b), "{kind:?} {ages:?}");
        }
    }

    #[test]
    fn deer_sleep_at_night_and_wolves_by_day_unless_they_are_hungry() {
        let tired =
            |kind, food| [12.0, 23.5].map(|hour| Animal { food, ..Animal::at(kind, Vec3::ZERO) }.is_tired(hour));
        assert_eq!([Kind::Deer, Kind::Wolf].map(|kind| tired(kind, 0.95)), [[false, true], [true, false]]);
        assert_eq!(tired(Kind::Deer, 0.0), [false; 2]);
    }

    #[test]
    fn knives_are_bad_weapons_and_two_are_a_bit_less_bad() {
        let hurts = |item| hit_with(item).0;
        let of =
            |tool: Tool, metal: Option<Metal>| metal.map_or(tool.of_stone(), |metal| Some(Item::Tool(tool, metal)));
        for metal in [None].into_iter().chain(Metal::ALL.map(Some)) {
            let knife = of(Tool::Knife, metal).expect("there's one of each");
            let (one, two) = (hurts(Some(knife)), hurts(Some(knife)) + second_hurts(knife));
            assert!(hurts(None) < one && one < two && two < 1.5 * one, "{knife:?}: {one}, {two}");
            for weapon in [Tool::Axe, Tool::Spear, Tool::Sword].into_iter().filter_map(|tool| of(tool, metal)) {
                assert!(two < hurts(Some(weapon)), "{knife:?}, {weapon:?}");
            }
        }
    }

    #[test]
    fn metal_hurts_more_than_stone_and_spears_reach_farther() {
        let [spear, sword] = [Tool::Spear, Tool::Sword].map(|tool| hit_with(Some(Item::Tool(tool, Metal::Copper))));
        let stone = hit_with(Some(Item::Spear));
        assert!(spear.0 > stone.0 && spear.1 == stone.1 && spear.1 > sword.1 + 0.5);
        assert_eq!(hits_to_kill(Kind::Beaver, Item::Spear), 1);
    }

    #[test]
    fn a_rat_eats_out_of_wooden_chests_and_crates_beside_it_but_not_out_of_stone_ones() {
        let of_wood = [Block::Chest, Block::BirchChest, Block::Crate].map(|block| (block, true));
        let of_stone = [Block::StoneChest, Block::StoneCrate].map(|block| (block, false));
        for (block, eats) in of_wood.into_iter().chain(of_stone) {
            let mut sim = made::sim(1, 1);
            let mut rat = Animal::at(Kind::Rat, sim.entities.me.player.pos);
            rat.food = 0.1;
            let p = rat.pos.floor().as_ivec3() + IVec3::X;
            sim.world.set(p, block);
            if block.is_chest() {
                let mut chest = crate::Chest::default();
                chest.items.add(Item::Turnip, 5);
                sim.chests.insert(p, chest);
            } else {
                let mut stored = crate::food::Stored::new(Item::Turnip);
                stored.pile.add(crate::food::Batch { rot: 0.0, count: 5 });
                sim.crates.insert(p, stored);
            }
            let left = |sim: &Sim| match sim.chests.get(&p) {
                Some(chest) => chest.items.count(Item::Turnip),
                None => sim.crates[&p].pile.count(),
            };
            // It takes a while to eat a piece.
            for _ in 0..10_000 {
                if left(&sim) < 5 {
                    break;
                }
                sim.turn().raid(&mut rat);
            }
            assert_eq!((left(&sim), rat.food > 0.1), if eats { (4, true) } else { (5, false) }, "{block:?}");
        }
    }

    /// A garden on a field of dirt with a fence around it, and the cell in its middle.
    fn garden() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 1);
        let middle = sim.entities.me.player.pos.floor().as_ivec3();
        fence_in(&mut sim, middle);
        (sim, middle)
    }

    fn fence_in(sim: &mut Sim, middle: IVec3) {
        for (x, z) in (-7..=7).flat_map(|x| (-7..=7).map(move |z| (x, z))) {
            (-4..0).for_each(|y| sim.world.set(middle + IVec3::new(x, y, z), Block::Dirt));
            (0..6).for_each(|y| sim.world.set(middle + IVec3::new(x, y, z), Block::Air));
            if x.abs().max(z.abs()) == 3 {
                sim.world.set(middle + IVec3::new(x, 0, z), Block::Fence);
            }
        }
    }

    #[test]
    fn none_turn_up_in_a_fenced_garden() {
        let (mut sim, middle) = garden();
        let mut turns_up = |kind: Kind, x: i32| {
            let at = paths::center(middle + IVec3::X * x);
            sim.give_place(&Animal::at(kind, at), at.xz()).is_some()
        };
        for kind in [Kind::Rat, Kind::Hare] {
            assert_eq!([0, 2, 5].map(|x| turns_up(kind, x)), [false, false, true], "{kind:?}");
        }
    }

    #[test]
    fn none_turn_up_in_a_garden_of_which_only_half_is_loaded() {
        let mut sim = made::sim(1, 1);
        while !sim.world.is_settled() {
            sim.stream();
        }
        let here = sim.entities.me.player.pos.floor().as_ivec3();
        let is_loaded = |x: &i32| sim.world.is_loaded_at((here + IVec3::X * *x).xz());
        let last = (0..).take_while(is_loaded).last().unwrap();
        let middle = here + IVec3::X * last;
        fence_in(&mut sim, middle);
        let mut turns_up = |x: i32| {
            let at = paths::center(middle + IVec3::X * x);
            sim.give_place(&Animal::at(Kind::Hare, at), at.xz()).is_some()
        };
        assert_eq!([-1, -5].map(&mut turns_up), [false, true]);
    }

    #[test]
    fn none_that_sleep_turn_up_in_a_burrow_in_a_fenced_garden() {
        let (mut sim, middle) = garden();
        sim.time = (sim.time / DAY).floor() * DAY + 0.5 * DAY;
        let home = dig_burrow(&mut sim, middle);
        let at = |x: i32| paths::center(middle + IVec3::X * x);
        let rat = sim.give_place(&Animal::at(Kind::Rat, at(6)), at(6).xz()).expect("there's room");
        assert!(rat.home != Some(home) && (rat.pos - at(0)).x > 3.0, "{:?}", rat.pos - at(0));
    }

    /// A burrow of rats from inside of the garden to under its fence.
    fn dig_burrow(sim: &mut Sim, middle: IVec3) -> IVec3 {
        let way = [(1, 0), (2, -1), (3, -1)].map(|(x, y)| middle + IVec3::new(x, y, 0));
        way.iter().skip(1).for_each(|&p| sim.world.set(p, Block::Air));
        sim.animals.burrows.push(crate::burrows::Burrow::new(Kind::Rat, way.to_vec()));
        way[0]
    }

    #[test]
    fn a_rat_does_not_dig_its_way_out_into_the_garden_next_door() {
        let (mut sim, middle) = garden();
        // They share a fence, and it's by that.
        for (x, z) in (3..=7).flat_map(|x| (-3i32..=3).map(move |z| (x, z))) {
            if x == 7 || z.abs() == 3 {
                sim.world.set(middle + IVec3::new(x, 0, z), Block::Fence);
            }
        }
        let at = paths::center(middle + IVec3::X * 2);
        let gait = Animal::at(Kind::Rat, at).gait();
        let pen = sim.world.paths().pen_around(&gait, at).0.expect("it's shut in");
        let (goals, _) = sim.world.paths().beyond(&gait, at, &pen, BEYOND_UP);
        let is_in = |x: i32, z: i32| goals.contains(&(middle + IVec3::new(x, 0, z)));
        assert!(is_in(0, 5) && !is_in(5, 0) && !is_in(0, 0));
    }

    #[test]
    fn a_rat_digs_out_of_a_cellar() {
        let (mut sim, middle) = garden();
        let cells = |y: std::ops::Range<i32>, far: i32| {
            let flat = (-far..=far).flat_map(move |x| (-far..=far).map(move |z| (x, z)));
            flat.flat_map(move |(x, z)| y.clone().map(move |y| middle + IVec3::new(x, y, z)))
        };
        // 3 blocks high, with 3 of ground over it.
        cells(-8..0, 7).for_each(|p| sim.world.set(p, Block::Dirt));
        cells(-6..-3, 1).for_each(|p| sim.world.set(p, Block::Air));
        cells(0..1, 7).for_each(|p| sim.world.set(p, Block::Air));
        let mut rat = Animal::at(Kind::Rat, paths::center(middle - IVec3::Y * 6));
        let gets_out = (0..60 * 60).any(|_| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            let wanted = sim.turn().dig_out_of_pen(&mut rat).unwrap_or(Vec3::ZERO);
            rat.step(&sim.world, wanted, rat.hops);
            rat.pos.y > middle.y as f32 - 0.1
        });
        assert!(gets_out, "{:?}", rat.pos - paths::center(middle));
    }

    #[test]
    fn a_rat_digs_out_of_a_fenced_garden_unless_it_can_not() {
        for (floor, has_burrow, gets_out) in [
            (Block::Dirt, false, true),
            (Block::Dirt, true, true),
            (Block::Soil, false, true),
            (Block::Stone, false, false),
        ] {
            let (mut sim, middle) = garden();
            for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
                sim.world.set(middle + IVec3::new(x, -1, z), floor);
            }
            if has_burrow {
                dig_burrow(&mut sim, middle);
            }
            sim.animals.spawning = false;
            // They're up at night, and it isn't hungry.
            sim.time = (sim.time / DAY).floor() * DAY + 22.0 / 24.0 * DAY;
            sim.entities.me.player.pos += Vec3::Y * 40.0;
            sim.goes_on = true;
            let rat = Animal::at(Kind::Rat, paths::center(middle));
            sim.entities.animals = vec![Animal { food: 1.0, ..rat }].into();
            let left = (0..60 * 20).any(|_| {
                sim.heal();
                sim.tick(&Input::default());
                let off = (sim.entities.animals[0].pos - paths::center(middle)).with_y(0.0);
                off.abs().max_element() > 3.6
            });
            assert_eq!(left, gets_out, "{floor:?} {has_burrow}");
            if gets_out && !has_burrow {
                // It runs off at once, and doesn't get to closing it before it's far away.
                let rat = &mut sim.entities.animals[0];
                rat.pos = rat.pos + (rat.pos - paths::center(middle)).with_y(0.0).normalize() * 6.0;
                (rat.previous_pos, rat.route) = (rat.pos, None);
                let is_whole = |sim: &Sim| {
                    let floor = (-7..=7).flat_map(|x| (-7..=7).map(move |z| middle + IVec3::new(x, -1, z)));
                    floor.clone().all(|p| sim.world.at(p).is_some_and(Block::is_solid))
                };
                assert!(!is_whole(&sim));
                let hole = middle.as_vec3() + (sim.entities.animals[0].pos - paths::center(middle)).with_y(0.0) * 0.4;
                let closes = (0..60 * 60).any(|tick| {
                    sim.heal();
                    // Nothing caves in near a player, so it has to try again once they leave.
                    let up = if tick < 60 * 15 { 0.0 } else { 40.0 };
                    sim.entities.me.player.pos = Point::from(hole) + Vec3::Y * up;
                    sim.tick(&Input::default());
                    is_whole(&sim)
                });
                assert!(closes, "nobody else gets in by its tunnel");
            }
            assert_eq!(sim.world.at(middle + IVec3::X * 3), Some(Block::Fence));
        }
    }

    #[test]
    fn a_rat_leaves_food_alone_for_a_while_that_it_does_not_get_to_but_not_other_food() {
        let mut sim = made::sim(1, 1);
        let mut rat = Animal::at(Kind::Rat, sim.entities.me.player.pos);
        let p = rat.pos.floor().as_ivec3() + IVec3::X * 5;
        for (x, y, z) in (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))) {
            sim.world.set(p + IVec3::new(x, y, z), Block::Stone);
        }
        sim.world.set(p, Block::Crate);
        let mut stored = crate::food::Stored::new(Item::Turnip);
        stored.pile.add(crate::food::Batch { rot: 0.0, count: 5 });
        sim.crates.insert(p, stored);
        // Whether it goes for food at any time in so many ticks, and how often it looks for a way.
        let raids = |sim: &mut Sim, rat: &mut Animal, ticks: u32| {
            let (mut goes, mut looks) = (false, 0);
            for _ in 0..ticks {
                sim.ticks += 1;
                sim.animals.looks.set(0);
                goes |= sim.turn().raid(rat).is_some();
                looks += u32::from(sim.animals.looks.get() > 0);
            }
            (goes, looks)
        };
        let leaves_it = rat.gives_up_for();
        assert_eq!(raids(&mut sim, &mut rat, leaves_it), (false, 1));
        // It's opened, and the rat finds out in the end.
        (0..=1).for_each(|y| sim.world.set(p + IVec3::new(-1, y, 0), Block::Air));
        assert!(raids(&mut sim, &mut rat, 2 * paths::LOOKS).0);

        let mut rat = Animal::at(Kind::Rat, sim.entities.me.player.pos);
        (0..=1).for_each(|y| sim.world.set(p + IVec3::new(-1, y, 0), Block::Stone));
        assert!(!raids(&mut sim, &mut rat, 1).0);
        sim.turn().drop_item(Item::Turnip, crate::food::Batch { rot: 0.0, count: 1 }, rat.pos + Vec3::NEG_X * 3.0);
        assert!(raids(&mut sim, &mut rat, 2 * paths::LOOKS).0);
    }

    #[test]
    fn what_is_in_a_chest_is_left_when_it_is_broken() {
        let mut sim = made::sim(1, 2);
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(4, 0, 0);
        sim.world.set(p, Block::Chest);
        let mut chest = crate::Chest::default();
        chest.items.add(Item::Rock, 7);
        sim.chests.insert(p, chest);
        sim.turn().dig_out(p);
        assert_eq!((sim.world.at(p), sim.chests.len()), (Some(Block::Air), 0));
        assert!(sim.entities.drops.iter().any(|d| d.item == Item::Rock && d.batch.count == 7));
    }

    #[test]
    fn an_animal_plops_once_as_it_goes_in_and_not_while_it_bobs() {
        let mut ashore = 0.0;
        let mut count = |seconds: f32, wet: bool, deep: bool| {
            (0..(seconds / TICK).round() as usize).filter(|_| plops(&mut ashore, wet, deep)).count()
        };
        let (dry, wades, swims) = ((false, false), (true, false), (true, true));
        // It was in there from the start.
        assert_eq!(count(1.0, swims.0, swims.1), 0);
        assert_eq!(count(DRIES * 1.1, dry.0, dry.1), 0);
        // Not before it's deep.
        assert_eq!(count(3.0, wades.0, wades.1), 0);
        assert_eq!(count(3.0, swims.0, swims.1), 1);
        for _ in 0..10 {
            assert_eq!(count(DRIES * 0.5, dry.0, dry.1) + count(0.1, swims.0, swims.1), 0);
        }
        assert_eq!(count(3.0, wades.0, wades.1) + count(1.0, swims.0, swims.1), 0, "it never left the water");
    }

    #[test]
    fn prey_tires() {
        let fast = Kind::Deer.speed();
        assert_eq!(flees_at(Kind::Deer, fast, 1.0), fast);
        assert!(flees_at(Kind::Deer, fast, 0.0) < 0.6 * fast);
    }

    #[test]
    fn it_keeps_to_the_way_it_flees_unless_that_leads_back_to_what_it_runs_from() {
        assert_eq!([0.1, 0.5, 1.5].map(|seconds| flees_on(true, seconds)), [true, true, false]);
        assert_eq!([0.1, 0.5, 1.5].map(|seconds| flees_on(false, seconds)), [true, false, false]);
        let [at, next, end] = [0.0, 2.0, 8.0].map(|x| Point::from(Vec3::X * x));
        // Behind it, right on its way, and past the end of that.
        let leads_off = [-3.0, 3.0, 9.0].map(|x| leads_off(Point::from(Vec3::X * x), at, next, end));
        assert_eq!(leads_off, [true, false, false]);
    }

    #[test]
    fn a_hare_is_not_sent_back_on_its_way_through_its_burrow() {
        let mut sim = made::sim(1, 3);
        (sim.animals.spawning, sim.time) = (false, DAY / 2.0);
        made::settle(&mut sim);
        let near = sim.entities.me.player.pos + Vec3::X * 20.0;
        let (home, bed) = sim.settle(Kind::Hare, near).expect("there's room");
        let mut hare = Animal { food: 1.0, home: Some(home), ..Animal::at(Kind::Hare, paths::center(home)) };
        let gait = hare.gait();
        hare.pick(&sim.world, &gait, Aim::Anywhere, sim.ticks + STROLL_TICKS, |p, _| -paths::center(p).distance(bed));
        sim.entities.animals.push(hare);
        let ever = |sim: &mut Sim, is_there: &dyn Fn(Point) -> bool| {
            (0..15 * 60).any(|_| {
                sim.tick(&Input::default());
                is_there(sim.entities.animals[0].pos)
            })
        };
        assert!(ever(&mut sim, &|at| at.distance(bed) < 0.6));
        // And out again, wherever it strolls from there.
        assert!(ever(&mut sim, &|at| at.y >= home.y as f32));
    }

    #[test]
    fn mothers_that_hunt_know_how_much_room_their_young_have() {
        let mut sim = made::sim(1, 1);
        let new = |food: f32, life: Life| Animal { food, life, ..Animal::at(Kind::Eagle, sim.entities.me.player.pos) };
        let young = |food: f32| new(food, Life { id: 0, ..Life::born(5, false, None) });
        sim.entities.animals = vec![new(0.4, Life { id: 5, ..Life::default() }), young(0.4), young(0.7)].into();
        let room = sim.look_around().young_room;
        assert!(room.len() == 1 && (room[&5] - 0.9).abs() < 1e-6, "{room:?}");
    }

    #[test]
    fn a_bear_without_a_cub_warns_and_then_leaves_unless_its_hungry() {
        let mut sim = made::sim(1, 3);
        (sim.animals.spawning, sim.time) = (false, DAY / 2.0);
        made::settle(&mut sim);
        // One that isn't bold.
        let is_shy = |n: &u32| !standoff::attacks(false, Random(*n).next());
        sim.animals.random = Random((0..).find(is_shy).expect("most are"));
        let at = sim.world.place_to_stand(sim.entities.me.player.pos + Vec3::X * 9.0).expect("there's room");
        let close = Creature::player(sim.those_up().next().expect("there's a player"));
        let warns = |food| {
            let mut bear = Animal { food, ..Animal::at(Kind::Bear, at) };
            // As in `tick_bear`.
            let danger = Some(close).filter(|_| !bear.is_after_players(sim.time));
            matches!(sim.turn().bear_does(&mut bear, (None, danger), &[close], &[]), BearDoes::Warns(_))
        };
        assert_eq!([0.9, 0.6, 0.4].map(warns), [true, true, false]);
        sim.entities.animals.push(Animal { food: 0.9, ..Animal::at(Kind::Bear, at) });
        let mut far_after = |seconds: u32| {
            (0..seconds * 60).for_each(|_| sim.tick(&Input::default()));
            assert_eq!(sim.entities.me.player.health, 100.0);
            sim.entities.animals[0].pos.distance(sim.entities.me.player.pos)
        };
        let (warns, leaves) = (far_after(8), far_after(7));
        assert!(warns < BEAR_WARNS && leaves > BEAR_WARNS + 5.0, "{warns} {leaves}");
    }

    #[test]
    fn hungry_wolves_and_bears_hunt_players_that_they_notice_at_any_time_of_year() {
        let mut sim = made::sim(1, 3);
        made::settle(&mut sim);
        let at = sim.world.place_to_stand(sim.entities.me.player.pos + Vec3::X * 12.5).expect("there's room");
        let player = Creature::player(sim.those_up().next().expect("there's a player"));
        let mut hunts = |kind: Kind, food: f32, tame: bool, noise: f32| {
            let mut animal = Animal { food, ..Animal::at(kind, at) };
            animal.life.tame = tame;
            let others = [Creature { noise, ..player }];
            // By day, in spring and in winter.
            let does = [0.5, 10.5].map(|day| {
                sim.time = day * DAY;
                if kind == Kind::Bear {
                    matches!(sim.turn().bear_does(&mut animal, (None, None), &others, &[]), BearDoes::Hunts(_))
                } else {
                    matches!(sim.turn().wolf_does(&mut animal, (None, None), &others, &[]), WolfDoes::Hunts(_))
                }
            });
            assert_eq!(does[0], does[1], "{kind:?} {food}");
            does[0]
        };
        for kind in [Kind::Wolf, Kind::Bear] {
            assert!(hunts(kind, 0.4, false, player.noise) && !hunts(kind, 0.95, false, player.noise), "{kind:?}");
            assert!(!hunts(kind, 0.55, false, player.noise), "{kind:?} isn't quite hungry");
            assert!(!hunts(kind, 0.4, false, player.noise / 2.0), "{kind:?} doesn't notice who crouches there");
        }
        assert!(!hunts(Kind::Wolf, 0.4, true, player.noise), "it's tame");
    }

    #[test]
    fn what_was_bitten_before_its_turn_is_only_scared_after_it() {
        let mut deer = Animal::at(Kind::Deer, Vec3::ZERO);
        for scared in [6.0, 0.4] {
            deer.fear = scared;
            deer.put_off_scare(0.0, 7);
        }
        deer.get_scared(7);
        assert_eq!(deer.fear, 0.0);
        deer.get_scared(8);
        assert_eq!((deer.fear, deer.scare), (6.0, None));
    }

    /// One with this `id`.
    fn known(id: u32, mut animal: Animal) -> Animal {
        animal.id = id;
        animal
    }

    #[test]
    fn a_hungry_bear_hunts_even_if_a_wolf_is_near() {
        let (mut sim, top) = at_noon();
        let middle = paths::center(top);
        let deer = Creature::animal(&known(1, Animal::at(Kind::Deer, middle + Vec3::X * 8.0)));
        let mut wolf = known(2, Animal::at(Kind::Wolf, middle + Vec3::NEG_X * 8.0));
        for tame in [false, true] {
            wolf.life.tame = tame;
            let wolf = Creature::animal(&wolf);
            let mut does = |food| {
                let mut bear = Animal { food, ..Animal::at(Kind::Bear, middle) };
                bear.on_ground = true;
                sim.turn().bear_does(&mut bear, (None, Some(wolf)), &[wolf], &[deer])
            };
            assert!(matches!(does(0.2), BearDoes::Hunts(_)), "tame: {tame}");
            assert!(matches!(does(0.95), BearDoes::Warns(_)), "a fed one warns the wolf, tame: {tame}");
        }
    }

    /// Put stone around whoever stands here.
    fn wall_in(sim: &mut Sim, feet: IVec3) {
        let around = (-1..=1).flat_map(|x| (-1..=2).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z))));
        for off in around.filter(|off| *off != IVec3::ZERO && *off != IVec3::Y) {
            sim.world.set(feet + off, Block::Stone);
        }
    }

    #[test]
    fn hungry_wolves_and_bears_leave_a_player_in_a_stone_hut_for_a_deer() {
        for kind in [Kind::Wolf, Kind::Bear] {
            let (mut sim, top) = at_noon();
            let middle = paths::center(top);
            sim.entities.me.player.pos = middle + Vec3::X * 5.0;
            let feet = sim.entities.me.player.pos.floor().as_ivec3();
            wall_in(&mut sim, feet);
            let deer = Animal::at(Kind::Deer, middle + Vec3::NEG_X * 7.0);
            let at = deer.pos;
            sim.entities.animals = vec![Animal { food: 0.2, ..Animal::at(kind, middle) }, deer].into();
            let caught = (0..30 * crate::TICK_RATE as u32).any(|_| {
                sim.ticks += 1;
                sim.tick_animals();
                let Some(deer) = sim.entities.animals.get_mut(1) else { return true };
                // It doesn't run off.
                deer.pos = at;
                deer.is_dead()
            });
            assert!(caught, "{kind:?}");
        }
    }

    #[test]
    fn hungry_wolves_and_bears_go_for_the_nearest_player_that_they_get_to() {
        for kind in [Kind::Wolf, Kind::Bear] {
            let (mut sim, top) = at_noon();
            let middle = paths::center(top);
            sim.entities.me.player.pos = middle + Vec3::X * 3.0;
            let feet = sim.entities.me.player.pos.floor().as_ivec3();
            wall_in(&mut sim, feet);
            let inside = Creature::player(sim.those_up().next().expect("there's a player"));
            let off = Vec3::NEG_X * 9.0;
            let who = Who::Player(PlayerId(7));
            let outside = Creature { who, pos: inside.pos + off, seen_at: inside.seen_at + off, ..inside };
            let mut hunter = Animal { food: 0.3, ..Animal::at(kind, middle) };
            hunter.on_ground = true;
            assert!(sim.turn().quarry_of(&mut hunter, &[], &[inside, outside]).is_some());
            assert!(hunter.hunts == Some(who), "{kind:?}");
        }
    }

    #[test]
    fn hungry_wolves_and_bears_pick_only_whom_they_notice_and_whoever_is_where_they_go() {
        for kind in [Kind::Wolf, Kind::Bear] {
            let (mut sim, top) = at_noon();
            let middle = paths::center(top);
            sim.entities.me.player.pos = middle + Vec3::X * 9.0;
            let player = Creature::player(sim.those_up().next().expect("there's a player"));
            let deer = |x: f32| Creature::animal(&known(1, Animal::at(Kind::Deer, middle + Vec3::X * x)));
            let new = || {
                let mut hunter = Animal { food: 0.2, ..Animal::at(kind, middle) };
                hunter.on_ground = true;
                hunter
            };

            let mut hunter = new();
            let crouched = Creature { noise: player.noise / 2.0, ..player };
            assert!(sim.turn().quarry_of(&mut hunter, &[deer(8.0)], &[crouched]).is_some());
            // It's still on its way to where the deer was.
            assert!(sim.turn().quarry_of(&mut hunter, &[deer(14.0)], &[crouched]).is_some());
            assert!(hunter.hunts == Some(deer(0.0).who), "{kind:?} doesn't know of the player");

            let mut hunter = new();
            sim.animals.looks.set(0);
            assert!(sim.turn().quarry_of(&mut hunter, &[deer(10.0)], &[player]).is_some());
            assert!(hunter.hunts == Some(player.who), "{kind:?}: the player is nearer than the deer beside them");
        }
    }

    #[test]
    fn a_stroll_that_gets_nowhere_is_given_up() {
        let mut world = made::world(1, 1);
        let top = world.prepare(0, 0);
        let (mut hare, mut random) = (Animal::at(Kind::Hare, top), Random(1));
        for start in [0, 5000] {
            hare.stroll(&world, start, &mut random);
            assert!(hare.is_under_way(Aim::Anywhere));
            hare.until_turn = 0.0;
            assert!(!hare.sets_off(start) && !hare.sets_off(start + STROLL_TICKS - 1));
            assert!(hare.clone().sets_off(start + STROLL_TICKS));
        }
        // Loaded again, where ticks start over.
        assert!(hare.sets_off(0));
    }

    #[test]
    fn an_animal_asleep_in_its_burrow_is_at_home_once_loaded() {
        let mut sim = made::sim(1, 3);
        (sim.animals.spawning, sim.time) = (false, DAY * 23.5 / 24.0);
        made::settle(&mut sim);
        let near = sim.entities.me.player.pos + Vec3::X * 20.0;
        let (home, bed) = sim.settle(Kind::Hare, near).expect("there's room");
        sim.entities.animals.push(Animal { food: 1.0, asleep: true, home: Some(home), ..Animal::at(Kind::Hare, bed) });
        let mut loaded = made::load(&sim.save(), 3).unwrap();
        loaded.animals.spawning = false;
        (0..5).for_each(|_| loaded.tick(&Input::default()));
        let hare = &loaded.entities.animals[0];
        assert!(hare.asleep && hare.home == Some(home) && !hare.is_prey());
    }

    #[test]
    fn a_new_block_is_dug_from_the_start() {
        let mut sim = made::sim(1, 2);
        sim.animals.spawning = false;
        let p = sim.entities.me.player.pos.floor().as_ivec3() + IVec3::new(3, 2, 0);
        sim.world.set(p, Block::Dirt);
        let mut wolf = Animal::at(Kind::Wolf, sim.entities.me.player.pos);
        sim.turn().dig_through(&mut wolf, p);
        sim.tick(&Input::default());
        assert!(sim.animals.dug.contains_key(&p));
        sim.world.set(p, Block::Air);
        sim.tick(&Input::default());
        assert!(!sim.animals.dug.contains_key(&p));
    }

    #[test]
    fn prey_goes_on_with_what_it_does_until_it_is_scared_or_its_time_to_choose() {
        let chooses = |doing: Doing, afraid, ticks| doing.chooses((Kind::Deer, 0.5), afraid, ticks);
        assert_eq!((1..=CHOOSES).filter(|t| chooses(Doing::Eats, false, *t)).count(), 1);
        assert!(chooses(Doing::Eats, true, 1) && chooses(Doing::Flees, false, 1));
        assert!(!chooses(Doing::Flees, true, 1) && !chooses(Doing::Eats, false, 1));
        let first = |kind| Doing::all(kind, true).next();
        assert_eq!(first(Kind::Squirrel), Some(Doing::RunsUpTree));
        assert_eq!(first(Kind::Beaver), Some(Doing::GoesToLodge));
    }

    #[test]
    fn a_hungry_deer_goes_to_eat_and_runs_as_soon_as_its_scared() {
        let (mut sim, top) = at_noon();
        let shrub = top + IVec3::X * 4;
        sim.world.set(shrub, Block::Shrub);
        sim.world.find_plants(ChunkPos::of_block(shrub.x, shrub.z));
        let mut deer = Animal::at(Kind::Deer, paths::center(top));
        deer.food = 0.1;
        let mut tick = |deer: &mut Animal| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.turn().tick_prey(deer, &[]);
            deer.doing
        };
        assert_eq!(tick(&mut deer), Some(Doing::Eats));
        deer.fear = 1.0;
        assert_eq!(tick(&mut deer), Some(Doing::Flees));
        deer.fear = 0.0;
        assert_eq!(tick(&mut deer), Some(Doing::Eats));
    }

    /// Make it level and open around here, with nothing to eat.
    fn clear_around(sim: &mut Sim, top: IVec3) {
        for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            sim.world.set(top + IVec3::new(x, -1, z), Block::Stone);
            (0..4).for_each(|y| sim.world.set(top + IVec3::new(x, y, z), Block::Air));
        }
        let chunks: Vec<_> = ChunkPos::of_block(top.x, top.z).around(1).collect();
        chunks.into_iter().for_each(|pos| sim.world.find_plants(pos));
    }

    fn grow(sim: &mut Sim, grass: IVec3) {
        sim.world.set(grass, Block::TallGrass3);
        sim.world.find_plants(ChunkPos::of_block(grass.x, grass.z));
    }

    fn fill_crate(sim: &mut Sim, p: IVec3, item: Item) {
        sim.world.set(p, Block::Crate);
        let mut stored = crate::food::Stored::new(item);
        stored.pile.add(crate::food::Batch { rot: 0.0, count: 5 });
        sim.crates.insert(p, stored);
    }

    #[test]
    fn animals_eat_the_nearest_whether_it_was_sown_or_grows_wild() {
        for (sown, wild) in [(2, 5), (5, 2)] {
            let (mut sim, top) = at_noon();
            clear_around(&mut sim, top);
            let (crop, grass) = (top - IVec3::X * sown, top + IVec3::X * wild);
            grow(&mut sim, grass);
            sim.world.set(crop, Block::Barley1);
            sim.crops.insert(crop, Default::default());
            for kind in [Kind::Hare, Kind::Rat, Kind::Chipmunk, Kind::Deer, Kind::Bear] {
                sim.animals.looks.set(0);
                let mut animal = Animal { food: 0.1, ..Animal::at(kind, paths::center(top)) };
                let nearest = if sown < wild { crop } else { grass };
                assert_eq!(sim.turn().find_meal(&mut animal), Some((nearest, Meal::Plant)), "{kind:?}");
            }
        }
    }

    #[test]
    fn animals_dig_deep_for_a_crop_only_if_there_is_nothing_easier() {
        for has_grass in [true, false] {
            let (mut sim, top) = at_noon();
            clear_around(&mut sim, top);
            let (crop, grass) = (top - IVec3::X * 2, top + IVec3::X * 5);
            sim.world.set(crop, Block::Barley1);
            sim.world.set_layers(crop, 6);
            sim.crops.insert(crop, Default::default());
            if has_grass {
                grow(&mut sim, grass);
            }
            let mut hare = Animal { food: 0.1, ..Animal::at(Kind::Hare, paths::center(top)) };
            sim.animals.looks.set(0);
            let best = if has_grass { grass } else { crop };
            assert_eq!(sim.turn().find_meal(&mut hare), Some((best, Meal::Plant)));
        }
    }

    #[test]
    fn a_hare_leaves_crops_as_often_as_grass_and_a_deer_never() {
        let (mut sim, top) = at_noon();
        clear_around(&mut sim, top);
        let mut goes = |kind: Kind, plant: Block| {
            let mut animal = Animal::at(kind, paths::center(top));
            let gone = (0..400).filter(|_| {
                sim.world.set(top, plant);
                sim.world.find_plants(ChunkPos::of_block(top.x, top.z));
                assert!(sim.eat_meal(&mut animal, (top, Meal::Plant)).kcal() > 0.0);
                sim.world.at(top) == Some(Block::Air)
            });
            gone.count() as f32 / 400.0
        };
        for plant in [Block::Barley1, Block::TallGrass3] {
            assert!((goes(Kind::Hare, plant) - Kind::Hare.uses_up()).abs() < 0.1, "{plant:?}");
            assert_eq!(goes(Kind::Deer, plant), 1.0, "{plant:?}");
        }
    }

    #[test]
    fn a_bite_is_one_plant_at_most_and_bigger_animals_are_done_with_it_sooner() {
        let (mut sim, top) = at_noon();
        let mut last = f32::INFINITY;
        for kind in [Kind::Rat, Kind::Hare, Kind::Deer, Kind::Moose] {
            clear_around(&mut sim, top);
            [top, top + IVec3::X].into_iter().for_each(|p| grow(&mut sim, p));
            let (meal, grass) = ((top, Meal::Plant), Block::TallGrass3.worth());
            let part = sim.part_of_bite(kind, meal);
            let eaten = sim.eat_meal(&mut Animal::at(kind, paths::center(top)), meal).kcal();
            assert!((eaten - kind.bite_of_plants().min(grass)).abs() < 0.01, "{kind:?} ate {eaten}");
            assert!((part - eaten / kind.bite_of_plants()).abs() < 0.01, "{kind:?} takes {part} of a bite's time");
            assert!(part < last && sim.world.at(top + IVec3::X) == Some(Block::TallGrass3), "{kind:?}");
            last = part;
        }
    }

    #[test]
    fn animals_only_go_for_what_is_stored_if_nothing_grows_nearer_that_they_get_to() {
        for (kind, item, goes) in
            [(Kind::Rat, Item::Turnip, Doing::Raids), (Kind::Deer, Item::Fiber, Doing::EatsFodder)]
        {
            for (stored, wild, walled, expected) in
                [(3, 6, false, goes), (6, 3, false, Doing::Eats), (6, 3, true, goes)]
            {
                let (mut sim, top) = at_noon();
                clear_around(&mut sim, top);
                let grass = top + IVec3::X * wild;
                fill_crate(&mut sim, top - IVec3::X * stored, item);
                grow(&mut sim, grass);
                if walled {
                    let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z)));
                    for p in around.filter(|p| *p != IVec3::ZERO) {
                        (0..3).for_each(|y| sim.world.set(grass + p + IVec3::Y * y, Block::Stone));
                    }
                }
                let mut animal = Animal { food: 0.1, ..Animal::at(kind, paths::center(top)) };
                animal.life.tame = kind == Kind::Deer;
                // It has to find out that it doesn't get there, and chooses again after that.
                for _ in 0..3 * CHOOSES {
                    sim.ticks += 1;
                    sim.animals.looks.set(0);
                    sim.turn().tick_prey(&mut animal, &[]);
                    if animal.doing == Some(expected) {
                        break;
                    }
                    assert!(walled, "{kind:?} does {:?}, not {expected:?}", animal.doing);
                }
                assert_eq!(animal.doing, Some(expected), "{kind:?}, {stored}, {wild}, {walled}");
            }
        }
    }

    #[test]
    fn an_animal_that_decides_less_often_is_afraid_for_as_long_and_moves_in_every_tick() {
        assert!(CHOOSES.is_multiple_of(DECIDES));
        let (mut sim, top) = at_noon();
        let mut deer = Animal::at(Kind::Deer, paths::center(top) + Vec3::Y);
        (deer.food, deer.fear, deer.flees_from) = (1.0, 2.0, paths::center(top) + Vec3::X);
        sim.entities.animals = vec![deer].into();
        // Nobody else is there to run from.
        sim.entities.me.player.pos.x -= 40.0;
        let all = 1.5 * crate::TICK_RATE;
        let (mut decided, mut stood) = (0, 0);
        for _ in 0..all as u32 {
            sim.ticks += 1;
            sim.tick_animals();
            let deer = &sim.entities.animals[0];
            decided += u32::from(deer.went_on == 0);
            stood += u32::from(deer.pos == deer.previous_pos);
        }
        let left = sim.entities.animals[0].fear;
        assert!((left - 0.5).abs() < 2.5 * TICK, "it's afraid for {left} s more");
        assert!(decided <= all as u32 / DECIDES + 2, "it decided {decided} times in {all} ticks");
        assert!(stood < 10, "it stood in {stood} of {all} ticks");
    }

    #[test]
    fn all_animals_are_looked_at_again_once_they_decide_and_at_once_if_one_comes_or_dies() {
        let mut sim = crate::made::sim(1, 1);
        (sim.animals.spawning, sim.time) = (false, 1.5 * DAY);
        let middle = paths::center(sim.world.prepare(0, 0).floor().as_ivec3());
        sim.entities.me.player.pos.x -= 40.0;
        let hare = |x: f32| Animal::at(Kind::Hare, middle + Vec3::X * x);
        sim.entities.animals = vec![hare(0.0), hare(3.0)].into();
        let mut tick = |change: fn(&mut crate::List<Animal>, Animal)| {
            change(&mut sim.entities.animals, hare(6.0));
            sim.ticks += 1;
            let looks = sim.looks_again();
            sim.tick_animals();
            let game: Vec<_> = sim.animals.others.prey[0].iter().filter_map(|c| c.who.as_animal()).collect();
            (looks, game)
        };
        assert!(tick(|_, _| ()).0, "nobody has looked yet");
        let looked = (0..DECIDES * 4).filter(|_| tick(|_, _| ()).0).count();
        assert_eq!(looked, 4);
        // Up to just before the next time anyway.
        while !tick(|_, _| ()).0 {}
        assert_eq!(tick(|all, new| all.push(new)), (true, vec![1, 2, 3]));
        while !tick(|_, _| ()).0 {}
        assert_eq!(tick(|all, _| all[0].health = 0.0), (true, vec![2, 3]));
        while !tick(|_, _| ()).0 {}
        assert_eq!(tick(|all, _| all.swap(0, 2)), (true, vec![3, 2]));
        while !tick(|_, _| ()).0 {}
        assert!(tick(|all, new| all.push(Animal { kind: Kind::Bear, asleep: true, ..new })).0);
        while !tick(|_, _| ()).0 {}
        assert!(tick(|all, _| all[3].asleep = false).0, "a bear woke up");
    }

    #[test]
    fn a_wolf_keeps_apart_from_others_but_not_from_where_it_just_was() {
        let mut wolf = Animal::at(Kind::Wolf, Vec3::ZERO);
        wolf.id = 7;
        let behind = wolf.pos + Vec3::NEG_X * 0.2;
        assert_eq!(wolf.keeps_apart(&[(7, behind)]), Vec3::ZERO);
        assert!((wolf.keeps_apart(&[(7, behind), (8, behind)]) - Vec3::X * 2.0).length() < 1e-4);
        assert_eq!(wolf.keeps_apart(&[(8, wolf.pos + Vec3::NEG_X)]), Vec3::ZERO);
    }

    #[test]
    fn a_wolf_that_wakes_up_to_hunt_decides_less_often_too() {
        let (mut sim, top) = at_noon();
        let middle = paths::center(top);
        sim.entities.me.player.pos.x -= 40.0;
        let mut wolf = Animal::at(Kind::Wolf, middle);
        (wolf.food, wolf.asleep, wolf.is_idle) = (0.1, true, true);
        sim.entities.animals = vec![wolf, Animal::at(Kind::Hare, middle + Vec3::X * 4.0)].into();
        let decided = (0..30).filter(|_| {
            sim.ticks += 1;
            sim.tick_animals();
            sim.entities.animals[0].went_on == 0
        });
        let decided = decided.count();
        assert!(sim.entities.animals[0].hunts.is_some());
        assert!(decided < 20, "it decided {decided} times in 30 ticks");
    }

    #[test]
    fn a_calm_deer_does_nothing_most_of_the_time_until_its_scared() {
        assert!(CHOOSES.is_multiple_of(LISTENS));
        let (mut sim, top) = at_noon();
        let mut deer = Animal::at(Kind::Deer, paths::center(top));
        deer.food = 1.0;
        let mut tick = |deer: &mut Animal| {
            sim.ticks += 1;
            sim.animals.looks.set(0);
            sim.turn().tick_prey(deer, &[]);
            deer.skipped > 0
        };
        let all = 60 * crate::TICK_RATE as u32;
        let idle = (0..all).filter(|_| tick(&mut deer)).count() as u32;
        assert!(idle > all / 3, "{idle} of {all} ticks");
        while !tick(&mut deer) {}
        deer.fear = 1.0;
        tick(&mut deer);
        assert_eq!(deer.doing, Some(Doing::Flees), "at once");
    }

    #[test]
    fn moose_stroll_faster_than_others_and_beavers_slower_and_no_young_has_to_run_to_keep_up() {
        for kind in Kind::ALL {
            let mut young = Animal::at(kind, Vec3::ZERO);
            young.life.age = 0.0;
            assert!(HEADS_ON * kind.strolls() < young.speed(), "{kind:?}");
            assert!(kind == Kind::Moose || kind.strolls() < Kind::Moose.strolls(), "{kind:?}");
            assert!(kind == Kind::Beaver || kind.strolls() > Kind::Beaver.strolls(), "{kind:?}");
        }
    }

    #[test]
    fn it_looks_for_all_food_again_if_it_did_something_else_meanwhile() {
        assert_eq!([100, 100 + CHOOSES, 100 + 10 * CHOOSES].map(|ticks| looks_on((2, 100), ticks)), [2, 2, 0]);
    }
}
