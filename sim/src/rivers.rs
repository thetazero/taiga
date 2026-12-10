//! Rivers: springs in the hills, streams and rivers from them down to a big lake, and ponds in hollows on the way.
//!
//! Land is divided into basins, each with a big lake and higher ground around it. All of the water in a basin goes to
//! its lake, so each is worked out by itself, on a coarse grid: water is let up from the lake over the
//! lowest edges, which tells the way down from anywhere, and the level that hollows fill to.

use crate::Block;
use crate::generate::{self, WATER_LEVEL};
use crate::hash::{HashMap, HashSet};
use crate::lakes::{self, Basin, basin};
use crate::noise::{hash, hash01, noise_over};
use crate::torus;
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex, OnceLock};

/// Width of the cells of the grid, in blocks.
const CELL: i32 = 8;
/// Rivers keep this far inside of their basin, as in `Basin::inside`.
const INSIDE: f32 = 26.0;
/// There's a spring for every so many cells of land.
const PER_SPRING: usize = 520;
/// How far above lakes springs are, in blocks.
const HILLS: std::ops::Range<f32> = 13.0..85.0;
/// Springs are at least this far from each other, and from rivers, in cells.
const SPRINGS_APART: i32 = 9;
const FROM_RIVERS: i32 = 4;
/// Streams that get this close join, in cells.
const JOINS: i32 = 2;
/// How far below the ground water is.
const BELOW: f32 = 1.2;
/// How deep a hollow fills at most: if it's deeper, the stream cut through its edge.
const DEEPEST_POND: f32 = 4.0;
const DEEPEST_LAKE: f32 = 8.0;
/// How many cells a pond has at least, and at most.
const POND: std::ops::RangeInclusive<usize> = 3..=120;
/// And a hollow that's meant to be a lake. It can come out a bit bigger than meant.
const LAKE: std::ops::RangeInclusive<usize> = 3..=(lakes::BIG as usize * 3 / 2 / (CELL * CELL) as usize);
/// How far out of the water land is shaped by it, in blocks.
const REACH: f32 = 28.0;
/// Width of the squares that reaches are looked up by, in blocks.
const SQUARE: i32 = 32;

type Cell = (i32, i32);

/// How much water a spring gives, and the block that it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tier {
    Small,
    Medium,
    Large,
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Small, Tier::Medium, Tier::Large];

    /// In parts.
    pub fn gives(self) -> u32 {
        match self {
            Tier::Small => 1,
            Tier::Medium => 4,
            Tier::Large => 16,
        }
    }

    pub fn block(self) -> Block {
        match self {
            Tier::Small => Block::SmallSpring,
            Tier::Medium => Block::Spring,
            Tier::Large => Block::LargeSpring,
        }
    }

    /// How far its pool reaches, in blocks.
    pub(crate) fn pool(self) -> f32 {
        match self {
            Tier::Small => 1.5,
            Tier::Medium => 2.3,
            Tier::Large => 3.8,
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
    fn moved(self, by: IVec2) -> Self {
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
}

impl Reach {
    /// How far a point is from the water, less than 0 if it's in it, and the level of that.
    fn at(&self, p: Vec2) -> (f32, f32) {
        let [a, b] = self.ends;
        let along = ((p - a).dot(b - a) / (b - a).length_squared().max(0.01)).clamp(0.0, 1.0);
        let mix = |v: [f32; 2]| v[0] + (v[1] - v[0]) * along;
        (p.distance(a.lerp(b, along)) - mix(self.half), mix(self.levels).floor())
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
}

/// The rivers in a basin.
#[derive(Default)]
struct Rivers {
    squares: HashMap<Cell, Vec<Reach>>,
    springs: HashMap<Cell, Spring>,
    /// The middles of ponds, and where rivers get to the lake and how much water they bring, for pictures and tests.
    ponds: Vec<Cell>,
    mouths: Vec<(Cell, u32)>,
    stretches: Vec<Stretch>,
}

/// Part of a river, from one cell of the grid to the next.
#[derive(Clone, Copy)]
pub(crate) struct Stretch {
    pub from: Vec2,
    pub to: Vec2,
    /// The y of the highest water block at the start.
    pub level: i32,
    /// Half of how wide it is.
    pub half: f32,
    /// What a spring at the start of it gives, in parts.
    pub gives: u32,
    /// The next one. If there's none, it's the lake.
    pub down: Option<usize>,
}

/// All the rivers of a basin, from the springs down.
pub(crate) fn stretches(seed: u32, id: (i32, i32)) -> Vec<Stretch> {
    with_stretches(seed, id, <[_]>::to_vec)
}

/// The same, without copying them.
pub(crate) fn with_stretches<T>(seed: u32, id: (i32, i32), look: impl FnOnce(&[Stretch]) -> T) -> T {
    let (rivers, laps) = rivers(seed, id);
    if laps == IVec2::ZERO {
        return look(&rivers.stretches);
    }
    let by = laps.as_vec2();
    let moved = |s: &Stretch| Stretch { from: s.from + by, to: s.to + by, ..*s };
    look(&rivers.stretches.iter().map(moved).collect::<Vec<_>>())
}

/// Whether a column is in a pond, or the pool of a spring.
pub(crate) fn in_pond(seed: u32, id: (i32, i32), x: i32, z: i32) -> bool {
    let (rivers, laps) = rivers(seed, id);
    let (x, z) = (x - laps.x, z - laps.y);
    let reaches = rivers.squares.get(&(x.div_euclid(SQUARE), z.div_euclid(SQUARE)));
    let p = Vec2::new(x as f32, z as f32) + 0.5;
    reaches.into_iter().flatten().any(|r| r.flow == 0 && r.at(p).0 < 1.0)
}

/// All that's in a basin, by the id of it. It's known by where that is in the middle of the world: the rest is how far
/// from there the basin is.
fn rivers(seed: u32, id: (i32, i32)) -> (Arc<Rivers>, IVec2) {
    let laps = torus::laps(id.0, id.1);
    (rivers_here(seed, (id.0 - laps.x, id.1 - laps.y)), laps)
}

fn rivers_here(seed: u32, id: (i32, i32)) -> Arc<Rivers> {
    const MOST_KEPT: usize = 400;
    type Known = HashMap<(u32, i32, i32), Arc<OnceLock<Arc<Rivers>>>>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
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
            let known = known.get_or_insert_default();
            if known.len() > MOST_KEPT {
                known.clear();
            }
            known.entry(key).or_default().clone()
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
    /// In which order it was got to from the lake.
    order: usize,
}

fn corner((x, z): Cell) -> Vec2 {
    Vec2::new((x * CELL + CELL / 2) as f32, (z * CELL + CELL / 2) as f32)
}

fn around((x, z): Cell, far: i32) -> impl Iterator<Item = Cell> {
    (-far..=far).flat_map(move |dx| (-far..=far).map(move |dz| (x + dx, z + dz)))
}

/// A cell that a river goes through.
struct Wet {
    down: Option<Cell>,
    /// How much water goes through, in parts.
    flow: u32,
    level: f32,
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
        let ponds = Self::fill(&grounds, &lakes, &order, &mut wet);
        Self::lay(seed, &grounds, &springs, &wet, &order, &ponds)
    }

    /// Let water up from the lake, over the lowest edges.
    fn find_ways(seed: u32, id: (i32, i32)) -> HashMap<Cell, Ground> {
        let start = lakes::middle(seed, id);
        let start = ((start.x as i32).div_euclid(CELL), (start.y as i32).div_euclid(CELL));
        let lake = WATER_LEVEL as f32;
        let mut grounds: HashMap<Cell, Ground> = HashMap::default();
        grounds.insert(start, Ground { height: lake, fills: lake, down: None, order: 0 });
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
                // Those in between are where it goes last.
                let height = generate::lie(seed, p.x, p.y).max(lake);
                let fills = fills.max(height);
                count += 1;
                let down = (height > lake || fills > lake).then_some(cell);
                grounds.insert(other, Ground { height, fills, down, order: 0 });
                // Where it's flat, at random, so that rivers don't go straight.
                next.push(Reverse((key(fills), hash(seed ^ 0xF1A7, other.0, other.1), other)));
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
                match others - 1 {
                    i if i * 8 < count => Tier::Large,
                    i if i * 5 < count * 2 => Tier::Medium,
                    _ => Tier::Small,
                }
            };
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
                let wet = wet.entry(cell).or_insert(Wet { down, flow: 0, level: 0.0, order: ground.order });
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
        let cell = |p: Vec2| ((p.x.floor() as i32).div_euclid(CELL), (p.y.floor() as i32).div_euclid(CELL));
        let mut lakes: Vec<_> = lakes::middles(seed, id, low, high).into_iter().map(|(p, a)| (cell(p), a)).collect();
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

    /// Find the level of water everywhere, and the cells of ponds, with the level of each.
    fn fill(
        grounds: &HashMap<Cell, Ground>,
        lakes: &[(Cell, f32)],
        order: &[Cell],
        wet: &mut HashMap<Cell, Wet>,
    ) -> Vec<Vec<Cell>> {
        let lake = WATER_LEVEL as f32;
        let meant: HashSet<Cell> = lakes.iter().map(|l| l.0).collect();
        // Hollows that rivers go through.
        let mut hollow_of: HashMap<Cell, usize> = HashMap::default();
        let mut hollows: Vec<(Vec<Cell>, f32)> = Vec::new();
        let is_lake = |cells: &[Cell]| cells.iter().any(|c| meant.contains(c));
        let in_hollow = |c: &Cell| grounds.get(c).is_some_and(|g| g.fills - g.height > 0.01);
        for &cell in order.iter().filter(|c| in_hollow(c)) {
            if hollow_of.contains_key(&cell) {
                continue;
            }
            let fills = grounds[&cell].fills;
            let (mut cells, mut next) = (Vec::new(), vec![cell]);
            while let Some(c) = next.pop() {
                if in_hollow(&c) && grounds[&c].fills == fills && !hollow_of.contains_key(&c) {
                    hollow_of.insert(c, hollows.len());
                    cells.push(c);
                    next.extend(around(c, 1));
                }
            }
            let bottom = cells.iter().map(|c| grounds[c].height).fold(f32::INFINITY, f32::min);
            let deepest = if is_lake(&cells) { DEEPEST_LAKE } else { DEEPEST_POND };
            hollows.push((cells, (fills - 0.3).min(bottom + deepest)));
        }
        loop {
            for cell in order {
                let ground = &grounds[cell];
                let level = hollow_of.get(cell).map_or(ground.fills - BELOW, |&i| hollows[i].1);
                wet.get_mut(cell).expect("it's wet").level = level.max(lake);
            }
            for cell in order {
                let level = wet[cell].level;
                if let Some(down) = wet[cell].down {
                    let down = wet.get_mut(&down).expect("rivers go all the way down");
                    down.level = down.level.min(level);
                }
            }
            // All of a pond is level, with the lowest of it.
            let mut lowered = false;
            for cell in order {
                if let Some(&i) = hollow_of.get(cell)
                    && wet[cell].level < hollows[i].1
                {
                    hollows[i].1 = wet[cell].level;
                    lowered = true;
                }
            }
            if !lowered {
                break;
            }
        }
        let mut ponds = Vec::new();
        for (i, (cells, level)) in hollows.iter().enumerate() {
            let start = order.iter().copied().filter(|c| hollow_of.get(c) == Some(&i));
            let (mut pond, mut next) = (HashSet::default(), start.collect::<Vec<_>>());
            while let Some(c) = next.pop() {
                if hollow_of.get(&c) == Some(&i) && grounds[&c].height < level - 0.4 && pond.insert(c) {
                    next.extend(around(c, 1));
                }
            }
            let sizes = if is_lake(cells) { LAKE } else { POND };
            if sizes.contains(&pond.len()) && *level >= lake + 1.0 {
                ponds.push(cells.iter().copied().filter(|c| pond.contains(c)).collect());
            }
            // The stream still goes through, along the bottom.
        }
        ponds
    }

    /// Put water where it goes.
    fn lay(
        seed: u32,
        grounds: &HashMap<Cell, Ground>,
        springs: &[(Cell, Tier)],
        wet: &HashMap<Cell, Wet>,
        order: &[Cell],
        ponds: &[Vec<Cell>],
    ) -> Self {
        let mut rivers = Self::default();
        let jittered = |c: Cell| {
            let off = |salt| (hash01(seed ^ salt, c.0, c.1) - 0.5) * 5.0;
            corner(c) + Vec2::new(off(0x71), off(0x72))
        };
        let springy: HashMap<Cell, Tier> = springs.iter().copied().collect();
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
            _ if springy.contains_key(&c) => jittered(c).floor() + 0.5,
            (Some(&up), Some(down)) => (jittered(up) + jittered(c) * 2.0 + jittered(down)) / 4.0,
            _ => jittered(c),
        };
        let half = |flow: u32| 0.4 + 0.7 * (flow as f32).sqrt();
        let mut reaches = Vec::new();
        let running = order.iter().filter(|c| wet[c].down.is_some());
        let numbers: HashMap<Cell, usize> = running.enumerate().map(|(i, c)| (*c, i)).collect();
        for &cell in order {
            let Wet { down, flow, level, .. } = wet[&cell];
            let at = place(cell);
            if let Some(tier) = springy.get(&cell) {
                reaches.push(Reach { ends: [at; 2], levels: [level; 2], half: [tier.pool(); 2], flow: 0 });
                let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
                rivers.springs.insert((x, z), Spring { x, y: level.floor() as i32, z, tier: *tier });
            }
            let Some(down) = down else {
                rivers.mouths.push(((at.x as i32, at.y as i32), flow));
                continue;
            };
            // As wide as below where others come in.
            let half = [half(flow), half(flow)];
            rivers.stretches.push(Stretch {
                from: at,
                to: place(down),
                level: level.floor() as i32,
                half: half[0],
                gives: springy.get(&cell).map_or(0, |t| t.gives()),
                down: numbers.get(&down).copied(),
            });
            reaches.push(Reach { ends: [at, place(down)], levels: [level, wet[&down].level], half, flow });
        }
        for pond in ponds {
            let wet_cell = pond.iter().find(|c| wet.contains_key(c)).expect("a river goes through it");
            let level = wet[wet_cell].level;
            let deepest = pond.iter().min_by(|a, b| grounds[a].height.total_cmp(&grounds[b].height));
            let deepest = corner(*deepest.expect("it has cells"));
            rivers.ponds.push((deepest.x as i32, deepest.y as i32));
            let pond: HashSet<Cell> = pond.iter().copied().collect();
            for &cell in &pond {
                let at = corner(cell);
                // Also in between.
                for to in [(1, 0), (0, 1), (1, 1), (1, -1), (0, 0)].map(|(x, z)| (cell.0 + x, cell.1 + z)) {
                    if pond.contains(&to) {
                        reaches.push(Reach { ends: [at, corner(to)], levels: [level; 2], half: [4.6; 2], flow: 0 });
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
                ((x, z), self::wet(&rivers, reaches, seed, (x, z), 0.0, false).height as i32)
            })
            .collect();
        for (at, level) in levels {
            rivers.springs.get_mut(&at).expect("it's there").y = level;
        }
        rivers
    }
}

/// How far a column that isn't in water may be above and below that, so far out of it.
fn slopes(away: f32) -> (f32, f32) {
    let steeper = (away / 9.0).powi(3);
    (0.9 + 0.45 * (away - 1.0).max(0.0) + steeper, -(0.8 * (away - 2.5).max(0.0) + steeper))
}

/// Make a bed and banks of land that's this high.
///
/// `is_lake` is whether a column is in the lake.
pub(crate) fn shape(
    seed: u32,
    x: i32,
    z: i32,
    height: f32,
    basin: Basin,
    is_lake: impl Fn(i32, i32) -> bool,
) -> Shaped {
    let (rivers, laps) = rivers(seed, basin.id);
    let (x, z) = (x - laps.x, z - laps.y);
    let is_lake = |x: i32, z: i32| is_lake(x + laps.x, z + laps.y);
    let lake = is_lake(x, z);
    let dry = Shaped { height, level: None, away: f32::INFINITY, spring: None };
    let Some(reaches) = rivers.squares.get(&(x.div_euclid(SQUARE), z.div_euclid(SQUARE))) else { return dry };
    let here = wet(&rivers, reaches, seed, (x, z), height, lake);
    if here.spring.is_some() || here.away > 2.5 {
        return here;
    }
    const SIDES: [Cell; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    if here.away < 0.0 {
        // Where it's a step down, there's a sill, which keeps the water above it in.
        let Some(level) = here.level else { return here };
        let is_lower = |(dx, dz): Cell| {
            let (x, z) = (x + dx, z + dz);
            let there = wet(&rivers, reaches, seed, (x, z), height, false);
            (there.away < 0.0 && there.level.is_some_and(|l| l < level))
                || (level > WATER_LEVEL && level < WATER_LEVEL + 5 && is_lake(x, z))
        };
        let sill = SIDES.into_iter().any(is_lower);
        return Shaped { height: if sill { here.height.max(level as f32 - 0.9) } else { here.height }, ..here };
    }
    // Water never stands higher than a bank.
    let beside = SIDES.into_iter().filter_map(|(dx, dz)| {
        let there = wet(&rivers, reaches, seed, (x + dx, z + dz), height, lake);
        there.level.filter(|_| there.away < 0.0)
    });
    let level = beside.max();
    Shaped { height: here.height.max(level.filter(|_| !lake).map_or(0.0, |l| l as f32 + 0.1)), ..here }
}

fn wet(rivers: &Rivers, reaches: &[Reach], seed: u32, (x, z): Cell, height: f32, lake: bool) -> Shaped {
    let p = Vec2::new(x as f32, z as f32) + 0.5;
    let ragged = noise_over(seed ^ 0x4A6, p.x, p.y, 6.0);
    let spring = rivers.springs.get(&(x, z));
    let mut highest = f32::INFINITY;
    // How far the nearest water is, and its level. Where it's in several, the lowest.
    let mut near = (f32::INFINITY, 0.0);
    let mut wide: f32 = 0.0;
    for reach in reaches {
        let (mut away, level) = reach.at(p);
        let half = reach.half[0];
        if half > 1.5 {
            away += ragged * (half * 0.35).min(1.6);
        }
        if away > REACH {
            continue;
        }
        highest = highest.min(level + slopes(away.max(0.0)).0);
        let better = if away < 0.0 && near.0 < 0.0 { level < near.1 } else { away < near.0 };
        if away < 0.0 {
            wide = wide.max(half);
        }
        if better {
            near = (away, level);
        }
    }
    let (away, level) = near;
    if away == f32::INFINITY {
        return Shaped { height, level: None, away, spring: None };
    }
    if let Some(spring) = spring {
        return Shaped { height: level, level: Some(level as i32), away, spring: Some(spring.tier) };
    }
    if away < 0.0 {
        if lake {
            // It's the lake's by now.
            return Shaped { height, level: None, away: f32::INFINITY, spring: None };
        }
        let deep = (1.2 - away * 0.6).min(1.2 + wide * 0.4).min(4.2);
        // Hollows can be deeper.
        let height = (level - deep).min(height.max(level - 9.0));
        return Shaped { height, level: Some(level as i32), away, spring: None };
    }
    let mut lowest = if lake { 0.0 } else { level + 0.1 + slopes(away).1 };
    // Pools of bogs stay out of it.
    if !lake && away < 8.0 {
        lowest = lowest.max(WATER_LEVEL as f32 + 0.1);
    }
    let height = height.min(highest).max(lowest);
    let level = Some(level as i32).filter(|&l| away < 5.0 && height >= l as f32);
    Shaped { height, level, away, spring: None }
}

/// The springs within so many blocks of a column. Not those of other basins: none is close to the edge of its own.
pub(crate) fn springs_near(seed: u32, x: i32, z: i32, far: i32) -> Vec<Spring> {
    let (rivers, laps) = rivers(seed, basin(seed, x as f32, z as f32).id);
    let near = |s: &Spring| (s.x - x).abs().max((s.z - z).abs()) <= far;
    rivers.springs.values().map(|s| s.moved(laps)).filter(near).collect()
}

/// Part of a river.
pub(crate) struct Run {
    pub from: Vec2,
    pub to: Vec2,
    /// In parts.
    pub flow: u32,
}

/// The rivers within so many blocks of a column, and some that are farther.
pub(crate) fn runs_near(seed: u32, x: i32, z: i32, far: i32) -> Vec<Run> {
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
                runs.push(Run { from, to, flow: reach.flow });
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
