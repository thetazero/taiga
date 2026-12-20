//! Populations of animals: they eat, breed, starve and wander everywhere the player has been near, also while
//! they're away. Far from the player that's simulated simply, in long steps.

use crate::animals::{Kind, Random};
use crate::chunk::SIZE;
use crate::climate::{Season, WINTER, YEAR, day_of_year, latitude, season};
use crate::depths::SpiderNest;
use crate::feeding::TREE;
use crate::forage::{self, PLANTS, Plant};
use crate::generate::TREE_CELL;
use crate::hash::{HashMap, HashSet};
use crate::lairs::Lair;
use crate::lodges::{Lodges, Search};
use crate::nests::{Egg, HATCHES, Nest};
use crate::noise::smoothstep;
use crate::players::Crowd;
use crate::populations::is_number;
use crate::snow::{Past, settled};
use crate::species::{Food, Site};
use crate::torus::wrap_cell;
use crate::young::Life;
use crate::{Block, DAY, Flat, Land, Point, Weather, beavers, dragons, fish, geese, raptors, salmon};
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::JoinHandle;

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
/// With this many of one kind of plant in an area, animals find them as easily as they can.
const MANY: f32 = 500.0;
/// How many warm days the bark and twigs of a tree take to grow back.
pub(crate) const TREE_REGROWS: f32 = 4.0;
/// How many days what can't be seen takes to grow back while it's warm.
const WARM_REGROWS: f32 = 3.0;
/// How much what lives in water that fish eat feeds, under each block of its surface.
const MORSEL: f32 = 0.03;
/// How many days what can't be seen takes to grow back while it's freezing.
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
/// How many times what it needs an animal eats, at most.
const FEAST: f32 = 3.0;
/// The same of bark and twigs.
const BARK_FEAST: f32 = 1.5;
/// Predators with less food in them than this hunt, but for bears.
pub(crate) const PECKISH: f32 = 0.85;
/// Wolves with less than this also go for the player, and smell them from this far away, in blocks.
pub(crate) const HUNGRY: f32 = 0.75;
const SMELLS_PLAYER: f32 = 400.0;
/// A predator finds half as many animals as it could when there are only this many around it.
const FEW: f32 = 12.0;
/// How many old trees an area has that owls like best.
const MANY_OLD: f32 = 30.0;
/// How many wolves make a full pack, and how far they follow each other, in blocks.
const PACK: usize = 5;
const FOLLOWS: f32 = 200.0;
/// How many of the animals that get to the edge of the land that's simulated go on.
const LEAVES: f32 = 0.1;
/// How much of its health a fed animal heals in a day.
const HEALS: f32 = 0.5;

/// With how few berries left in an area an animal finds only half of what it could.
const FEW_BERRIES: f32 = 5.0;
/// A bear hunts when it's this much less fat than it usually is.
const CRAVES: f32 = 0.1;
/// How fat bears usually are on a day of the year. That's their food: it lasts them through winter.
const BEAR_FAT: [(f32, f32); 5] = [(0.0, 0.75), (5.0, 0.97), (9.0, 0.97), (19.33, 0.42), (24.0, 0.75)];
/// While salmon run, hungry bears come to rivers from this far away, in blocks, and how likely one heads there in a step.
const COMES_TO_FISH: f32 = 300.0;
const HEADS_TO_FISH: f32 = 0.75;
/// How far off a bear knows a cave to hibernate in, in blocks.
pub(crate) const KNOWS_CAVE: f32 = 100.0;

/// Animals that hibernate do if they're fat enough as winter starts, which takes this many days; and how many of them are
/// on land that's new.
const TURNS_IN: f64 = 1.0;
const USUALLY_FAT: f32 = 0.9;
/// How near a grown bird is that a chick without a mother follows, in blocks.
const TAKES_TO: f32 = 16.0;
/// How many birds on land that's new have eggs, while they lay any, and how many those have at most.
const USUALLY_NESTS: f32 = 0.5;
const USUALLY_LAID: f32 = 3.0;
/// How much of what they'd need otherwise kinds that hibernate use up in autumn, when they live off what they hoarded.
const HOARD: f32 = 0.6;
/// With how little food left they get up early.
const EMPTY: f32 = 0.12;

/// What songbirds tell trees apart by, and how many of those they live among are in an area that's full of them.
const CROWNS: [Block; 4] = [Block::SpruceLeaves, Block::BirchLeaves, Block::PineLeaves, Block::LarchLeaves];
const FULL: f32 = 60.0;

/// How many trees there are in an area that's all woods.
const WOODS: f32 = 80.0;
/// How many blocks of floor the caves have in an area that's full of them.
const ROOMY: f32 = 1000.0;
/// How much the gnats on one that grows in a cave feed.
const GNATS: f32 = 2.25;
/// How many of the bats, beetles and salamanders that are missing in a cave turn up in it from nowhere in a step: 1.6% a
/// day, grown. For every `ROOMY` blocks of floor in an empty cave, that's a beetle every 8 days, a bat every 12 and a
/// salamander every 80. Those have young, so about half as many bats and beetles as usual live there after a year, and
/// salamanders after two: see `report_emptied_caves`.
/// Of the spiders that are missing in a nest, just as many do, so about a quarter of them are back after a year.
const TURNS_UP: f32 = 0.0005;
/// How well fed a spider is that turns up.
const USUALLY_FED: f32 = 0.6;

/// How much `Food::Tidbits` feed in the richest area, and besides that in one that's all woods.
const TIDBITS: f32 = 200.0;
const WOODS_TIDBITS: f32 = 140.0;

/// How likely a dragon finds a deer in a step on land that nobody was near yet.
const FINDS_GAME: f32 = 0.06;

/// How many times what it needs a beaver eats of what it stored, at most, and how far from the player it fells trees
/// without being seen, in blocks.
const STORED_FEAST: f32 = 1.1;
const UNSEEN: f32 = 100.0;
/// How likely a beaver without a lodge looks for a place for one in a step.
const LOOKS_FOR_HOME: f32 = 0.125;

const KINDS: usize = Kind::ALL.len();

/// How land usually is on a day of the year: how many of each of `Kind::ALL` there are in the richest area, fish in one
/// that's all water, or beavers in one with the most shore, songbirds in one that's full of the trees they live among,
/// those that live in caves in one that's full of those, how many of its trees have their bark, and how well fed they are. Ice dragons come with their lairs,
/// cave spiders with their nests, and frost walkers with the cold.
const USUAL: [(f32, [f32; KINDS], f32, f32); 5] = [
    (
        0.0,
        [
            1.1, 1.5, 0.6, 0.1, 0.6, 0.9, 1.1, 0.1, 7.0, 1.0, 0.2, 0.06, 1.5, 6.0, 0.5, 3.0, 1.6, 1.6, 1.4, 0.0, 0.0,
            5.0, 8.0, 0.8, 0.0,
        ],
        0.7,
        0.9,
    ),
    (
        5.0,
        [
            1.2, 2.0, 0.65, 0.1, 0.8, 1.0, 1.3, 0.1, 8.0, 1.1, 0.22, 0.06, 1.6, 6.0, 0.5, 3.3, 1.6, 1.6, 1.4, 0.0, 0.0,
            5.0, 8.0, 0.8, 0.0,
        ],
        0.8,
        0.95,
    ),
    (
        14.0,
        [
            0.5, 0.8, 0.55, 0.1, 0.6, 0.7, 0.8, 0.1, 5.5, 0.9, 0.2, 0.06, 1.4, 6.0, 0.5, 2.7, 1.6, 1.6, 1.4, 0.0, 0.0,
            5.0, 8.0, 0.8, 0.0,
        ],
        0.5,
        0.5,
    ),
    (
        19.5,
        [
            0.25, 0.4, 0.3, 0.1, 0.5, 0.4, 0.5, 0.1, 4.5, 0.8, 0.18, 0.05, 0.8, 6.0, 0.5, 2.3, 1.6, 1.6, 1.4, 0.0, 0.0,
            5.0, 8.0, 0.8, 0.0,
        ],
        0.4,
        0.4,
    ),
    (
        24.0,
        [
            1.1, 1.5, 0.6, 0.1, 0.6, 0.9, 1.1, 0.1, 7.0, 1.0, 0.2, 0.06, 1.5, 6.0, 0.5, 3.0, 1.6, 1.6, 1.4, 0.0, 0.0,
            5.0, 8.0, 0.8, 0.0,
        ],
        0.7,
        0.9,
    ),
];

impl Kind {
    /// How far it gets in a step, in blocks.
    fn roams(self) -> f32 {
        match self {
            Kind::Hare => 8.0,
            Kind::Rat | Kind::Chipmunk => 5.0,
            Kind::Grouse | Kind::Salmon => 10.0,
            Kind::Jay | Kind::GreatTit | Kind::Warbler | Kind::Chaffinch | Kind::Robin => 12.0,
            Kind::Perch | Kind::Pike | Kind::Beaver => 8.0,
            Kind::Deer => 12.0,
            // So that flocks stay together.
            Kind::Goose => 3.0,
            Kind::Owl => 12.0,
            Kind::Wolf | Kind::Eagle => 40.0,
            Kind::Bear => 14.0,
            // As far from its lair as it hunts.
            Kind::IceDragon => dragons::RANGE,
            // It stays in its nest.
            Kind::CaveSpider => 0.0,
            Kind::Bat => 12.0,
            Kind::Beetle => 4.0,
            Kind::Salamander => 6.0,
            // It isn't anywhere but near players.
            Kind::FrostWalker => 0.0,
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
            Kind::Bat => 2,
            _ => 1,
        }
    }
}

/// How fat bears usually are at a time of year. They don't eat more than it takes.
fn usual_fat(time: f64) -> f32 {
    let day = day_of_year(time) as f32;
    let i = BEAR_FAT.iter().rposition(|f| f.0 <= day).unwrap_or(0).min(BEAR_FAT.len() - 2);
    let ((from, a), (to, b)) = (BEAR_FAT[i], BEAR_FAT[i + 1]);
    a + (b - a) * (day - from) / (to - from)
}

/// With how much fat on it an animal stops eating.
pub(crate) fn appetite(kind: Kind, time: f64) -> f32 {
    let full = kind.species().full;
    if kind == Kind::Bear { bear_appetite(time).min(full) } else { full }
}

/// Whether a grown predator that's awake would hunt now.
pub(crate) fn would_hunt(kind: Kind, food: f32, time: f64) -> bool {
    kind.is_out(time) && if kind == Kind::Bear { food < bear_appetite(time) - CRAVES } else { food < PECKISH }
}

/// How fat a bear that's awake wants to be. In winter, that's as fat as it can.
pub(crate) fn bear_appetite(time: f64) -> f32 {
    if season(time) == Season::Winter { 1.0 } else { usual_fat(time) }
}

/// Whether a bear is after the player too, like wolves: it wasn't fat enough to hibernate.
pub(crate) fn bear_is_desperate(food: f32, hibernating: bool, time: f64) -> bool {
    season(time) == Season::Winter && !hibernating && food < HUNGRY
}

/// Share what predators of some kind caught, which feeds this much. The first get theirs first.
pub(crate) fn feast<'a>(hunter: Kind, feeds: f32, eaters: impl Iterator<Item = &'a mut f32>) {
    let mut left = hunter.filled_by(feeds);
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
    pub pos: Flat,
    /// How well fed it is, 0 to 1. At 0 it starves.
    pub food: f32,
    pub health: f32,
    /// Whether it's asleep until spring.
    pub hibernating: bool,
    pub life: Life,
    /// The log that a beaver has for its pile.
    pub(crate) carries: Option<Block>,
    /// If it's near the player, where it moves and hunts by itself: which of those it is.
    pub(crate) near: Option<usize>,
}

impl Roamer {
    /// Whether it stays wherever it is: near a player, or tame, also if it was only just born.
    fn is_kept(&self) -> bool {
        self.near.is_some() || self.life.tame
    }

    /// Whether it's a bear that's after the player.
    fn is_desperate(&self, time: f64) -> bool {
        self.kind == Kind::Bear
            && self.kind.eats(Food::Player)
            && !self.life.is_young()
            && bear_is_desperate(self.food, self.hibernating, time)
    }

    /// Whether it starved, froze, or died of old age.
    pub(crate) fn is_done(&self) -> bool {
        self.food <= 0.0 || self.health <= 0.0 || self.life.is_over(self.kind)
    }
}

/// Where an area is, counted in those from the start. However it's come by, it's the one in the middle of the world: see
/// `torus`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct AreaPos {
    x: i32,
    z: i32,
}

impl AreaPos {
    pub fn new(x: i32, z: i32) -> Self {
        let wrap = |v| wrap_cell(v, AREA as i32);
        Self { x: wrap(x), z: wrap(z) }
    }

    pub fn of_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(AREA as i32), z.div_euclid(AREA as i32))
    }

    pub fn saved(self) -> (i32, i32) {
        (self.x, self.z)
    }

    fn beside(self, x: i32, z: i32) -> Self {
        Self::new(self.x + x, self.z + z)
    }

    /// Somewhere in it, from 0 to 1 along x and z.
    fn at(self, share: Vec2) -> Vec2 {
        (Vec2::new(self.x as f32, self.z as f32) + share) * AREA
    }
}

fn area_of(p: Flat) -> AreaPos {
    AreaPos::new((p.x.raw() / AREA).floor() as i32, (p.z.raw() / AREA).floor() as i32)
}

fn around(pos: AreaPos, by: i32) -> impl Iterator<Item = AreaPos> {
    (-by..=by).flat_map(move |dx| (-by..=by).map(move |dz| pos.beside(dx, dz)))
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

    /// This and another together.
    fn with(self, other: Self) -> Self {
        Self { grow: self.grow + other.grow, eaten: self.eaten + other.eaten }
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
    middle: Point,
    /// By `Plant`.
    pub plants: [Stock; PLANTS],
    pub trees: Stock,
    /// What fish eat.
    pub water: Stock,
    /// `Food::Tidbits`.
    pub tidbits: Stock,
    /// `Food::Gnats`.
    pub gnats: Stock,
    /// How much shore there is, for beavers: 1 where it's the most.
    pub shore: f32,
    /// How much of it is in a lake, and in a big one, 0 to 1.
    lake: f32,
    big_lake: f32,
    /// How many blocks of floor the caves under it have.
    cave: f32,
    /// Where cave spiders live under it.
    nests: Vec<SpiderNest>,
    /// How many old trees there are, for owls.
    old: f32,
    /// How many trees there are with each of `CROWNS`, for songbirds.
    leaves: [f32; CROWNS.len()],
    /// Layers of snow on open ground.
    pub snow: f32,
    /// How warm it was in the last step.
    temperature: f32,
}

impl Area {
    fn new(land: &Land, pos: AreaPos) -> Self {
        let (x, z) = (pos.x * AREA as i32, pos.z * AREA as i32);
        // Looking at some is enough to tell how many there are.
        let some = |every: i32| {
            let along = move || (0..AREA as i32 / every).map(move |i| i * every + every / 2);
            along().flat_map(move |dx| along().map(move |dz| (x + dx, z + dz)))
        };
        let mut plants = [Stock::default(); PLANTS];
        let floors = land.terrain.cave_floors(x, z, AREA as i32);
        let nests = land.terrain.nests(x, z, AREA as i32);
        plants[Plant::Fungi as usize].grow = floors.iter().filter(|f| f.fungi).count() as f32;
        for plant in some(8).filter_map(|(x, z)| forage::grows(land, x, z)) {
            plants[plant as usize].grow += 64.0;
        }
        // Patches of them are small.
        let berries = some(4).filter(|&(x, z)| !land.is_wet(x, z));
        let berries = berries.map(|(x, z)| land.terrain.berries(x, z, land.top(x, z).1));
        plants[Plant::Berries as usize].grow = 16.0 * berries.sum::<f32>();
        let cell = |v: i32| v.div_euclid(TREE_CELL);
        let some_trees: Vec<_> = some(8).filter_map(|(x, z)| land.tree(cell(x), cell(z))).collect();
        let trees = 4 * some_trees.iter().filter(|t| forage::has_bark(t)).count();
        let leaves = CROWNS.map(|b| 4.0 * some_trees.iter().filter(|t| t.species.leaves() == Some(b)).count() as f32);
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
        let (trees, water) = (stock(trees), stock(water));
        let mut area = Self {
            middle: middle.into(),
            plants,
            trees,
            water,
            tidbits: Stock::default(),
            gnats: Stock { grow: GNATS * plants[Plant::Fungi as usize].grow, eaten: 0.0 },
            shore,
            lake,
            big_lake,
            cave: floors.len() as f32,
            nests,
            old,
            leaves,
            snow: 0.0,
            temperature: 0.0,
        };
        area.tidbits.grow = TIDBITS * area.rich() + WOODS_TIDBITS * area.woods();
        area
    }

    /// The same after the land changed.
    fn changed(&self, land: &Land, pos: AreaPos) -> Self {
        let mut area = Area { snow: self.snow, ..Area::new(land, pos) };
        let stocks =
            [&mut area.trees, &mut area.water, &mut area.tidbits, &mut area.gnats].into_iter().chain(&mut area.plants);
        for (now, was) in stocks.zip([self.trees, self.water, self.tidbits, self.gnats].into_iter().chain(self.plants))
        {
            now.eat(was.eaten);
        }
        area
    }

    /// How much land like this feeds, of what the richest does.
    fn rich(&self) -> f32 {
        let here = Plant::ALL.into_iter().filter(|p| *p != Plant::Fungi);
        here.map(|p| self.plants[p as usize].grow).sum::<f32>() / RICHEST
    }

    /// How much of it is woods, 0 to 1.
    fn woods(&self) -> f32 {
        (self.trees.grow / WOODS).min(1.0)
    }

    /// How many of the trees are such that a songbird lives among.
    fn homes(&self, kind: Kind) -> f32 {
        let here = CROWNS.iter().zip(self.leaves).filter(|(b, _)| kind.lives_among().contains(b));
        here.map(|(_, count)| count).sum()
    }

    /// How much it suits a kind of animal, of what the best land does.
    fn suits(&self, kind: Kind) -> f32 {
        // However cold it is outside.
        if kind.lives_in_caves() {
            return self.would_suit(kind);
        }
        let north = -latitude(self.middle.z.raw());
        let cold = match kind {
            Kind::Deer | Kind::Hare | Kind::Wolf | Kind::Perch => 0.8 * smoothstep(0.5, 0.9, north),
            _ => smoothstep(0.3, 0.7, north),
        };
        (1.0 - cold) * self.would_suit(kind)
    }

    /// The same if it weren't for the climate.
    fn would_suit(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Beaver => self.shore,
            _ if kind.lives_in_caves() => self.cave / ROOMY,
            Kind::Owl => (self.old / MANY_OLD).min(1.0),
            _ if kind.is_songbird() => (self.homes(kind) / FULL).min(1.0),
            Kind::Pike => self.lake,
            Kind::Salmon => self.big_lake,
            _ if kind.swims() || kind.floats() => self.water.grow / (AREA * AREA),
            _ => self.rich(),
        }
    }

    /// How easily an animal finds some food, 0 to 1.
    fn finds(&self, kind: Kind, food: Food) -> f32 {
        let scarce = |stock: Stock| {
            let left = if stock.grow > 0.0 { 1.0 - stock.share() } else { 0.0 };
            left / (left + SCARCE)
        };
        let reach = kind.species().finds_under(self.snow);
        match food {
            Food::Berries => {
                let left = self.plants[Plant::Berries as usize].left() * reach;
                left / (left + FEW_BERRIES)
            }
            Food::Greens | Food::Moss => {
                let stock = food.plants().map(|p| self.plants[p as usize]).fold(Stock::default(), Stock::with);
                reach * (stock.grow / MANY).min(1.0) * scarce(stock)
            }
            // The last ones are in the cracks.
            Food::Fungi => {
                let stock = self.plants[Plant::Fungi as usize];
                if stock.grow > 0.0 { (1.0 - stock.share()).powi(2) } else { 0.0 }
            }
            Food::Gnats => scarce(self.gnats),
            Food::Bark { .. } => self.trees.left() / (self.trees.left() + FEW_TREES),
            Food::Tidbits => scarce(self.tidbits),
            Food::Morsels => scarce(self.water),
            Food::Plenty => 1.0,
            // Elsewhere.
            Food::Branches | Food::Prey { .. } => 0.0,
            // Only near the player.
            Food::Crops | Food::Stores | Food::Bait | Food::MeatBait | Food::Player => 0.0,
        }
    }

    /// How much there is to eat for an animal, besides others.
    fn offers(&self, kind: Kind) -> f32 {
        kind.species().eats.iter().map(|&food| self.finds(kind, food)).sum()
    }

    /// Let an animal eat up to so much of some food. `needs` is how much it uses up meanwhile. Returns how much it ate.
    fn feed(&mut self, r: &Roamer, food: Food, wanted: f32, needs: f32, random: &mut Random) -> f32 {
        let finds = self.finds(r.kind, food);
        let most = if r.kind.fattens_on(food) { wanted } else { wanted.min(needs) };
        let (stock, feeds) = match food {
            Food::Gnats => (&mut self.gnats, 1.0),
            Food::Greens | Food::Berries | Food::Moss | Food::Fungi => {
                // It takes them as they come, so as much of each as there is of it.
                let left = |p: Plant| self.plants[p as usize].left() * p.feeds();
                let all: f32 = food.plants().map(left).sum();
                let eaten = (most * finds).min(all);
                for plant in food.plants().filter(|_| all > 0.0) {
                    let stock = &mut self.plants[plant as usize];
                    stock.eat(stock.left() * eaten / all);
                }
                return eaten;
            }
            Food::Tidbits => (&mut self.tidbits, 1.0),
            Food::Morsels => (&mut self.water, MORSEL),
            Food::Bark { below } => {
                // A whole tree at a time.
                let most = wanted.min(BARK_FEAST * needs);
                let eats = r.food < below && self.trees.left() >= 1.0 && random.next() < most / TREE * finds;
                self.trees.eat(if eats { 1.0 } else { 0.0 });
                return if eats { TREE } else { 0.0 };
            }
            Food::Plenty => return wanted,
            _ => return 0.0,
        };
        let eaten = (most * finds).min(stock.left() * feeds);
        stock.eat(eaten / feeds);
        eaten
    }
}

/// Where bears could sleep in caves, if that's within so far of a point.
fn beds_near(land: &Land, at: Flat, distance: f32) -> Vec<Flat> {
    let beds = land.dens_near(at, distance).into_iter().filter_map(|way| way.last().copied());
    beds.map(|bed| Flat::new(bed.x as f32 + 0.5, bed.z as f32 + 0.5)).collect()
}

/// What new land is like.
struct Scouted {
    area: Area,
    /// Where bears there could sleep in caves, if that was looked for.
    beds: Option<Vec<Flat>>,
    /// Where a dragon lives there.
    lair: Option<Lair>,
}

impl Scouted {
    fn new(land: &Land, pos: AreaPos, find_beds: bool) -> Self {
        let area = Area::new(land, pos);
        // From its corners too.
        let far = KNOWS_CAVE + AREA * std::f32::consts::FRAC_1_SQRT_2;
        let beds = find_beds.then(|| beds_near(land, area.middle.xz(), far));
        let lair = land.lair_near(area.middle.xz(), AREA).filter(|l| area_of(l.middle().xz()) == pos);
        Self { area, beds, lair }
    }
}

/// Where the lair is of a dragon that's somewhere, or that place if it has none.
fn home_of_dragon(land: &Land, at: Flat) -> Flat {
    land.lair_near(at, 2.0 * dragons::RANGE).map_or(at, |l| l.middle().xz())
}

/// The dragon that lives in a lair, on land that's new.
fn dragon_of(lair: &Lair, food: f32, time: f64) -> Roamer {
    let (kind, life) = (Kind::IceDragon, Life::aged(lair.age + (time / YEAR) as f32));
    let (pos, health) = (lair.middle().xz(), life.health(kind));
    Roamer { kind, pos, food, health, hibernating: false, life, near: None, carries: None }
}

/// How many of some kind there usually are of those that are there in summer, 0 to 1.
fn present(kind: Kind, area: &Area, time: f64) -> f32 {
    if kind.species().migrates && !geese::winters_here(area.middle.xz()) { geese::share(time) } else { 1.0 }
}

/// How land usually is at a time of year, with all that leave for winter.
fn usual(time: f64) -> ([f32; KINDS], f32, f32) {
    let day = day_of_year(time) as f32;
    let i = USUAL.iter().rposition(|u| u.0 <= day).unwrap_or(0).min(USUAL.len() - 2);
    let (a, b) = (USUAL[i], USUAL[i + 1]);
    let mix = |from: f32, to: f32| from + (to - from) * (day - a.0) / (b.0 - a.0);
    let counts = std::array::from_fn(|k| mix(a.1[k], b.1[k]));
    (counts, mix(a.2, b.2), mix(a.3, b.3))
}

/// A grown one that turns up somewhere, as fed as they usually are at that time of year.
pub(crate) fn newcomer(kind: Kind, pos: Flat, time: f64, random: &mut Random) -> Roamer {
    let winter = kind.hibernates() && season(time) == Season::Winter;
    let hibernating = winter && random.next() < USUALLY_FAT;
    let food = match kind {
        Kind::Bear if hibernating || !winter => usual_fat(time),
        _ if hibernating => kind.species().hibernates.as_ref().map_or(1.0, |h| h.fat),
        _ => usual(time).2,
    };
    let food = (food + random.between(-0.2, 0.2)).clamp(0.1, 1.0);
    let life = Life::grown(kind, pos);
    Roamer { kind, pos, food, health: kind.health(), hibernating, life, near: None, carries: None }
}

/// Whether animals have young: in spring and summer, or only in spring.
fn breeds(kind: Kind, time: f64) -> bool {
    let day = day_of_year(time);
    day > 19.8 || (day < 4.5 && !kind.species().young.spring_only)
}

/// Whether a kind of animal can be somewhere.
fn lives_at(land: &Land, kind: Kind, p: Flat) -> bool {
    let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
    match kind {
        Kind::Beaver => beavers::is_shore(land, x, z),
        Kind::Pike => fish::is_in_lake(land, x, z),
        Kind::Salmon => fish::is_in_big_lake(land, x, z),
        _ if kind.swims() || kind.floats() => fish::is_deep(land, x, z),
        // However wet it is far above it.
        Kind::CaveSpider => true,
        _ if kind.lives_in_caves() => !land.terrain.cave_floors(x, z, 1).is_empty(),
        _ => !land.is_wet(x, z),
    }
}

/// How much was eaten in an area, for loading.
pub(crate) struct Eaten {
    /// By `Plant`.
    pub plants: [f32; PLANTS],
    pub trees: f32,
    pub water: f32,
    pub tidbits: f32,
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
    /// Those of birds.
    pub nests: Vec<Nest>,
    /// Where some were that fell apart.
    pub(crate) old_nests: Vec<IVec3>,
    /// Where there may be lodges on that.
    lodging: Vec<Search>,
    /// Land that the player just came near.
    new: HashSet<AreaPos>,
    /// What land is like that the player came near since the last step, and where they were when that was last looked
    /// at. It's slow, so that's done in the background.
    scouted: HashMap<AreaPos, Scouted>,
    scouted_from: Vec<AreaPos>,
    scout: Option<JoinHandle<Vec<(AreaPos, Scouted)>>>,
    /// The last `Life::id` that was given out.
    pub(crate) last_id: u32,
    /// Where geese that come back are about to land, near the player.
    pub(crate) arriving: Vec<Flat>,
    /// Whether animals come from land that the player was never near.
    open: bool,
    random: Random,
}

impl Ecology {
    /// What others know an animal by from now on: its `id`.
    pub(crate) fn name(&mut self, life: &mut Life) -> u32 {
        if life.id == 0 {
            self.last_id += 1;
            life.id = self.last_id;
        }
        life.id
    }

    pub fn new(seed: u32) -> Self {
        Self::on(Arc::new(Land::new(seed)))
    }

    pub fn on(land: Arc<Land>) -> Self {
        let seed = land.seed;
        let random = Random(seed.wrapping_mul(0x9E37_79B1));
        Self {
            land,
            edits: 0,
            time: None,
            areas: BTreeMap::new(),
            roamers: Vec::new(),
            lodges: Lodges::default(),
            nests: Vec::new(),
            old_nests: Vec::new(),
            lodging: Vec::new(),
            new: HashSet::default(),
            scouted: HashMap::default(),
            scouted_from: Vec::new(),
            scout: None,
            last_id: 0,
            arriving: Vec::new(),
            open: true,
            random,
        }
    }

    /// For loading.
    pub(crate) fn add_area(&mut self, pos: AreaPos, snow: f32, eaten: Eaten) {
        let mut area = Area { snow, ..Area::new(&self.land, pos) };
        for (stock, eaten) in area.plants.iter_mut().zip(eaten.plants) {
            stock.eat(eaten);
        }
        area.trees.eat(eaten.trees);
        area.water.eat(eaten.water);
        area.tidbits.eat(eaten.tidbits);
        self.areas.insert(pos, area);
    }

    /// For loading: how much of the gnats in an area was eaten.
    pub(crate) fn add_eaten_gnats(&mut self, pos: AreaPos, eaten: f32) {
        if let Some(area) = self.areas.get_mut(&pos) {
            area.gnats.eat(eaten);
        }
    }

    /// The same of a kind of plant.
    pub(crate) fn add_eaten(&mut self, pos: AreaPos, plant: Plant, eaten: f32) {
        if let Some(area) = self.areas.get_mut(&pos) {
            area.plants[plant as usize].eat(eaten);
        }
    }

    /// How much of each kind of plant, and of the trees, in each area has been eaten, 0 to 1.
    pub(crate) fn eaten(&self) -> HashMap<AreaPos, ([f32; PLANTS], f32)> {
        let shares = |a: &Area| (a.plants.map(Stock::share), a.trees.share());
        self.areas.iter().map(|(pos, a)| (*pos, shares(a))).collect()
    }

    /// A plant, or else a tree, that was eaten near the player is among those eaten in its area from now on.
    pub(crate) fn count_eaten(&mut self, p: IVec3, plant: Option<Plant>) {
        if let Some(area) = self.areas.get_mut(&area_of(Vec2::new(p.x as f32, p.z as f32).into())) {
            plant.map_or(&mut area.trees, |p| &mut area.plants[p as usize]).eat(1.0);
        }
    }

    /// Let time pass, with players here. Wolves that are hungry go for those that are `hunted`.
    pub fn advance(&mut self, players: &Crowd, time: f64, hunted: &Crowd) {
        self.notice_edits();
        // Nobody has seen any of it yet.
        let is_new = self.areas.is_empty();
        self.discover(players, time);
        self.settle_beavers(time, is_new);
        let last = self.time.get_or_insert(time);
        if time < *last || time > *last + YEAR {
            *last = time;
        }
        let mut last = *last;
        while last + STEP <= time {
            last += STEP;
            self.step(players, last, hunted);
        }
        self.time = Some(last);
    }

    /// Find out what the land is like now where it changed.
    fn notice_edits(&mut self) {
        let edits = self.land.edits(self.edits);
        self.edits += edits.len();
        for pos in edits.iter().collect::<HashSet<_>>() {
            self.lodges.notice_edit(&self.land, *pos);
        }
        let middle = |v: i32| (v * SIZE + SIZE / 2) as f32;
        let changed: HashSet<_> =
            edits.iter().map(|pos| area_of(Vec2::new(middle(pos.x), middle(pos.z)).into())).collect();
        for pos in changed {
            // It's left for the next step.
            self.scouted.remove(&pos);
            if let Some(area) = self.areas.get_mut(&pos) {
                *area = area.changed(&self.land, pos);
            }
        }
    }

    /// Whether `advance` has something to do.
    pub(crate) fn is_due(&self, time: f64) -> bool {
        self.time.is_none_or(|last| time < last || time >= last + STEP)
    }

    /// Areas around one that have no animals yet.
    fn unknown(&self, pos: AreaPos) -> impl Iterator<Item = AreaPos> {
        let within = (-KNOWN..=KNOWN).flat_map(|dx| (-KNOWN..=KNOWN).map(move |dz| (dx, dz)));
        let within =
            within.filter(|(dx, dz)| dx * dx + dz * dz <= KNOWN * KNOWN).map(move |(dx, dz)| pos.beside(dx, dz));
        within.filter(|pos| !self.areas.contains_key(pos))
    }

    /// Do a bit of what's slow, every tick, so that it isn't all in one.
    pub(crate) fn prepare(&mut self, players: &Crowd, time: f64) {
        self.lodges.search(&self.land, time, players);
        // At first, it's all needed at once.
        if self.areas.is_empty() {
            return;
        }
        if let Some(scout) = self.scout.take_if(|s| s.is_finished()) {
            self.scouted.extend(scout.join().expect("looking at land doesn't panic"));
        }
        let here = players.0.iter().map(|p| area_of(*p));
        if self.scout.is_none() && !here.clone().eq(self.scouted_from.iter().copied()) {
            self.scouted_from = here.collect();
            let unknown = self.scouted_from.iter().flat_map(|here| self.unknown(*here));
            let new: HashSet<_> = unknown.filter(|pos| !self.scouted.contains_key(pos)).collect();
            if !new.is_empty() {
                let (land, winter) = (self.land.clone(), season(time) == Season::Winter);
                let scout = move || new.into_iter().map(|pos| (pos, Scouted::new(&land, pos, winter))).collect();
                self.scout = Some(crate::background::spawn("scout", scout));
            }
        }
    }

    /// Give land around the players its animals, if it's new.
    fn discover(&mut self, players: &Crowd, time: f64) {
        let mut scouted = std::mem::take(&mut self.scouted);
        self.scouted_from.clear();
        let mut new: Vec<AreaPos> = Vec::new();
        for here in players.0.iter().map(|p| area_of(*p)) {
            // What wasn't scouted yet is far off, and left for the next step.
            let waits = self.areas.contains_key(&here);
            let unknown = self.unknown(here).filter(|pos| !waits || scouted.contains_key(pos));
            let unknown: Vec<_> = unknown.filter(|pos| !new.contains(pos)).collect();
            new.extend(unknown);
        }
        if new.is_empty() {
            return;
        }
        let past = Past::new(self.land.seed, time);
        let (counts, left, food) = usual(time);
        let mut owed = Kind::ALL.map(|kind| if kind.multiplies() { self.random.next() } else { 0.0 });
        self.new.extend(&new);
        if salmon::run_at(time) && !is_number(Kind::Salmon) {
            let is_new: HashSet<_> = new.iter().copied().collect();
            let middles = new.iter().map(|pos| pos.at(Vec2::splat(0.5)));
            let there = |p: Flat| is_new.contains(&area_of(p));
            let found = salmon::already_in(&self.land, middles, there, &mut self.random);
            self.add_to_rivers(found, time);
        }
        for pos in new {
            let Scouted { mut area, beds, lair } =
                scouted.remove(&pos).unwrap_or_else(|| Scouted::new(&self.land, pos, false));
            area.snow = past.cover(area.middle.raw());
            area.trees.eat(area.trees.grow * (1.0 - left));
            let suits = Kind::ALL.map(|kind| area.suits(kind) * present(kind, &area, time));
            let nests = area.nests.clone();
            self.areas.insert(pos, area);
            self.roamers.extend(lair.map(|lair| dragon_of(&lair, self.random.between(0.6, 1.0), time)));
            for nest in nests.into_iter().filter(|_| !is_number(Kind::CaveSpider)) {
                for _ in 0..nest.spiders {
                    let food = self.random.between(0.6, 1.0);
                    self.arrive(Kind::CaveSpider, nest.middle(), food, false);
                }
            }
            for (kind, count) in Kind::ALL.into_iter().zip(counts).filter(|k| !is_number(k.0) || k.0 == Kind::Beaver) {
                let group = kind.group();
                // Spread evenly, so that no land has none by chance.
                let owed = &mut owed[kind as usize];
                *owed += count * suits[kind as usize] / group as f32;
                while *owed >= 1.0 {
                    *owed -= 1.0;
                    let at = self.somewhere(kind, pos);
                    if kind == Kind::Beaver {
                        self.lodging.push(Search::new(at, true));
                        continue;
                    }
                    for _ in 0..group {
                        let winter = kind.hibernates() && season(time) == Season::Winter;
                        let hibernating = winter && self.random.next() < USUALLY_FAT;
                        let food = match kind {
                            Kind::Bear if hibernating || !winter => usual_fat(time),
                            _ if hibernating => kind.species().hibernates.as_ref().map_or(food, |h| h.fat),
                            _ => food,
                        };
                        let food = (food + self.random.between(-0.2, 0.2)).clamp(0.1, 1.0);
                        let before = self.roamers.len();
                        self.arrive(kind, at, food, hibernating);
                        if self.roamers.len() > before {
                            self.nest_already(time);
                        }
                        if kind == Kind::Bear && hibernating && lives_at(&self.land, kind, at) {
                            self.move_into_cave(self.roamers.len() - 1, beds.clone());
                        }
                    }
                }
            }
        }
    }

    /// The animal that just arrived may have laid eggs before.
    fn nest_already(&mut self, time: f64) {
        let Some(r) = self.roamers.last_mut().filter(|r| r.kind.nests().is_some() && breeds(r.kind, time)) else {
            return;
        };
        if self.random.next() >= USUALLY_NESTS {
            return;
        }
        self.last_id += 1;
        r.life.id = self.last_id;
        let mut nest = Nest::new(r.kind, r.life.id, r.pos);
        let count = 1 + (self.random.next() * USUALLY_LAID) as usize;
        nest.eggs = (0..count).map(|_| Egg::warmed(HATCHES * f64::from(self.random.next()))).collect();
        self.nests.push(nest);
    }

    /// Let a bear that hibernates be in a cave, if there's one near without another bear. `beds` is where it could be, if
    /// that's known.
    fn move_into_cave(&mut self, i: usize, beds: Option<Vec<Flat>>) {
        let pos = self.roamers[i].pos;
        let mut beds = beds.unwrap_or_else(|| beds_near(&self.land, pos, KNOWS_CAVE));
        let sleeping = |p: Flat| {
            let mut bears = self.roamers.iter().filter(|r| r.kind == Kind::Bear && r.hibernating);
            bears.any(|r| r.pos.distance(p) < 2.0)
        };
        beds.retain(|bed| bed.distance(pos) < KNOWS_CAVE);
        beds.sort_by(|a, b| a.distance(pos).total_cmp(&b.distance(pos)));
        let bed = beds.into_iter().find(|&bed| !sleeping(bed) && self.areas.contains_key(&area_of(bed)));
        self.roamers[i].pos = bed.unwrap_or(pos);
    }

    /// Beavers without lodges look for places for them: those on new land, and now and then one of the others. In a new
    /// world, they all have them already.
    fn settle_beavers(&mut self, time: f64, is_new: bool) {
        let new = std::mem::take(&mut self.new);
        let beavers = self.roamers.iter().filter(|r| r.kind == Kind::Beaver);
        let homeless = beavers.filter(|r| self.lodges.home(r.pos).is_none());
        let mut searches: Vec<_> = homeless.map(|r| Search::new(r.pos, new.contains(&area_of(r.pos)))).collect();
        searches.append(&mut self.lodging);
        if is_new {
            self.lodges.search_all(&self.land, time, searches);
        } else {
            let busy = !self.lodges.searches.is_empty();
            searches.retain(|s| s.old || (!busy && self.random.next() < LOOKS_FOR_HOME));
            self.lodges.searches.extend(searches);
        }
        self.count_residents();
    }

    /// Beavers that were on their way to their pile with a log get there, unless a player would see it grow by itself.
    fn bring_logs(&mut self, players: &Crowd) {
        for r in self.roamers.iter_mut().filter(|r| r.near.is_none() && r.carries.is_some()) {
            let home = self.lodges.home(r.pos);
            if let Some(i) = home.filter(|&i| players.distance(self.lodges.all[i].xz()) > UNSEEN) {
                r.carries = None;
                self.lodges.store_log(i);
            }
        }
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
    fn somewhere(&mut self, kind: Kind, area: AreaPos) -> Flat {
        let mut place = || area.at(Vec2::new(self.random.next(), self.random.next()));
        let first = place();
        if kind.lives_in_caves() {
            let floors = self.land.terrain.cave_floors(area.x * AREA as i32, area.z * AREA as i32, AREA as i32);
            let pick = floors.get((self.random.next() * floors.len() as f32) as usize);
            return pick.map_or(first, |f| f.at.as_vec3().xz() + 0.5).into();
        }
        if !kind.needs_water() {
            return first.into();
        }
        let mut places = std::iter::once(first).chain(std::iter::repeat_with(place).take(40));
        places.find(|&p| lives_at(&self.land, kind, p.into())).unwrap_or(first).into()
    }

    fn arrive(&mut self, kind: Kind, pos: Flat, food: f32, hibernating: bool) {
        if lives_at(&self.land, kind, pos) {
            let life = Life::grown(kind, pos);
            self.roamers.push(Roamer {
                kind,
                pos,
                food,
                health: kind.health(),
                hibernating,
                life,
                near: None,
                carries: None,
            });
        }
    }

    fn step(&mut self, players: &Crowd, time: f64, hunted: &Crowd) {
        let weather = Weather::new(self.land.seed, time);
        for area in self.areas.values_mut() {
            let here = weather.at(area.middle);
            area.temperature = here.temperature;
            area.snow = settled(area.snow, &here, STEP as f32);
            let unseen = if here.temperature > 0.0 { WARM_REGROWS } else { COLD_REGROWS };
            area.water.regrow(unseen);
            area.tidbits.regrow(unseen);
            area.gnats.regrow(WARM_REGROWS);
            let grows = here.temperature > 0.0 && area.snow < 1.0;
            for plant in Plant::ALL.into_iter().filter(|p| grows || p.grows_in_winter()) {
                area.plants[plant as usize].regrow(forage::GROWS_BACK);
            }
            if grows {
                area.trees.regrow(TREE_REGROWS);
            }
        }
        self.bring_logs(players);
        // The strong eat first, so that when there's too little, it's enough for some.
        self.roamers.sort_by(|a, b| b.food.total_cmp(&a.food));
        self.hibernate(time);
        self.graze(time);
        self.chill(time);
        self.hunt(time);
        self.grow();
        // Those near a player are seen to die.
        self.roamers.retain(|r| r.near.is_some() || !r.is_done());
        self.breed(time);
        crate::milk::make(&mut self.roamers, DAYS);
        self.hatch(time);
        self.wander(time, hunted);
        // Where their water is gone.
        let dry = |p: Flat| !self.land.is_wet(p.x.floor() as i32, p.z.floor() as i32);
        self.roamers.retain(|r| r.is_kept() || !(r.kind.swims() || r.kind.floats()) || !dry(r.pos));
        self.count_residents();
        let random = &mut self.random;
        self.lodges.stock(&self.land, time, |p| players.distance(p) > UNSEEN, || random.next());
        self.lodges.rot(time);
        if self.open {
            self.immigrate(time);
        }
    }

    /// Nothing walks from one cave to another, so where fewer live than usual, now and then a grown one is added: see
    /// `TURNS_UP`. Players don't see that happen: see `Sim::cave_comes`.
    fn turn_up(&mut self, time: f64) {
        let (counts, _, food) = usual(time);
        let caves: Vec<_> = self.areas.iter().filter(|(_, a)| a.cave > 0.0).map(|(pos, a)| (*pos, a.cave)).collect();
        for kind in Kind::IN_CAVES {
            let mut there: HashMap<AreaPos, f32> = HashMap::default();
            for r in self.roamers.iter().filter(|r| r.kind == kind) {
                *there.entry(area_of(r.pos)).or_default() += 1.0;
            }
            for &(pos, cave) in &caves {
                // It may have just gone next door.
                let here: f32 = around(pos, 1).filter_map(|a| there.get(&a)).sum();
                let usual: f32 = around(pos, 1).filter_map(|a| self.areas.get(&a)).map(|a| a.cave).sum();
                let usual = counts[kind as usize] * usual / ROOMY;
                let missing = (1.0 - here / usual).max(0.0);
                if self.random.next() < TURNS_UP * counts[kind as usize] * cave / ROOMY * missing {
                    let at = self.somewhere(kind, pos);
                    self.arrive(kind, at, food, false);
                }
            }
        }
    }

    /// The same of spiders, in each nest of which some are missing.
    fn turn_up_in_nests(&mut self) {
        let mut there: HashMap<IVec2, u32> = HashMap::default();
        let cell = |p: Flat| p.floor().as_ivec2();
        for r in self.roamers.iter().filter(|r| r.kind == Kind::CaveSpider) {
            *there.entry(cell(r.pos)).or_default() += 1;
        }
        let nests: Vec<_> = self.areas.values().flat_map(|a| a.nests.iter().copied()).collect();
        for nest in nests {
            let here = there.get(&cell(nest.middle())).copied().unwrap_or(0);
            if self.random.next() < TURNS_UP * nest.spiders.saturating_sub(here) as f32 {
                self.arrive(Kind::CaveSpider, nest.middle(), USUALLY_FED, false);
            }
        }
    }

    /// Songbirds that left for winter come back: the more are missing, the more of them do, to where they like it.
    fn welcome_songbirds(&mut self, time: f64) {
        let counts = usual(time).0;
        for kind in Kind::SONGBIRDS.into_iter().filter(|k| k.species().migrates) {
            let wanted = |a: &Area| counts[kind as usize] * a.suits(kind) * present(kind, a, time);
            let wanted: Vec<_> = self.areas.iter().map(|(pos, a)| (*pos, wanted(a))).collect();
            let all: f32 = wanted.iter().map(|w| w.1).sum();
            let here = self.roamers.iter().filter(|r| r.kind == kind).count() as f32;
            let missing = 1.0 - here / all.max(1.0);
            for (pos, count) in wanted {
                if self.random.next() < count * missing {
                    let at = self.somewhere(kind, pos);
                    self.arrive(kind, at, 0.8, false);
                }
            }
        }
    }

    /// Geese and most songbirds leave in autumn, and come back in spring.
    fn migrate(&mut self, players: &Crowd, time: f64) {
        let seed = self.land.seed;
        // Those that a player could see fly off aren't gone yet.
        let seen = |r: &Roamer| r.kind == Kind::Goose && players.distance(r.pos) < geese::SEEN;
        let stays = |r: &Roamer| r.is_kept() || !geese::all_left(time) && seen(r);
        let leaves = |r: &Roamer| r.kind.species().migrates && geese::have_left(seed, r.kind, r.pos.raw().into(), time);
        self.roamers.retain(|r| stays(r) || !leaves(r));
        if !geese::return_at(time) {
            return;
        }
        self.welcome_songbirds(time);
        let usual = usual(time).0[Kind::Goose as usize];
        let wanted: f32 =
            self.areas.values().map(|a| usual * a.suits(Kind::Goose) * present(Kind::Goose, a, time)).sum();
        let here = self.roamers.iter().filter(|r| r.kind == Kind::Goose && !r.life.tame).count();
        if (here + (self.arriving.len() + 1) * geese::FLOCK) as f32 > wanted {
            return;
        }
        let water: Vec<_> =
            self.areas.iter().filter(|(_, a)| a.suits(Kind::Goose) > 0.03).map(|(pos, _)| *pos).collect();
        let pick = (self.random.next() * water.len() as f32) as usize;
        let Some(&area) = water.get(pick) else { return };
        let at = self.somewhere(Kind::Goose, area);
        if !lives_at(&self.land, Kind::Goose, at) {
            return;
        }
        if players.distance(at) < geese::SEEN {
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
    fn mothers(&self) -> HashMap<u32, Flat> {
        self.roamers.iter().filter(|r| r.life.id > 0).map(|r| (r.life.id, r.pos)).collect()
    }

    fn hibernate(&mut self, time: f64) {
        let winter = season(time) == Season::Winter;
        let starts = winter && time.rem_euclid(YEAR) < WINTER + TURNS_IN * DAY;
        for i in 0..self.roamers.len() {
            let r = &mut self.roamers[i];
            let Some(hibernation) = &r.kind.species().hibernates else { continue };
            let was = r.hibernating;
            r.hibernating = if was { winter && r.food > EMPTY } else { starts && r.food >= hibernation.fat };
            // Those near the player walk there, and the young are with their mother.
            if r.kind == Kind::Bear && r.life.mother == 0 && r.hibernating && !was && r.near.is_none() {
                self.move_into_cave(i, None);
            }
        }
    }

    /// Let all use up food, and eat what isn't an animal.
    fn graze(&mut self, time: f64) {
        let (autumn, winter) = (season(time) == Season::Autumn, season(time) == Season::Winter);
        for r in &mut self.roamers {
            let species = r.kind.species();
            let uses = match &species.hibernates {
                Some(hibernation) if r.hibernating => hibernation.uses,
                Some(_) if autumn => HOARD,
                _ if r.kind.swims() && winter => SLUGGISH,
                _ => 1.0,
            };
            let needs = species.needs * DAYS;
            let mut eaten = 0.0;
            let lodge = if winter && r.kind.eats(Food::Branches) { self.lodges.home(r.pos) } else { None };
            if let Some(i) = lodge {
                // Under the ice.
                eaten = self.lodges.eat(i, if r.food < 1.0 { needs * STORED_FEAST } else { needs });
            } else if !r.hibernating
                // Without water, beavers starve.
                && (r.kind != Kind::Beaver || lives_at(&self.land, r.kind, r.pos))
                && let Some(area) = self.areas.get_mut(&area_of(r.pos))
            {
                // Up to what it uses up meanwhile, and what it lacks.
                let most = if species.fasts && winter { 0.0 } else { FEAST };
                let room = (appetite(r.kind, time) - r.food) / DAYS * species.endures;
                let wanted = needs * (room + uses).clamp(0.0, most);
                // Those near the player go and eat by themselves, but for what isn't really there. Tame ones only get
                // what is.
                for &food in species.eats.iter().filter(|f| r.near.is_none() || (f.is_fake() && !r.life.tame)) {
                    eaten += area.feed(r, food, (wanted - eaten).max(0.0), needs, &mut self.random);
                }
            }
            let gains = if needs > 0.0 { eaten / needs } else { 0.0 };
            r.food = (r.food + (gains - uses) * DAYS / species.endures).clamp(0.0, 1.0);
            heal(r);
        }
    }

    /// Cold hurts those that aren't near the player. For others, see `Sim::chill_animal`.
    fn chill(&mut self, time: f64) {
        let winter = season(time) == Season::Winter;
        for r in self.roamers.iter_mut().filter(|r| r.near.is_none()) {
            let Some(area) = self.areas.get(&area_of(r.pos)) else { continue };
            let in_lodge = winter && r.kind.has_lodge() && self.lodges.home(r.pos).is_some();
            r.chill(area.temperature, area.snow, in_lodge, DAYS);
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
            if winter && r.kind.has_lodge() {
                continue;
            }
            prey.entry(area_of(r.pos)).or_default().push(i);
        }
        let mut caught = vec![false; self.roamers.len()];
        for i in 0..self.roamers.len() {
            let Roamer { kind: hunter, pos, food, near, hibernating, life, .. } = self.roamers[i];
            let Some(hunt) = &hunter.species().hunts else { continue };
            let idle = hibernating || near.is_some() || food <= 0.0 || life.is_young();
            if idle || !would_hunt(hunter, food, time) {
                continue;
            }
            let here = around(area_of(pos), 1).flat_map(|a| prey.get(&a).into_iter().flatten().copied());
            // Those under the ice are safe from birds.
            let safe = |kind: Kind| winter && kind.swims() && !hunter.swims();
            let hunted = |r: &Roamer| {
                let in_reach = || hunter.swims() || salmon::in_reach(&self.land, r.kind, r.pos.raw(), time);
                hunter.preys_on(r.kind, &r.life).is_some() && !safe(r.kind) && in_reach()
            };
            let here: Vec<_> = here.filter(|&p| !caught[p] && hunted(&self.roamers[p])).collect();
            // Few are hard to find.
            let many = here.len() as f32;
            let random = &mut self.random;
            if random.next() >= hunt.catches * many * many / (many + FEW) {
                continue;
            }
            let pick = here[(random.next() * here.len() as f32) as usize];
            let escapes = hunter.preys_on(self.roamers[pick].kind, &self.roamers[pick].life).unwrap_or_default();
            if random.next() < escapes {
                continue;
            }
            caught[pick] = true;
            let prey = self.roamers[pick].kind.worth(&self.roamers[pick].life, self.roamers[pick].food);
            let fed = |r: &&mut Roamer| {
                // Others than packs take it to their young.
                let close = r.pos.distance(pos) < AREA || !hunter.hunts_in_packs();
                let here = !r.hibernating && r.near.is_none() && close;
                r.kind == hunter && here && hunter.shares(&life, &r.life)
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
        // A dragon has no more of them as long as one lives with it.
        let dragons = self.roamers.iter().filter(|r| r.kind == Kind::IceDragon);
        let busy: HashSet<u32> = dragons.map(|r| r.life.mother).filter(|&id| id > 0).collect();
        for r in &mut self.roamers {
            let young = &r.kind.species().young;
            if r.food < young.fat || r.health <= 0.0 || !r.life.may_breed(r.kind) || !breeds(r.kind, time) {
                continue;
            }
            if busy.contains(&r.life.id) {
                continue;
            }
            // Tame ones lay where they are: see `tame`.
            if r.life.tame && r.kind.nests().is_some() {
                continue;
            }
            if self.random.next() < young.a_day * DAYS {
                let nest = self.nests.iter_mut().find(|n| r.life.id > 0 && n.mother == r.life.id);
                if nest.as_ref().is_some_and(|n| n.eggs.len() >= r.kind.clutch().into()) {
                    continue;
                }
                r.food -= young.costs;
                if r.life.id == 0 {
                    self.last_id += 1;
                    r.life.id = self.last_id;
                }
                if r.kind.nests().is_some() {
                    match nest {
                        Some(nest) => nest.eggs.push(Egg::of(r.life.tame)),
                        None => {
                            // Dragons may be out to hunt.
                            let is_in_lair = r.kind.nests() == Some(Site::Lair);
                            let lair = if is_in_lair { home_of_dragon(&self.land, r.pos) } else { r.pos };
                            let nest = Nest::new(r.kind, r.life.id, lair);
                            self.nests.push(Nest { eggs: vec![Egg::of(r.life.tame)], ..nest });
                        }
                    }
                    continue;
                }
                let life = Life { age: 0.0, id: 0, mother: r.life.id, tame: r.life.tame, milk: 0.0 };
                born.push(Roamer {
                    food: 0.6,
                    health: life.health(r.kind),
                    life,
                    near: None,
                    carries: None,
                    ..r.clone()
                });
            }
        }
        self.roamers.extend(born);
    }

    /// Eggs hatch once they were kept warm for long enough: see `nests`. What's left of empty nests is gone after winter,
    /// if their birds are.
    fn hatch(&mut self, time: f64) {
        let mothers = self.mothers();
        // Where birds are that aren't seen to sit on their eggs, and where any are.
        let grown = || self.roamers.iter().filter(|r| r.kind.nests().is_some() && !r.life.is_young());
        let far: HashSet<_> = grown().filter(|r| r.near.is_none()).map(|r| (r.kind, area_of(r.pos))).collect();
        let any: HashSet<_> = grown().map(|r| (r.kind, area_of(r.pos))).collect();
        let mut born = Vec::new();
        for nest in self.nests.iter_mut().filter(|n| !n.eggs.is_empty()) {
            let (kind, pos) = (nest.kind, nest.pos);
            let around = |birds: &HashSet<(Kind, AreaPos)>| around(area_of(pos), 1).any(|a| birds.contains(&(kind, a)));
            let warm = match kind.nests() {
                Some(Site::Lair) => mothers.contains_key(&nest.mother),
                _ => nest.is_warm(time) || around(if nest.place.is_some() { &far } else { &any }),
            };
            nest.eggs.iter_mut().for_each(|egg| egg.pass(warm, STEP));
            nest.eggs.retain(|egg| !egg.is_bad());
            born.extend(
                nest.eggs.extract_if(.., |egg| egg.hatches(kind)).map(|egg| (kind, pos, nest.mother, egg.tame)),
            );
        }
        for (kind, pos, mother, tame) in born {
            let life = Life { age: 0.0, id: 0, mother: self.takes_to(kind, pos, mother), tame, milk: 0.0 };
            let health = life.health(kind);
            self.roamers.push(Roamer {
                kind,
                pos,
                food: 0.6,
                health,
                hibernating: false,
                life,
                near: None,
                carries: None,
            });
        }
        if season(time) == Season::Winter {
            let lasts = |n: &Nest| !n.eggs.is_empty() || mothers.contains_key(&n.mother);
            let left = self.nests.extract_if(.., |n| !lasts(n));
            self.old_nests.extend(left.filter_map(|n| n.place));
        }
    }

    /// Whom one that just hatched follows: the one whose nest it is, or else the nearest that's grown, if one is near.
    fn takes_to(&mut self, kind: Kind, pos: Flat, mother: u32) -> u32 {
        if self.roamers.iter().any(|r| r.life.id == mother && mother > 0) {
            return mother;
        }
        let near = |r: &&mut Roamer| r.kind == kind && !r.life.is_young() && r.pos.distance(pos) < TAKES_TO;
        let nearest =
            self.roamers.iter_mut().filter(near).min_by(|a, b| a.pos.distance(pos).total_cmp(&b.pos.distance(pos)));
        let Some(bird) = nearest else { return 0 };
        if bird.life.id == 0 {
            self.last_id += 1;
            bird.life.id = self.last_id;
        }
        bird.life.id
    }

    fn wander(&mut self, time: f64, hunted: &Crowd) {
        let winter = season(time) == Season::Winter;
        // How much there is to hunt, for each predator.
        let prey: [HashMap<AreaPos, f32>; KINDS] = Kind::ALL.map(|hunter| {
            let mut prey = HashMap::default();
            if hunter.species().hunts.is_some() {
                for r in self.roamers.iter().filter(|r| !r.hibernating) {
                    if hunter.preys_on(r.kind, &r.life).is_some() {
                        *prey.entry(area_of(r.pos)).or_default() += hunter.filled_by(r.kind.usually_worth());
                    }
                }
            }
            prey
        });
        // No more than a pack goes for a player, with those that are near them already.
        let near = self.roamers.iter().filter(|r| r.near.is_some());
        let wolves = near.clone().filter(|r| r.kind == Kind::Wolf && !r.life.is_young());
        let mut wolves: Vec<_> = wolves.map(|r| r.pos).collect();
        // Nor more than one bear.
        let mut bears: Vec<_> = near.filter(|r| r.is_desperate(time)).map(|r| r.pos).collect();
        let around_player = |all: &[Flat], p: Flat| all.iter().filter(|a| a.distance(p) < SMELLS_PLAYER).count();
        let runs = |r: &&Roamer| r.kind == Kind::Salmon && salmon::in_reach(&self.land, r.kind, r.pos.raw(), time);
        let salmon: Vec<_> = self.roamers.iter().filter(runs).map(|r| r.pos).collect();
        // Where each pack's leader is, and how many follow.
        let mut packs: Vec<(Flat, usize)> = Vec::new();
        let mothers = self.mothers();
        let nesting: HashMap<u32, Flat> =
            self.nests.iter().filter(|n| !n.eggs.is_empty()).map(|n| (n.mother, n.pos)).collect();
        let mut left = vec![false; self.roamers.len()];
        for (i, gone) in left.iter_mut().enumerate() {
            let Roamer { kind, pos, food, hibernating, near, life, .. } = self.roamers[i];
            // Those that were just born: see `tame`.
            if life.tame && near.is_none() {
                continue;
            }
            // The young are with their mother. Those of dragons stay in the lair: see `fly_out`.
            if near.is_none()
                && life.is_young()
                && kind != Kind::IceDragon
                && let Some(&to) = mothers.get(&life.mother)
            {
                self.roamers[i].pos = to;
                continue;
            }
            if kind == Kind::IceDragon {
                if near.is_none() {
                    self.fly_out(i, &prey[kind as usize], time);
                }
                continue;
            }
            if kind == Kind::CaveSpider {
                continue;
            }
            let home = if kind == Kind::Beaver { self.lodges.home(pos) } else { None };
            if near.is_some() || hibernating || (winter && home.is_some()) {
                continue;
            }
            if kind == Kind::Salmon
                && !life.is_young()
                && (salmon::run_at(time) || salmon::in_river(&self.land, pos.raw()))
            {
                let next = salmon::swim_far(&self.land, pos.raw(), time, &mut self.random);
                let known = self.areas.contains_key(&area_of(next.into()));
                *gone = !known && self.open;
                if known {
                    self.roamers[i].pos = next.into();
                }
                continue;
            }
            // Those with eggs stay around their nest.
            let mut to = nesting.get(&life.id).copied();
            let mut leads = false;
            let smelled = hunted.nearest(pos).filter(|p| p.distance(pos) < SMELLS_PLAYER);
            if kind == Kind::Wolf {
                let pack = packs.iter_mut().find(|p| p.1 < PACK && p.0.distance(pos) < FOLLOWS);
                let hunts = kind.eats(Food::Player) && food < HUNGRY && !life.is_young();
                let smelled = smelled.filter(|p| hunts && around_player(&wolves, *p) < PACK);
                if let Some(player) = smelled {
                    wolves.push(player);
                    to = Some(player);
                } else if let Some(pack) = pack {
                    pack.1 += 1;
                    to = Some(pack.0);
                } else {
                    leads = true;
                }
            }
            let is_free = |p: &Flat| around_player(&bears, *p) == 0;
            if let Some(player) = smelled.filter(|p| self.roamers[i].is_desperate(time) && is_free(p)) {
                bears.push(player);
                to = Some(player);
            }
            let fishes = kind == Kind::Bear && to.is_none() && !salmon.is_empty() && would_hunt(kind, food, time);
            // Not always, so that it gets around lakes.
            if fishes && self.random.next() < HEADS_TO_FISH {
                let nearest = salmon.iter().copied().min_by(|a, b| a.distance(pos).total_cmp(&b.distance(pos)));
                to = nearest.filter(|s| s.distance(pos) < COMES_TO_FISH);
            }
            // Where its water is gone, it looks for other.
            let lost = kind == Kind::Beaver && !lives_at(&self.land, kind, pos);
            // The best of a few places, if it can be there.
            let mut places = [0; 3].map(|_| {
                let way = Vec2::from_angle(self.random.between(0.0, std::f32::consts::TAU));
                let strays = kind.needs_water() && (self.random.next() < STRAYS || lost);
                let next = match to {
                    _ if strays => pos + way * self.random.between(0.0, STRAYS_FAR),
                    Some(to) => pos + (to - pos).clamp_length_max(kind.roams()) + way * 5.0,
                    None => pos + way * kind.roams(),
                };
                let offers = self.areas.get(&area_of(next)).map_or(0.0, |a| a.offers(kind)) * 3.0;
                // Those that eat other things too go by those.
                let hunted = kind.species().only_hunts().then(|| &prey[kind as usize]);
                let hunted = hunted.map_or(0.0, |prey| around(area_of(next), 1).filter_map(|a| prey.get(&a)).sum());
                let rivals = packs.iter().filter(|p| kind == Kind::Wolf && p.0.distance(next) < FOLLOWS).count();
                // Songbirds go by the trees, too.
                let trees = self.areas.get(&area_of(next)).filter(|_| kind.is_songbird());
                let trees = trees.map_or(0.0, |a| a.suits(kind)) * 3.0;
                let score = offers + hunted + trees - rivals as f32 * 2.0;
                (score + self.random.next(), next)
            });
            places.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Those with a lodge stay around it, unless they leave for another place.
            let stays =
                |p: Flat| home.is_none_or(|i| self.lodges.all[i].is_home(p) || p.distance(pos) > 2.0 * kind.roams());
            // Owls stay where there are old trees, if they're there.
            let roosts = |p: Flat| kind != Kind::Owl || self.areas.get(&area_of(p)).is_none_or(|a| a.old > 0.0);
            let fits = |p: &Flat| lives_at(&self.land, kind, *p) && stays(*p) && (roosts(*p) || !roosts(pos));
            let next = places.into_iter().map(|p| p.1).find(fits);
            if let Some(next) = next {
                let known = self.areas.contains_key(&area_of(next));
                if known {
                    self.roamers[i].pos = next;
                }
                // Caves go on elsewhere, but what's in them stays.
                *gone = !known && self.open && !kind.lives_in_caves() && self.random.next() < LEAVES;
            }
            if leads {
                packs.push((self.roamers[i].pos, 1));
            }
        }
        let mut left = left.into_iter();
        self.roamers.retain(|_| !left.next().unwrap_or(false));
    }

    /// A dragon is in its lair, unless it's hungry. Then it goes where there's the most to hunt. On land that nobody was
    /// near yet, that isn't known, so it just finds something now and then. Its young wait for it to bring them some.
    fn fly_out(&mut self, i: usize, prey: &HashMap<AreaPos, f32>, time: f64) {
        let Roamer { kind, pos, food, life, .. } = self.roamers[i];
        let home = home_of_dragon(&self.land, pos);
        if life.is_young() || !would_hunt(kind, food, time) {
            self.roamers[i].pos = home;
            return;
        }
        let mut place = || {
            let way = Vec2::from_angle(self.random.between(0.0, std::f32::consts::TAU));
            home + way * kind.roams() * self.random.next().sqrt()
        };
        let score = |p: Flat| around(area_of(p), 1).filter_map(|a| prey.get(&a)).sum::<f32>();
        let places = [0; 5].map(|_| place());
        let best = places.into_iter().max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(home);
        if self.areas.contains_key(&area_of(best)) {
            self.roamers[i].pos = best;
        } else if self.random.next() < FINDS_GAME {
            let family = |r: &&mut Roamer| r.kind == kind && r.near.is_none() && kind.shares(&life, &r.life);
            let mut family: Vec<_> = self.roamers.iter_mut().filter(family).map(|r| &mut r.food).collect();
            family.sort_by(|a, b| a.total_cmp(b));
            feast(kind, Kind::Deer.usually_worth(), family.into_iter());
        }
    }

    /// Salmon come up rivers from lakes that aren't known.
    fn run_up_rivers(&mut self, time: f64) {
        if !salmon::set_off_at(time) || is_number(Kind::Salmon) {
            return;
        }
        let Self { land, areas, random, .. } = self;
        let middles = areas.values().map(|a| a.middle.xz().raw());
        let found = salmon::coming_up(land, middles, |p| areas.contains_key(&area_of(p)), random);
        self.add_to_rivers(found, time);
    }

    fn add_to_rivers(&mut self, places: Vec<Flat>, time: f64) {
        let (_, _, food) = usual(time);
        for pos in places.into_iter().filter(|p| self.land.is_wet(p.x.floor() as i32, p.z.floor() as i32)) {
            let (kind, life) = (Kind::Salmon, Life::grown(Kind::Salmon, pos));
            self.roamers.push(Roamer {
                kind,
                pos,
                food,
                health: kind.health(),
                hibernating: false,
                life,
                near: None,
                carries: None,
            });
        }
    }

    /// From land that the player was never near, about as many come as leave.
    fn immigrate(&mut self, time: f64) {
        let (counts, _, food) = usual(time);
        let mut coming = Vec::new();
        for (pos, area) in &self.areas {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if self.areas.contains_key(&pos.beside(dx, dz)) {
                    continue;
                }
                for (kind, count) in Kind::ALL.into_iter().zip(counts) {
                    if kind.lives_in_caves() || !kind.multiplies() || is_number(kind) {
                        continue;
                    }
                    // It's asleep.
                    if kind.hibernates() && season(time) == Season::Winter {
                        continue;
                    }
                    // In the run, they all head for the rivers.
                    let leaves = if kind == Kind::Salmon && salmon::run_at(time) { 1.0 } else { LEAVES };
                    // How many of those in an area cross one side of it in a step.
                    let cross = leaves * count * area.suits(kind) * present(kind, area, time) * kind.roams().min(12.0)
                        / (AREA * std::f32::consts::PI);
                    if self.random.next() < cross {
                        let (along, inside) = (self.random.between(-0.5, 0.5), self.random.between(0.4, 0.5));
                        let side = Vec2::new(dx as f32, dz as f32);
                        let at = area.middle.xz() + (side * inside + side.perp() * along) * AREA;
                        coming.push((kind, at));
                    }
                }
            }
        }
        self.run_up_rivers(time);
        for (kind, at) in coming {
            let food = if kind == Kind::Bear { usual_fat(time) } else { food };
            self.arrive(kind, at.into(), food, false);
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

    #[test]
    fn the_fat_have_young_in_season() {
        let summer = 20.5 * DAY;
        for kind in Kind::ALL.into_iter().filter(|k| k.species().young.a_day > 0.0) {
            for (time, food, has) in [(summer, 0.9, true), (summer, 0.5, false), (WINTER, 0.9, false)] {
                let mut e = Ecology::on(made::land(1));
                let life = if kind == Kind::IceDragon { Life::aged(dragons::MATURE) } else { Life::default() };
                let health = kind.health();
                e.roamers = vec![Roamer {
                    kind,
                    pos: Vec2::ZERO.into(),
                    food,
                    health,
                    hibernating: false,
                    life,
                    near: None,
                    carries: None,
                }];
                for _ in 0..2000 {
                    e.roamers[0].food = food;
                    e.breed(time);
                }
                // Those of birds are still eggs.
                assert!(kind.nests().is_none() || e.roamers.len() == 1);
                assert_eq!(!e.nests.is_empty(), has && kind.nests().is_some());
                let hatches = kind.species().young.hatches;
                e.nests.iter_mut().flat_map(|n| &mut n.eggs).for_each(|egg| egg.warmed = hatches - 1.5 * STEP);
                e.hatch(time);
                assert!(kind.nests().is_none() || e.roamers.len() == 1);
                e.hatch(time + STEP);
                let young = &e.roamers[1..];
                assert_eq!(!young.is_empty(), has, "{kind:?} {time} {food}");
                let id = e.roamers[0].life.id;
                // And have none themselves yet.
                assert!(young.iter().all(|r| r.life.is_young() && r.life.mother == id && id > 0));
            }
        }
    }

    #[test]
    fn a_dragon_has_young_once_it_is_old_enough_and_none_lives_with_it() {
        let laid = |years: f32, with_young: bool| {
            let mut e = Ecology::on(made::land(1));
            let lair = Lair { at: IVec3::ZERO, mouth: None, age: years };
            let mut mother = dragon_of(&lair, 1.0, 0.0);
            mother.life.id = 1;
            let life = Life { age: 0.0, id: 0, mother: 1, ..mother.life };
            let young = Roamer { life, ..mother.clone() };
            e.roamers = std::iter::once(mother).chain(with_young.then_some(young)).collect();
            for _ in 0..2000 {
                e.roamers[0].food = 1.0;
                e.breed(20.5 * DAY);
            }
            e.nests.iter().map(|n| n.eggs.len()).sum::<usize>()
        };
        assert_eq!([laid(5.0, false), laid(50.0, false), laid(50.0, true)], [0, 1, 0]);
    }

    #[test]
    fn a_dragon_feeds_its_young_in_the_lair() {
        let mut e = Ecology::on(made::land(1));
        let lair = Lair { at: IVec3::ZERO, mouth: None, age: 50.0 };
        let mut mother = dragon_of(&lair, 0.8, 0.0);
        mother.life.id = 1;
        let young = Roamer { food: 0.3, life: Life { age: 1.0, mother: 1, ..Life::default() }, ..mother.clone() };
        let home = young.pos;
        e.roamers = vec![mother, young];
        for _ in 0..500 {
            e.roamers[0].food = 0.8;
            (0..2).for_each(|i| e.fly_out(i, &HashMap::default(), 0.0));
        }
        assert!(e.roamers[1].food > 0.7 && e.roamers[1].pos.distance(home) < 1.0);
    }

    #[test]
    fn eggs_hatch_by_how_warm_they_are_and_not_by_what_became_of_their_mother() {
        let (kind, pos) = (Kind::Goose, Flat::from(Vec2::ZERO));
        let goose = |id, tame, near| {
            let life = Life { id, tame, ..Life::default() };
            Roamer { kind, pos, food: 0.9, health: 1.0, hibernating: false, life, near, carries: None }
        };
        // Whom what hatches follows, and whether it's tame, from the egg of a tame one.
        let hatches = |birds: Vec<Roamer>, warm: bool| {
            let mut e = Ecology::on(made::land(1));
            (e.roamers, e.last_id) = (birds, 5);
            let egg = Egg { warmed: HATCHES - STEP, ..Egg::of(true) };
            let warm_at = if warm { WINTER } else { f64::NEG_INFINITY };
            e.nests.push(Nest {
                eggs: vec![egg, Egg::of(false)],
                place: Some(IVec3::ZERO),
                warm_at,
                ..Nest::new(kind, 1, pos)
            });
            e.hatch(WINTER);
            assert_eq!(e.nests.len(), 1, "it stays through winter");
            let chick = e.roamers.iter().find(|r| r.life.is_young());
            chick.map(|r| (r.life.mother, r.life.tame))
        };
        assert_eq!(hatches(vec![goose(1, true, Some(0))], true), Some((1, true)));
        assert_eq!(hatches(vec![goose(1, false, Some(0))], true), Some((1, true)), "someone hit her since");
        assert_eq!(hatches(vec![goose(0, true, Some(0))], true), Some((6, true)), "another took over");
        assert_eq!(hatches(vec![], true), Some((0, true)), "it's in a warm room");
        assert_eq!(hatches(vec![goose(1, true, Some(0))], false), None, "she doesn't sit");
        assert_eq!(hatches(vec![goose(2, false, None)], false), Some((2, true)), "nobody is there to see");
    }

    #[test]
    fn geese_leave_in_autumn() {
        for year in 0..3 {
            let geese_on = |day: f64| {
                let (kind, life) = (Kind::Goose, Life::default());
                let goose = |pos| Roamer {
                    kind,
                    pos,
                    food: 1.0,
                    health: 1.0,
                    hibernating: false,
                    life,
                    near: None,
                    carries: None,
                };
                let mut e = Ecology::on(made::land(1));
                e.roamers = (0..20).map(|i| goose(Vec2::splat(1000.0 + i as f32 * 100.0).into())).collect();
                e.migrate(&Vec2::ZERO.into(), f64::from(year) * YEAR + day * DAY);
                e.roamers.len()
            };
            assert_eq!([0.5, 5.9].map(geese_on), [20; 2]);
            assert_eq!([8.2, 14.0, 20.5].map(geese_on), [0; 3]);
        }
    }

    #[test]
    fn only_great_tits_stay_for_winter_and_the_others_return() {
        let mut e = Ecology::on(made::land(1));
        let mut songbirds = |day: f64| {
            let (mut next, time) = (e.time.map_or(0.0, |t| t + STEP), day * DAY);
            while next <= time {
                e.advance(&Vec2::ZERO.into(), next, &Crowd::default());
                next += STEP;
            }
            Kind::SONGBIRDS.map(|kind| e.roamers.iter().filter(|r| r.kind == kind).count())
        };
        let (summer, winter, spring) = (songbirds(1.0), songbirds(14.0), songbirds(23.5));
        let [tits, others @ ..] = winter;
        assert!(tits * 5 > summer[0] && others == [0; 3], "{summer:?} {winter:?}");
        assert!((1..4).all(|i| summer[i] > 0 && spring[i] * 2 > summer[i]), "{summer:?} {spring:?}");
    }

    #[test]
    fn songbirds_live_among_their_own_trees() {
        let mut area = Area::new(&made::land(1), AreaPos::new(0, 0));
        let mut lives = |crown: Block| {
            area.leaves = CROWNS.map(|b| if b == crown { FULL } else { 0.0 });
            Kind::SONGBIRDS.map(|kind| area.would_suit(kind) > 0.5)
        };
        assert_eq!(lives(Block::BirchLeaves), [true, true, false, false]);
        assert_eq!(lives(Block::PineLeaves), [true, false, true, false]);
        assert_eq!(lives(Block::LarchLeaves), [true, false, true, false]);
        assert_eq!(lives(Block::SpruceLeaves), [true, false, false, true]);
    }

    #[test]
    fn they_grow_up_and_die_of_old_age() {
        for kind in Kind::ALL.into_iter().filter(|k| k.multiplies()) {
            let life = Life { age: 0.0, ..Life::default() };
            let (pos, health) = (Vec2::ZERO, life.health(kind));
            let mut e = Ecology::on(made::land(1));
            e.roamers = vec![Roamer {
                kind,
                pos: pos.into(),
                food: 1.0,
                health,
                hibernating: false,
                life,
                near: None,
                carries: None,
            }];
            let mut age = |days: f32| {
                (0..(days / DAYS) as u32).for_each(|_| e.grow());
                e.roamers[0].clone()
            };
            let year = (YEAR / DAY) as f32;
            assert!(age(0.9 * year).life.is_young());
            let grown = age(0.2 * year);
            assert!(!grown.life.is_young() && !grown.is_done());
            assert!((grown.health / grown.life.health(kind) - 1.0).abs() < 0.01, "{grown:?}");
            assert!(!age(2.0 * year).is_done());
            assert!(age(kind.species().lives * year).is_done());
        }
    }

    #[test]
    fn the_young_stay_with_their_mother() {
        let mut e = Ecology::on(made::land(1));
        e.advance(&Vec2::ZERO.into(), 0.0, &Crowd::default());
        e.advance(&Vec2::ZERO.into(), 2.0 * DAY, &Crowd::default());
        let mothers = e.mothers();
        let young = e.roamers.iter().filter(|r| r.life.is_young());
        let far: Vec<_> = young.filter_map(|r| Some(mothers.get(&r.life.mother)?.distance(r.pos))).collect();
        // Those in or by water may have moved away at once.
        let close = far.iter().filter(|&&d| d < 50.0).count();
        assert!(far.len() > 100 && close * 10 > far.len() * 9, "{} {close}", far.len());
    }

    /// How many of each kind there are over the years, also without predators: run it with
    /// `--ignored --nocapture report_numbers`.
    #[test]
    #[ignore = "it only measures"]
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
        for step in 0..=years * 6 {
            let time = f64::from(step) * 4.0 * DAY;
            while e.time.is_none_or(|t| t + STEP <= time) {
                let next = e.time.map_or(0.0, |t| t + STEP);
                e.advance(&Vec2::ZERO.into(), next, &Crowd::default());
                e.roamers.retain(|r| predators || !matches!(r.kind, Kind::Wolf | Kind::Bear));
            }
            let young = e.roamers.iter().filter(|r| r.life.is_young()).count();
            lines.push(format!("{} {} {:?} {young}", step / 6 + 1, step % 6 * 4, count(&e)));
        }
        lines
    }

    #[test]
    fn hungry_wolves_come_for_the_player() {
        let mut e = Ecology::on(made::land(1));
        e.advance(&Vec2::ZERO.into(), 0.0, &Crowd::default());
        let wolf = Roamer {
            kind: Kind::Wolf,
            pos: Vec2::ZERO.into(),
            food: 0.4,
            health: 50.0,
            hibernating: false,
            life: Life::default(),
            near: None,
            carries: None,
        };
        e.roamers = (0..8)
            .map(|i| Vec2::from_angle(i as f32) * 250.0)
            .filter(|&p| lives_at(&e.land, Kind::Wolf, p.into()))
            .take(1)
            .map(|pos| Roamer { pos: pos.into(), ..wolf.clone() })
            .collect();
        let from = e.roamers[0].pos;
        e.open = false;
        e.advance(&Vec2::ZERO.into(), 0.3 * DAY, &Vec2::ZERO.into());
        assert!(e.roamers[0].pos.distance(Vec2::ZERO) < from.distance(Vec2::ZERO) / 2.0, "{:?}", e.roamers);
    }

    /// A bear, far from the player.
    fn bear(e: &mut Ecology, food: f32) {
        let places = (0..8).map(|i| Vec2::from_angle(i as f32) * 250.0);
        let pos = places.into_iter().find(|&p| lives_at(&e.land, Kind::Bear, p.into())).unwrap();
        e.roamers = vec![Roamer {
            kind: Kind::Bear,
            pos: pos.into(),
            food,
            health: 120.0,
            hibernating: false,
            life: Life::default(),
            near: None,
            carries: None,
        }];
        e.open = false;
    }

    #[test]
    fn thin_bears_come_for_the_player_in_winter_and_starve() {
        let start = WINTER + 1.5 * DAY;
        let mut e = Ecology::on(made::land(1));
        e.advance(&Vec2::ZERO.into(), start, &Crowd::default());
        bear(&mut e, 0.5);
        let from = e.roamers[0].pos;
        e.advance(&Vec2::ZERO.into(), start + 0.5 * DAY, &Vec2::ZERO.into());
        assert!(e.roamers[0].pos.distance(Vec2::ZERO) < from.distance(Vec2::ZERO) / 2.0, "{:?}", e.roamers);
        e.advance(&Vec2::ZERO.into(), SPRING - DAY, &Crowd::default());
        assert!(e.roamers.is_empty(), "{:?}", e.roamers);
    }

    #[test]
    fn bears_fatten_on_berries_and_are_thin_in_spring() {
        let mut e = Ecology::on(made::land(1));
        e.advance(&Vec2::ZERO.into(), 0.0, &Crowd::default());
        bear(&mut e, 0.6);
        e.advance(&Vec2::ZERO.into(), AUTUMN, &Crowd::default());
        assert!(e.roamers[0].food > 0.9, "{:?}", e.roamers);
        assert!(e.areas.values().any(|a| a.plants[Plant::Berries as usize].eaten > 0.0));
        e.roamers[0].food = 0.95;
        e.advance(&Vec2::ZERO.into(), WINTER, &Crowd::default());
        e.roamers[0].food = 0.95;
        e.advance(&Vec2::ZERO.into(), SPRING, &Crowd::default());
        assert!((0.2..0.5).contains(&e.roamers[0].food), "{:?}", e.roamers);
    }

    #[test]
    fn bears_far_away_hunt_deer() {
        let mut e = Ecology::on(made::land(1));
        e.advance(&Vec2::ZERO.into(), 0.0, &Crowd::default());
        bear(&mut e, 0.3);
        let deer = Roamer { kind: Kind::Deer, food: 0.9, ..e.roamers[0].clone() };
        e.roamers.extend(vec![deer; 60]);
        for _ in 0..40 {
            e.roamers[0].food = 0.3;
            e.hunt(0.0);
        }
        assert!(e.roamers.len() < 60, "{}", e.roamers.len());
    }

    #[test]
    fn pike_far_away_hunt_perch_and_young_salmon() {
        let grown = Life::default();
        let young = Life { age: 0.0, ..grown };
        // In winter too, under the ice.
        for time in [0.0, WINTER + DAY] {
            for (kind, life, hunted) in
                [(Kind::Perch, grown, true), (Kind::Salmon, young, true), (Kind::Salmon, grown, false)]
            {
                let mut e = Ecology::on(made::land(1));
                let pos = Vec2::splat(made::LAKES as f32 / 2.0);
                let pike = Roamer {
                    kind: Kind::Pike,
                    pos: pos.into(),
                    food: 0.3,
                    health: Kind::Pike.health(),
                    hibernating: false,
                    life: grown,
                    near: None,
                    carries: None,
                };
                let prey = Roamer { kind, health: life.health(kind), life, ..pike.clone() };
                e.roamers = vec![pike];
                e.roamers.extend(vec![prey; 60]);
                for _ in 0..40 {
                    e.roamers[0].food = 0.3;
                    e.hunt(time);
                }
                assert_eq!(e.roamers.len() < 61, hunted, "{kind:?} {life:?} {time}");
            }
        }
    }

    #[test]
    fn spiders_far_away_hunt_what_lives_in_caves_and_starve_without() {
        let mut e = Ecology::on(made::land(1));
        let (pos, life) = (Vec2::ZERO.into(), Life::default());
        let of = |kind: Kind, food: f32| Roamer {
            kind,
            pos,
            food,
            health: kind.health(),
            hibernating: false,
            life,
            near: None,
            carries: None,
        };
        for kind in Kind::IN_CAVES {
            e.roamers = vec![of(Kind::CaveSpider, 0.3)];
            e.roamers.extend(vec![of(kind, 1.0); 200]);
            let fed = (0..400).any(|_| {
                e.hunt(0.0);
                e.roamers[0].food > 0.3
            });
            assert!(fed && e.roamers.len() == 200, "{kind:?}");
        }
        e.roamers = vec![of(Kind::CaveSpider, 0.3)];
        let days = Kind::CaveSpider.species().endures * 0.3;
        (0..(days / DAYS) as u32 + 2).for_each(|_| e.graze(0.0));
        assert!(e.roamers[0].is_done());
    }

    /// How many live in and around a deep cave system over the years, if nothing comes from elsewhere, or if it may: run
    /// it with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_caves() {
        let runs = (1..=4).flat_map(|seed| [(seed, false), (seed, true)]);
        let runs: Vec<_> = runs.map(|run| std::thread::spawn(move || (run, cave_numbers(run.0, run.1)))).collect();
        for run in runs {
            let ((seed, open), lines) = run.join().unwrap();
            println!(
                "seed {seed}, open {open}: year day bats beetles salamanders spiders+young (how fed), fungi left, floor"
            );
            lines.iter().for_each(|line| println!("{line}"));
        }
    }

    /// How long caves take to fill again once everything in them was killed: run it with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn report_emptied_caves() {
        let runs: Vec<_> = (1..=4).map(|seed| std::thread::spawn(move || (seed, refill(seed)))).collect();
        for (seed, lines) in runs.into_iter().map(|run| run.join().unwrap()) {
            println!(
                "seed {seed}: days since they were emptied, bats beetles salamanders spiders+young (how fed), floor"
            );
            lines.iter().for_each(|line| println!("{line}"));
        }
    }

    fn refill(seed: u32) -> Vec<String> {
        let systems = crate::depths::near(seed, -1500, -1500, 3000);
        let Some(system) = systems.first() else { return Vec::new() };
        let at = Vec2::new(system.mouth.x as f32, system.mouth.z as f32).into();
        let mut e = Ecology::new(seed);
        let mut lines = Vec::new();
        e.advance(&at, 0.0, &Crowd::default());
        let floor: f32 = e.areas.values().map(|a| a.cave).sum();
        let mut tell = |e: &Ecology, day: i32| {
            let [bats, beetles, salamanders] = Kind::IN_CAVES.map(|k| count(e)[k as usize]);
            let spiders = count(e)[Kind::CaveSpider as usize];
            lines.push(format!("{day} {bats} {beetles} {salamanders} {spiders}, {floor}"));
        };
        tell(&e, -1);
        e.roamers.retain(|r| !r.kind.lives_in_caves() && r.kind != Kind::CaveSpider);
        for day in 1..=96 {
            e.advance(&at, f64::from(day) * DAY, &Crowd::default());
            if day % 4 == 0 {
                tell(&e, day);
            }
        }
        lines
    }

    fn cave_numbers(seed: u32, open: bool) -> Vec<String> {
        let systems = crate::depths::near(seed, -1500, -1500, 3000);
        let Some(system) = systems.first() else { return Vec::new() };
        let at = Vec2::new(system.mouth.x as f32, system.mouth.z as f32);
        let mut e = Ecology::new(seed);
        e.open = open;
        let mut lines = Vec::new();
        for step in 0..=60 {
            e.advance(&at.into(), f64::from(step) * 4.0 * DAY, &Crowd::default());
            let numbers = count(&e);
            let [bats, beetles, salamanders] = Kind::IN_CAVES.map(|k| numbers[k as usize]);
            let spiders = e.roamers.iter().filter(|r| r.kind == Kind::CaveSpider);
            let (young, old): (Vec<_>, Vec<_>) = spiders.partition(|r| r.life.is_young());
            let (young, grown) = (young.len(), old.len());
            let fed = old.iter().map(|r| r.food).sum::<f32>() / grown as f32;
            let fungi = e.areas.values().map(|a| a.plants[Plant::Fungi as usize]);
            let (left, grow) = fungi.fold((0.0, 0.0), |(l, g), f| (l + f.left(), g + f.grow));
            let floor: f32 = e.areas.values().map(|a| a.cave).sum();
            lines.push(format!(
                "{} {} {bats} {beetles} {salamanders} {grown}+{young} ({fed:.2}), {left:.0} of {grow:.0}, {floor}",
                step / 6 + 1,
                step % 6 * 4
            ));
        }
        lines
    }

    /// How many fish there are around lakes over the years, and how many of the salmon are young: run it with
    /// `--ignored --nocapture report_fish`.
    #[test]
    #[ignore = "it only measures"]
    fn report_fish() {
        let runs: Vec<_> = (1..=4).map(|seed| std::thread::spawn(move || (seed, fish_numbers(seed)))).collect();
        for run in runs {
            let (seed, lines) = run.join().unwrap();
            println!("seed {seed}: year day perch pike salmon young");
            lines.iter().for_each(|line| println!("{line}"));
        }
    }

    fn fish_numbers(seed: u32) -> Vec<String> {
        let land = Ecology::new(seed).land;
        let mut places = (0..100).flat_map(|r| (0..16).map(move |i| Vec2::from_angle(i as f32) * r as f32 * 100.0));
        let Some(lake) = places.find(|&p| lives_at(&land, Kind::Salmon, p.into())) else { return Vec::new() };
        let mut e = Ecology::new(seed);
        // Nothing comes from elsewhere.
        e.open = false;
        let mut lines = Vec::new();
        for step in 0..=120 {
            e.advance(&lake.into(), f64::from(step) * 4.0 * DAY, &Crowd::default());
            let numbers = count(&e);
            let [perch, pike, salmon] = [Kind::Perch, Kind::Pike, Kind::Salmon].map(|k| numbers[k as usize]);
            let young = e.roamers.iter().filter(|r| r.kind == Kind::Salmon && r.life.is_young()).count();
            lines.push(format!("{} {} {perch} {pike} {salmon} {young}", step / 6 + 1, step % 6 * 4));
        }
        lines
    }

    #[test]
    fn hungry_bears_far_away_come_to_rivers_for_the_salmon_run_and_fish() {
        for (day, food, comes) in [(7.0, 0.5, true), (7.0, 0.95, false), (4.0, 0.5, false)] {
            let mut e = Ecology::on(made::land(1));
            let z = -40;
            let river = Vec2::new(made::river_x(z) as f32 + 0.5, z as f32 + 0.5);
            let start = day * DAY;
            e.advance(&river.into(), start, &Crowd::default());
            bear(&mut e, food);
            e.roamers[0].pos = Flat::from(river + Vec2::X * 130.0);
            let salmon = Roamer { kind: Kind::Salmon, pos: river.into(), food: 0.9, ..e.roamers[0].clone() };
            e.roamers.extend(vec![salmon; 60]);
            let mut closest = f32::MAX;
            for step in 1..=64 {
                // However much else it eats.
                e.roamers.iter_mut().filter(|r| r.kind == Kind::Bear).for_each(|r| r.food = food);
                e.advance(&river.into(), start + STEP * f64::from(step), &Crowd::default());
                let bear = e.roamers.iter().find(|r| r.kind == Kind::Bear).unwrap();
                closest = closest.min(bear.pos.distance(river));
            }
            let caught = count(&e)[Kind::Salmon as usize] < 60;
            assert_eq!(caught, comes, "day {day}, food {food}: {closest}");
            assert!(closest < 25.0 || !comes, "{closest}");
        }
    }
}
