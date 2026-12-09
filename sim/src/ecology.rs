//! Populations of animals: they eat, breed, starve and wander everywhere the player has been near, also while
//! they're away. Far from the player that's simulated simply, in long steps.

use crate::animals::{Kind, Random};
use crate::beavers;
use crate::chunk::SIZE;
use crate::climate::{Season, WINTER, YEAR, season};
use crate::fish;
use crate::forage;
use crate::geese;
use crate::generate::{self, TREE_CELL};
use crate::hash::{HashMap, HashSet};
use crate::lodges::Lodges;
use crate::raptors;
use crate::salmon;
use crate::snow::{Past, settled};
use crate::young::Life;
use crate::{DAY, Land, Weather};
use glam::{IVec3, Vec2, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Seconds between steps.
const STEP: f64 = DAY / 32.0;
/// How many days that is.
const DAYS: f32 = (STEP / DAY) as f32;
/// Plants and trees are counted in square areas this wide, in blocks.
pub(crate) const AREA: f32 = 64.0;
/// How far around the player land gets animals, in areas.
const KNOWN: i32 = 7;

/// About how many plants that animals eat grow where the most do.
const RICHEST: f32 = 3500.0;
/// How much a plant feeds, and the bark and twigs of a tree. A hare needs a bit less than 1 a day.
pub(crate) const PLANT: f32 = 0.08;
pub(crate) const TREE: f32 = 0.35;
/// How many warm days they take to grow back.
pub(crate) const PLANT_REGROWS: f32 = 3.0;
pub(crate) const TREE_REGROWS: f32 = 4.0;
/// How much what lives in water that fish eat feeds, under each block of its surface.
const MORSEL: f32 = 0.002;
/// How many days it takes to grow back while it's freezing.
const COLD_REGROWS: f32 = 12.0;
/// How much of what they'd need otherwise fish use up in winter, when they're sluggish.
const SLUGGISH: f32 = 0.5;
/// How likely a fish gets to other water in a step, as eggs do on the feet of birds, or a beaver moves there, and how
/// far, in blocks.
const STRAYS: f32 = 0.01;
const STRAYS_FAR: f32 = 160.0;
/// An animal finds half as many plants as it could when only this much of them is left, and half as many trees
/// when this many are.
const SCARCE: f32 = 0.15;
const FEW_TREES: f32 = 10.0;
/// With this much fat on it, an animal stops eating, and a beaver.
const FULL: f32 = 0.97;
const BEAVER_FULL: f32 = 0.85;
/// How many times what it needs an animal eats, at most.
const FEAST: f32 = 3.0;
/// Animals with less food in them than this eat bark and twigs, and how many times what they need, at most.
pub(crate) const EATS_BARK: f32 = 0.6;
const BARK_FEAST: f32 = 1.5;
/// Animals fatter than this have young, in season. Being born takes some of it.
const BREEDS: f32 = 0.7;
const BIRTH: f32 = 0.35;
/// Wolves with less food in them than this hunt.
pub(crate) const PECKISH: f32 = 0.85;
/// Those with less than this also go for the player, and smell them from this far away, in blocks.
pub(crate) const HUNGRY: f32 = 0.75;
const SMELLS_PLAYER: f32 = 400.0;
/// How likely a wolf catches each animal around it in a step.
const CATCHES: f32 = 0.005;
const FEW: f32 = 12.0;
/// The same for an owl.
const OWL_CATCHES: f32 = 0.02;
/// How likely a hare gets away from an owl or an eagle.
const HARE_ESCAPES: f32 = 0.75;
/// How many old trees an area has that owls like best.
const MANY_OLD: f32 = 30.0;
/// How many wolves make a full pack, and how far they follow each other, in blocks.
const PACK: usize = 5;
const FOLLOWS: f32 = 200.0;
/// How many of the animals that get to the edge of the land that's simulated go on.
const LEAVES: f32 = 0.1;
/// How much of its health a fed animal heals in a day.
const HEALS: f32 = 0.5;

/// How much a bush of berries feeds a bear, and with how few left in an area it finds only half of what it could.
pub(crate) const BERRIES: f32 = 0.12;
/// How many warm days berries that bears ate take to grow back.
const BERRY_REGROWS: f32 = 12.0;
const FEW_BERRIES: f32 = 20.0;
/// How full a deer makes a bear, of what it makes wolves; and how likely a bear catches one, of how likely a wolf does.
const BEAR_SHARE: f32 = 0.3;
const BEAR_CATCHES: f32 = 0.4;
/// A bear hunts when it's this much less fat than it usually is.
const CRAVES: f32 = 0.1;
/// How much being born takes of a bear's fat, and how fat one must be.
const BEAR_BIRTH: f32 = 0.1;
const BEAR_BREEDS: f32 = 0.6;
/// How fat bears usually are on a day of the year. That's their food: it lasts them through winter.
const BEAR_FAT: [(f32, f32); 5] = [(0.0, 0.75), (3.0, 0.97), (6.0, 0.97), (12.33, 0.42), (16.0, 0.75)];
/// How far off a bear knows a cave to hibernate in, in blocks.
pub(crate) const KNOWS_CAVE: f32 = 100.0;

/// Animals that hibernate do if they're at least this fat as winter starts, which takes this many days. How many of
/// them are that fat on land that's new; how much of what they'd need otherwise they use up; and with how little food
/// left they get up early.
const FAT: f32 = 0.7;
const TURNS_IN: f64 = 1.0;
const USUALLY_FAT: f32 = 0.9;
const DORMANT: f32 = 0.1;
/// The same for a bear, which must be fatter, and comes out thin.
const BEAR_IS_FAT: f32 = 0.75;
const BEAR_DORMANT: f32 = 0.52;
/// The same in autumn, when they live off what they hoarded.
const HOARD: f32 = 0.6;
const EMPTY: f32 = 0.12;

/// How many trees there are in an area that's all woods.
const WOODS: f32 = 80.0;

/// How likely a beaver gets away from wolves, how many times what it needs it eats of what it stored, at most, and how
/// far from the player it fells trees without being seen, in blocks.
const ESCAPES: f32 = 0.5;
const STORED_FEAST: f32 = 1.1;
const UNSEEN: f32 = 100.0;

/// How many kinds have `Kind::tidbits`.
pub(crate) const TIDBITS: usize = 5;

const KINDS: usize = Kind::ALL.len();

/// How land usually is on a day of the year: how many of each of `Kind::ALL` there are in the richest area, fish in one
/// that's all water, or beavers in one with the most shore, songbirds in one that's all woods, how many of its trees have their bark, and how well fed they are.
const USUAL: [(f32, [f32; KINDS], f32, f32); 5] = [
    (0.0, [1.1, 1.5, 0.6, 0.1, 0.6, 0.9, 1.1, 0.1, 7.0, 1.0, 0.2, 0.06, 3.2, 6.0, 0.5, 3.0], 0.7, 0.9),
    (3.0, [1.2, 2.0, 0.65, 0.1, 0.8, 1.0, 1.3, 0.1, 8.0, 1.1, 0.22, 0.06, 3.4, 6.0, 0.5, 3.3], 0.8, 0.95),
    (9.0, [0.5, 0.8, 0.55, 0.1, 0.6, 0.7, 0.8, 0.1, 5.5, 0.9, 0.2, 0.06, 2.5, 6.0, 0.5, 2.7], 0.5, 0.5),
    (12.5, [0.25, 0.4, 0.3, 0.1, 0.5, 0.4, 0.5, 0.1, 4.5, 0.8, 0.18, 0.05, 1.1, 6.0, 0.5, 2.3], 0.4, 0.4),
    (16.0, [1.1, 1.5, 0.6, 0.1, 0.6, 0.9, 1.1, 0.1, 7.0, 1.0, 0.2, 0.06, 3.2, 6.0, 0.5, 3.0], 0.7, 0.9),
];

impl Kind {
    /// How many days it lives without eating.
    pub(crate) fn endures(self) -> f32 {
        match self {
            Kind::Hare => 4.5,
            Kind::Grouse | Kind::Jay | Kind::Songbird | Kind::Goose | Kind::Perch => 4.0,
            Kind::Rat | Kind::Chipmunk => 3.0,
            Kind::Deer | Kind::Wolf | Kind::Owl => 5.0,
            Kind::Eagle => 6.0,
            // Fat, as there's less to eat by water.
            Kind::Beaver => 8.0,
            Kind::Salmon => 6.0,
            // It mostly lurks.
            Kind::Pike => 8.0,
            Kind::Bear => 6.0,
        }
    }

    /// How much it needs to eat in a day.
    pub(crate) fn grazes(self) -> f32 {
        match self {
            Kind::Hare => 0.7,
            Kind::Grouse => 0.15,
            Kind::Rat | Kind::Chipmunk | Kind::Jay | Kind::Songbird | Kind::Perch | Kind::Salmon => 0.1,
            Kind::Beaver => 0.5,
            Kind::Deer => 2.5,
            // Geese find enough as long as they're here.
            Kind::Wolf | Kind::Owl | Kind::Eagle | Kind::Goose | Kind::Pike => 0.0,
            Kind::Bear => 1.5,
        }
    }

    /// Whether it sleeps through winter, if it's fat enough.
    pub(crate) fn hibernates(self) -> bool {
        matches!(self, Kind::Chipmunk | Kind::Bear)
    }

    /// How many layers of snow keep it from all food on the ground.
    pub(crate) fn digs(self) -> f32 {
        match self {
            Kind::Rat => 12.0,
            // They hid some in trees.
            Kind::Jay => 10.0,
            _ => 6.5,
        }
    }

    /// How many young it has in a day, if it's fed, when animals breed.
    fn births(self) -> f32 {
        match self {
            Kind::Hare => 0.75,
            Kind::Rat => 0.9,
            Kind::Chipmunk => 0.8,
            Kind::Grouse | Kind::Jay | Kind::Songbird | Kind::Perch => 0.7,
            Kind::Beaver | Kind::Salmon => 0.5,
            Kind::Deer => 0.4,
            Kind::Goose => 0.25,
            Kind::Wolf | Kind::Eagle | Kind::Pike => 0.15,
            Kind::Owl => 0.2,
            Kind::Bear => 0.12,
        }
    }

    /// How far it gets in a step, in blocks.
    fn roams(self) -> f32 {
        match self {
            Kind::Hare => 8.0,
            Kind::Rat | Kind::Chipmunk => 5.0,
            Kind::Grouse | Kind::Salmon => 10.0,
            Kind::Jay | Kind::Songbird => 12.0,
            Kind::Perch | Kind::Pike | Kind::Beaver => 8.0,
            Kind::Deer => 12.0,
            // So that flocks stay together.
            Kind::Goose => 3.0,
            Kind::Owl => 12.0,
            Kind::Wolf | Kind::Eagle => 40.0,
            Kind::Bear => 14.0,
        }
    }

    /// Whether a predator of some kind hunts it. Bears don't bother with hares.
    pub(crate) fn is_hunted_by(self, hunter: Kind) -> bool {
        match hunter {
            Kind::Wolf => self.is_game(),
            Kind::Bear => self == Kind::Deer,
            Kind::Owl => matches!(self, Kind::Rat | Kind::Chipmunk | Kind::Hare),
            Kind::Eagle => matches!(self, Kind::Hare | Kind::Chipmunk | Kind::Grouse | Kind::Perch),
            Kind::Pike => self == Kind::Perch,
            _ => false,
        }
    }

    /// Whether any predator does.
    pub(crate) fn is_hunted(self) -> bool {
        Self::ALL.into_iter().any(|hunter| self.is_hunted_by(hunter))
    }

    /// Whether wolves hunt it. Rats and chipmunks aren't worth it, and birds fly off.
    pub(crate) fn is_game(self) -> bool {
        matches!(self, Kind::Hare | Kind::Deer | Kind::Beaver)
    }

    /// How full it makes those that hunt it, all together.
    fn feeds(self, hunter: Kind) -> f32 {
        match self {
            Kind::Rat | Kind::Chipmunk if hunter.is_raptor() => 0.12,
            Kind::Hare | Kind::Grouse | Kind::Perch if hunter.is_raptor() => 0.4,
            Kind::Hare => 0.35,
            Kind::Rat | Kind::Chipmunk | Kind::Pike | Kind::Salmon => 0.0,
            Kind::Grouse | Kind::Jay | Kind::Songbird | Kind::Goose => 0.0,
            Kind::Perch => 0.6,
            Kind::Deer => 1.3,
            Kind::Beaver => 0.6,
            Kind::Wolf | Kind::Bear | Kind::Owl | Kind::Eagle => 0.0,
        }
    }

    /// Whether it eats the bark and twigs of trees.
    pub(crate) fn eats_bark(self) -> bool {
        matches!(self, Kind::Hare | Kind::Deer | Kind::Beaver)
    }

    /// If it lives on what can't be seen, like seeds, insects, buds and what it hid: which of those in an area, and how
    /// much of it there is in the richest, or for songbirds in one that's all woods. Each has its own, which snow doesn't keep it from.
    pub(crate) fn tidbits(self) -> Option<(usize, f32)> {
        match self {
            Kind::Rat => Some((0, 1.5)),
            Kind::Chipmunk => Some((1, 0.8)),
            Kind::Grouse => Some((2, 1.8)),
            Kind::Jay => Some((3, 1.3)),
            Kind::Songbird => Some((4, 3.8)),
            _ => None,
        }
    }

    /// Whether it lives in or by water.
    fn needs_water(self) -> bool {
        self.swims() || self.floats() || self == Kind::Beaver
    }

    /// Whether it lives on water.
    fn floats(self) -> bool {
        self == Kind::Goose
    }

    /// How many are in one place on land that's new.
    fn group(self) -> usize {
        match self {
            Kind::Wolf => 3,
            Kind::Goose => geese::FLOCK,
            _ => 1,
        }
    }
}

/// How fat bears usually are at a time of year. They don't eat more than it takes.
fn usual_fat(time: f64) -> f32 {
    let day = (time.rem_euclid(YEAR) / DAY) as f32;
    let i = BEAR_FAT.iter().rposition(|f| f.0 <= day).unwrap_or(0).min(BEAR_FAT.len() - 2);
    let ((from, a), (to, b)) = (BEAR_FAT[i], BEAR_FAT[i + 1]);
    a + (b - a) * (day - from) / (to - from)
}

/// With how much fat on it an animal stops eating.
pub(crate) fn appetite(kind: Kind, time: f64) -> f32 {
    match kind {
        Kind::Bear => bear_appetite(time).min(FULL),
        // They don't eat all the time, so that they get to swim.
        Kind::Beaver => BEAVER_FULL,
        _ => FULL,
    }
}

/// How fat a bear that's awake wants to be. In winter, that's as fat as it can.
pub(crate) fn bear_appetite(time: f64) -> f32 {
    if season(time) == Season::Winter { 1.0 } else { usual_fat(time) }
}

/// Whether a bear is after deer.
pub(crate) fn bear_hunts(food: f32, time: f64) -> bool {
    food < bear_appetite(time) - CRAVES
}

/// Whether a bear is after the player too, like wolves: it wasn't fat enough to hibernate.
pub(crate) fn bear_is_desperate(food: f32, hibernating: bool, time: f64) -> bool {
    season(time) == Season::Winter && !hibernating && food < HUNGRY
}

/// Share what predators of some kind caught.
pub(crate) fn feast<'a>(hunter: Kind, (caught, life): (Kind, Life), eaters: impl Iterator<Item = &'a mut f32>) {
    let mut left = caught.feeds(hunter) * life.feeds() * if hunter == Kind::Bear { BEAR_SHARE } else { 1.0 };
    for food in eaters {
        let eats = left.min(1.0 - *food);
        *food += eats;
        left -= eats;
    }
}

/// An animal that's too far away to be seen, or a stand-in for one that isn't.
#[derive(Clone, Debug)]
pub struct Roamer {
    pub kind: Kind,
    /// Its x and z.
    pub pos: Vec2,
    /// How well fed it is, 0 to 1. At 0 it starves.
    pub food: f32,
    pub health: f32,
    /// Whether it's asleep until spring.
    pub hibernating: bool,
    pub life: Life,
    /// If it's near the player, where it moves and hunts by itself: which of those it is.
    pub(crate) near: Option<usize>,
}

impl Roamer {
    /// Whether it's a bear that's after the player.
    fn is_desperate(&self, time: f64) -> bool {
        self.kind == Kind::Bear && !self.life.is_young() && bear_is_desperate(self.food, self.hibernating, time)
    }

    /// Whether it starved, or died of old age.
    pub(crate) fn is_done(&self) -> bool {
        self.food <= 0.0 || self.life.is_over(self.kind)
    }

    /// Whether a predator of some kind can hunt it. Those that hibernate are under ground.
    fn is_prey_of(&self, hunter: Kind) -> bool {
        self.kind.is_hunted_by(hunter) && !self.hibernating
    }
}

type AreaPos = (i32, i32);

fn area_of(p: Vec2) -> AreaPos {
    ((p.x / AREA).floor() as i32, (p.y / AREA).floor() as i32)
}

fn around((x, z): AreaPos, by: i32) -> impl Iterator<Item = AreaPos> {
    (-by..=by).flat_map(move |dx| (-by..=by).map(move |dz| (x + dx, z + dz)))
}

/// How many of something grow in an area, and how many of those have been eaten.
#[derive(Clone, Copy, Default)]
pub(crate) struct Stock {
    grow: f32,
    pub eaten: f32,
}

impl Stock {
    fn left(self) -> f32 {
        (self.grow - self.eaten).max(0.0)
    }

    /// How much of it has been eaten, 0 to 1.
    fn share(self) -> f32 {
        if self.grow > 0.0 { (self.eaten / self.grow).min(1.0) } else { 0.0 }
    }

    pub fn eat(&mut self, count: f32) {
        self.eaten = (self.eaten + count).min(self.grow);
    }

    fn regrow(&mut self, days: f32) {
        self.eaten *= 1.0 - DAYS / days;
    }
}

pub(crate) struct Area {
    /// The middle of it, on the ground.
    middle: Vec3,
    pub plants: Stock,
    pub trees: Stock,
    /// Those that bears ate are counted here, and not among the plants.
    pub berries: Stock,
    /// What fish eat.
    pub water: Stock,
    /// What each of the small kinds eats.
    pub tidbits: [Stock; TIDBITS],
    /// How much shore there is, for beavers: 1 where it's the most.
    pub shore: f32,
    /// How much of it is in a lake, and in a big one, 0 to 1.
    lake: f32,
    big_lake: f32,
    /// How many old trees there are, for owls.
    old: f32,
    /// Layers of snow on open ground.
    pub snow: f32,
}

impl Area {
    fn new(land: &Land, (x, z): AreaPos) -> Self {
        let (x, z) = (x * AREA as i32, z * AREA as i32);
        // Looking at some is enough to tell how many there are.
        let some = |every: i32| {
            let along = move || (0..AREA as i32 / every).map(move |i| i * every + every / 2);
            along().flat_map(move |dx| along().map(move |dz| (x + dx, z + dz)))
        };
        let plants = 64 * some(8).filter(|&(x, z)| forage::grows(land, x, z)).count();
        let patches = some(8).filter(|&(x, z)| {
            let (_, ground) = land.top(x, z);
            !land.is_wet(x, z) && land.terrain.has_berries(x, z, ground)
        });
        let berries = Stock { grow: 64.0 * patches.count() as f32 * generate::BERRY_SHARE, eaten: 0.0 };
        let cell = |v: i32| v.div_euclid(TREE_CELL);
        let trees = 4 * some(8).filter(|&(x, z)| forage::tree(land, cell(x), cell(z)).is_some()).count();
        let water = 64 * some(8).filter(|&(x, z)| fish::is_deep(land, x, z)).count();
        let share = |count: usize| count as f32 * 64.0 / (AREA * AREA);
        let lake = share(some(8).filter(|&(x, z)| fish::is_in_lake(land, x, z)).count());
        let big_lake = share(some(8).filter(|&(x, z)| fish::is_in_big_lake(land, x, z)).count());
        let old =
            some(4).filter(|&(x, z)| land.tree(cell(x), cell(z)).is_some_and(|t| raptors::is_old(&t))).count() as f32;
        let shore = beavers::shore(land, x, z, AREA as i32);
        let stock = |count: usize| Stock { grow: count as f32, eaten: 0.0 };
        let (x, z) = (x + AREA as i32 / 2, z + AREA as i32 / 2);
        let y = land.ground(x, z).max(land.level(x, z));
        let middle = Vec3::new(x as f32, y as f32, z as f32);
        let (plants, trees, water) = (stock(plants), stock(trees), stock(water));
        let tidbits = [Stock::default(); TIDBITS];
        let mut area = Self { middle, plants, trees, berries, water, tidbits, shore, lake, big_lake, old, snow: 0.0 };
        for kind in Kind::ALL {
            if let Some((i, most)) = kind.tidbits() {
                area.tidbits[i].grow = most * area.suits(kind);
            }
        }
        area
    }

    /// The same after the land changed.
    fn changed(&self, land: &Land, pos: AreaPos) -> Self {
        let mut area = Area { snow: self.snow, ..Area::new(land, pos) };
        let stocks = [&mut area.plants, &mut area.trees, &mut area.berries, &mut area.water];
        for (now, was) in stocks.into_iter().zip([self.plants, self.trees, self.berries, self.water]) {
            now.eat(was.eaten);
        }
        for (now, was) in area.tidbits.iter_mut().zip(self.tidbits) {
            now.eat(was.eaten);
        }
        area
    }

    /// How much land like this feeds, of what the richest does.
    fn rich(&self) -> f32 {
        self.plants.grow / RICHEST
    }

    /// The same for a kind of animal.
    fn suits(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Beaver => self.shore,
            Kind::Owl => (self.old / MANY_OLD).min(1.0),
            Kind::Songbird => (self.trees.grow / WOODS).min(1.0),
            Kind::Pike => self.lake,
            Kind::Salmon => self.big_lake,
            _ if kind.swims() || kind.floats() => self.water.grow / (AREA * AREA),
            _ => self.rich(),
        }
    }

    /// How easily an animal finds plants, and trees, 0 to 1. For fish, plants are what's in the water.
    fn finds(&self, kind: Kind) -> (f32, f32) {
        let unseen = kind.tidbits().map(|(i, _)| self.tidbits[i]).or(kind.swims().then_some(self.water));
        if let Some(stock) = unseen {
            let left = if stock.grow > 0.0 { 1.0 - stock.share() } else { 0.0 };
            return (left / (left + SCARCE), 0.0);
        }
        let reach = (1.0 - self.snow / kind.digs()).max(0.0);
        let left = 1.0 - self.plants.share();
        let trees = if kind.eats_bark() { self.trees.left() } else { 0.0 };
        (reach * self.rich().min(1.0) * left / (left + SCARCE), trees / (trees + FEW_TREES))
    }
}

impl Area {
    /// How many berries a bear can get at.
    fn berries_left(&self) -> f32 {
        let reach = (1.0 - self.snow / Kind::Bear.digs()).max(0.0);
        self.berries.left() * (1.0 - self.plants.share()) * reach
    }

    /// Let a bear eat up to so much, berries first. Plants don't make it fat. Returns how much it found.
    fn feed_bear(&mut self, wanted: f32, needs: f32) -> f32 {
        let left = self.berries_left();
        let berries = (wanted * left / (left + FEW_BERRIES)).min(left * BERRIES);
        self.berries.eat(berries / BERRIES);
        let plants = (wanted - berries).min(needs) * self.finds(Kind::Bear).0;
        let plants = plants.min(self.plants.left() * PLANT);
        self.plants.eat(plants / PLANT);
        berries + plants
    }
}

/// How land usually is at a time of year.
fn usual(time: f64) -> ([f32; KINDS], f32, f32) {
    let day = (time.rem_euclid(YEAR) / DAY) as f32;
    let i = USUAL.iter().rposition(|u| u.0 <= day).unwrap_or(0).min(USUAL.len() - 2);
    let (a, b) = (USUAL[i], USUAL[i + 1]);
    let mix = |from: f32, to: f32| from + (to - from) * (day - a.0) / (b.0 - a.0);
    let mut counts: [f32; KINDS] = std::array::from_fn(|k| mix(a.1[k], b.1[k]));
    counts[Kind::Goose as usize] *= geese::share(time);
    (counts, mix(a.2, b.2), mix(a.3, b.3))
}

/// Whether animals have young: in spring and summer, and wolves only in spring.
fn breeds(kind: Kind, time: f64) -> bool {
    let day = time.rem_euclid(YEAR) / DAY;
    day > 12.8 || (day < 2.5 && kind != Kind::Wolf)
}

/// Whether a kind of animal can be somewhere.
fn lives_at(land: &Land, kind: Kind, p: Vec2) -> bool {
    let (x, z) = (p.x.floor() as i32, p.y.floor() as i32);
    match kind {
        Kind::Beaver => beavers::is_shore(land, x, z),
        Kind::Pike => fish::is_in_lake(land, x, z),
        Kind::Salmon => fish::is_in_big_lake(land, x, z),
        _ if kind.swims() || kind.floats() => fish::is_deep(land, x, z),
        _ => !land.is_wet(x, z),
    }
}

/// Fish and those by water have their own, and so do birds of prey and songbirds, so that they change nothing for other
/// animals.
struct Dice {
    land: Random,
    water: Random,
    fish: Random,
    raptors: Random,
    songbirds: Random,
}

impl Dice {
    fn of(&mut self, kind: Kind) -> &mut Random {
        match kind {
            Kind::Songbird => &mut self.songbirds,
            _ if kind.is_raptor() => &mut self.raptors,
            _ if kind.swims() => &mut self.fish,
            _ if kind.needs_water() => &mut self.water,
            _ => &mut self.land,
        }
    }
}

pub struct Ecology {
    land: Arc<Land>,
    /// How many of its edits are known.
    edits: usize,
    /// When the last step was.
    pub(crate) time: Option<f64>,
    pub(crate) areas: BTreeMap<AreaPos, Area>,
    pub roamers: Vec<Roamer>,
    pub lodges: Lodges,
    /// Land that the player just came near.
    new: HashSet<AreaPos>,
    /// The last `Life::id` that was given out.
    pub(crate) last_id: u32,
    /// Land from before there were some kinds of animal, which gets them.
    lacking: Vec<(Kind, AreaPos)>,
    /// The same for geese, all over: whether it has had them.
    pub(crate) had_geese: bool,
    /// Where geese that come back are about to land, near the player.
    pub(crate) arriving: Vec<Vec2>,
    /// Whether animals come from land that the player was never near.
    open: bool,
    random: Dice,
}

impl Ecology {
    pub fn new(seed: u32) -> Self {
        Self::on(Arc::new(Land::new(seed)))
    }

    pub fn on(land: Arc<Land>) -> Self {
        let seed = land.seed;
        let start = seed.wrapping_mul(0x9E37_79B1);
        let random = Dice {
            land: Random(start),
            water: Random(!start),
            fish: Random(!start ^ 0xF15),
            raptors: Random(start ^ 0x0A31),
            songbirds: Random(start ^ 0x50_4E_47),
        };
        Self {
            land,
            edits: 0,
            time: None,
            areas: BTreeMap::new(),
            roamers: Vec::new(),
            lodges: Lodges::default(),
            new: HashSet::default(),
            last_id: 0,
            lacking: Vec::new(),
            had_geese: true,
            arriving: Vec::new(),
            open: true,
            random,
        }
    }

    /// For loading. `more` is what's eaten in the water, how much shore there is, and what's eaten of berries and tidbits, which older versions didn't have.
    pub(crate) fn add_area(&mut self, pos: AreaPos, plants: f32, trees: f32, snow: f32, more: &[f32]) {
        let mut area = Area { snow, ..Area::new(&self.land, pos) };
        area.plants.eat(plants);
        area.trees.eat(trees);
        match more.first() {
            Some(&water) => area.water.eat(water),
            None => self.lacking.push((Kind::Perch, pos)),
        }
        area.berries.eat(more.get(2).copied().unwrap_or(0.0));
        for (stock, eaten) in area.tidbits.iter_mut().zip(more.iter().skip(3)) {
            stock.eat(*eaten);
        }
        if more.len() < 2 {
            self.lacking.push((Kind::Beaver, pos));
        }
        self.areas.insert(pos, area);
    }

    /// For loading: a world from before there was a kind of animal gets it.
    pub(crate) fn add_kind(&mut self, kind: Kind) {
        self.lacking.extend(self.areas.keys().map(|&pos| (kind, pos)));
    }

    /// How much of the plants, of the trees and of the berries in each area has been eaten, 0 to 1.
    pub(crate) fn eaten(&self) -> HashMap<AreaPos, [f32; 3]> {
        let shares = |a: &Area| [a.plants.share(), a.trees.share(), a.berries.share()];
        self.areas.iter().map(|(pos, a)| (*pos, shares(a))).collect()
    }

    /// A plant or a tree that was eaten near the player is among those eaten in its area from now on.
    pub(crate) fn count_eaten(&mut self, p: IVec3, is_tree: bool) {
        if let Some(area) = self.areas.get_mut(&area_of(Vec2::new(p.x as f32, p.z as f32))) {
            if is_tree { &mut area.trees } else { &mut area.plants }.eat(1.0);
        }
    }

    /// Let time pass, with the player here. `hunted` is whether wolves that are hungry go for them.
    pub fn advance(&mut self, player: Vec2, time: f64, hunted: bool) {
        self.notice_edits();
        self.discover(player, time);
        self.add_lacking(time);
        self.settle_beavers(player, time);
        let last = self.time.get_or_insert(time);
        if time < *last || time > *last + YEAR {
            *last = time;
        }
        let mut last = *last;
        while last + STEP <= time {
            last += STEP;
            self.step(player, last, hunted);
        }
        self.time = Some(last);
    }

    /// Find out what the land is like now where it changed.
    fn notice_edits(&mut self) {
        let edits = self.land.edits(self.edits);
        self.edits += edits.len();
        let middle = |v: i32| (v * SIZE + SIZE / 2) as f32;
        let changed: HashSet<_> = edits.iter().map(|pos| area_of(Vec2::new(middle(pos.x), middle(pos.z)))).collect();
        for pos in changed {
            if let Some(area) = self.areas.get_mut(&pos) {
                *area = area.changed(&self.land, pos);
            }
        }
    }

    /// Whether `advance` has something to do.
    pub(crate) fn is_due(&self, time: f64) -> bool {
        self.time.is_none_or(|last| time < last || time >= last + STEP)
    }

    /// Give land around the player its animals, if it's new.
    fn discover(&mut self, player: Vec2, time: f64) {
        let (x, z) = area_of(player);
        let within = (-KNOWN..=KNOWN).flat_map(|dx| (-KNOWN..=KNOWN).map(move |dz| (dx, dz)));
        let within = within.filter(|(dx, dz)| dx * dx + dz * dz <= KNOWN * KNOWN).map(|(dx, dz)| (x + dx, z + dz));
        let new: Vec<_> = within.filter(|pos| !self.areas.contains_key(pos)).collect();
        if new.is_empty() {
            return;
        }
        let past = Past::new(self.land.seed, time);
        let (counts, left, food) = usual(time);
        let mut owed = Kind::ALL.map(|kind| self.random.of(kind).next());
        self.new.extend(&new);
        if salmon::run_at(time) {
            let is_new: HashSet<_> = new.iter().copied().collect();
            let middles = new.iter().map(|&(x, z)| (Vec2::new(x as f32, z as f32) + 0.5) * AREA);
            let there = |p: Vec2| is_new.contains(&area_of(p));
            let found = salmon::already_in(&self.land, middles, there, &mut self.random.fish);
            self.add_to_rivers(found, time);
        }
        for pos in new {
            let mut area = Area::new(&self.land, pos);
            area.snow = past.cover(area.middle);
            area.trees.eat(area.trees.grow * (1.0 - left));
            let suits = Kind::ALL.map(|kind| area.suits(kind));
            self.areas.insert(pos, area);
            for (kind, count) in Kind::ALL.into_iter().zip(counts) {
                let group = kind.group();
                // Spread evenly, so that no land has none by chance.
                let owed = &mut owed[kind as usize];
                *owed += count * suits[kind as usize] / group as f32;
                while *owed >= 1.0 {
                    *owed -= 1.0;
                    let at = self.somewhere(kind, pos);
                    for _ in 0..group {
                        let winter = kind.hibernates() && season(time) == Season::Winter;
                        let hibernating = winter && self.random.of(kind).next() < USUALLY_FAT;
                        let food = match kind {
                            Kind::Bear if hibernating || !winter => usual_fat(time),
                            _ if hibernating => FAT,
                            _ => food,
                        };
                        let food = (food + self.random.of(kind).between(-0.2, 0.2)).clamp(0.1, 1.0);
                        self.arrive(kind, at, food, hibernating);
                        if kind == Kind::Bear && hibernating && lives_at(&self.land, kind, at) {
                            self.move_into_cave(self.roamers.len() - 1);
                        }
                    }
                }
            }
        }
    }

    /// Let a bear that hibernates be in a cave, if there's one near without another bear.
    fn move_into_cave(&mut self, i: usize) {
        let pos = self.roamers[i].pos;
        let sleeping = |p: Vec2| {
            let mut bears = self.roamers.iter().filter(|r| r.kind == Kind::Bear && r.hibernating);
            bears.any(|r| r.pos.distance(p) < 2.0)
        };
        let beds = self.land.dens_near(pos, KNOWS_CAVE).into_iter().filter_map(|way| way.last().copied());
        let beds = beds.map(|bed| Vec2::new(bed.x as f32 + 0.5, bed.z as f32 + 0.5));
        let bed = beds.into_iter().find(|&bed| !sleeping(bed) && self.areas.contains_key(&area_of(bed)));
        self.roamers[i].pos = bed.unwrap_or(pos);
    }

    /// Give land its animals of some kinds that was known before there were any.
    fn add_lacking(&mut self, time: f64) {
        let (counts, _, food) = usual(time);
        if !std::mem::replace(&mut self.had_geese, true) {
            self.lacking.extend(self.areas.keys().map(|pos| (Kind::Goose, *pos)));
        }
        let mut owed = [self.random.water.next(); KINDS];
        for (kind, pos) in std::mem::take(&mut self.lacking) {
            let Some(area) = self.areas.get(&pos) else { continue };
            let owed = &mut owed[kind as usize];
            *owed += counts[kind as usize] * area.suits(kind) / kind.group() as f32;
            while *owed >= 1.0 {
                *owed -= 1.0;
                let at = self.somewhere(kind, pos);
                for _ in 0..kind.group() {
                    self.arrive(kind, at, food, false);
                }
            }
        }
    }

    /// Beavers get lodges, if they have none.
    fn settle_beavers(&mut self, player: Vec2, time: f64) {
        let new = std::mem::take(&mut self.new);
        // Those of a world from before there were lodges have long lived there.
        let old = |pos: Vec2| !self.lodges.known || new.contains(&area_of(pos));
        let beavers = self.roamers.iter().filter(|r| r.kind == Kind::Beaver);
        let homeless: Vec<_> =
            beavers.filter(|r| self.lodges.home(r.pos).is_none()).map(|r| (r.pos, old(r.pos))).collect();
        self.lodges.found(&self.land, time, &homeless, player);
        self.lodges.known = true;
        self.count_residents();
    }

    fn count_residents(&mut self) {
        self.lodges.all.iter_mut().for_each(|l| l.residents = 0);
        for r in self.roamers.iter().filter(|r| r.kind == Kind::Beaver) {
            if let Some(i) = self.lodges.home(r.pos) {
                self.lodges.all[i].residents += 1;
            }
        }
    }

    /// Somewhere in an area. For those that need water, it's there if that's found.
    fn somewhere(&mut self, kind: Kind, (x, z): AreaPos) -> Vec2 {
        let mut place = || {
            (Vec2::new(x as f32, z as f32) + Vec2::new(self.random.of(kind).next(), self.random.of(kind).next())) * AREA
        };
        let first = place();
        if !kind.needs_water() {
            return first;
        }
        let mut places = std::iter::once(first).chain(std::iter::repeat_with(place).take(40));
        places.find(|&p| lives_at(&self.land, kind, p)).unwrap_or(first)
    }

    fn arrive(&mut self, kind: Kind, pos: Vec2, food: f32, hibernating: bool) {
        if lives_at(&self.land, kind, pos) {
            let life = Life::grown(kind, pos);
            self.roamers.push(Roamer { kind, pos, food, health: kind.health(), hibernating, life, near: None });
        }
    }

    fn step(&mut self, player: Vec2, time: f64, hunted: bool) {
        let weather = Weather::new(self.land.seed, time);
        for area in self.areas.values_mut() {
            let here = weather.at(area.middle);
            area.snow = settled(area.snow, &here, STEP as f32);
            let unseen = if here.temperature > 0.0 { PLANT_REGROWS } else { COLD_REGROWS };
            area.water.regrow(unseen);
            area.tidbits.iter_mut().for_each(|t| t.regrow(unseen));
            if here.temperature > 0.0 && area.snow < 1.0 {
                area.plants.regrow(PLANT_REGROWS);
                area.berries.regrow(BERRY_REGROWS);
                area.trees.regrow(TREE_REGROWS);
            }
        }
        // The strong eat first, so that when there's too little, it's enough for some.
        self.roamers.sort_by(|a, b| b.food.total_cmp(&a.food));
        self.hibernate(time);
        self.graze(time);
        self.hunt(time);
        self.grow();
        // Those near the player are seen to die.
        self.roamers.retain(|r| r.near.is_some() || !r.is_done());
        self.breed(time);
        self.wander(player, time, hunted);
        self.migrate(player, time);
        // Where their water is gone.
        let dry = |p: Vec2| !self.land.is_wet(p.x.floor() as i32, p.y.floor() as i32);
        self.roamers.retain(|r| r.near.is_some() || !(r.kind.swims() || r.kind.floats()) || !dry(r.pos));
        self.count_residents();
        let water = &mut self.random.water;
        self.lodges.stock(&self.land, time, |p| p.distance(player) > UNSEEN, || water.next());
        self.lodges.rot(time);
        if self.open {
            self.immigrate(time);
        }
    }

    /// Geese leave in autumn, and come back in spring.
    fn migrate(&mut self, player: Vec2, time: f64) {
        let seed = self.land.seed;
        // Those that the player could see fly off aren't gone yet.
        let stays = |r: &Roamer| r.near.is_some() || !geese::all_left(time) && r.pos.distance(player) < geese::SEEN;
        self.roamers.retain(|r| r.kind != Kind::Goose || stays(r) || !geese::have_left(seed, r.pos, time));
        if !geese::return_at(time) {
            return;
        }
        let usual = usual(time).0[Kind::Goose as usize];
        let wanted: f32 = self.areas.values().map(|a| usual * a.suits(Kind::Goose)).sum();
        let here = self.roamers.iter().filter(|r| r.kind == Kind::Goose).count();
        if (here + (self.arriving.len() + 1) * geese::FLOCK) as f32 > wanted {
            return;
        }
        let water: Vec<_> =
            self.areas.iter().filter(|(_, a)| a.suits(Kind::Goose) > 0.03).map(|(pos, _)| *pos).collect();
        let pick = (self.random.water.next() * water.len() as f32) as usize;
        let Some(&area) = water.get(pick) else { return };
        let at = self.somewhere(Kind::Goose, area);
        if !lives_at(&self.land, Kind::Goose, at) {
            return;
        }
        if at.distance(player) < geese::SEEN {
            self.arriving.push(at);
        } else {
            (0..geese::FLOCK).for_each(|_| self.arrive(Kind::Goose, at, 0.8, false));
        }
    }

    fn grow(&mut self) {
        for r in &mut self.roamers {
            let before = r.life.health(r.kind);
            r.life.age += DAYS;
            r.health *= r.life.health(r.kind) / before;
        }
    }

    /// Where animals with young are, by what those know them by.
    fn mothers(&self) -> HashMap<u32, Vec2> {
        self.roamers.iter().filter(|r| r.life.id > 0).map(|r| (r.life.id, r.pos)).collect()
    }

    fn hibernate(&mut self, time: f64) {
        let winter = season(time) == Season::Winter;
        let starts = winter && time.rem_euclid(YEAR) < WINTER + TURNS_IN * DAY;
        for i in 0..self.roamers.len() {
            let r = &mut self.roamers[i];
            if !r.kind.hibernates() {
                continue;
            }
            let was = r.hibernating;
            let fat = if r.kind == Kind::Bear { BEAR_IS_FAT } else { FAT };
            r.hibernating = if was { winter && r.food > EMPTY } else { starts && r.food >= fat };
            // Those near the player walk there, and the young are with their mother.
            if r.kind == Kind::Bear && r.life.mother == 0 && r.hibernating && !was && r.near.is_none() {
                self.move_into_cave(i);
            }
        }
    }

    fn graze(&mut self, time: f64) {
        let (autumn, winter) = (season(time) == Season::Autumn, season(time) == Season::Winter);
        for r in &mut self.roamers {
            if r.kind == Kind::Goose {
                r.food = (r.food + DAYS).min(1.0);
                heal(r);
                continue;
            }
            let mut change = match r.kind.hibernates() {
                true if r.hibernating && r.kind == Kind::Bear => -BEAR_DORMANT,
                true if r.hibernating => -DORMANT,
                true if autumn => -HOARD,
                _ if r.kind.swims() && winter => -SLUGGISH,
                _ => -1.0,
            };
            let lodge = if r.kind == Kind::Beaver && winter { self.lodges.home(r.pos) } else { None };
            if let Some(i) = lodge {
                // Under the ice.
                let needs = r.kind.grazes() * DAYS;
                let wanted = if r.food < 1.0 { needs * STORED_FEAST } else { needs };
                change += self.lodges.eat(i, wanted) / needs;
            }
            // Those near the player go and eat by themselves, but for fish and small ones, whose food can't be seen.
            if r.kind.grazes() > 0.0
                && (r.near.is_none() || r.kind.swims() || r.kind.tidbits().is_some())
                && !r.hibernating
                && lodge.is_none()
                && let Some(area) = self.areas.get_mut(&area_of(r.pos))
            {
                let needs = r.kind.grazes() * DAYS;
                // In winter, nothing that bears eat is left.
                let most = if r.kind == Kind::Bear && winter { 0.0 } else { FEAST };
                let room = (appetite(r.kind, time) - r.food) / DAYS * r.kind.endures();
                // Up to what it uses up meanwhile, and what it lacks.
                let wanted = needs * (room - change).clamp(0.0, most);
                if r.kind == Kind::Bear {
                    change += area.feed_bear(wanted, needs) / needs;
                    r.food = (r.food + change * DAYS / r.kind.endures()).clamp(0.0, 1.0);
                    heal(r);
                    continue;
                }
                let (plants, trees) = area.finds(r.kind);
                let (stock, feeds) = match r.kind.tidbits() {
                    Some((i, _)) => (&mut area.tidbits[i], 1.0),
                    None if r.kind.swims() => (&mut area.water, MORSEL),
                    None => (&mut area.plants, PLANT),
                };
                let mut eaten = (wanted * plants).min(stock.left() * feeds);
                stock.eat(eaten / feeds);
                let hungry = r.kind.eats_bark()
                    && (r.food < EATS_BARK || r.kind == Kind::Beaver && r.food < BREEDS + 0.1)
                    && area.trees.left() >= 1.0;
                if hungry && self.random.of(r.kind).next() < (BARK_FEAST * needs - eaten) / TREE * trees {
                    area.trees.eat(1.0);
                    eaten += TREE;
                }
                change += eaten / needs;
            }
            r.food = (r.food + change * DAYS / r.kind.endures()).clamp(0.0, 1.0);
            heal(r);
        }
    }

    /// Predators that aren't near the player catch what isn't either.
    fn hunt(&mut self, time: f64) {
        let winter = season(time) == Season::Winter;
        let mut prey: HashMap<AreaPos, Vec<usize>> = HashMap::default();
        for (i, r) in
            self.roamers.iter().enumerate().filter(|(_, r)| r.near.is_none() && r.kind.is_hunted() && !r.hibernating)
        {
            // They're in their lodges.
            if winter && r.kind == Kind::Beaver {
                continue;
            }
            prey.entry(area_of(r.pos)).or_default().push(i);
        }
        let mut caught = vec![false; self.roamers.len()];
        for i in 0..self.roamers.len() {
            let Roamer { kind: hunter, pos, food, near, hibernating, life, .. } = self.roamers[i];
            let (hunts, catches) = match hunter {
                Kind::Wolf | Kind::Pike => (food <= PECKISH, CATCHES),
                Kind::Bear => (!hibernating && bear_hunts(food, time), CATCHES * BEAR_CATCHES),
                Kind::Owl => (food <= PECKISH && raptors::is_out(hunter, time), OWL_CATCHES),
                Kind::Eagle => (food <= PECKISH && raptors::is_out(hunter, time), CATCHES),
                _ => continue,
            };
            if !hunts || near.is_some() || food <= 0.0 || life.is_young() {
                continue;
            }
            let here = around(area_of(pos), 1).flat_map(|a| prey.get(&a).into_iter().flatten().copied());
            // Those under the ice are safe from birds.
            let safe = |kind: Kind| winter && kind.swims() && !hunter.swims();
            let hunted = |kind: Kind| kind.is_hunted_by(hunter) && !safe(kind);
            let here: Vec<_> = here.filter(|&p| !caught[p] && hunted(self.roamers[p].kind)).collect();
            // Few are hard to find.
            let many = here.len() as f32;
            let random = self.random.of(hunter);
            if random.next() >= catches * many * many / (many + FEW) {
                continue;
            }
            let pick = here[(random.next() * here.len() as f32) as usize];
            // Most get into the water in time.
            if self.roamers[pick].kind == Kind::Beaver && self.random.water.next() < ESCAPES {
                continue;
            }
            if self.roamers[pick].kind == Kind::Hare && hunter.is_raptor() && self.random.raptors.next() < HARE_ESCAPES
            {
                continue;
            }
            caught[pick] = true;
            let prey = (self.roamers[pick].kind, self.roamers[pick].life);
            // Wolves share with the pack, and others with their young.
            let fed = |r: &&mut Roamer| {
                let shares = hunter == Kind::Wolf || r.life == life || (life.id > 0 && r.life.mother == life.id);
                r.kind == hunter && shares && !r.hibernating && r.near.is_none() && r.pos.distance(pos) < AREA
            };
            // Those who need it most first.
            let mut pack: Vec<_> = self.roamers.iter_mut().filter(fed).collect();
            pack.sort_by(|a, b| a.food.total_cmp(&b.food));
            feast(hunter, prey, pack.into_iter().map(|r| &mut r.food));
        }
        let mut caught = caught.into_iter();
        self.roamers.retain(|_| !caught.next().unwrap_or(false));
    }

    fn breed(&mut self, time: f64) {
        let mut born = Vec::new();
        for r in &mut self.roamers {
            let (breeds_at, birth) = if r.kind == Kind::Bear { (BEAR_BREEDS, BEAR_BIRTH) } else { (BREEDS, BIRTH) };
            if r.food < breeds_at || r.health <= 0.0 || r.life.is_young() || !breeds(r.kind, time) {
                continue;
            }
            if self.random.of(r.kind).next() < r.kind.births() * DAYS {
                r.food -= birth;
                if r.life.id == 0 {
                    self.last_id += 1;
                    r.life.id = self.last_id;
                }
                let life = Life { age: 0.0, id: 0, mother: r.life.id };
                born.push(Roamer { food: 0.6, health: life.health(r.kind), life, near: None, ..r.clone() });
            }
        }
        self.roamers.extend(born);
    }

    fn wander(&mut self, player: Vec2, time: f64, hunted: bool) {
        let winter = season(time) == Season::Winter;
        let prey_of = |hunter: Kind| {
            let mut prey: HashMap<AreaPos, f32> = HashMap::default();
            for r in self.roamers.iter().filter(|r| r.is_prey_of(hunter)) {
                *prey.entry(area_of(r.pos)).or_default() += r.kind.feeds(hunter);
            }
            prey
        };
        let (game, perch) = (prey_of(Kind::Wolf), prey_of(Kind::Pike));
        // No more than a pack goes for the player.
        let mut after_player =
            self.roamers.iter().filter(|r| r.kind == Kind::Wolf && !r.life.is_young() && r.near.is_some()).count();
        // Nor more than one bear.
        let mut bear_after_player = self.roamers.iter().any(|r| r.near.is_some() && r.is_desperate(time));
        // Where each pack's leader is, and how many follow.
        let mut packs: Vec<(Vec2, usize)> = Vec::new();
        let mothers = self.mothers();
        let mut left = vec![false; self.roamers.len()];
        for (i, gone) in left.iter_mut().enumerate() {
            let Roamer { kind, pos, food, hibernating, near, life, .. } = self.roamers[i];
            // The young are with their mother.
            if near.is_none()
                && life.is_young()
                && let Some(&to) = mothers.get(&life.mother)
            {
                self.roamers[i].pos = to;
                continue;
            }
            let home = if kind == Kind::Beaver { self.lodges.home(pos) } else { None };
            if near.is_some() || hibernating || (winter && home.is_some()) {
                continue;
            }
            if kind == Kind::Salmon && !life.is_young() && (salmon::run_at(time) || salmon::in_river(&self.land, pos)) {
                let next = salmon::swim_far(&self.land, pos, time, &mut self.random.fish);
                let known = self.areas.contains_key(&area_of(next));
                *gone = !known && self.open;
                if known {
                    self.roamers[i].pos = next;
                }
                continue;
            }
            let mut to = None;
            let mut leads = false;
            if kind == Kind::Wolf {
                let pack = packs.iter_mut().find(|p| p.1 < PACK && p.0.distance(pos) < FOLLOWS);
                if hunted
                    && food < HUNGRY
                    && !life.is_young()
                    && pos.distance(player) < SMELLS_PLAYER
                    && after_player < PACK
                {
                    after_player += 1;
                    to = Some(player);
                } else if let Some(pack) = pack {
                    pack.1 += 1;
                    to = Some(pack.0);
                } else {
                    leads = true;
                }
            }
            let comes = hunted && !bear_after_player && pos.distance(player) < SMELLS_PLAYER;
            if comes && self.roamers[i].is_desperate(time) {
                bear_after_player = true;
                to = Some(player);
            }
            // The best of a few places, if it can be there.
            let mut places = [0; 3].map(|_| {
                let way = Vec2::from_angle(self.random.of(kind).between(0.0, std::f32::consts::TAU));
                let strays = kind.needs_water() && self.random.of(kind).next() < STRAYS;
                let next = match to {
                    _ if strays => pos + way * self.random.of(kind).between(0.0, STRAYS_FAR),
                    Some(to) => pos + (to - pos).clamp_length_max(kind.roams()) + way * 5.0,
                    None => pos + way * kind.roams(),
                };
                let score = match kind {
                    Kind::Wolf => {
                        let rivals = packs.iter().filter(|p| p.0.distance(next) < FOLLOWS).count();
                        let prey = around(area_of(next), 1).filter_map(|a| game.get(&a)).sum::<f32>();
                        prey - rivals as f32 * 2.0
                    }
                    Kind::Pike => perch.get(&area_of(next)).copied().unwrap_or(0.0),
                    Kind::Bear => self.areas.get(&area_of(next)).map_or(0.0, |a| {
                        let berries = a.berries_left();
                        (a.finds(kind).0 + berries / (berries + FEW_BERRIES)) * 3.0
                    }),
                    _ => self.areas.get(&area_of(next)).map_or(0.0, |a| a.finds(kind).0 + a.finds(kind).1) * 3.0,
                };
                (score + self.random.of(kind).next(), next)
            });
            places.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Those with a lodge stay around it, unless they leave for another place.
            let stays =
                |p: Vec2| home.is_none_or(|i| self.lodges.all[i].is_home(p) || p.distance(pos) > 2.0 * kind.roams());
            // Owls stay where there are old trees, if they're there.
            let roosts = |p: Vec2| kind != Kind::Owl || self.areas.get(&area_of(p)).is_none_or(|a| a.old > 0.0);
            let fits = |p: &Vec2| lives_at(&self.land, kind, *p) && stays(*p) && (roosts(*p) || !roosts(pos));
            let next = places.into_iter().map(|p| p.1).find(fits);
            if let Some(next) = next {
                let known = self.areas.contains_key(&area_of(next));
                if known {
                    self.roamers[i].pos = next;
                }
                *gone = !known && self.open && self.random.of(kind).next() < LEAVES;
            }
            if leads {
                packs.push((self.roamers[i].pos, 1));
            }
        }
        let mut left = left.into_iter();
        self.roamers.retain(|_| !left.next().unwrap_or(false));
    }

    /// Salmon come up rivers from lakes that aren't known.
    fn run_up_rivers(&mut self, time: f64) {
        if !salmon::set_off_at(time) {
            return;
        }
        let Self { land, areas, random, .. } = self;
        let middles = areas.values().map(|a| Vec2::new(a.middle.x, a.middle.z));
        let found = salmon::coming_up(land, middles, |p| areas.contains_key(&area_of(p)), &mut random.fish);
        self.add_to_rivers(found, time);
    }

    fn add_to_rivers(&mut self, places: Vec<Vec2>, time: f64) {
        let (_, _, food) = usual(time);
        for pos in places.into_iter().filter(|p| self.land.is_wet(p.x.floor() as i32, p.y.floor() as i32)) {
            let (kind, life) = (Kind::Salmon, Life::grown(Kind::Salmon, pos));
            self.roamers.push(Roamer { kind, pos, food, health: kind.health(), hibernating: false, life, near: None });
        }
    }

    /// From land that the player was never near, about as many come as leave.
    fn immigrate(&mut self, time: f64) {
        let (counts, _, food) = usual(time);
        let mut coming = Vec::new();
        for (&(x, z), area) in &self.areas {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if self.areas.contains_key(&(x + dx, z + dz)) {
                    continue;
                }
                for (kind, count) in Kind::ALL.into_iter().zip(counts) {
                    // It's asleep.
                    if kind.hibernates() && season(time) == Season::Winter {
                        continue;
                    }
                    // In the run, they all head for the rivers.
                    let leaves = if kind == Kind::Salmon && salmon::run_at(time) { 1.0 } else { LEAVES };
                    // How many of those in an area cross one side of it in a step.
                    let cross =
                        leaves * count * area.suits(kind) * kind.roams().min(12.0) / (AREA * std::f32::consts::PI);
                    if self.random.of(kind).next() < cross {
                        let (along, inside) =
                            (self.random.of(kind).between(-0.5, 0.5), self.random.of(kind).between(0.4, 0.5));
                        let side = Vec2::new(dx as f32, dz as f32);
                        let at = Vec2::new(area.middle.x, area.middle.z) + (side * inside + side.perp() * along) * AREA;
                        coming.push((kind, at));
                    }
                }
            }
        }
        self.run_up_rivers(time);
        for (kind, at) in coming {
            let food = if kind == Kind::Bear { usual_fat(time) } else { food };
            self.arrive(kind, at, food, false);
        }
    }
}

/// Let an animal that's fed heal.
fn heal(r: &mut Roamer) {
    let fed = if r.kind == Kind::Bear { EMPTY } else { HUNGRY };
    let most = r.life.health(r.kind);
    if r.food > fed && r.health > 0.0 {
        r.health = (r.health + most * HEALS * DAYS).min(most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::climate::{AUTUMN, SPRING, WINTER};
    use crate::made;

    fn count(e: &Ecology) -> [usize; KINDS] {
        Kind::ALL.map(|k| e.roamers.iter().filter(|r| r.kind == k).count())
    }

    fn die_out_nowhere(seed: u32) {
        let mut e = Ecology::new(seed);
        e.advance(Vec2::ZERO, 0.0, false);
        const PREDATORS: [Kind; 4] = [Kind::Wolf, Kind::Bear, Kind::Owl, Kind::Eagle];
        // There may be none around.
        let lives_in_lakes = |kind| matches!(kind, Kind::Pike | Kind::Salmon);
        let mut predators = [0; 4];
        for year in 0..12 {
            for at in [3.0 * DAY, WINTER + 3.0 * DAY, SPRING] {
                e.advance(Vec2::ZERO, f64::from(year) * YEAR + at, false);
                let counts = count(&e);
                let lasts = |k: &Kind| !k.fights() && !k.is_raptor() && *k != Kind::Goose && !lives_in_lakes(*k);
                for kind in Kind::ALL.into_iter().filter(lasts) {
                    assert!((3..2000).contains(&counts[kind as usize]), "{kind:?} {counts:?}");
                }
                for (sum, kind) in predators.iter_mut().zip(PREDATORS) {
                    assert!(counts[kind as usize] < 100, "{kind:?} {counts:?}");
                    *sum += counts[kind as usize];
                }
            }
        }
        let [wolves, bears, owls, eagles] = predators.map(|p| p / 36);
        assert!(wolves >= 3 && bears >= 3 && owls >= 3 && eagles >= 1, "{predators:?}");
    }

    #[test]
    fn animals_last() {
        die_out_nowhere(1);
    }

    #[test]
    fn animals_last_elsewhere() {
        die_out_nowhere(2);
    }

    #[test]
    fn prey_explodes_without_predators() {
        let most = |predators: bool| {
            let mut e = Ecology::on(made::land(1));
            let mut most = 0;
            for step in 0..3 * 16 {
                e.advance(Vec2::ZERO, f64::from(step) * DAY, false);
                e.roamers.retain(|r| predators || !r.kind.fights());
                most = most.max(count(&e)[Kind::Deer as usize]);
            }
            most
        };
        let (with, without) = (most(true), most(false));
        assert!(without > 2 * with, "{without} {with}");
    }

    #[test]
    fn the_fat_have_young_in_season() {
        let summer = 13.5 * DAY;
        for kind in Kind::ALL {
            for (time, food, has) in [(summer, 0.9, true), (summer, 0.5, false), (WINTER, 0.9, false)] {
                let mut e = Ecology::on(made::land(1));
                let life = Life::default();
                let health = kind.health();
                e.roamers = vec![Roamer { kind, pos: Vec2::ZERO, food, health, hibernating: false, life, near: None }];
                for _ in 0..2000 {
                    e.roamers[0].food = food;
                    e.breed(time);
                }
                let young = &e.roamers[1..];
                assert_eq!(!young.is_empty(), has, "{kind:?} {time} {food}");
                let id = e.roamers[0].life.id;
                // And have none themselves yet.
                assert!(young.iter().all(|r| r.life.is_young() && r.life.mother == id && id > 0));
            }
        }
    }

    #[test]
    fn geese_leave_in_autumn() {
        for year in 0..3 {
            let geese_on = |day: f64| {
                let (kind, life) = (Kind::Goose, Life::default());
                let goose = |pos| Roamer { kind, pos, food: 1.0, health: 1.0, hibernating: false, life, near: None };
                let mut e = Ecology::on(made::land(1));
                e.roamers = (0..20).map(|i| goose(Vec2::splat(1000.0 + i as f32 * 100.0))).collect();
                e.migrate(Vec2::ZERO, f64::from(year) * YEAR + day * DAY);
                e.roamers.len()
            };
            assert_eq!([0.5, 2.9].map(geese_on), [20; 2]);
            assert_eq!([5.2, 9.0, 13.5].map(geese_on), [0; 3]);
        }
    }

    #[test]
    fn they_grow_up_and_die_of_old_age() {
        for kind in Kind::ALL {
            let life = Life { age: 0.0, id: 0, mother: 0 };
            let (pos, health) = (Vec2::ZERO, life.health(kind));
            let mut e = Ecology::on(made::land(1));
            e.roamers = vec![Roamer { kind, pos, food: 1.0, health, hibernating: false, life, near: None }];
            let mut age = |days: f32| {
                (0..(days / DAYS) as u32).for_each(|_| e.grow());
                e.roamers[0].clone()
            };
            let year = (YEAR / DAY) as f32;
            assert!(age(0.9 * year).life.is_young());
            let grown = age(0.2 * year);
            assert!(!grown.life.is_young() && !grown.is_done());
            assert!((grown.health / kind.health() - 1.0).abs() < 0.01, "{grown:?}");
            assert!(!age(2.0 * year).is_done());
            assert!(age(25.0 * year).is_done());
        }
    }

    #[test]
    fn the_young_stay_with_their_mother() {
        let mut e = Ecology::on(made::land(1));
        e.advance(Vec2::ZERO, 0.0, false);
        e.advance(Vec2::ZERO, 2.0 * DAY, false);
        let mothers = e.mothers();
        let young = e.roamers.iter().filter(|r| r.life.is_young());
        let far: Vec<_> = young.filter_map(|r| Some(mothers.get(&r.life.mother)?.distance(r.pos))).collect();
        // Those in or by water may have moved away at once.
        let close = far.iter().filter(|&&d| d < 50.0).count();
        assert!(far.len() > 100 && close * 10 > far.len() * 9, "{} {close}", far.len());
    }

    /// How fish fare over the years: run it with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_fish() {
        for seed in 1..=6 {
            let mut e = Ecology { open: false, ..Ecology::new(seed) };
            let (x, z) = crate::rivers::places(seed, 0, 0).lakes[0];
            let lake = Vec2::new(x as f32, z as f32);
            println!("seed {seed}: year day perch pike salmon food_of_pike");
            for step in 0..=12 * 4 {
                e.advance(lake, f64::from(step) * 4.0 * DAY + DAY / 2.0, false);
                let [perch, pike, salmon] = [Kind::Perch, Kind::Pike, Kind::Salmon].map(|k| count(&e)[k as usize]);
                let food = e.roamers.iter().filter(|r| r.kind == Kind::Pike).map(|r| r.food).sum::<f32>();
                println!("{} {} {perch} {pike} {salmon} {:.2}", step / 4 + 1, step % 4 * 4, food / pike as f32);
            }
        }
    }

    /// How beavers fare over the years: run it with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_beavers() {
        for seed in 1..=3 {
            let mut e = Ecology::new(seed);
            println!("seed {seed}: year day beavers lodges lived_in felled branches food");
            for step in 0..=12 * 4 {
                let time = f64::from(step) * 4.0 * DAY + DAY / 2.0;
                e.advance(Vec2::ZERO, time, false);
                let beavers: Vec<_> = e.roamers.iter().filter(|r| r.kind == Kind::Beaver).collect();
                let food = beavers.iter().map(|r| r.food).sum::<f32>() / beavers.len() as f32;
                let lived_in = e.lodges.all.iter().filter(|l| l.residents > 0).count();
                let felled = e.lodges.all.iter().map(|l| l.felled.len()).sum::<usize>();
                let pile = e.lodges.all.iter().map(|l| l.pile).sum::<f32>();
                let (year, day) = (step / 4 + 1, step % 4 * 4);
                let (count, lodges) = (beavers.len(), e.lodges.all.len());
                println!("{year} {day} {count} {lodges} {lived_in} {felled} {pile:.1} {food:.2}");
            }
            for l in &e.lodges.all {
                println!("lodge {} out {} residents {}", l.middle, l.out, l.residents);
            }
        }
    }

    /// How birds of prey and what they hunt fare over the years, and the latter without owls: run it with
    /// `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_raptors() {
        for (seed, owls) in (1..=3).flat_map(|seed| [(seed, true), (seed, false)]) {
            let mut e = Ecology::new(seed);
            println!("seed {seed}, owls: {owls}: year, hares, rats, chipmunks, grouse, perch, wolves, owls, eagles");
            for day in 0..=16 * 10 {
                e.advance(Vec2::ZERO, f64::from(day) * DAY + DAY / 2.0, false);
                if !owls {
                    e.roamers.retain(|r| r.kind != Kind::Owl);
                }
                if day % 16 == 3 {
                    let c = count(&e);
                    println!(
                        "{} {} {} {} {} {} {} {} {}",
                        day / 16 + 1,
                        c[0],
                        c[1],
                        c[4],
                        c[5],
                        c[8],
                        c[3],
                        c[10],
                        c[11]
                    );
                }
            }
        }
    }

    /// How many of each kind there are over the years, also without predators: run it with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_numbers() {
        let runs = (1..=3).flat_map(|seed| [(seed, true), (seed, false)]);
        let runs: Vec<_> = runs.map(|run| std::thread::spawn(move || (run, numbers(run.0, run.1, 10)))).collect();
        for run in runs {
            let ((seed, predators), lines) = run.join().unwrap();
            println!("seed {seed}, predators {predators}: year day {:?} young", Kind::ALL.map(Kind::name));
            lines.iter().for_each(|line| println!("{line}"));
        }
    }

    fn numbers(seed: u32, predators: bool, years: u32) -> Vec<String> {
        let mut e = Ecology::new(seed);
        let mut lines = Vec::new();
        for step in 0..=years * 4 {
            let time = f64::from(step) * 4.0 * DAY;
            while e.time.is_none_or(|t| t + STEP <= time) {
                let next = e.time.map_or(0.0, |t| t + STEP);
                e.advance(Vec2::ZERO, next, false);
                e.roamers.retain(|r| predators || !matches!(r.kind, Kind::Wolf | Kind::Bear));
            }
            let young = e.roamers.iter().filter(|r| r.life.is_young()).count();
            lines.push(format!("{} {} {:?} {young}", step / 4 + 1, step % 4 * 4, count(&e)));
        }
        lines
    }

    #[test]
    fn hungry_wolves_come_for_the_player() {
        let mut e = Ecology::on(made::land(1));
        e.advance(Vec2::ZERO, 0.0, false);
        let wolf = Roamer {
            kind: Kind::Wolf,
            pos: Vec2::ZERO,
            food: 0.4,
            health: 50.0,
            hibernating: false,
            life: Life::default(),
            near: None,
        };
        e.roamers = (0..8)
            .map(|i| Vec2::from_angle(i as f32) * 250.0)
            .filter(|&p| lives_at(&e.land, Kind::Wolf, p))
            .take(1)
            .map(|pos| Roamer { pos, ..wolf.clone() })
            .collect();
        let from = e.roamers[0].pos;
        e.open = false;
        e.advance(Vec2::ZERO, 0.3 * DAY, true);
        assert!(e.roamers[0].pos.length() < from.length() / 2.0, "{:?}", e.roamers);
    }

    /// A bear, far from the player.
    fn bear(e: &mut Ecology, food: f32) {
        let places = (0..8).map(|i| Vec2::from_angle(i as f32) * 250.0);
        let pos = places.into_iter().find(|&p| lives_at(&e.land, Kind::Bear, p)).unwrap();
        e.roamers = vec![Roamer {
            kind: Kind::Bear,
            pos,
            food,
            health: 120.0,
            hibernating: false,
            life: Life::default(),
            near: None,
        }];
        e.open = false;
    }

    #[test]
    fn thin_bears_come_for_the_player_in_winter_and_starve() {
        let start = WINTER + 1.5 * DAY;
        let mut e = Ecology::on(made::land(1));
        e.advance(Vec2::ZERO, start, false);
        bear(&mut e, 0.5);
        let from = e.roamers[0].pos;
        e.advance(Vec2::ZERO, start + 0.5 * DAY, true);
        assert!(e.roamers[0].pos.length() < from.length() / 2.0, "{:?}", e.roamers);
        e.advance(Vec2::ZERO, SPRING - DAY, false);
        assert!(e.roamers.is_empty(), "{:?}", e.roamers);
    }

    #[test]
    fn bears_fatten_on_berries_and_are_thin_in_spring() {
        let mut e = Ecology::on(made::land(1));
        e.advance(Vec2::ZERO, 0.0, false);
        bear(&mut e, 0.6);
        e.advance(Vec2::ZERO, AUTUMN, false);
        assert!(e.roamers[0].food > 0.9, "{:?}", e.roamers);
        assert!(e.areas.values().any(|a| a.berries.eaten > 0.0));
        e.roamers[0].food = 0.95;
        e.advance(Vec2::ZERO, WINTER, false);
        e.roamers[0].food = 0.95;
        e.advance(Vec2::ZERO, SPRING, false);
        assert!((0.2..0.5).contains(&e.roamers[0].food), "{:?}", e.roamers);
    }

    #[test]
    fn bears_far_away_hunt_deer() {
        let mut e = Ecology::on(made::land(1));
        e.advance(Vec2::ZERO, 0.0, false);
        bear(&mut e, 0.3);
        let deer = Roamer { kind: Kind::Deer, food: 0.9, ..e.roamers[0].clone() };
        e.roamers.extend(vec![deer; 60]);
        for _ in 0..40 {
            e.roamers[0].food = 0.3;
            e.hunt(0.0);
        }
        assert!(e.roamers.len() < 60, "{}", e.roamers.len());
    }
}
