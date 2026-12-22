//! Rivers: springs in the hills, streams and rivers from them down to a big lake, and ponds in hollows on the way.
//!
//! Land is divided into basins, each with a big lake and higher ground around it. All of the water in a basin goes to
//! its lake, so each is worked out by itself, on a coarse grid: the way down from anywhere is found from the lake up,
//! always on from the lowest ground that was got to. So rivers run along the bottom of hollows, and out over the lowest
//! place in their rims, which they cut a valley through.
//!
//! Banks are never raised: water is lower than the land beside it, and ponds are all of a hollow that's lower than them.

use crate::Block;
use crate::chunk::{ChunkPos, SIZE};
use crate::craters;
use crate::generate::{self, WATER_LEVEL};
use crate::geothermal;
use crate::hash::{HashMap, HashSet};
use crate::heat::HEAVIEST;
use crate::lakes::{self, Basin, basin};
use crate::noise::{along, hash, hash01, mix, noise_over};
use crate::overview::share;
use crate::torus;
use crate::water::{PART, kept, spills, tilts};
use crate::ways::SIDES;
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

/// Width of the cells of the grid, in blocks.
const CELL: i32 = 8;
/// Rivers keep this far inside of their basin, as in `Basin::inside`.
const INSIDE: f32 = 26.0;
/// There's a spring for every so many cells of land.
const PER_SPRING: usize = 520;
/// How far above lakes springs are, in blocks.
const HILLS: std::ops::Range<f32> = 13.0..85.0;
/// How much lower land right by one is at most, in blocks: it'd be at the bottom of a pit.
const STEEPEST: f32 = 5.0;
/// Springs are at least this far from each other, and from rivers, in cells.
const SPRINGS_APART: i32 = 9;
const FROM_RIVERS: i32 = 4;
/// Streams that get this close join, in cells.
const JOINS: i32 = 2;
/// How far below the ground water is.
const BELOW: f32 = 1.2;
/// How far from a river no land is lower than it, in blocks, and how far apart that's looked at.
const BANKS: f32 = 8.0;
const LOOKS: f32 = 3.0;
/// How deep a hollow fills at most: if it's deeper, the stream cut through its edge.
const DEEPEST_POND: f32 = 4.0;
const DEEPEST_LAKE: f32 = 8.0;
/// In how many steps ponds are looked for on the way from one cell to the next.
const ALONG: usize = 7;
/// Width of the squares that ponds are filled by, in blocks.
const FINE: i32 = 2;
/// How many cells a pond has at least, and at most.
const POND: std::ops::RangeInclusive<usize> = 3..=120;
/// And a hollow that's meant to be a lake. It can come out a bit bigger than meant.
const LAKE: std::ops::RangeInclusive<usize> = 3..=(lakes::BIG as usize * 3 / 2 / (CELL * CELL) as usize);
/// How far out of a river its water can get at most, as its edges are ragged, in blocks.
const RAGGED: f32 = 1.6;
/// How far out of the water land is shaped by it, in blocks.
const REACH: f32 = 28.0;
/// Width of the squares that reaches are looked up by, in blocks.
const SQUARE: i32 = 32;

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

    /// How much warmer its water is than what else there is, about, when that isn't known.
    pub(crate) fn warm(self) -> f32 {
        self.heated_to().map_or(0.0, |t| t - HEAVIEST)
    }

    /// What the springs of a basin are that don't fill lakes, by which of them it is, and how many springs it has. Small
    /// ones can still be hot.
    fn of(i: usize, count: usize) -> Self {
        match i {
            i if i * 8 < count => Tier::Large,
            i if i * 5 < count * 2 => Tier::Medium,
            _ => Tier::Small,
        }
    }

    /// The same, or a hot one if heat in the ground gets to it, given how likely that is and a random number.
    fn heated(self, chance: f32, random: f32) -> Self {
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

/// Part of a river from one point to another, or of a pond, around one.
#[derive(Clone, Copy)]
struct Reach {
    ends: [Vec2; 2],
    /// The y of the highest water block, before it's rounded down.
    levels: [f32; 2],
    /// Half of how wide it is.
    half: [f32; 2],
    /// How much water goes from the first end to the second, in parts. A pond's doesn't.
    flow: u32,
    /// Whether it's a pond, which is only where the land is lower than it.
    pond: bool,
    /// How much warmer its water is than other water at each end, because of hot springs.
    warm: [f32; 2],
}

impl Reach {
    /// How far a point is from the water, less than 0 if it's in it, and the level of that.
    fn at(&self, p: Vec2) -> (f32, f32) {
        let ([a, b], along) = (self.ends, along(self.ends, p));
        (p.distance(a.lerp(b, along)) - mix(self.half, along), mix(self.levels, along).floor())
    }

    /// Half of how wide it is, at the closest to a point.
    fn half_at(&self, p: Vec2) -> f32 {
        mix(self.half, along(self.ends, p))
    }

    /// How much warmer its water is than other water, at the closest to a point.
    fn warm_at(&self, p: Vec2) -> f32 {
        mix(self.warm, along(self.ends, p))
    }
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
    /// Whether it's where the sill of a step down is cut deeper: see `notch`.
    notched: bool,
}

/// The rivers in a basin.
#[derive(Default)]
struct Rivers {
    squares: HashMap<Cell, Vec<Reach>>,
    /// The levels of ponds, by the squares of `FINE` that they're in, and right by that.
    filled: HashMap<Cell, f32>,
    springs: HashMap<Cell, Spring>,
    /// The middles of ponds, and where rivers get to the lake and how much water they bring, for pictures and tests.
    ponds: Vec<Cell>,
    mouths: Vec<(Cell, u32)>,
    stretches: Vec<Stretch>,
    /// The ways from the mouths on to the middle of the lake, which may be shallow for a while, from cell to cell.
    through_lake: Vec<(Cell, Cell)>,
}

/// Part of a river, from one cell of the grid to the next.
#[derive(Clone, Copy)]
struct Stretch {
    from: Vec2,
    to: Vec2,
    /// Half of how wide it is at each end.
    half: [f32; 2],
    /// As in a `Reach`.
    levels: [f32; 2],
    /// As in a `Wet`: it's level until there.
    in_pond: f32,
}

impl Stretch {
    /// The squares of `FINE` that are by its steps down. There's a sill across the river, where those who walk can wade.
    fn sills(&self) -> Vec<Cell> {
        /// How far from a step they are, in blocks.
        const BY: f32 = 2.0;
        let by = BY / self.from.distance(self.to).max(BY);
        let level = |along: f32| {
            let sinks = (along.clamp(0.0, 1.0) - self.in_pond) / (1.0 - self.in_pond).max(0.01);
            mix(self.levels, sinks.clamp(0.0, 1.0)).floor()
        };
        if level(0.0) == level(1.0) {
            return Vec::new();
        }
        self.squares(self.half[0].max(self.half[1]), |along, _| level(along - by) != level(along + by))
    }

    /// The squares of `FINE` where nobody can stand in it, if it's wide enough to fill a chunk.
    fn deep_squares(&self) -> Vec<Cell> {
        /// How far in from its banks that is, in blocks.
        const IN: f32 = 2.0;
        let widest = self.half[0].max(self.half[1]) - IN;
        if 2.0 * widest < SIZE as f32 {
            return Vec::new();
        }
        self.squares(widest, |along, away| away < mix(self.half, along) - IN)
    }

    /// The squares of `FINE` within so many blocks that are so, given how much of the way along it they are, and how far from its
    /// middle.
    fn squares(&self, far: f32, is_so: impl Fn(f32, f32) -> bool) -> Vec<Cell> {
        let (low, high) = (fine_of(self.from.min(self.to) - far), fine_of(self.from.max(self.to) + far));
        let is_in = |&(x, z): &Cell| {
            let p = (Vec2::new(x as f32, z as f32) + 0.5) * FINE as f32;
            let along = along([self.from, self.to], p);
            let away = p.distance(self.from.lerp(self.to, along));
            away < far && is_so(along, away)
        };
        (low.0..=high.0).flat_map(|x| (low.1..=high.1).map(move |z| (x, z))).filter(is_in).collect()
    }
}

/// What's to be done for each basin, by the id of it, when all are looked at.
pub(crate) type Meanwhile<'a> = dyn Fn((i32, i32)) + Sync + 'a;

/// All that's in a basin, by the id of it. It's known by where that is in the middle of the world: the rest is how far
/// from there the basin is.
fn rivers(seed: u32, id: (i32, i32)) -> (Arc<Rivers>, IVec2) {
    let laps = torus::laps(id.0, id.1);
    (rivers_here(seed, (id.0 - laps.x, id.1 - laps.y)), laps)
}

fn rivers_here(seed: u32, id: (i32, i32)) -> Arc<Rivers> {
    const MOST_KEPT: usize = 400;
    /// And when each was last asked for.
    type Known = HashMap<(u32, i32, i32), (Arc<OnceLock<Arc<Rivers>>>, u64)>;
    static KNOWN: Mutex<(Option<Known>, u64)> = Mutex::new((None, 0));
    thread_local! {
        static LAST: RefCell<Vec<((u32, i32, i32), Arc<Rivers>)>> = RefCell::default();
    }
    let key = (seed, id.0, id.1);
    LAST.with_borrow_mut(|last| {
        if let Some((_, found)) = last.iter().find(|(k, _)| *k == key) {
            return found.clone();
        }
        let slot = {
            let mut known = KNOWN.lock().unwrap();
            let (known, now) = &mut *known;
            let known = known.get_or_insert_default();
            *now += 1;
            if known.len() > MOST_KEPT {
                let mut asked: Vec<_> = known.values().map(|k| k.1).collect();
                let (_, middle, _) = asked.select_nth_unstable(MOST_KEPT / 2);
                let middle = *middle;
                known.retain(|_, k| k.1 > middle);
            }
            let slot = known.entry(key).or_default();
            slot.1 = *now;
            slot.0.clone()
        };
        // Other threads can get at other basins meanwhile.
        let found = slot.get_or_init(|| Arc::new(Rivers::new(seed, id))).clone();
        if last.len() >= 6 {
            last.remove(0);
        }
        last.push((key, found.clone()));
        found
    })
}

/// A cell that water could get down to the lake from.
struct Ground {
    height: f32,
    /// The level that water from there has to rise to, to get away.
    fills: f32,
    down: Option<Cell>,
    /// Where it was got to from, also in the lake.
    from: Cell,
    /// In which order it was got to from the lake.
    order: usize,
}

fn corner((x, z): Cell) -> Vec2 {
    Vec2::new((x * CELL + CELL / 2) as f32, (z * CELL + CELL / 2) as f32)
}

fn cell_of(p: Vec2) -> Cell {
    ((p.x.floor() as i32).div_euclid(CELL), (p.y.floor() as i32).div_euclid(CELL))
}

fn fine_of(p: Vec2) -> Cell {
    ((p.x.floor() as i32).div_euclid(FINE), (p.y.floor() as i32).div_euclid(FINE))
}

fn around((x, z): Cell, far: i32) -> impl Iterator<Item = Cell> {
    (-far..=far).flat_map(move |dx| (-far..=far).map(move |dz| (x + dx, z + dz)))
}

/// Places by the rivers in each cell, and how high the land is there.
type Banks = HashMap<Cell, Vec<(Vec2, f32)>>;

/// A pond: its cells, and its level.
struct Pond {
    cells: HashSet<Cell>,
    /// The squares of `FINE` that its water gets to.
    fine: HashSet<Cell>,
    /// The x and z of where it's the deepest.
    deepest: Cell,
    level: f32,
}

/// A hollow that a river goes through.
struct Hollow {
    cells: HashSet<Cell>,
    bottom: f32,
    is_lake: bool,
    pond: Option<Pond>,
}

/// A cell that a river goes through.
struct Wet {
    down: Option<Cell>,
    /// How much water goes through, in parts.
    flow: u32,
    level: f32,
    /// How much of the way to the next it's in a pond for, 0 to 1. It's level until there.
    in_pond: f32,
    order: usize,
}

impl Rivers {
    fn new(seed: u32, id: (i32, i32)) -> Self {
        let grounds = Self::find_ways(seed, id);
        let lakes = Self::find_lakes(seed, id, &grounds);
        let (springs, mut wet) = Self::place_springs(seed, &lakes, &grounds);
        // From up in the hills down.
        let mut order: Vec<Cell> = wet.keys().copied().collect();
        order.sort_by_key(|c| (Reverse(wet[c].order), *c));
        for cell in &order {
            let flow = wet[cell].flow;
            if let Some(down) = wet[cell].down {
                wet.get_mut(&down).expect("rivers go all the way down").flow += flow;
            }
        }
        let places = Self::place(seed, &springs, &wet, &order);
        let ponds = Self::fill(seed, &grounds, &lakes, &order, &places, &mut wet);
        let mut rivers = Self::lay(seed, &springs, &wet, &order, &places, &ponds);
        let mut seen = HashSet::default();
        for &mouth in order.iter().filter(|c| wet[c].down.is_none()) {
            let mut at = mouth;
            while seen.insert(at) && grounds[&at].from != at {
                rivers.through_lake.push((at, grounds[&at].from));
                at = grounds[&at].from;
            }
        }
        rivers
    }

    /// Roughly where it's deep: rivers are in the middle, and ponds if enough of a chunk is in one.
    fn deep(&self) -> Deep {
        let mut deep = Deep::default();
        self.stretches.iter().for_each(|s| deep.go_along(s.from, s.to));
        self.through_lake.iter().for_each(|(from, to)| deep.go_along(corner(*from), corner(*to)));
        let mut ponds: HashMap<ChunkPos, usize> = HashMap::default();
        for &(x, z) in self.filled.keys() {
            *ponds.entry(ChunkPos::of_block(x * FINE, z * FINE)).or_default() += 1;
        }
        // Where their water goes on from one chunk into the next.
        let of = |x: i32, z: i32| ChunkPos::of_block(x * FINE, z * FINE);
        for &(x, z) in self.filled.keys() {
            for (side, (x2, z2)) in [(x + 1, z), (x, z + 1)].into_iter().enumerate() {
                if of(x2, z2) != of(x, z) && self.filled.contains_key(&(x2, z2)) {
                    deep.goes_on.insert((of(x, z), side));
                }
            }
        }
        let whole = (SIZE / FINE).pow(2) as usize;
        deep.some.extend(ponds.iter().filter(|(_, n)| **n >= whole / 4).map(|(pos, _)| *pos));
        // Wide rivers can fill a chunk, too, also together with a pond.
        let mut filled: HashMap<ChunkPos, usize> = ponds;
        let mut wide: HashSet<Cell> = self.stretches.iter().flat_map(Stretch::deep_squares).collect();
        if !wide.is_empty() {
            self.stretches.iter().flat_map(Stretch::sills).for_each(|c| _ = wide.remove(&c));
        }
        for (x, z) in wide.into_iter().filter(|c| !self.filled.contains_key(c)) {
            *filled.entry(of(x, z)).or_default() += 1;
        }
        deep.all.extend(filled.iter().filter(|(_, n)| **n == whole).map(|(pos, _)| *pos));
        deep
    }

    /// Find the ways down, from the lake up.
    fn find_ways(seed: u32, id: (i32, i32)) -> HashMap<Cell, Ground> {
        let start = lakes::middle(seed, id);
        let start = ((start.x as i32).div_euclid(CELL), (start.y as i32).div_euclid(CELL));
        let lake = WATER_LEVEL as f32;
        let mut grounds: HashMap<Cell, Ground> = HashMap::default();
        grounds.insert(start, Ground { height: lake, fills: lake, down: None, from: start, order: 0 });
        // Heights in steps, which can be compared.
        let key = |height: f32| (height * 256.0) as i64;
        let mut next = BinaryHeap::from([Reverse((key(lake), 0, start))]);
        let mut count = 0;
        while let Some(Reverse((_, _, cell))) = next.pop() {
            let fills = grounds[&cell].fills;
            grounds.get_mut(&cell).expect("it's been found").order = count;
            for other in around(cell, 1).filter(|&c| c != cell) {
                if grounds.contains_key(&other) {
                    continue;
                }
                let p = corner(other);
                let basin = basin(seed, p.x, p.y);
                if basin.id != id || basin.inside < INSIDE {
                    continue;
                }
                let height = generate::lie_in(seed, p.x, p.y, basin).max(lake);
                let fills = fills.max(height);
                count += 1;
                let down = (height > lake || fills > lake).then_some(cell);
                grounds.insert(other, Ground { height, fills, down, from: cell, order: 0 });
                // Where it's flat, at random, so that rivers don't go straight.
                next.push(Reverse((key(height), hash(seed ^ 0xF1A7, other.0, other.1), other)));
            }
        }
        grounds
    }

    fn place_springs(
        seed: u32,
        lakes: &[(Cell, f32)],
        grounds: &HashMap<Cell, Ground>,
    ) -> (Vec<(Cell, Tier)>, HashMap<Cell, Wet>) {
        let lake = WATER_LEVEL as f32;
        let land = grounds.values().filter(|g| g.fills > lake).count();
        let good = |(_, g): &(&Cell, &Ground)| HILLS.contains(&(g.height - lake)) && g.fills - g.height < 0.01;
        let mut places: Vec<Cell> = grounds.iter().filter(good).map(|(c, _)| *c).collect();
        places.sort_by_key(|&(x, z)| (hash(seed ^ 0x5B21, x, z), x, z));
        let count = land / PER_SPRING;
        let (mut springs, mut wet) = (Vec::<(Cell, Tier)>::new(), HashMap::<Cell, Wet>::default());
        let mut filled = HashSet::default();
        // First for hollows that are meant to be lakes, then anywhere.
        let for_lakes = Self::springs_for_lakes(lakes, grounds, &places);
        let mut others = 0;
        for (place, lake) in for_lakes.into_iter().chain(places.into_iter().map(|p| (p, None))) {
            // It's got water by now.
            if lake.is_some_and(|(middle, _)| wet.contains_key(&middle) || filled.contains(&middle)) {
                continue;
            }
            if lake.is_none() && springs.len() >= count {
                break;
            }
            let height = grounds[&place].height;
            let lowest = around((0, 0), 1).map(|(x, z)| {
                let p = corner(place) + Vec2::new(x as f32, z as f32) * BANKS;
                generate::lie(seed, p.x, p.y)
            });
            if lowest.fold(f32::INFINITY, f32::min) < (height - STEEPEST).max(WATER_LEVEL as f32 + HILLS.start - 2.0) {
                continue;
            }
            let near = |&(c, _): &(Cell, Tier)| (c.0 - place.0).abs().max((c.1 - place.1).abs()) < SPRINGS_APART;
            if springs.iter().any(near) || around(place, FROM_RIVERS).any(|c| wet.contains_key(&c)) {
                continue;
            }
            // Nor may its water come right by another.
            let way = std::iter::successors(Some(place), |c| grounds[c].down.filter(|_| !wet.contains_key(c)));
            let by_spring = |c: Cell| springs.iter().any(|&(s, _)| (s.0 - c.0).abs().max((s.1 - c.1).abs()) <= JOINS);
            if way.into_iter().any(by_spring) {
                continue;
            }
            let tier = if let Some((middle, tier)) = lake {
                filled.insert(middle);
                tier
            } else {
                others += 1;
                Tier::of(others - 1, count)
            };
            let at = corner(place).as_ivec2();
            let tier = tier.heated(geothermal::chance(seed, at.x, at.y), hash01(seed ^ 0x407, place.0, place.1));
            springs.push((place, tier));
            let (mut cell, mut gives) = (place, tier.gives());
            loop {
                let ground = &grounds[&cell];
                let mut down = ground.down;
                // Into a river beside it, rather than along with that.
                if !wet.contains_key(&cell) {
                    let lower = |c: &Cell| wet.get(c).is_some_and(|w| w.order < ground.order);
                    let beside = around(cell, JOINS).filter(lower);
                    let off = |c: &Cell| ((c.0 - cell.0).pow(2) + (c.1 - cell.1).pow(2), *c);
                    down = beside.min_by_key(off).or(down);
                }
                let known = wet.contains_key(&cell);
                let wet =
                    wet.entry(cell).or_insert(Wet { down, flow: 0, level: 0.0, in_pond: 0.0, order: ground.order });
                wet.flow += std::mem::take(&mut gives);
                match wet.down {
                    Some(down) if !known => cell = down,
                    _ => break,
                }
            }
        }
        (springs, wet)
    }

    /// The hollows that are meant to be lakes: the cells in their middles, and their areas.
    fn find_lakes(seed: u32, id: (i32, i32), grounds: &HashMap<Cell, Ground>) -> Vec<(Cell, f32)> {
        let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for &cell in grounds.keys() {
            (low, high) = (low.min(corner(cell)), high.max(corner(cell)));
        }
        let mut lakes: Vec<_> = lakes::middles(seed, id, low, high).into_iter().map(|(p, a)| (cell_of(p), a)).collect();
        lakes.sort_by(|a, b| b.1.total_cmp(&a.1));
        lakes
    }

    /// Places for a spring for each of those, with the middle of it.
    fn springs_for_lakes(
        lakes: &[(Cell, f32)],
        grounds: &HashMap<Cell, Ground>,
        places: &[Cell],
    ) -> Vec<(Cell, Option<(Cell, Tier)>)> {
        let mut of: HashMap<Cell, usize> = lakes.iter().enumerate().map(|(i, l)| (l.0, i)).collect();
        // Which of them water from anywhere comes to first. All of a hollow is the same.
        for (i, lake) in lakes.iter().enumerate() {
            let start = lake.0;
            let Some(fills) = grounds.get(&start).filter(|g| g.fills - g.height > 0.01).map(|g| g.fills) else {
                continue;
            };
            let mut next = vec![start];
            while let Some(c) = next.pop() {
                for c in around(c, 1) {
                    if grounds.get(&c).is_some_and(|g| g.fills == fills && g.fills - g.height > 0.01)
                        && of.insert(c, i) != Some(i)
                    {
                        next.push(c);
                    }
                }
            }
        }
        let inside = of.clone();
        let mut order: Vec<_> = grounds.iter().map(|(c, g)| (g.order, *c)).collect();
        order.sort_unstable();
        for (_, c) in order {
            if let Some(&i) = grounds[&c].down.and_then(|down| of.get(&down)) {
                of.entry(c).or_insert(i);
            }
        }
        let mut found = vec![Vec::new(); lakes.len()];
        for &place in places.iter().filter(|p| !inside.contains_key(p)) {
            if let Some(&i) = of.get(&place) {
                found[i].push(place);
            }
        }
        let tier = |area: f32| if area > lakes::BIG / 3.0 { Tier::Medium } else { Tier::Small };
        let all = lakes.iter().zip(found);
        all.flat_map(|(lake, places)| places.into_iter().map(|p| (p, Some((lake.0, tier(lake.1)))))).collect()
    }

    /// Where rivers go through each cell.
    fn place(seed: u32, springs: &[(Cell, Tier)], wet: &HashMap<Cell, Wet>, order: &[Cell]) -> HashMap<Cell, Vec2> {
        let jittered = |c: Cell| {
            let off = |salt| (hash01(seed ^ salt, c.0, c.1) - 0.5) * 5.0;
            corner(c) + Vec2::new(off(0x71), off(0x72))
        };
        let springy: HashSet<Cell> = springs.iter().map(|s| s.0).collect();
        // The one with the most water that comes into each.
        let mut main: HashMap<Cell, Cell> = HashMap::default();
        for &cell in order {
            if let Some(down) = wet[&cell].down {
                let most = main.entry(down).or_insert(cell);
                if wet[&cell].flow > wet[most].flow {
                    *most = cell;
                }
            }
        }
        let place = |c: Cell| match (main.get(&c), wet[&c].down) {
            // Springs are in the middle of a block.
            _ if springy.contains(&c) => jittered(c).floor() + 0.5,
            (Some(&up), Some(down)) => (jittered(up) + jittered(c) * 2.0 + jittered(down)) / 4.0,
            _ => jittered(c),
        };
        order.iter().map(|&c| (c, place(c))).collect()
    }

    /// What land there is beside the rivers in each cell: where, and how high.
    fn find_banks(seed: u32, order: &[Cell], places: &HashMap<Cell, Vec2>, wet: &HashMap<Cell, Wet>) -> Banks {
        let mut banks: Banks = HashMap::default();
        for &cell in order {
            let Wet { down: Some(down), flow, .. } = wet[&cell] else { continue };
            let (from, to) = (places[&cell], places[&down]);
            let side = (to - from).perp().normalize_or(Vec2::X);
            let far = ((half(flow as f32) + BANKS) / LOOKS).ceil() as i32;
            for (along, of) in [(0.0, cell), (0.33, cell), (0.67, cell), (1.0, down)] {
                let spots = (-far..=far).map(|i| from.lerp(to, along) + side * i as f32 * LOOKS);
                banks.entry(of).or_default().extend(spots.map(|p| (p, generate::lie(seed, p.x, p.y))));
            }
        }
        banks
    }

    /// How much farther out than usual each bank of a river is, by cell. Flowing water gets higher on the way up a river, as
    /// something has to push it along. So where one is level for long, it's wide, and gets by with less.
    fn widen(order: &[Cell], places: &HashMap<Cell, Vec2>, wet: &HashMap<Cell, Wet>) -> HashMap<Cell, f32> {
        let level_down = |cell: &Cell| wet[cell].down.filter(|d| wet[d].level.floor() == wet[cell].level.floor());
        // How much higher the water would get on the way up to each from where it's no longer level.
        let mut higher: HashMap<Cell, f32> = HashMap::default();
        for cell in order.iter().rev() {
            let up = level_down(cell).map_or(0.0, |down| {
                let Wet { flow, in_pond, .. } = wet[cell];
                let far = places[cell].distance(places[&down]) * (1.0 - in_pond);
                higher[&down] + far * tilts_by(flow as f32, 0.0)
            });
            higher.insert(*cell, up);
        }
        // For each, that of the highest that comes by it. So brooks that join a long river stay as they are.
        for cell in order {
            if let Some(down) = level_down(cell) {
                let up = higher[cell];
                higher.entry(down).and_modify(|h| *h = h.max(up));
            }
        }
        let room = Self::find_room(order, places, wet);
        let widened =
            |cell: &Cell| wider(wet[cell].flow as f32, higher[cell]).min(room.get(cell).copied().unwrap_or(WIDEST));
        order.iter().map(|cell| (*cell, widened(cell))).collect()
    }

    /// How much farther out than usual the banks can be in cells that are close to another river at another level, so that
    /// there's land left between them.
    fn find_room(order: &[Cell], places: &HashMap<Cell, Vec2>, wet: &HashMap<Cell, Wet>) -> HashMap<Cell, f32> {
        /// How many cells apart they can be to be too close.
        const FAR: i32 = 5;
        /// How many cells farther down a river is still the same one, with its steps down. It winds, so that's more than `FAR`.
        const SAME: usize = 3 * FAR as usize;
        /// How many cells farther down two are one river at most to be left alone, as they have to get close there.
        const JOIN: usize = 4;
        /// How much land is left between two, in blocks.
        const BETWEEN: f32 = 1.0 + 2.0 * RAGGED;
        let course = |cell: Cell, far: usize| std::iter::successors(Some(cell), |c| wet[c].down).take(far + 1);
        let level = |c: &Cell| wet[c].level.floor();
        let mut room: HashMap<Cell, f32> = HashMap::default();
        for &cell in order {
            let p = places[&cell];
            for other in around(cell, FAR).filter(|o| wet.contains_key(o) && level(o) != level(&cell)) {
                let is_same = course(cell, SAME).any(|c| c == other) || course(other, SAME).any(|c| c == cell);
                if is_same || course(cell, JOIN).any(|c| course(other, JOIN).any(|o| o == c)) {
                    continue;
                }
                let down = wet[&other].down.unwrap_or(other);
                let ends = [places[&other], places[&down]];
                let away = p.distance(ends[0].lerp(ends[1], along(ends, p)));
                let halves = half(wet[&cell].flow as f32) + half(wet[&other].flow as f32);
                // Half of it for each.
                let left = ((away - halves - BETWEEN) / 2.0).max(0.0);
                for c in [cell, other, down] {
                    room.entry(c).and_modify(|r| *r = r.min(left)).or_insert(left);
                }
            }
        }
        room
    }

    /// Find the level of water everywhere, and the ponds.
    fn fill(
        seed: u32,
        grounds: &HashMap<Cell, Ground>,
        lakes: &[(Cell, f32)],
        order: &[Cell],
        places: &HashMap<Cell, Vec2>,
        wet: &mut HashMap<Cell, Wet>,
    ) -> Vec<Pond> {
        let lake = WATER_LEVEL as f32;
        let meant: HashSet<Cell> = lakes.iter().map(|l| l.0).collect();
        let banks = Self::find_banks(seed, order, places, wet);
        // What land rivers go over on the way to the next cell.
        let bed = |c: &Cell| {
            let Wet { down, flow, .. } = wet[c];
            let (from, to) = (places[c], places[&down?]);
            let side = (to - from).perp().normalize_or(Vec2::X) * half(flow as f32);
            let spots = (0..3 * (ALONG + 1))
                .map(|i| from.lerp(to, (i / 3) as f32 / ALONG as f32) + side * (i as f32 % 3.0 - 1.0));
            Some((*c, spots.map(|p| (p, generate::lie(seed, p.x, p.y))).collect()))
        };
        let beds: Banks = order.iter().filter_map(bed).collect();
        // Hollows that rivers go through.
        let mut hollow_of: HashMap<Cell, usize> = HashMap::default();
        let mut hollows: Vec<Hollow> = Vec::new();
        let in_hollow = |c: &Cell| grounds.get(c).is_some_and(|g| g.fills - g.height > 0.01);
        for &cell in order.iter().filter(|c| in_hollow(c)) {
            if hollow_of.contains_key(&cell) {
                continue;
            }
            let fills = grounds[&cell].fills;
            let (mut cells, mut next) = (HashSet::default(), vec![cell]);
            while let Some(c) = next.pop() {
                if in_hollow(&c) && grounds[&c].fills == fills && cells.insert(c) {
                    next.extend(around(c, 1));
                }
            }
            hollow_of.extend(cells.iter().map(|&c| (c, hollows.len())));
            let bottom = cells.iter().map(|c| grounds[c].height).fold(f32::INFINITY, f32::min);
            let is_lake = cells.iter().any(|c| meant.contains(c));
            // A crater that's as low as the big lakes is full of water already.
            let is_flooded = bottom <= lake
                && cells
                    .iter()
                    .map(|&c| corner(c))
                    .any(|p| craters::is_flooded(seed, p.x, p.y, generate::lie(seed, p.x, p.y)));
            let mut hollow = Hollow { cells, bottom, is_lake, pond: None };
            let deepest = if is_lake { DEEPEST_LAKE } else { DEEPEST_POND };
            if !is_flooded {
                hollow.fill(seed, grounds, &banks, (fills - BELOW).min(bottom + deepest));
            }
            hollows.push(hollow);
        }
        loop {
            let mut filled: HashMap<Cell, usize> = HashMap::default();
            for (i, hollow) in hollows.iter().enumerate() {
                filled.extend(hollow.pond.iter().flat_map(|p| p.squares()).map(|c| (c, i)));
            }
            let level_of = |i: usize| hollows[i].pond.as_ref().expect("it's filled").level;
            // The pond that a place is in, if any, given how high the land is there.
            let pond_at =
                |&(p, height): &(Vec2, f32)| filled.get(&fine_of(p)).filter(|&&i| height < level_of(i).floor());
            // The pond that the river goes through or down to from each cell, in the same hollow, and whether it's
            // there.
            let mut ponds: HashMap<Cell, (usize, bool)> = HashMap::default();
            for cell in order.iter().rev() {
                let below = wet[cell].down.and_then(|d| ponds.get(&d)).map(|p| p.0);
                if let Some(&i) = beds.get(cell).into_iter().flatten().find_map(pond_at) {
                    ponds.insert(*cell, (i, true));
                } else if let Some(i) = below.filter(|i| hollow_of.get(cell) == Some(i)) {
                    ponds.insert(*cell, (i, false));
                }
            }
            for cell in order {
                let dry = banks.get(cell).into_iter().flatten().filter(|b| pond_at(b).is_none());
                let bank = dry.map(|b| b.1).min_by(f32::total_cmp).unwrap_or(grounds[cell].height) - BELOW;
                let level = match ponds.get(cell) {
                    Some(&(i, true)) => level_of(i),
                    Some(&(i, false)) => bank.max(level_of(i)),
                    None => bank,
                };
                let spots = beds.get(cell).into_iter().flatten().enumerate();
                let last = spots.filter(|(_, b)| pond_at(b).is_some()).last();
                let wet = wet.get_mut(cell).expect("it's wet");
                wet.level = level.max(lake);
                wet.in_pond = last.map_or(0.0, |(i, _)| (i / 3) as f32 / ALONG as f32);
            }
            // A pond is no higher than what comes into it.
            let mut lowest: HashMap<usize, f32> = HashMap::default();
            for cell in order {
                let level = wet[cell].level;
                if let Some(down) = wet[cell].down {
                    let down = wet.get_mut(&down).expect("rivers go all the way down");
                    down.level = down.level.min(level);
                }
                if let Some(&(i, true)) = ponds.get(cell)
                    && level < level_of(i)
                {
                    let lowest = lowest.entry(i).or_insert(f32::INFINITY);
                    *lowest = lowest.min(level);
                }
            }
            if lowest.is_empty() {
                break;
            }
            for (i, level) in lowest {
                hollows[i].fill(seed, grounds, &banks, level);
            }
        }
        hollows.into_iter().filter_map(|h| h.pond).collect()
    }

    /// How much warmer the water in each cell is than other water, where it comes in and where it leaves. Hot springs heat it,
    /// what else comes in cools it down, and so does the air on the way.
    fn carry_heat(
        springy: &HashMap<Cell, Tier>,
        wet: &HashMap<Cell, Wet>,
        order: &[Cell],
        places: &HashMap<Cell, Vec2>,
        ponds: &[Pond],
        widened: &HashMap<Cell, f32>,
    ) -> HashMap<Cell, [f32; 2]> {
        // How many columns of water there are besides the river, for each cell of it in a pond.
        let mut beside: HashMap<Cell, f32> = HashMap::default();
        for pond in ponds {
            let through: Vec<Cell> = pond.cells.iter().copied().filter(|c| wet.contains_key(c)).collect();
            let each = (pond.fine.len() as i32 * FINE * FINE) as f32 / through.len().max(1) as f32;
            beside.extend(through.into_iter().map(|c| (c, each)));
        }
        let mut heat: HashMap<Cell, f32> = HashMap::default();
        let mut warm = HashMap::default();
        for &cell in order {
            let Wet { down, flow, .. } = wet[&cell];
            let spring = springy.get(&cell).map_or(0.0, |t| t.warm() * t.gives() as f32);
            let comes = (heat.get(&cell).copied().unwrap_or(0.0) + spring) / flow.max(1) as f32;
            let wide = |d: Cell| 2.0 * half(flow as f32) + widened[&cell] + widened[&d];
            let columns = down.map_or(0.0, |d| places[&cell].distance(places[&d]) * wide(d))
                + beside.get(&cell).copied().unwrap_or(0.0);
            let leaves = comes * kept(columns, flow.max(1) as f32 * PART);
            warm.insert(cell, [comes, leaves]);
            if let Some(down) = down {
                *heat.entry(down).or_default() += leaves * flow as f32;
            }
        }
        warm
    }

    /// Put water where it goes.
    fn lay(
        seed: u32,
        springs: &[(Cell, Tier)],
        wet: &HashMap<Cell, Wet>,
        order: &[Cell],
        places: &HashMap<Cell, Vec2>,
        ponds: &[Pond],
    ) -> Self {
        let mut rivers = Self::default();
        let springy: HashMap<Cell, Tier> = springs.iter().copied().collect();
        let widened = Self::widen(order, places, wet);
        let warm = Self::carry_heat(&springy, wet, order, places, ponds, &widened);
        let mut reaches = Vec::new();
        for &cell in order {
            let Wet { down, flow, level, in_pond, .. } = wet[&cell];
            let at = places[&cell];
            if let Some(tier) = springy.get(&cell) {
                reaches.push(Reach {
                    ends: [at; 2],
                    levels: [level; 2],
                    half: [tier.pool(); 2],
                    flow: 0,
                    pond: false,
                    warm: [warm[&cell][0]; 2],
                });
                let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
                rivers.springs.insert((x, z), Spring { x, y: level.floor() as i32, z, tier: *tier });
            }
            let Some(down) = down else {
                rivers.mouths.push(((at.x as i32, at.y as i32), flow));
                continue;
            };
            let warm = warm[&cell];
            // As wide as below where others come in.
            let half = [cell, down].map(|c| half(flow as f32) + widened[&c]);
            let levels = [level, wet[&down].level];
            rivers.stretches.push(Stretch { from: at, to: places[&down], half, levels, in_pond });
            let to = places[&down];
            let leaves = at.lerp(to, in_pond);
            let after = Reach { ends: [leaves, to], levels, half, flow, pond: false, warm };
            if in_pond > 0.0 {
                let there = mix(half, in_pond);
                reaches.push(Reach { ends: [at, leaves], levels: [level; 2], half: [half[0], there], ..after });
                // It cools down in the pond.
                reaches.push(Reach { warm: [warm[1]; 2], half: [there, half[1]], ..after });
            } else {
                reaches.push(after);
            }
        }
        for pond in ponds {
            let Pond { cells, deepest, level, .. } = pond;
            for c in pond.squares() {
                let filled = rivers.filled.entry(c).or_insert(*level);
                *filled = filled.min(*level);
            }
            rivers.ponds.push(*deepest);
            // What goes through it mixes.
            let through: Vec<f32> = cells.iter().filter_map(|c| warm.get(c)).map(|w| w[1]).collect();
            let warm = [through.iter().sum::<f32>() / through.len().max(1) as f32; 2];
            for &cell in cells {
                let at = corner(cell);
                // Also in between.
                for to in [(1, 0), (0, 1), (1, 1), (1, -1), (0, 0)].map(|(x, z)| (cell.0 + x, cell.1 + z)) {
                    if cells.contains(&to) {
                        reaches.push(Reach {
                            ends: [at, corner(to)],
                            levels: [*level; 2],
                            half: [4.6; 2],
                            flow: 0,
                            pond: true,
                            warm,
                        });
                    }
                }
            }
        }
        for reach in reaches {
            let far = reach.half[0].max(reach.half[1]) + REACH;
            let low = reach.ends[0].min(reach.ends[1]) - far;
            let high = reach.ends[0].max(reach.ends[1]) + far;
            let squares = |from: f32, to: f32| (from as i32).div_euclid(SQUARE)..=(to as i32).div_euclid(SQUARE);
            for x in squares(low.x, high.x) {
                for z in squares(low.y, high.y) {
                    rivers.squares.entry((x, z)).or_default().push(reach);
                }
            }
        }
        // Lower water can come right by one.
        let levels: Vec<_> = rivers
            .springs
            .keys()
            .map(|&(x, z)| {
                let reaches = &rivers.squares[&(x.div_euclid(SQUARE), z.div_euclid(SQUARE))];
                ((x, z), self::wet(&rivers, reaches, seed, (x, z), || 0.0, false).height as i32)
            })
            .collect();
        for (at, level) in levels {
            rivers.springs.get_mut(&at).expect("it's there").y = level;
        }
        rivers
    }
}

/// How much warmer the water in each column of a square is than other water, because of hot springs up the river from there.
/// `corner` is its lowest x and z. And all the hot springs in that basin. There's nothing if none of it is.
pub(crate) fn warm_in(seed: u32, (x, z): (i32, i32), width: i32) -> (Vec<f32>, Vec<Spring>) {
    // Rivers stay away from the edge of their basin.
    let (rivers, laps) = rivers(seed, basin(seed, (x + width / 2) as f32, (z + width / 2) as f32).id);
    let (x, z) = (x - laps.x, z - laps.y);
    let squares = |v: i32| v.div_euclid(SQUARE)..=(v + width - 1).div_euclid(SQUARE);
    let squares = squares(x).flat_map(|sx| squares(z).map(move |sz| (sx, sz)));
    let mut reaches: Vec<&Reach> = squares.filter_map(|s| rivers.squares.get(&s)).flatten().collect();
    if reaches.iter().all(|r| r.warm == [0.0; 2]) {
        return Default::default();
    }
    // Where one that's warm joins another, it's as warm as after that.
    reaches.sort_by_key(|r| Reverse(r.flow));
    let columns = (x..x + width).flat_map(|x| (z..z + width).map(move |z| Vec2::new(x as f32, z as f32) + 0.5));
    let warm = |p: Vec2| reaches.iter().find(|r| r.at(p).0 < RAGGED).map_or(0.0, |r| r.warm_at(p));
    let hot = rivers.springs.values().filter(|s| s.tier == Tier::Hot).map(|s| s.moved(laps));
    (columns.map(warm).collect(), hot.collect())
}

/// Half of how wide a river is, with so much water.
pub(crate) fn half(flow: f32) -> f32 {
    0.4 + 0.7 * flow.sqrt()
}

/// How far the banks of one that's half so wide are from where they'd be if they weren't ragged, at most.
pub(crate) fn ragged_by(half: f32) -> f32 {
    (half * 0.35).min(RAGGED)
}

impl Pond {
    /// The squares of `FINE` that it's in, and those right by them.
    fn squares(&self) -> impl Iterator<Item = Cell> {
        self.fine.iter().flat_map(|&c| around(c, 1))
    }
}

impl Hollow {
    /// Find where its pond is, if it's at most this high. It's lower if that would be too big, or run out.
    fn fill(&mut self, seed: u32, grounds: &HashMap<Cell, Ground>, banks: &Banks, highest: f32) {
        self.pond = None;
        let sizes = if self.is_lake { LAKE } else { POND };
        let mut level = highest;
        while level > self.bottom + 0.4 && level >= WATER_LEVEL as f32 + 1.0 {
            match self.filled(seed, grounds, banks, level, *sizes.end()) {
                Some(pond) => {
                    self.pond = Some(pond).filter(|p| p.cells.len() >= *sizes.start());
                    return;
                }
                None => level -= 1.0,
            }
        }
    }

    /// The pond that there is if it's this high, unless that's out of the hollow, or more than `most`.
    fn filled(
        &self,
        seed: u32,
        grounds: &HashMap<Cell, Ground>,
        banks: &Banks,
        level: f32,
        most: usize,
    ) -> Option<Pond> {
        // As with blocks.
        let blocks = level.floor();
        let cell = |(x, z): Cell| (x.div_euclid(CELL / FINE), z.div_euclid(CELL / FINE));
        // From wherever there's lower land by the river.
        let by_river = self.cells.iter().filter_map(|c| banks.get(c)).flatten().filter(|b| b.1 < blocks);
        let mut next: Vec<Cell> =
            by_river.map(|b| b.0).filter(|&p| self.cells.contains(&cell_of(p))).map(fine_of).collect();
        let (mut seen, mut fine, mut cells) = (HashSet::default(), HashSet::default(), HashSet::default());
        let mut lowest = (f32::INFINITY, (0, 0));
        while let Some((x, z)) = next.pop() {
            if !seen.insert((x, z)) {
                continue;
            }
            let at = (x * FINE, z * FINE);
            let height = generate::lie(seed, at.0 as f32, at.1 as f32);
            if height >= blocks {
                continue;
            }
            if (height, at) < lowest {
                lowest = (height, at);
            }
            fine.insert((x, z));
            let c = cell((x, z));
            let is_in = || grounds.contains_key(&c) && around(c, 1).any(|c| self.cells.contains(&c));
            if cells.insert(c) && (cells.len() > most || !is_in()) {
                return None;
            }
            next.extend([(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)]);
        }
        Some(Pond { cells, fine, deepest: lowest.1, level })
    }
}

/// How far below its water the bed of a river is, so far out of it, less than 0 in it, if it's half so wide. Big ones have
/// to be deep: where it's flat, water would have to stand much higher farther up to get through otherwise.
fn deep(away: f32, half: f32) -> f32 {
    (1.2 - away * 0.6).min(1.2 + half * 0.4).min(4.2)
}

/// How high rivers stand over the sills in their beds, in blocks. Beds are carved for that, and it's what they start with: with
/// more, what's too much would run down them in a wave, and over their banks.
pub(crate) const STANDS: f32 = 0.3;

/// How wide the middle of a sill is cut a block deeper, for a river that's half so wide and has so much water, in blocks.
/// More would back up behind it otherwise, and get over the banks.
fn notch(half: f32, flow: f32) -> f32 {
    // How much gets over each block of a sill, in blocks per second, and where it's deeper.
    let (over, through) = (spills(STANDS), spills(STANDS + 1.0));
    ((flow * PART - 2.0 * half * over) / (through - over)).clamp(0.0, 2.0 * half)
}

/// How much lower the water of a river gets for each block that it runs where it's level, with its banks so much farther out
/// than usual.
fn tilts_by(flow: f32, wider: f32) -> f32 {
    let half = half(flow) + wider;
    // On average, from one bank to the other.
    let depth = 0.8 * deep(-half, half);
    tilts(flow * PART / (2.0 * half), depth)
}

/// How much farther out the banks of a river can be than usual, in blocks. Land is looked at only so far out, and has to be
/// higher than the water there.
const WIDEST: f32 = BANKS - 1.0;

/// How much farther out the banks of a river have to be where it's level, if its water would get so much higher over all of
/// that with the usual ones.
fn wider(flow: f32, higher: f32) -> f32 {
    /// How much higher it may get, in blocks: half of what's left of its banks, which are a block high, over what it stands at
    /// where it leaves. The rest is for waves, and for what players do.
    const MOST: f32 = (1.0 - STANDS) / 2.0;
    let usual = tilts_by(flow, 0.0);
    let steps = (0..=(WIDEST * 2.0) as i32).map(|i| i as f32 / 2.0);
    steps.into_iter().find(|&w| higher * tilts_by(flow, w) <= MOST * usual).unwrap_or(WIDEST)
}

/// How far above water a valley may be at most, so far out of it, and how far below what's beside it.
fn slopes(away: f32) -> (f32, f32) {
    let beyond = (away - BANKS).max(0.0);
    (0.9 + 0.45 * (away - 1.0).max(0.0) + (away / 9.0).powi(3), -(0.8 * beyond + (beyond / 9.0).powi(3)))
}

/// Make a bed and banks of land, given how high that is without them.
///
/// `is_lake` is whether a column is in the lake.
pub(crate) fn shape(
    seed: u32,
    x: i32,
    z: i32,
    lie: impl Fn(i32, i32) -> f32,
    basin: Basin,
    is_lake: impl Fn(i32, i32) -> bool,
) -> Shaped {
    let (rivers, laps) = rivers(seed, basin.id);
    let (x, z) = (x - laps.x, z - laps.y);
    let is_lake = |x: i32, z: i32| is_lake(x + laps.x, z + laps.y);
    let lie = |x: i32, z: i32| lie(x + laps.x, z + laps.y);
    let (lake, height) = (is_lake(x, z), lie(x, z));
    let dry = Shaped { height, level: None, away: f32::INFINITY, spring: None, notched: false };
    let Some(reaches) = rivers.squares.get(&(x.div_euclid(SQUARE), z.div_euclid(SQUARE))) else { return dry };
    let here = wet(&rivers, reaches, seed, (x, z), || height, lake);
    const SIDES: [Cell; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let by_pond =
        || SIDES.iter().any(|s| rivers.filled.contains_key(&((x + s.0).div_euclid(FINE), (z + s.1).div_euclid(FINE))));
    if here.spring.is_some() || (here.away > 2.5 && !by_pond()) {
        return here;
    }
    if here.away < 0.0 {
        // Where it's a step down, there's a sill, which keeps the water above it in.
        let Some(level) = here.level else { return here };
        let is_lower = |(dx, dz): Cell| {
            let (x, z) = (x + dx, z + dz);
            let there = wet(&rivers, reaches, seed, (x, z), || lie(x, z), false);
            (there.away < 0.0 && there.level.is_some_and(|l| l < level))
                || (level > WATER_LEVEL && level < WATER_LEVEL + 5 && is_lake(x, z))
        };
        let sill = SIDES.into_iter().any(is_lower);
        return Shaped {
            height: if sill {
                here.height.max(level as f32 - if here.notched { 1.9 } else { 0.9 })
            } else {
                here.height
            },
            ..here
        };
    }
    // Water never stands higher than a bank.
    let beside = SIDES.into_iter().filter_map(|(dx, dz)| {
        let there = wet(&rivers, reaches, seed, (x + dx, z + dz), || lie(x + dx, z + dz), lake);
        there.level.filter(|_| there.away < 0.0)
    });
    let level = beside.max();
    Shaped { height: here.height.max(level.filter(|_| !lake).map_or(0.0, |l| l as f32 + 0.1)), ..here }
}

/// What a column is like, given how high the land is there, if that matters.
fn wet(
    rivers: &Rivers,
    reaches: &[Reach],
    seed: u32,
    (x, z): Cell,
    height: impl FnOnce() -> f32,
    lake: bool,
) -> Shaped {
    let p = Vec2::new(x as f32, z as f32) + 0.5;
    let ragged = noise_over(seed ^ 0x4A6, p.x, p.y, 6.0);
    let spring = rivers.springs.get(&(x, z));
    let mut highest = f32::INFINITY;
    // How far the nearest water is, and its level. Where it's in several, the lowest.
    let mut near = (f32::INFINITY, 0.0);
    let mut pond = near;
    let mut wide: f32 = 0.0;
    // How far in the bed it is, which may be that of another than the lowest, and the same from the middle.
    let (mut within, mut middle) = (0.0_f32, (f32::INFINITY, 0.0));
    for reach in reaches {
        let (mut away, level) = reach.at(p);
        let half = reach.half_at(p);
        let from_middle = away + half;
        if reach.pond {
            if away < pond.0 && away < REACH {
                pond = (away, level);
            }
            continue;
        }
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
                middle = (from_middle, notch(half, reach.flow as f32));
            }
        }
        if better {
            near = (away, level);
        }
    }
    let (mut away, mut level) = near;
    let height = height();
    if away == f32::INFINITY && pond.0 == f32::INFINITY {
        return Shaped { height, level: None, away, spring: None, notched: false };
    }
    if let Some(spring) = spring {
        return Shaped { height: level, level: Some(level as i32), away, spring: Some(spring.tier), notched: false };
    }
    let deep = deep(within, wide);
    let notched = middle.0 < middle.1 / 2.0;
    let filled = rivers.filled.get(&fine_of(p)).filter(|&&l| height < l.floor() && !lake);
    // Where a river leaves one, it's the river's.
    if let Some(&filled) = filled.filter(|&&l| away >= 0.0 || level >= l.floor()) {
        // Rivers go on along the bottom.
        let height = if away < 0.0 { height.min(filled - deep) } else { height };
        return Shaped { height, level: Some(filled as i32), away: -0.5, spring: None, notched };
    }
    if away < 0.0 {
        if lake {
            // It's the lake's by now.
            return Shaped { height, level: None, away: f32::INFINITY, spring: None, notched: false };
        }
        // Hollows can be deeper.
        let height = (level - deep).min(height.max(level - 9.0));
        return Shaped { height, level: Some(level as i32), away, spring: None, notched };
    }
    // Valleys don't let out the water of what's beside them.
    let mut lowest = if lake { 0.0 } else { level + 0.1 + slopes(away).1 };
    if pond.0 < f32::INFINITY && !lake {
        // Its shore is where the land gets higher than it.
        let from_pond = pond.0.max(0.5 + (height - pond.1).clamp(0.0, 6.0));
        lowest = lowest.max(pond.1 + 0.1 + slopes(from_pond).1);
        if from_pond < away {
            (away, level) = (from_pond, pond.1);
        }
    }
    let mut height = height.min(highest).max(lowest.min(height));
    // Pools of bogs stay out of it.
    if !lake && near.0 < 8.0 {
        height = height.max(WATER_LEVEL as f32 + 0.1);
    }
    let level = Some(level as i32).filter(|&l| away < 5.0 && height >= l as f32);
    Shaped { height, level, away, spring: None, notched }
}

/// The springs within so many blocks of a column. Not those of other basins: none is close to the edge of its own.
pub(crate) fn springs_near(seed: u32, x: i32, z: i32, far: i32) -> Vec<Spring> {
    let (rivers, laps) = rivers(seed, basin(seed, x as f32, z as f32).id);
    let near = |s: &Spring| (s.x - x).abs().max((s.z - z).abs()) <= far;
    rivers.springs.values().map(|s| s.moved(laps)).filter(near).collect()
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
    let squares = |v: i32| (v - far).div_euclid(SQUARE)..=(v + far).div_euclid(SQUARE);
    let squares: Vec<Cell> = squares(x).flat_map(|sx| squares(z).map(move |sz| (sx, sz))).collect();
    let middle = |v: i32| (v * SQUARE + SQUARE / 2) as f32;
    let ids: HashSet<_> = squares.iter().map(|&(sx, sz)| basin(seed, middle(sx), middle(sz)).id).collect();
    for id in ids {
        let (rivers, laps) = rivers(seed, id);
        let square = |s: &Cell| (s.0 - laps.x / SQUARE, s.1 - laps.y / SQUARE);
        let mut seen = HashSet::default();
        for reach in squares.iter().filter_map(|s| rivers.squares.get(&square(s))).flatten().filter(|r| r.flow > 0) {
            let [from, to] = reach.ends.map(|end| end + laps.as_vec2());
            // It's in all the squares that it's close to.
            if seen.insert([from.x, from.y, to.x, to.y].map(f32::to_bits)) {
                runs.push(Run { from, to, flow: reach.flow, half: reach.half });
            }
        }
    }
    runs
}

/// What's in the basins around a column, for pictures and tests.
#[derive(Default, Debug)]
pub struct Places {
    pub springs: Vec<Spring>,
    /// The x and z of their middles.
    pub ponds: Vec<(i32, i32)>,
    /// Where rivers get to a lake, and how much water they bring.
    pub mouths: Vec<((i32, i32), u32)>,
    /// The x and z of the middles of big lakes.
    pub lakes: Vec<(i32, i32)>,
}

/// Work out all the rivers in the world, and return what `look` tells of those in each basin, by its id. It takes several
/// seconds.
fn all<T: Send>(seed: u32, look: impl Fn(Cell, &Rivers) -> T + Sync) -> Vec<T> {
    // Big lakes are closer to each other than this.
    const STEP: usize = 1000;
    let corners = || (-torus::AROUND / 2..torus::AROUND / 2).step_by(STEP);
    let ids: HashSet<_> = corners()
        .flat_map(|x| corners().map(move |z| (x, z)))
        .flat_map(|(x, z)| lakes::basins(seed, x, z))
        .map(|id| (id, torus::laps(id.0, id.1)))
        .map(|(id, laps)| (id.0 - laps.x, id.1 - laps.y))
        .collect();
    // One after another from the north, so that those around are still known while one is looked at.
    let mut ids: Vec<_> = ids.into_iter().collect();
    ids.sort_unstable_by_key(|id| (id.1, id.0));
    let found = share(ids.len(), &AtomicBool::new(false), |i| look(ids[i], &rivers_here(seed, ids[i])));
    found.expect("it isn't cancelled")
}

/// All the springs in the world, for pictures.
pub fn all_springs(seed: u32) -> Vec<Spring> {
    all(seed, |_, rivers| rivers.springs.values().copied().collect::<Vec<_>>()).concat()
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

/// That of the whole world, by basin. `meanwhile` is called with the id of each basin, from several threads, while the
/// rivers there are known, so that asking for the ground there is quick.
pub(crate) fn all_deep(seed: u32, meanwhile: &Meanwhile) -> Vec<Deep> {
    all(seed, |id, rivers| {
        meanwhile(id);
        rivers.deep()
    })
}

pub fn places(seed: u32, x: i32, z: i32) -> Places {
    let mut places = Places::default();
    for id in lakes::basins(seed, x, z) {
        let (rivers, laps) = rivers(seed, id);
        let moved = |&(x, z): &Cell| (x + laps.x, z + laps.y);
        places.springs.extend(rivers.springs.values().map(|s| s.moved(laps)));
        // Not the ones that a lake reaches into.
        let ponds = rivers.ponds.iter().map(moved);
        places.ponds.extend(ponds.filter(|p| generate::level(seed, p.0, p.1) > generate::WATER_LEVEL));
        places.mouths.extend(rivers.mouths.iter().map(|(p, flow)| (moved(p), *flow)));
        let at = lakes::middle(seed, id);
        places.lakes.push((at.x as i32, at.y as i32));
    }
    let near = |&(a, b): &(i32, i32)| ((a - x) as i64).pow(2) + ((b - z) as i64).pow(2);
    places.springs.sort_by_key(|s| near(&(s.x, s.z)));
    places.ponds.sort_by_key(near);
    places.mouths.sort_by_key(|m| near(&m.0));
    places.lakes.sort_by_key(near);
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ways::Ways;

    #[test]
    fn rivers_and_ponds_are_deep_where_they_are_said_to_be() {
        let id = lakes::basins(1, 0, 0)[0];
        let deep = Rivers::new(1, id).deep();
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
    fn only_small_springs_are_heated() {
        assert_eq!(Tier::Small.heated(0.5, 0.4), Tier::Hot);
        assert_eq!(Tier::Small.heated(0.5, 0.6), Tier::Small);
        assert_eq!(Tier::Large.heated(0.5, 0.4), Tier::Large);
    }

    #[test]
    fn a_river_is_warm_below_a_hot_spring_and_less_so_once_others_come_in() {
        // Down along x, with another spring that joins half of the way.
        let end = 10;
        let mut wet: HashMap<Cell, Wet> = (0..=end)
            .map(|x| {
                let down = (x < end).then_some((x + 1, 0));
                let flow = if x < 5 { 1 } else { 5 };
                ((x, 0), Wet { down, flow, level: 0.0, in_pond: 0.0, order: 0 })
            })
            .collect();
        wet.insert((4, 1), Wet { down: Some((5, 0)), flow: 4, level: 0.0, in_pond: 0.0, order: 0 });
        let order: Vec<Cell> = std::iter::once((4, 1)).chain((0..=end).map(|x| (x, 0))).collect();
        let places = order.iter().map(|&c| (c, corner(c))).collect();
        let springy = HashMap::from_iter([((0, 0), Tier::Hot), ((4, 1), Tier::Medium)]);
        let warm = Rivers::carry_heat(&springy, &wet, &order, &places, &[], &Rivers::widen(&order, &places, &wet));
        assert_eq!(warm[&(4, 1)], [0.0; 2]);
        assert_eq!(warm[&(0, 0)][0], Tier::Hot.warm());
        assert!((0..end).all(|x| warm[&(x, 0)][1] < warm[&(x, 0)][0]), "the air cools it");
        assert!((warm[&(5, 0)][0] - warm[&(4, 0)][1] / 5.0).abs() < 0.01, "it mixes");
    }

    #[test]
    fn rivers_are_wider_where_they_are_level_for_long() {
        assert_eq!(wider(52.0, 0.3), 0.0);
        let (long, longer) = (wider(52.0, 0.6), wider(52.0, 0.9));
        assert!(0.0 < long && long < longer, "{long} {longer}");
        assert!(0.9 * tilts_by(52.0, longer) <= 0.35 * tilts_by(52.0, 0.0));

        // 800 blocks, of which the upper half falls a block every 40.
        let mut order: Vec<Cell> = (0..=100).rev().map(|x| (x, 0)).collect();
        // And a brook that joins it by the end.
        order.splice(0..0, [(2, 2), (2, 1)]);
        let places = order.iter().map(|&(x, z)| ((x, z), Vec2::new(x as f32, z as f32) * 8.0)).collect();
        let of = |&(x, z): &Cell| {
            let level = 51.0 + ((x - 50).max(0) / 5) as f32;
            let (down, flow) = if z > 0 { (Some((x, z - 1)), 1) } else { ((x > 0).then_some((x - 1, z)), 52) };
            ((x, z), Wet { down, flow, level, in_pond: 0.0, order: 0 })
        };
        let wet = order.iter().map(of).collect();
        let widened = Rivers::widen(&order, &places, &wet);
        assert!(widened[&(10, 0)] > 1.0 && widened[&(40, 0)] == widened[&(10, 0)]);
        assert_eq!([(2, 2), (2, 1)].map(|c| widened[&c]), [0.0; 2]);
        assert_eq!(widened[&(80, 0)], 0.0);
    }

    #[test]
    fn rivers_side_by_side_leave_land_between_them() {
        // Both are long and level, and 3 cells apart. Only their levels differ, or not even those.
        let widened = |other: f32| {
            let mut wet = HashMap::default();
            for (z, level) in [(0, 60.0), (3, other)] {
                for x in 0..200 {
                    let down = (x > 0).then(|| (x - 1, z));
                    wet.insert((x, z), Wet { down, flow: 52, level, in_pond: 0.0, order: x as usize });
                }
            }
            let mut order: Vec<Cell> = wet.keys().copied().collect();
            order.sort_by_key(|c| (Reverse(wet[c].order), *c));
            let places = order.iter().map(|&c| (c, corner(c))).collect();
            Rivers::widen(&order, &places, &wet)
        };
        let across = |widened: &HashMap<Cell, f32>| 2.0 * half(52.0) + widened[&(100, 0)] + widened[&(100, 3)];
        let apart = 3.0 * CELL as f32;
        assert!(across(&widened(60.0)) > apart - 1.0, "{} of {apart}", across(&widened(60.0)));
        assert!(across(&widened(58.0)) <= apart - 1.0);
    }

    #[test]
    fn a_winding_river_has_room_beside_itself() {
        // It steps down all the time, and goes to and fro.
        let bend = |i: i32| if i / 3 % 2 == 0 { i % 3 } else { 2 - i % 3 };
        let cell = |i: i32| (i, bend(i));
        let wet = |i: i32| Wet {
            down: (i > 0).then(|| cell(i - 1)),
            flow: 200,
            level: 60.0 + i as f32,
            in_pond: 0.0,
            order: i as usize,
        };
        let wet = (0..40).map(|i| (cell(i), wet(i))).collect();
        let order: Vec<Cell> = (0..40).rev().map(cell).collect();
        let places = order.iter().map(|&c| (c, corner(c))).collect();
        assert!(Rivers::find_room(&order, &places, &wet).is_empty());
    }

    #[test]
    fn nobody_walks_through_a_chunk_that_a_wide_river_fills() {
        // It may step down at 8.
        let deep = |half: f32, below: f32| {
            let stretch = |x: f32| Stretch {
                from: Vec2::new(x, 8.0),
                to: Vec2::new(x + 8.0, 8.0),
                half: [half; 2],
                levels: [x, x + 8.0].map(|x| if x > 8.0 { below } else { 60.5 }),
                in_pond: 0.0,
            };
            Rivers { stretches: [-8.0, 0.0, 8.0, 16.0].map(stretch).to_vec(), ..Default::default() }.deep()
        };
        assert!(deep(12.0, 60.5).all.contains(&ChunkPos::new(0, 0)));
        assert!(deep(6.0, 60.5).all.is_empty());
        assert!(!deep(12.0, 59.5).all.contains(&ChunkPos::new(0, 0)), "they can wade at the step");
    }

    #[test]
    fn a_river_out_of_a_pond_is_one_stretch_and_stays_cool() {
        let wet = HashMap::from_iter([
            ((0, 0), Wet { down: Some((1, 0)), flow: 1, level: 60.0, in_pond: 0.5, order: 0 }),
            ((1, 0), Wet { down: None, flow: 1, level: 60.0, in_pond: 0.0, order: 0 }),
        ]);
        let order = [(0, 0), (1, 0)];
        let places = order.iter().map(|&c| (c, corner(c))).collect();
        let rivers = Rivers::lay(1, &[((0, 0), Tier::Hot)], &wet, &order, &places, &[]);
        let stretch = &rivers.stretches[0];
        let parts = || rivers.squares.values().flatten().filter(|r| r.flow > 0);
        let part = |from: Vec2| parts().find(|r| r.ends[0] == from).expect("it's there");
        let (before, after) = (part(stretch.from), part(stretch.from.lerp(stretch.to, 0.5)));
        assert!(before.warm[0] > before.warm[1] && after.warm == [before.warm[1]; 2]);
    }

    #[test]
    fn fish_get_from_the_lake_to_the_upper_ends_of_rivers() {
        let id = lakes::basins(1, 0, 0)[0];
        let rivers = Rivers::new(1, id);
        let of = |p: Vec2| ChunkPos::of_block(p.x.floor() as i32, p.y.floor() as i32);
        // Where nothing was generated yet.
        let mut ways = Ways::all_land();
        ways.add(&rivers.deep());
        let lake = of(corner(rivers.through_lake.last().expect("a river gets there").1));
        let from_lake = reached(&ways, lake);
        let mut springs = rivers.springs.values();
        assert!(springs.len() > 5 && springs.all(|s| from_lake.contains(&ChunkPos::of_block(s.x, s.z))));
        // And where it was, along the thinnest.
        let small = rivers.springs.values().filter(|s| s.tier == Tier::Small).min_by_key(|s| (s.y, s.x, s.z));
        let small = small.expect("there's a small one");
        let is_at = |s: &&Stretch| (s.from.x.floor() as i32, s.from.y.floor() as i32) == (small.x, small.z);
        let thin = rivers.stretches.iter().find(is_at).expect("it runs from there");
        let mut course = vec![thin];
        while let Some(down) = rivers.stretches.iter().find(|s| s.from == course[course.len() - 1].to) {
            course.push(down);
        }
        let mut deep = Deep::default();
        course.iter().for_each(|s| deep.go_along(s.from, s.to));
        let mut ways = Ways::all_land();
        deep.some.iter().for_each(|&pos| ways.see(pos, &crate::chunk_manager::generated_for_a_test(1, pos)));
        assert!(reached(&ways, of(course[course.len() - 1].to)).contains(&of(thin.from)));
        assert!(deep.some.iter().all(|&pos| ways.can_walk(pos)), "those on land can cross it");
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
}
