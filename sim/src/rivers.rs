//! Rivers: springs in the hills, streams and rivers from them down to a big lake or the ocean, and the ponds and smaller lakes
//! on the way.
//!
//! `plan` decides where they all go, and how high they are. Here, the course of each is worked out from that, block by block,
//! in square tiles. The land is made to fit: see `valley` for how it is around rivers, and `shape` for their beds and banks.
//!
//! Water is always lower than the land beside it.

use crate::Block;
use crate::chunk::{ChunkPos, SIZE};
use crate::generate::WATER_LEVEL;
use crate::hash::{HashMap, HashSet};
use crate::noise::{along, hash01, mix, noise, noise_over, smoothstep};
use crate::overview::Progress;
use crate::plan::{self, Down, Plan, bend, plan, short, unbend};
use crate::torus::{AROUND, wrap};
use crate::variety;
use crate::water::{PART, spills, tilts};
use crate::ways::SIDES;
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

/// How far a river goes from one point of its course to the next, in blocks.
const STEP: f32 = 8.0;
/// How long the smallest bends of rivers are, and how far they swing out in those, in blocks.
const WINDS: f32 = 42.0;
const WINDING: f32 = 17.0;
/// How far from a river no land is lower than it, in blocks.
const BANKS: f32 = 8.0;
/// How far out of a river its water can get at most, as its edges are ragged, in blocks.
const RAGGED: f32 = 1.6;
/// How far out of the water its banks reach, in blocks.
const REACH: f32 = 28.0;
/// How wide the valleys of the smallest rivers are, from the water to a side, in blocks.
const VALLEYS: [f32; 2] = [32.0, 100.0];
/// Width of the squares that reaches are looked up by, in blocks, and that valleys are.
const SQUARE: i32 = 32;
const WIDE: i32 = 64;
/// Width of the tiles that all of this is worked out in.
const TILE: i32 = 640;
const _: () = assert!(AROUND % TILE == 0 && TILE % WIDE == 0 && WIDE % SQUARE == 0);

type Cell = (i32, i32);

/// How warm the water of a hot spring is, in °C.
pub(crate) const HOT: f32 = 42.0;

/// How much water a spring gives, and the block that it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    Small,
    Medium,
    Large,
    /// As much as a small one, but it's hot.
    Hot,
}

impl Tier {
    pub const ALL: [Tier; 4] = [Tier::Small, Tier::Medium, Tier::Large, Tier::Hot];

    /// In parts.
    pub fn gives(self) -> u32 {
        match self {
            Tier::Small | Tier::Hot => 1,
            Tier::Medium => 4,
            Tier::Large => 16,
        }
    }

    /// Which one a block is the spring of.
    pub(crate) fn of_block(block: Block) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.block() == block)
    }

    pub fn block(self) -> Block {
        match self {
            Tier::Small => Block::SmallSpring,
            Tier::Medium => Block::Spring,
            Tier::Large => Block::LargeSpring,
            Tier::Hot => Block::HotSpring,
        }
    }

    /// How warm its water is, if that's not just as warm as water is around there.
    pub(crate) fn heated_to(self) -> Option<f32> {
        (self == Tier::Hot).then_some(HOT)
    }

    /// The same, or a hot one if heat in the ground gets to it, given how likely that is and a random number.
    pub(crate) fn heated(self, chance: f32, random: f32) -> Self {
        if self == Tier::Small && random < chance { Tier::Hot } else { self }
    }

    /// How far its pool reaches, in blocks.
    pub(crate) fn pool(self) -> f32 {
        match self {
            Tier::Small => 1.5,
            Tier::Medium => 2.3,
            Tier::Large => 3.8,
            Tier::Hot => 2.8,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spring {
    pub x: i32,
    /// It's level with its pool.
    pub y: i32,
    pub z: i32,
    pub tier: Tier,
}

impl Spring {
    pub(crate) fn moved(self, by: IVec2) -> Self {
        Self { x: self.x + by.x, z: self.z + by.y, ..self }
    }
}

/// Part of a river from one point to another, or the pool of a spring, around one.
#[derive(Clone, Copy)]
struct Reach {
    ends: [Vec2; 2],
    /// The y of the highest water block, before it's rounded down.
    levels: [f32; 2],
    /// Half of how wide it is.
    half: [f32; 2],
    /// How much water goes from the first end to the second, in parts.
    flow: u32,
}

impl Reach {
    /// How far a point is from the water, less than 0 if it's in it, the level of that, and half of how wide it is there.
    fn at(&self, p: Vec2) -> (f32, f32, f32) {
        let ([a, b], along) = (self.ends, along(self.ends, p));
        let half = mix(self.half, along);
        (p.distance(a.lerp(b, along)) - half, mix(self.levels, along).floor(), half)
    }
}

/// Part of a river's valley.
#[derive(Clone, Copy)]
struct Valley {
    ends: [Vec2; 2],
    levels: [f32; 2],
    half: f32,
    /// How far from the middle of the river it gets.
    wide: f32,
}

/// What rivers make of a column.
#[derive(Clone, Copy)]
pub(crate) struct Shaped {
    pub height: f32,
    /// The y of the highest block of the water that's here or close by.
    pub level: Option<i32>,
    /// How far that is, less than 0 if it's here.
    pub away: f32,
    pub spring: Option<Tier>,
    /// How much deeper than others the sill is cut that's here if it's a step down, in blocks: see `Sill`.
    cut: f32,
}

/// What a column is like before there are rivers.
#[derive(Clone, Copy)]
pub(crate) struct Lies {
    pub height: f32,
    /// Whether it's in a big lake, the ocean, or water that's level with them.
    pub is_lake: bool,
    /// How far the closest smaller lake is, less than 0 in it, and the y of its highest water.
    pub pond: Option<(f32, f32)>,
}

/// Things that get to some of the squares in and by a tile. Each is only here once, and squares have its number.
struct BySquare<T> {
    all: Box<[T]>,
    /// Which get to each square: those of the first, by x and then z, then those of the next, and so on.
    numbers: Box<[u16]>,
    /// Where those of each square start, and the end.
    starts: Box<[u16]>,
    /// The first square, and how many there are along each side.
    first: IVec2,
    along: i32,
}

impl<T> BySquare<T> {
    /// Of a tile with squares that are this wide, and so many more on each side of it. Each thing comes with the squares that
    /// it gets to, wherever those are.
    fn new<S: Iterator<Item = Cell>>(tile: Cell, width: i32, more: i32, things: impl Iterator<Item = (T, S)>) -> Self {
        let first = corner_and_middle(tile).0 / width - more;
        let along = TILE / width + 2 * more;
        let number = |n: usize| u16::try_from(n).expect("a tile isn't that big");
        let mut by_square = vec![Vec::new(); (along * along) as usize];
        let mut all = Vec::new();
        for (thing, squares) in things {
            let inside = squares.filter_map(|square| nth_square(first, along, square));
            if inside.map(|square| by_square[square].push(number(all.len()))).count() > 0 {
                all.push(thing);
            }
        }
        let mut starts = vec![0];
        let mut end = 0;
        starts.extend(by_square.iter().map(|some| {
            end += some.len();
            number(end)
        }));
        Self { all: all.into(), numbers: by_square.concat().into(), starts: starts.into(), first, along }
    }

    /// What gets to a square, in the order in which it was added.
    fn at(&self, square: Cell) -> impl ExactSizeIterator<Item = &T> {
        let nth = nth_square(self.first, self.along, square);
        let range = nth.map_or(0..0, |i| self.starts[i].into()..self.starts[i + 1].into());
        self.numbers[range].iter().map(|&nth| &self.all[usize::from(nth)])
    }

    fn squares(&self) -> impl Iterator<Item = Cell> + use<T> {
        let (first, along) = (self.first, self.along);
        (0..along).flat_map(move |x| (0..along).map(move |z| (first.x + x, first.y + z)))
    }
}

/// Which one a square is of those from the first on, if it's one of them.
fn nth_square(first: IVec2, along: i32, square: Cell) -> Option<usize> {
    let IVec2 { x, y: z } = IVec2::from(square) - first;
    let inside = (0..along).contains(&x) && (0..along).contains(&z);
    inside.then_some((x * along + z) as usize)
}

/// The reaches and springs in a tile and right by it: what a column is like goes by those beside it. They're only needed where
/// a column is looked at closely, as where land is made.
struct Reaches {
    by_square: BySquare<Reach>,
    springs: HashMap<Cell, Spring>,
}

/// The way of the river from a node of the plan to the next.
struct Course {
    /// Where it goes, with the levels as in `Reach`.
    points: Vec<(Vec2, f32)>,
    half: [f32; 2],
    flow: u32,
    spring: Option<Tier>,
    /// How far from the water its valley gets.
    valley: f32,
}

impl Course {
    fn new(plan: &Plan, seed: u32, id: u32) -> Option<Self> {
        let node = &plan.nodes[id as usize];
        let way = plan.way(id).filter(|_| node.flow > 0)?;
        let below = match node.down {
            Down::Node(down) => Some((down, &plan.nodes[down as usize])),
            _ => None,
        };
        // It goes straight on from what brings the most water, and others join from the side.
        let from = node.main.and_then(|main| plan.way(main));
        let leaves = from.map_or(way, |from| (from + way) / 2.0);
        let goes_on = below.filter(|(_, below)| below.main == Some(id)).and_then(|(down, _)| plan.way(down));
        let arrives = goes_on.map_or(way, |on| (way + on) / 2.0);
        let count = (way.length() / STEP).ceil().max(2.0) as usize;
        let spot = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            // It winds a bit on the way.
            let winds = noise(seed ^ 0x4AB ^ id, t * way.length() / WINDS, 0.5) * WINDING * (4.0 * t * (1.0 - t));
            let smooth = leaves * (t3 - 2.0 * t2 + t) + way * (3.0 * t2 - 2.0 * t3) + arrives * (t3 - t2);
            (way * t, smooth + way.perp().normalize_or_zero() * winds)
        };
        // Straighter by lakes that aren't its own, as the lower one of the two would drain the other.
        let its = [node.lake, below.and_then(|(_, below)| below.lake)];
        let room = half(node.flow as f32) + RAGGED + 3.0;
        let is_by = |spot: Vec2| {
            let mut lakes =
                plan.lakes_by(short(node.at + spot)).filter(|(i, l, _)| !l.lake.is_big() && !its.contains(&Some(*i)));
            lakes.any(|(_, _, away)| away < room)
        };
        let spot = |t: f32, bends: f32| {
            let (straight, bent) = spot(t);
            straight + (bent - straight) * bends
        };
        let looks = || (1..2 * count).map(|i| i as f32 / (2 * count) as f32);
        let fits = |bends: &f32| !looks().any(|t| is_by(spot(t, *bends)));
        let bends = [1.0, 0.6, 0.3].into_iter().find(fits).unwrap_or(0.0);
        let spot = |t: f32| spot(t, bends);
        let spots: Vec<_> = (0..=count).map(|i| spot(i as f32 / count as f32)).collect();
        // It's level in lakes, and falls in between.
        let ends_in = below.and_then(|(_, below)| below.lake);
        let is_in = |lake: Option<u16>, spot: Vec2| {
            lake.is_some_and(|lake| {
                let lake = &plan.lakes[usize::from(lake)].lake;
                lake.away(short(node.at + spot - lake.middle)) < 0.0
            })
        };
        let ends = |spot: Vec2| match below {
            Some((_, below)) if below.is_sea => plan.land(node.at + spot) < -0.5,
            Some(_) => is_in(ends_in, spot),
            None => plan.lakes_by(short(node.at + spot)).any(|(_, l, away)| l.lake.is_big() && away < 0.0),
        };
        // Also where just a puddle of one is in the way.
        const LOOKS: usize = 4;
        let look = |i: usize| spot(i as f32 / (count * LOOKS) as f32);
        let first = (0..=count * LOOKS).rev().find(|&i| is_in(node.lake, look(i)));
        let first = first.map_or(0, |i| (i / LOOKS + 1).min(count));
        let last = (0..=count * LOOKS).find(|&i| ends(look(i)));
        let last = last.map_or(count, |i| i.saturating_sub(1) / LOOKS).max(first);
        let to = below.map_or(0.0, |(_, below)| below.level.max(0.0));
        let falls = node.level - to;
        // Some streams have quiet parts, and rapids between them.
        let uneven = if node.flow < 40 { 0.75 * hash01(seed ^ 0x4A9, id as i32, 0) } else { 0.0 };
        let level = |i: usize| {
            let t = (i as f32 - first as f32) / (last - first).max(1) as f32;
            let t = if last == first { if i < first { 0.0 } else { 1.0 } } else { t.clamp(0.0, 1.0) };
            WATER_LEVEL as f32 + node.level - falls * mix([t, smoothstep(0.2, 0.8, t)], uneven)
        };
        let mut by = None;
        let points = spots.iter().enumerate().map(|(i, spot)| {
            let q = node.at + spot;
            let p = unbend(seed, q, by);
            by = Some(q - p);
            (p, level(i))
        });
        let mut points: Vec<_> = points.collect();
        let spring = node.spring;
        if spring.is_some() {
            // Springs are in the middle of a block.
            points[0].0 = points[0].0.floor() + 0.5;
        }
        let broad = smoothstep(-0.25, 0.4, noise_over(seed ^ 0x4AA, node.at.x, node.at.y, 1300.0));
        // Where they cut deep, that's a gorge.
        let broad = broad * (1.0 - variety::river_deepness(seed, node.at.x, node.at.y));
        let flow = node.flow;
        let after = below.filter(|_| goes_on.is_some()).map_or(flow, |(_, below)| below.flow);
        // Where another comes in, it gets wider.
        let half = [half(flow as f32), half((flow + after) as f32 / 2.0)];
        Some(Self { points, half, flow, spring, valley: mix(VALLEYS, broad) + 0.8 * half[0] })
    }

    /// Half of how wide it is at one of its points.
    fn half_at(&self, i: usize) -> f32 {
        mix(self.half, smoothstep(0.7, 1.0, i as f32 / (self.points.len() - 1) as f32))
    }

    fn reaches(&self) -> impl Iterator<Item = Reach> {
        (1..self.points.len()).map(|i| {
            let [(from, a), (to, b)] = [self.points[i - 1], self.points[i]];
            Reach { ends: [from, to], levels: [a, b], half: [i - 1, i].map(|i| self.half_at(i)), flow: self.flow }
        })
    }
}

/// The corner of a tile, which is counted from the corner of the world, and its middle.
fn corner_and_middle((x, z): Cell) -> (IVec2, Vec2) {
    let corner = IVec2::new(x, z) * TILE - AROUND / 2;
    (corner, corner.as_vec2() + TILE as f32 / 2.0)
}

/// The rivers by a tile whose valleys may get into it. They're next to it, though it may be across the seam.
fn courses(seed: u32, middle: Vec2) -> impl Iterator<Item = Course> {
    /// How far its valley gets, how far it may be from the straight way, and how much farther bends can bring it.
    const FAR: f32 = VALLEYS[1] + 40.0 + 50.0 + 2.0 * plan::BENDS;
    let (plan, planned) = (plan(seed), bend(seed, middle));
    let near: Vec<_> = plan.near(planned, TILE as f32 / 2.0 + VALLEYS[1] + 60.0).into_iter().collect();
    near.into_iter().filter_map(move |id| {
        let from = short(plan.nodes[id as usize].at - planned);
        let to = from + plan.way(id).unwrap_or_default();
        let past = from.min(to).max(-from.max(to)).max_element();
        if past > TILE as f32 / 2.0 + FAR {
            return None;
        }
        let mut course = Course::new(&plan, seed, id)?;
        let laps = course.points[0].0 - middle;
        let laps = short(laps) - laps;
        course.points.iter_mut().for_each(|p| p.0 += laps);
        Some(course)
    })
}

/// Its spring, if that's by the tile with this middle.
fn spring_of(course: &Course, middle: Vec2) -> Option<Spring> {
    let (first, level) = course.points[0];
    let is_near = (first - middle).abs().max_element() < TILE as f32 / 2.0 + REACH + 8.0;
    let tier = course.spring.filter(|_| is_near)?;
    Some(Spring { x: first.x.floor() as i32, y: level.floor() as i32, z: first.y.floor() as i32, tier })
}

/// The valleys in a tile. What looks at the whole world goes by these, so they're kept for all of it.
fn find_valleys(seed: u32, tile: Cell) -> BySquare<Valley> {
    let valleys = courses(seed, corner_and_middle(tile).1).flat_map(|course| {
        // It doesn't need as many points.
        let last = course.points.len() - 1;
        (0..last).step_by(3).map(move |i| {
            // It starts narrow.
            let grown = if course.spring.is_some() { mix([0.3, 1.0], i as f32 / last as f32) } else { 1.0 };
            let wide = course.half[1] + (course.valley * grown).max(REACH + 4.0);
            let [(from, a), (to, b)] = [i, (i + 3).min(last)].map(|i| course.points[i]);
            let valley = Valley { ends: [from, to], levels: [a, b], half: course.half_at(i), wide };
            (valley, squares(from, to, wide, WIDE))
        })
    });
    BySquare::new(tile, WIDE, 0, valleys)
}

impl Reaches {
    fn new(seed: u32, tile: Cell) -> Self {
        let (_, middle) = corner_and_middle(tile);
        let mut springs = HashMap::default();
        let mut all = Vec::new();
        for course in courses(seed, middle) {
            if let Some(spring) = spring_of(&course, middle) {
                springs.insert((spring.x, spring.z), spring);
                let (first, level) = course.points[0];
                all.push(Reach { ends: [first; 2], levels: [level; 2], half: [spring.tier.pool(); 2], flow: 0 });
            }
            all.extend(course.reaches());
        }
        let by_square = all.into_iter().map(|reach| {
            let far = reach.half[0].max(reach.half[1]) + REACH;
            (reach, squares(reach.ends[0], reach.ends[1], far, SQUARE))
        });
        Self { by_square: BySquare::new(tile, SQUARE, 2, by_square), springs }
    }
}

fn corner_of(square: Cell, width: i32) -> Vec2 {
    (IVec2::new(square.0, square.1) * width).as_vec2() + width as f32 / 2.0
}

/// The squares that are within so many blocks of the way from one point to another.
fn squares(from: Vec2, to: Vec2, far: f32, width: i32) -> impl Iterator<Item = Cell> {
    let [low, high] = [from.min(to) - far, from.max(to) + far].map(|p| (p / width as f32).floor().as_ivec2());
    let near = move |square: &Cell| {
        let middle = corner_of(*square, width);
        middle.distance(from.lerp(to, along([from, to], middle))) < far + width as f32 * 0.71
    };
    (low.x..=high.x).flat_map(move |x| (low.y..=high.y).map(move |z| (x, z))).filter(near)
}

/// The tile that a place in the middle of the world is in.
fn tile_of(x: i32, z: i32) -> Cell {
    ((x + AROUND / 2).div_euclid(TILE), (z + AROUND / 2).div_euclid(TILE))
}

type Key = (u32, Cell);

/// What's known of some tiles, for all threads.
struct Tiles<T>(Mutex<Known<T>>);

struct Known<T> {
    /// And when each was last asked for. Whoever needs one that another thread works out waits for it.
    tiles: BTreeMap<Key, (Arc<OnceLock<Arc<T>>>, u64)>,
    asked: u64,
}

/// What a thread was last asked for.
type Last<T> = RefCell<Vec<(Key, Rc<Arc<T>>)>>;

impl<T> Tiles<T> {
    const fn new() -> Self {
        Self(Mutex::new(Known { tiles: BTreeMap::new(), asked: 0 }))
    }

    /// If there are as many as `most`, the one that wasn't asked for the longest goes.
    fn get(&self, last: &Last<T>, key: Key, most: usize, new: fn(u32, Cell) -> T) -> Rc<Arc<T>> {
        /// How many each thread remembers.
        const LAST: usize = 6;
        let mut last = last.borrow_mut();
        if let Some((_, found)) = last.iter().rev().find(|(k, _)| *k == key) {
            return found.clone();
        }
        let slot = {
            let Known { tiles, asked } = &mut *self.0.lock().unwrap();
            *asked += 1;
            if tiles.len() >= most && !tiles.contains_key(&key) {
                let oldest = tiles.iter().min_by_key(|(_, tile)| tile.1).map(|(key, _)| *key);
                oldest.map(|key| tiles.remove(&key));
            }
            let (slot, when) = tiles.entry(key).or_default();
            *when = *asked;
            slot.clone()
        };
        let found = Rc::new(slot.get_or_init(|| Arc::new(new(key.0, key.1))).clone());
        if last.len() >= LAST {
            last.remove(0);
        }
        last.push((key, found.clone()));
        found
    }
}

fn valleys(seed: u32, tile: Cell) -> Rc<Arc<BySquare<Valley>>> {
    /// All those of a world: that's some 11 MB, and what looks at a whole new one does so several times.
    const MOST: usize = (AROUND / TILE * (AROUND / TILE)) as usize;
    static KNOWN: Tiles<BySquare<Valley>> = Tiles::new();
    thread_local! {
        static LAST: Last<BySquare<Valley>> = RefCell::default();
    }
    LAST.with(|last| KNOWN.get(last, (seed, tile), MOST, find_valleys))
}

fn reaches(seed: u32, tile: Cell) -> Rc<Arc<Reaches>> {
    /// About as many as five players far from each other see.
    const MOST: usize = 256;
    static KNOWN: Tiles<Reaches> = Tiles::new();
    thread_local! {
        static LAST: Last<Reaches> = RefCell::default();
    }
    LAST.with(|last| KNOWN.get(last, (seed, tile), MOST, Reaches::new))
}

/// How much a place in the middle of the world is in the valley of a river, 0 to 1, and how high the land is there.
pub(crate) fn valley(seed: u32, p: Vec2) -> (f32, f32) {
    let at = p.floor().as_ivec2();
    let valleys = valleys(seed, tile_of(at.x, at.y));
    let (mut most, mut sum, mut total) = (0.0_f32, 0.0, 0.0);
    for valley in valleys.at((at.x.div_euclid(WIDE), at.y.div_euclid(WIDE))) {
        let along = along(valley.ends, p);
        let away = p.distance(valley.ends[0].lerp(valley.ends[1], along));
        let near = 1.0 - smoothstep(valley.half + 5.0, valley.wide, away);
        if near > 0.0 {
            most = most.max(near);
            let height = mix(valley.levels, along) + 1.3 + 0.025 * (away - valley.half).max(0.0);
            // Mostly the nearest.
            let counts = near.powi(4);
            (sum, total) = (sum + counts * height, total + counts);
        }
    }
    (most, sum / total.max(f32::MIN_POSITIVE))
}

/// Half of how wide a river is, with so much water.
pub(crate) fn half(flow: f32) -> f32 {
    0.4 + 0.7 * flow.sqrt()
}

/// How far the banks of one that's half so wide are from where they'd be if they weren't ragged, at most.
pub(crate) fn ragged_by(half: f32) -> f32 {
    (half * 0.35).min(RAGGED)
}

/// How far below its water the bed of a river is, so far out of it, less than 0 in it, if it's half so wide. Big ones have
/// to be deep: where it's flat, water would have to stand much higher farther up to get through otherwise.
fn deep(away: f32, half: f32) -> f32 {
    let most = 4.2 + (0.35 * (half - 9.0)).clamp(0.0, 3.0);
    (1.2 - away * 0.6).min(1.2 + half * 0.4).min(most)
}

/// How high rivers stand over the sills in their beds, in blocks. Beds are carved for that, and it's what they start with: with
/// more, what's too much would run down them in a wave, and over their banks.
pub(crate) const STANDS: f32 = 0.3;

/// The sill across a river where it steps down. More water than gets over it would back up behind it, and get over the banks.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Sill {
    /// How many blocks deeper than those of brooks it is, where those who walk can wade.
    cut: f32,
    /// How wide the middle of it is cut one more block deeper.
    notch: f32,
}

/// How much of a big river has to fit through a sill as if it stood still behind it.
const RUNS: f32 = 0.6;

impl Sill {
    /// Of a river that's half so wide and has so much water.
    fn new(half: f32, flow: f32) -> Self {
        // How much gets over each block of it, in blocks per second, if it's so much deeper.
        let over = |cut: f32| spills(STANDS + cut);
        // Where it's deep, water comes with a run, and more gets over.
        let needs = flow * PART / (2.0 * half);
        let needs = needs * mix([1.0, RUNS], smoothstep(1.0, 4.0, needs));
        let cut = (0..6).map(|cut| cut as f32).take_while(|&cut| over(cut) <= needs).last().unwrap_or(0.0);
        let notch = (needs - over(cut)) / (over(cut + 1.0) - over(cut));
        Self { cut, notch: 2.0 * half * notch.clamp(0.0, 1.0) }
    }
}

/// How much lower the water of a river gets for each block that it runs where it's level.
fn tilts_by(flow: f32) -> f32 {
    let half = half(flow);
    // On average, from one bank to the other.
    let depth = 0.8 * deep(-half, half);
    tilts(flow * PART / (2.0 * half), depth)
}

/// How much a river has to fall for each block at least. Flowing water gets higher on the way up a river, as something has to
/// push it along. So if it were level for longer, it'd get over its banks.
pub(crate) fn least_fall(flow: f32) -> f32 {
    /// How much higher it may get, in blocks: half of what's left of its banks, which are a block high, over what it stands at
    /// where it leaves. The rest is for waves, and for what players do.
    const MOST: f32 = (1.0 - STANDS) / 2.0;
    (tilts_by(flow.max(1.0)) / MOST).max(0.003)
}

/// How far above water its banks may be at most, so far out of it, and how far below what's beside it.
fn slopes(away: f32) -> (f32, f32) {
    let beyond = (away - BANKS).max(0.0);
    (0.9 + 0.45 * (away - 1.0).max(0.0) + (away / 9.0).powi(3), -(0.8 * beyond + (beyond / 9.0).powi(3)))
}

/// Make a bed and banks of land in the middle of the world, given what columns are like without them.
pub(crate) fn shape(seed: u32, x: i32, z: i32, lies: impl Fn(i32, i32) -> Lies) -> Shaped {
    let here = lies(x, z);
    let reaches = reaches(seed, tile_of(x, z));
    let of = |x: i32, z: i32| reaches.by_square.at((x.div_euclid(SQUARE), z.div_euclid(SQUARE)));
    let is_by_pond = here.pond.is_some_and(|p| p.0 < REACH);
    if of(x, z).len() == 0 && !is_by_pond {
        return Shaped { height: here.height, level: None, away: f32::INFINITY, spring: None, cut: 0.0 };
    }
    let look = |x: i32, z: i32, lies: Lies| wet(&reaches.springs, of(x, z), seed, (x, z), lies);
    let shaped = look(x, z, here);
    if shaped.spring.is_some() || shaped.away > 2.5 && !here.pond.is_some_and(|p| p.0 < 4.0) {
        return shaped;
    }
    const SIDES: [Cell; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let beside = || SIDES.into_iter().map(|(dx, dz)| (x + dx, z + dz));
    if shaped.away < 0.0 {
        // Where it's a step down, there's a sill, which keeps the water above it in.
        let Some(level) = shaped.level else { return shaped };
        let is_lower = |(x, z): Cell| {
            let lies = lies(x, z);
            let there = look(x, z, lies);
            (there.away < 0.0 && there.level.is_some_and(|l| l < level)) || (level > WATER_LEVEL && lies.is_lake)
        };
        if beside().any(is_lower) {
            return Shaped { height: shaped.height.max(level as f32 - 0.9 - shaped.cut), ..shaped };
        }
        return shaped;
    }
    // Water never stands higher than a bank.
    let level = beside().filter_map(|(x, z)| {
        let there = look(x, z, lies(x, z));
        there.level.filter(|_| there.away < 0.0)
    });
    let level = level.max().filter(|_| !here.is_lake);
    Shaped { height: shaped.height.max(level.map_or(0.0, |l| l as f32 + 0.1)), ..shaped }
}

/// What a column is like, given what it'd be without rivers.
fn wet<'a>(
    springs: &HashMap<Cell, Spring>,
    reaches: impl ExactSizeIterator<Item = &'a Reach>,
    seed: u32,
    (x, z): Cell,
    lies: Lies,
) -> Shaped {
    let Lies { height, is_lake, pond } = lies;
    let p = Vec2::new(x as f32, z as f32) + 0.5;
    let mut highest = f32::INFINITY;
    // How far the nearest water is, and its level. Where it's in several, the lowest.
    let mut near = (f32::INFINITY, 0.0);
    let mut wide: f32 = 0.0;
    // How far in the bed it is, which may be that of another than the lowest, and the same from the middle.
    let (mut within, mut middle) = (0.0_f32, (f32::INFINITY, 0.0));
    let ragged = if reaches.len() == 0 { 0.0 } else { noise_over(seed ^ 0x4A6, p.x, p.y, 6.0) };
    for reach in reaches {
        let (mut away, level, half) = reach.at(p);
        let from_middle = away + half;
        if half > 1.5 {
            away += ragged * ragged_by(half);
        }
        if away > REACH {
            continue;
        }
        highest = highest.min(level + slopes(away.max(0.0)).0);
        let better = if away < 0.0 && near.0 < 0.0 { level < near.1 } else { away < near.0 };
        if away < 0.0 {
            wide = wide.max(half);
            within = within.min(away);
            if from_middle < middle.0 {
                let Sill { cut, notch } = Sill::new(half, reach.flow as f32);
                middle = (from_middle, cut + if from_middle < notch / 2.0 { 1.0 } else { 0.0 });
            }
        }
        if better {
            near = (away, level);
        }
    }
    let cut = middle.1;
    let (mut away, mut level) = near;
    let pond = pond.filter(|p| p.0 < REACH && !is_lake);
    if away == f32::INFINITY && pond.is_none() {
        return Shaped { height, level: None, away, spring: None, cut };
    }
    if let Some(spring) = springs.get(&(x, z)) {
        return Shaped { height: level, level: Some(level as i32), away, spring: Some(spring.tier), cut };
    }
    let deep = deep(within, wide);
    // Where a river leaves one, it's the river's.
    if let Some((_, filled)) = pond.filter(|&(out, l)| out < 0.0 && (away >= 0.0 || level >= l.floor())) {
        // Rivers go on along the bottom.
        let height = if away < 0.0 { height.min(filled - deep) } else { height };
        return Shaped { height, level: Some(filled as i32), away: -0.5, spring: None, cut };
    }
    if away < 0.0 {
        if is_lake {
            // It's the lake's by now.
            return Shaped { height, level: None, away: f32::INFINITY, spring: None, cut };
        }
        // Hollows can be deeper.
        let height = (level - deep).min(height.max(level - 9.0));
        return Shaped { height, level: Some(level as i32), away, spring: None, cut };
    }
    if is_lake {
        return Shaped { height: height.min(highest), level: None, away, spring: None, cut };
    }
    // Banks hold the water, and valleys don't let out that of what's beside them.
    let lowest = |away: f32, level: f32| {
        let lowest = level + 0.1 + slopes(away).1;
        if away < BANKS { lowest } else { lowest.min(height) }
    };
    let mut least = if away < f32::INFINITY { lowest(away, level) } else { 0.0 };
    if let Some((from_pond, pond)) = pond {
        let from_pond = from_pond.max(0.5);
        least = least.max(lowest(from_pond, pond.floor()));
        if from_pond < away {
            (away, level) = (from_pond, pond);
        }
    }
    let mut height = height.min(highest).max(least);
    // Pools of bogs stay out of it.
    if near.0 < 8.0 {
        height = height.max(WATER_LEVEL as f32 + 0.1);
    }
    let level = Some(level as i32).filter(|&l| away < 5.0 && height >= l as f32);
    Shaped { height, level, away, spring: None, cut }
}

/// The tiles that are within so many blocks of a column, as they're counted, and how far around the world they are from there.
fn tiles_near(x: i32, z: i32, far: i32) -> impl Iterator<Item = (Cell, IVec2)> {
    let [low, high] = [tile_of(x - far, z - far), tile_of(x + far, z + far)];
    let count = AROUND / TILE;
    let all = move |low: i32, high: i32| (low..=high).take(count as usize);
    all(low.0, high.0).flat_map(move |tile_x| {
        all(low.1, high.1).map(move |tile_z| {
            let tile = (tile_x.rem_euclid(count), tile_z.rem_euclid(count));
            (tile, IVec2::new(tile_x - tile.0, tile_z - tile.1) * TILE)
        })
    })
}

/// The springs within so many blocks of a column.
pub(crate) fn springs_near(seed: u32, x: i32, z: i32, far: i32) -> Vec<Spring> {
    let mut springs = Vec::new();
    for (tile, laps) in tiles_near(x, z, far) {
        let reaches = reaches(seed, tile);
        let near = |s: &Spring| (s.x - x).abs().max((s.z - z).abs()) <= far && tile_of(wrap(s.x), wrap(s.z)) == tile;
        springs.extend(reaches.springs.values().map(|s| s.moved(laps)).filter(near));
    }
    springs
}

/// Part of a river.
pub struct Run {
    pub from: Vec2,
    pub to: Vec2,
    /// In parts.
    pub flow: u32,
    /// Half of how wide it is at each end.
    pub half: [f32; 2],
}

/// The rivers within so many blocks of a column, and some that are farther.
pub fn runs_near(seed: u32, x: i32, z: i32, far: i32) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut seen = HashSet::default();
    let near = |v: i32, corner: i32| (v - corner - SQUARE / 2).abs() <= far + SQUARE;
    for (tile, laps) in tiles_near(x, z, far) {
        let reaches = reaches(seed, tile);
        let by_square = &reaches.by_square;
        let squares = by_square
            .squares()
            .filter(|square| near(x, square.0 * SQUARE + laps.x) && near(z, square.1 * SQUARE + laps.y));
        for reach in squares.flat_map(|square| by_square.at(square)).filter(|r| r.flow > 0) {
            let [from, to] = reach.ends.map(|end| end + laps.as_vec2());
            // It's in all the squares that it's close to.
            if seen.insert([from.x, from.y, to.x, to.y].map(|v| (v * 8.0).round() as i32)) {
                runs.push(Run { from, to, flow: reach.flow, half: reach.half });
            }
        }
    }
    // Always in the same order.
    runs.sort_unstable_by(|a, b| (a.from.x, a.from.y).partial_cmp(&(b.from.x, b.from.y)).expect("they're numbers"));
    runs
}

/// What's around a column, for pictures and tests.
#[derive(Default, Debug)]
pub struct Places {
    pub springs: Vec<Spring>,
    /// The x and z of the middles of smaller lakes.
    pub ponds: Vec<(i32, i32)>,
    /// Where rivers get to a big lake or the ocean, and how much water they bring.
    pub mouths: Vec<((i32, i32), u32)>,
    /// The x and z of the middles of big lakes, and which of them are huge.
    pub lakes: Vec<(i32, i32)>,
    pub huge: Vec<(i32, i32)>,
}

/// All that there is in the world, the closest to a column first.
pub fn all_places(seed: u32, x: i32, z: i32) -> Places {
    places_within(seed, x, z, AROUND)
}

/// The same, but only what's about as close as one sees.
pub fn places(seed: u32, x: i32, z: i32) -> Places {
    places_within(seed, x, z, 1800)
}

fn places_within(seed: u32, x: i32, z: i32, far: i32) -> Places {
    let plan = plan(seed);
    let from = Vec2::new(x as f32, z as f32);
    let planned = bend(seed, from);
    let off = |q: Vec2| short(q - planned);
    let is_near = |q: Vec2| off(q).length() < far as f32;
    let real = |q: Vec2| unbend(seed, planned + off(q), None).floor().as_ivec2();
    let mut places = Places::default();
    for (id, node) in plan.nodes.iter().enumerate().filter(|(_, n)| n.flow > 0 && is_near(n.at)) {
        if let Some(tier) = node.spring {
            let IVec2 { x, y: z } = real(node.at);
            places.springs.push(Spring { x, y: WATER_LEVEL + node.level as i32, z, tier });
        }
        let is_mouth = match node.down {
            Down::Lake(_) => true,
            Down::Node(down) => plan.nodes[down as usize].is_sea,
            Down::Nowhere => false,
        };
        if is_mouth && let Some(way) = plan.way(id as u32) {
            places.mouths.push((real(node.at + way).into(), node.flow));
        }
    }
    for lake in plan.lakes.iter().map(|l| &l.lake).filter(|l| is_near(l.middle)) {
        let at = real(lake.middle).into();
        if lake.is_big() { &mut places.lakes } else { &mut places.ponds }.push(at);
        places.huge.extend(lake.is_huge().then_some(at));
    }
    let near = |&(a, b): &Cell| ((a - x) as i64).pow(2) + ((b - z) as i64).pow(2);
    places.springs.sort_by_key(|s| near(&(s.x, s.z)));
    places.mouths.sort_by_key(|m| near(&m.0));
    [&mut places.ponds, &mut places.lakes, &mut places.huge].into_iter().for_each(|all| all.sort_by_key(near));
    places
}

/// All the springs in the world, for pictures.
pub fn all_springs(seed: u32) -> Vec<Spring> {
    all_places(seed, 0, 0).springs
}

/// The chunks that rivers and ponds make deep: those where some of it is, and those where all of it is. Rivers can be shallow,
/// and so can lakes where they flow into them, but fish get through.
#[derive(Default, Debug)]
pub(crate) struct Deep {
    pub some: HashSet<ChunkPos>,
    pub all: HashSet<ChunkPos>,
    /// From which chunks water goes on to which of `ways::SIDES`.
    pub goes_on: HashSet<(ChunkPos, usize)>,
}

impl Deep {
    /// Water goes from one point to another.
    fn go_along(&mut self, from: Vec2, to: Vec2) {
        let steps = from.distance(to).ceil().max(1.0) as i32;
        let along = (0..=steps).map(|i| from.lerp(to, i as f32 / steps as f32));
        let mut last = None;
        for at in along.map(|p| ChunkPos::of_block(p.x.floor() as i32, p.y.floor() as i32)) {
            // Around a corner, it goes through one of those beside it.
            let last = last.replace(at).unwrap_or(at);
            let between = ChunkPos { x: at.x, z: last.z };
            self.go_on(last, between);
            self.go_on(between, at);
        }
    }

    /// A river goes from a chunk into one beside it, or stays in it.
    fn go_on(&mut self, from: ChunkPos, to: ChunkPos) {
        self.some.extend([from, to]);
        let side = SIDES.iter().position(|&side| side == (to.x - from.x, to.z - from.z));
        self.goes_on.extend(side.map(|side| (from, side)));
    }
}

/// That of the whole world, in parts. `progress` gets to the part `to`, and it's `None` if that was cancelled.
pub(crate) fn all_deep(seed: u32, (progress, to): (&Progress, f32)) -> Option<Vec<Deep>> {
    /// How many nodes and lakes each thread looks at at once.
    const AT_ONCE: usize = 500;
    let plan = Arc::clone(&plan(seed));
    let (nodes, lakes) = (plan.nodes.len().div_ceil(AT_ONCE), plan.lakes.len().div_ceil(AT_ONCE));
    let part = |i: usize| {
        let mut deep = Deep::default();
        let of = |i: usize, all: usize| i * AT_ONCE..((i + 1) * AT_ONCE).min(all);
        if i < nodes {
            of(i, plan.nodes.len()).for_each(|id| deep.add_river(&plan, seed, id as u32));
        } else {
            let lakes = of(i - nodes, plan.lakes.len()).map(|i| &plan.lakes[i]);
            lakes.filter(|l| !l.lake.is_big()).for_each(|l| deep.add_pond(seed, l));
        }
        deep
    };
    progress.share(to, nodes + lakes, part)
}

impl Deep {
    /// The river from a node to the next. It's deep in the middle.
    fn add_river(&mut self, plan: &Plan, seed: u32, id: u32) {
        let Some(course) = Course::new(plan, seed, id) else { return };
        course.points.windows(2).for_each(|w| self.go_along(w[0].0, w[1].0));
        let node = &plan.nodes[id as usize];
        if let Down::Lake(to) = node.down {
            // On to where the lake is deep, too.
            let mut at = node.at + to;
            for _ in 0..12 {
                let away = |q: Vec2| {
                    let all = plan.lakes_by(short(q)).filter(|(_, l, _)| l.lake.is_big());
                    all.map(|(_, l, _)| l.lake.smooth(short(q - l.lake.middle))).fold(f32::INFINITY, f32::min)
                };
                if away(at) < -24.0 {
                    break;
                }
                let slope = Vec2::new(away(at + Vec2::X) - away(at), away(at + Vec2::Y) - away(at));
                let next = at - slope.normalize_or_zero() * 8.0;
                self.go_along(unbend(seed, at, None), unbend(seed, next, None));
                at = next;
            }
        }
        self.add_wide(&course);
    }

    /// The chunks that are all river, so that nobody can walk through. At steps down, brooks can be waded through.
    fn add_wide(&mut self, course: &Course) {
        /// How far in from its banks nobody can stand, in blocks.
        const IN: f32 = 2.0;
        let half = course.half[0] - IN;
        if 2.0 * half < SIZE as f32 {
            return;
        }
        let reaches: Vec<_> = course.reaches().collect();
        let can_wade = Sill::new(course.half[0], course.flow as f32).cut == 0.0;
        let chunks: HashSet<_> =
            course.points.iter().map(|(p, _)| ChunkPos::of_block(p.x.floor() as i32, p.y.floor() as i32)).collect();
        for pos in chunks
            .iter()
            .flat_map(|&c| (-1..=1).flat_map(move |x| (-1..=1).map(move |z| ChunkPos::new(c.x + x, c.z + z))))
        {
            let corner = IVec2::new(pos.x, pos.z).as_vec2() * SIZE as f32;
            let corners = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|c| corner + c * SIZE as f32);
            let in_it = |p: Vec2| {
                let near = reaches.iter().map(|r| r.at(short(p - r.ends[0]) + r.ends[0]));
                near.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|r| r.0 < -IN).map(|r| r.1)
            };
            let levels = corners.map(in_it);
            if levels.iter().all(Option::is_some) && (!can_wade || levels.iter().all(|l| *l == levels[0])) {
                self.all.insert(pos);
            }
        }
    }

    /// A smaller lake, where enough of a chunk is in it.
    fn add_pond(&mut self, seed: u32, pond: &plan::Placed) {
        /// How many places are looked at along each side of a chunk.
        const LOOKS: i32 = 4;
        let lake = &pond.lake;
        let middle = unbend(seed, lake.middle, None);
        let far = lake.reach() * 1.4 + SIZE as f32;
        let [low, high] = [middle - far, middle + far].map(|p| (p / SIZE as f32).floor().as_ivec2());
        let is_wet = |x: f32, z: f32| lake.away(short(bend(seed, Vec2::new(x, z)) - lake.middle)) < -1.0;
        for (x, z) in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z))) {
            let corner = Vec2::new(x as f32, z as f32) * SIZE as f32;
            let at = |i: i32| (i as f32 + 0.5) * (SIZE / LOOKS) as f32;
            if lake.smooth(short(bend(seed, corner + SIZE as f32 / 2.0) - lake.middle)) > lake.half * 0.4 + SIZE as f32
            {
                continue;
            }
            let spots = (0..LOOKS).flat_map(|a| (0..LOOKS).map(move |b| (at(a), at(b))));
            let count = spots.filter(|(a, b)| is_wet(corner.x + a, corner.y + b)).count() as i32;
            let pos = ChunkPos::new(x, z);
            if count >= LOOKS * LOOKS / 4 {
                self.some.insert(pos);
            }
            if count == LOOKS * LOOKS {
                self.all.insert(pos);
            }
            let end = SIZE as f32;
            for side in 0..2 {
                let goes_on = |i| {
                    if side == 0 {
                        is_wet(corner.x + end, corner.y + at(i))
                    } else {
                        is_wet(corner.x + at(i), corner.y + end)
                    }
                };
                if (0..LOOKS).any(goes_on) {
                    self.goes_on.insert((pos, side));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ways::Ways;

    fn stretch(half: f32, flow: u32, levels: [f32; 2]) -> Course {
        let points =
            (0..=8).map(|i| (Vec2::new(i as f32 * 8.0 - 24.0, 8.0), if i < 4 { levels[0] } else { levels[1] }));
        Course { points: points.collect(), half: [half; 2], flow, spring: None, valley: 30.0 }
    }

    #[test]
    fn only_small_springs_are_heated() {
        assert_eq!(Tier::Small.heated(0.5, 0.4), Tier::Hot);
        assert_eq!(Tier::Small.heated(0.5, 0.6), Tier::Small);
        assert_eq!(Tier::Large.heated(0.5, 0.4), Tier::Large);
    }

    #[test]
    fn sills_are_cut_as_deep_as_the_river_needs() {
        let brook = Sill::new(half(4.0), 4.0);
        assert_eq!(brook.cut, 0.0);
        let big = Sill::new(half(600.0), 600.0);
        assert!(big.cut >= 1.0 && big.notch <= 2.0 * half(600.0), "{big:?}");
        for flow in [1.0, 4.0, 16.0, 60.0, 200.0, 600.0, 1000.0] {
            let half = half(flow);
            let Sill { cut, notch } = Sill::new(half, flow);
            let through = notch * spills(STANDS + cut + 1.0) + (2.0 * half - notch) * spills(STANDS + cut);
            assert!(through > flow * PART * RUNS * 0.99, "{flow}: {through}");
        }
    }

    #[test]
    fn rivers_fall_as_much_as_they_need_to_flow() {
        for flow in [1.0, 30.0, 200.0, 800.0] {
            // From one step down to the next, it gets this much higher.
            let higher = tilts_by(flow) / least_fall(flow);
            assert!(higher <= (1.0 - STANDS) / 2.0 + 0.001, "{flow}: {higher}");
            assert!(least_fall(flow) < 0.02, "{flow}: it'd need high mountains");
        }
    }

    #[test]
    fn nobody_walks_through_a_chunk_that_a_wide_river_fills() {
        let all = |half: f32, flow: u32, levels: [f32; 2]| {
            let mut deep = Deep::default();
            deep.add_wide(&stretch(half, flow, levels));
            deep.all
        };
        let here = ChunkPos::new(0, 0);
        assert!(all(16.0, 100, [60.5; 2]).contains(&here));
        assert!(all(6.0, 100, [60.5; 2]).is_empty());
        assert!(!all(16.0, 100, [60.5, 59.5]).contains(&here), "they can wade at the step");
        assert!(all(16.0, 800, [60.5, 59.5]).contains(&here), "but not in a big river");
    }

    #[test]
    fn courses_go_down_and_never_cross() {
        let plan = plan(1);
        let near: Vec<_> = plan.near(Vec2::new(300.0, 200.0), 1200.0).collect();
        let courses: Vec<_> = near.iter().filter_map(|&id| Some((id, Course::new(&plan, 1, id)?))).collect();
        assert!(courses.len() > 50, "{}", courses.len());
        for (_, course) in &courses {
            assert!(course.points.windows(2).all(|w| w[1].1 <= w[0].1 + 0.001));
        }
        let crosses = |a: &[(Vec2, f32)], b: &[(Vec2, f32)]| {
            let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a) > 0.0;
            let [a, b, c, d] = [a[0].0, a[1].0, b[0].0, b[1].0];
            side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
        };
        // The big lake that one ends in, if it does.
        let lake = |id: u32| {
            let node = &plan.nodes[id as usize];
            let Down::Lake(to) = node.down else { return None };
            plan.lakes_by(node.at + to).min_by(|a, b| a.2.total_cmp(&b.2)).map(|(lake, ..)| lake)
        };
        for (i, (id, a)) in courses.iter().enumerate() {
            for (other, b) in &courses[..i] {
                // Where they meet, they do, also right by the lake that both end in.
                let [down, other_down] = [id, other].map(|&id| plan.nodes[id as usize].down);
                let end_in_one = lake(*id).is_some() && lake(*id) == lake(*other);
                if end_in_one || down == other_down || down == Down::Node(*other) || other_down == Down::Node(*id) {
                    continue;
                }
                let any = a.points.windows(2).any(|a| b.points.windows(2).any(|b| crosses(a, b)));
                assert!(!any, "{} and {}", a.points[0].0, b.points[0].0);
            }
        }
    }

    /// Water that's in a big lake doesn't get out of it, so what's farther down would be dry.
    #[test]
    fn rivers_do_not_go_through_big_lakes() {
        let mut bad = Vec::new();
        for seed in 1..4 {
            let plan = plan(seed);
            // Others end in one.
            let goes_on = |id: &u32| matches!(plan.nodes[*id as usize].down, Down::Node(_));
            let ids = (0..plan.nodes.len() as u32).filter(goes_on);
            for course in ids.filter_map(|id| Course::new(&plan, seed, id)) {
                let is_in = |p: Vec2| plan.lakes_by(bend(seed, p)).any(|(_, l, away)| l.lake.is_big() && away < 0.0);
                let first = course.points.iter().find(|(p, level)| *level > WATER_LEVEL as f32 + 1.0 && is_in(*p));
                bad.extend(first.map(|(p, level)| (seed, p.as_ivec2(), *level, course.flow)));
            }
        }
        assert!(bad.is_empty(), "{} {:?}", bad.len(), &bad[..bad.len().min(12)]);
    }

    /// Nor by smaller ones that they'd drain.
    #[test]
    fn rivers_keep_out_of_lakes_that_are_not_theirs() {
        let (mut bad, mut count) = (Vec::new(), 0);
        for seed in 1..3 {
            let plan = plan(seed);
            for id in 0..plan.nodes.len() as u32 {
                let Some(course) = Course::new(&plan, seed, id) else { continue };
                let node = &plan.nodes[id as usize];
                let below = if let Down::Node(down) = node.down { plan.nodes[down as usize].lake } else { None };
                let is_in = |p: Vec2, half: f32| {
                    let mut lakes = plan.lakes_by(bend(seed, p));
                    lakes.any(|(i, l, away)| !l.lake.is_big() && ![node.lake, below].contains(&Some(i)) && away < half)
                };
                count += 1;
                let first = (0..course.points.len()).find(|&i| is_in(course.points[i].0, course.half_at(i)));
                bad.extend(first.map(|i| (seed, course.points[i].0.as_ivec2(), course.flow)));
            }
        }
        assert!(bad.is_empty(), "{} of {count} {:?}", bad.len(), &bad[..bad.len().min(12)]);
    }

    /// Those around the start of world 1.
    fn deep_around(far: f32) -> (Deep, Vec<u32>) {
        let plan = plan(1);
        let mut deep = Deep::default();
        let ids: Vec<_> = plan.near(Vec2::ZERO, far).collect();
        ids.iter().for_each(|&id| deep.add_river(&plan, 1, id));
        for lake in plan.lakes.iter().filter(|l| !l.lake.is_big() && l.lake.middle.length() < far + 600.0) {
            deep.add_pond(1, lake);
        }
        (deep, ids)
    }

    #[test]
    fn rivers_and_ponds_are_deep_where_they_are_said_to_be() {
        let (deep, _) = deep_around(300.0);
        assert!(deep.all.is_subset(&deep.some) && deep.some.len() > 20);
        let land = crate::Land::new(1);
        let is_deep = |p: (i32, i32)| crate::fish::is_deep(&land, p.0, p.1);
        let has_deep = |pos: &&ChunkPos| pos.columns().any(is_deep);
        let mut some: Vec<_> = deep.some.iter().collect();
        some.sort_unstable_by_key(|pos| (pos.x, pos.z));
        let some: Vec<_> = some.into_iter().step_by(deep.some.len() / 10).collect();
        let right = some.iter().copied().filter(has_deep).count();
        assert!(right * 10 >= some.len() * 8, "{right} of {}", some.len());
    }

    #[test]
    fn fish_get_from_the_lake_to_the_upper_ends_of_rivers() {
        let plan = plan(1);
        let (deep, ids) = deep_around(1500.0);
        let mut ways = Ways::all_land();
        ways.add(&deep);
        let of = |p: Vec2| ChunkPos::of_block(p.x.floor() as i32, p.y.floor() as i32);
        // Follow a few down to where they end.
        let springs = ids.iter().filter(|&&id| {
            let node = &plan.nodes[id as usize];
            node.spring.is_some() && node.at.length() < 500.0
        });
        let mut count = 0;
        for &spring in springs {
            let mut course = vec![spring];
            while let Down::Node(down) = plan.nodes[course[course.len() - 1] as usize].down {
                course.push(down);
            }
            if !course.iter().all(|id| ids.contains(id)) {
                continue;
            }
            let last = course.into_iter().filter_map(|id| Course::new(&plan, 1, id)).last().expect("it flows");
            let from = of(last.points[last.points.len() - 1].0);
            let up = unbend(1, plan.nodes[spring as usize].at, None);
            assert!(reached(&ways, from).contains(&of(up)), "{up}");
            count += 1;
        }
        assert!(count > 2, "{count}");
    }

    /// The chunks that fish get to from the largest water in one.
    fn reached(ways: &Ways, from: ChunkPos) -> HashSet<ChunkPos> {
        let (mut seen, mut next) = (HashSet::from_iter([(from, 0)]), vec![(from, 0)]);
        while let Some((pos, water)) = next.pop() {
            for (side, (dx, dz)) in SIDES.into_iter().enumerate() {
                let there = ways.swims_to(pos, water, side);
                let to = (0..8).filter(|w| there >> w & 1 == 1).map(|w| (ChunkPos { x: pos.x + dx, z: pos.z + dz }, w));
                next.extend(to.filter(|to| seen.insert(*to)));
            }
        }
        seen.into_iter().map(|s| s.0).collect()
    }

    #[test]
    fn what_gets_to_a_square_is_kept_once_and_found_in_order() {
        let first = corner_and_middle((3, 4)).0 / WIDE;
        let square = |x: i32, z: i32| (first.x + x, first.y + z);
        let things = [
            ('a', vec![square(0, 0), square(9, 9), square(10, 0)]),
            ('b', vec![square(-1, 0)]),
            ('c', vec![square(9, 9), square(0, 0)]),
        ];
        let kept = BySquare::new((3, 4), WIDE, 0, things.into_iter().map(|(name, at)| (name, at.into_iter())));
        let at = |x: i32, z: i32| kept.at(square(x, z)).copied().collect::<String>();
        assert_eq!([at(0, 0), at(9, 9), at(5, 5), at(10, 0), at(-1, 0)], ["ac", "ac", "", "", ""]);
        assert_eq!(&*kept.all, ['a', 'c'], "the other is all outside");
    }

    #[test]
    fn the_tile_that_was_not_asked_for_the_longest_goes_first() {
        let tiles = Tiles::new();
        let mut get = |x: i32| drop(tiles.get(&RefCell::default(), (1, (x, 0)), 2, |_, tile| tile));
        [1, 2, 1, 3].into_iter().for_each(&mut get);
        let known: Vec<_> = tiles.0.lock().unwrap().tiles.keys().map(|(_, tile)| tile.0).collect();
        assert_eq!(known, [1, 3]);
    }
}
