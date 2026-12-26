//! Where all water in the world goes. That's worked out first, for the whole world at once, and the land is shaped around it.
//!
//! First come the ocean and the lakes. Then rivers are found on a net of nodes, about `APART` blocks from each other: the
//! ways down are the shortest from any lake or the ocean up, where it's longer over mountains, and at random. In a few
//! places, valleys that are much easier to get along join on the way to a huge lake, so that a big river comes to be
//! there. Then it's known how much water comes by each node, and that decides how high it is: rivers fall at least as much as
//! they need to flow, and otherwise go as high as the land would like to be.
//!
//! It takes a fraction of a second, and only has one row of numbers for each node. What the rivers are like from block to
//! block is worked out from that where it's needed: see `rivers`.
//!
//! All of it is in coordinates that land is bent from, so that rivers wind and shores are uneven: see `bend`. As that never
//! folds, what doesn't cross here doesn't cross there.

use crate::craters::{self, Crater};
use crate::generate;
use crate::geothermal;
use crate::lakes::{self, Lake, SWINGS, scattered};
use crate::mountains;
use crate::noise::{self, fractal_over, hash, hash01, noise_over, smoothstep};
use crate::rivers::{Tier, least_fall};
use crate::torus::AROUND;
use crate::variety::{self, Form};
use glam::Vec2;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

/// How far nodes are from each other, in blocks, and how many there are around the world.
pub(crate) const APART: i32 = 128;
const COUNT: i32 = AROUND / APART;
// Every other row is half a node farther along.
const _: () = assert!(AROUND % APART == 0 && COUNT % 2 == 0);
/// How far they are at most from where they'd be if they were even. With more, the lines between them could cross.
const JITTER: f32 = 33.0;
/// How far around a place nodes decide how high it is, in blocks.
const SMOOTH: f32 = 205.0;
/// How far land is bent, in blocks, and how long the bends are.
pub(crate) const BENDS: f32 = 58.0;
const BEND: f32 = 420.0;
/// Width of the squares that lakes are looked up by, in blocks.
const SQUARE: i32 = 128;
/// How much land there's at least between big lakes, and by smaller ones, in blocks.
const BIG_APART: f32 = 120.0;
const SMALL_APART: f32 = 60.0;
/// Rivers that aren't a smaller lake's keep this far from it, in blocks. Those that come this close to a big one end in it, as
/// they wind, and would lose their water to it on their way by.
const CLEAR: f32 = 18.0;
/// How far out of a lake land is shaped by it, in blocks.
pub(crate) const SHORES: f32 = 90.0;

/// How many huge lakes there are in the world, and how far apart they are at least, in blocks.
const HUGE: std::ops::RangeInclusive<u32> = 3..=5;
const HUGE_APART: f32 = 7000.0;
/// How wet the land is around them, at least.
const HUGE_WET: f32 = 0.35;
/// How far they are from where players start, at least.
const FROM_START: f32 = 1500.0;
/// How much dry land there is around that, in blocks.
const START: f32 = 45.0;
/// How long the big river to one is, from its shore to where the last of those that it's made of joins, and how long those are.
const TRUNK: f32 = 1700.0;
const ARM: f32 = 2600.0;
/// How far from those there are no other big lakes, in blocks, or they'd take the water.
const KEEPS_OFF: f32 = 700.0;
/// How much easier it is to get along them.
const EASIER: f32 = 0.06;
/// How much farther all other water would have to go to get to a huge lake than to another.
const HUGE_SHORE: f32 = 1500.0;

/// How far over the lakes springs are at least, in blocks.
const HILLS: f32 = 6.0;
/// The most that a small river rises for each block, where land is as steep as usual.
const STEEP: f32 = 0.11;

type Id = u32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Down {
    /// It can't get anywhere, or it's in the ocean or a big lake.
    Nowhere,
    Node(Id),
    /// To a big lake, this far from the node.
    Lake(Vec2),
}

#[derive(Clone, Copy)]
pub(crate) struct Node {
    pub at: Vec2,
    /// How high the land is over the lakes here, and how high the river is, in blocks. In the ocean, that's less than 0.
    pub land: f32,
    pub level: f32,
    pub down: Down,
    /// How much water goes through, in parts.
    pub flow: u32,
    pub spring: Option<Tier>,
    /// Where the most water comes from.
    pub main: Option<Id>,
    /// Which smaller lake it's in.
    pub lake: Option<u16>,
    pub is_sea: bool,
}

pub(crate) struct Placed {
    pub lake: Lake,
    /// How high it is over the big ones, in blocks.
    pub level: f32,
}

pub(crate) struct Plan {
    seed: u32,
    pub nodes: Vec<Node>,
    pub lakes: Vec<Placed>,
    /// Which of those reach into each square or shape land there.
    squares: Vec<Vec<u16>>,
    pub craters: Vec<Crater>,
}

/// The short way around the world.
pub(crate) fn short(off: Vec2) -> Vec2 {
    let laps = |v: f32| noise::floor(v / AROUND as f32 + 0.5) as f32;
    off - Vec2::new(laps(off.x), laps(off.y)) * AROUND as f32
}

fn bent(seed: u32, p: Vec2) -> Vec2 {
    let by = |salt| fractal_over(seed ^ salt, p.x, p.y, BEND, 3) * BENDS;
    Vec2::new(by(0x2B), by(0x2C))
}

/// Where in the plan a place is.
pub(crate) fn bend(seed: u32, p: Vec2) -> Vec2 {
    p + bent(seed, p)
}

/// The place that something in the plan is at, given how far places near it are bent, if that's known.
pub(crate) fn unbend(seed: u32, q: Vec2, near: Option<Vec2>) -> Vec2 {
    let mut p = near.map_or(q, |by| q - by);
    for _ in 0..if near.is_some() { 4 } else { 9 } {
        p = q - bent(seed, p);
    }
    p
}

/// The plan of a world. Working it out takes a moment, the first time.
pub(crate) fn plan(seed: u32) -> Rc<Arc<Plan>> {
    /// Of how many worlds it's kept.
    const WORLDS: usize = 6;
    type Known = Vec<(u32, Arc<OnceLock<Arc<Plan>>>)>;
    static KNOWN: Mutex<Known> = Mutex::new(Vec::new());
    thread_local! {
        static LAST: RefCell<Option<Rc<Arc<Plan>>>> = const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if let Some(plan) = last.as_ref().filter(|p| p.seed == seed) {
            return plan.clone();
        }
        let slot = {
            let mut known = KNOWN.lock().unwrap();
            let slot = known.iter().find(|k| k.0 == seed).map(|k| k.1.clone()).unwrap_or_else(|| {
                if known.len() >= WORLDS {
                    known.remove(0);
                }
                known.push((seed, Arc::default()));
                known[known.len() - 1].1.clone()
            });
            slot
        };
        let plan = Rc::new(slot.get_or_init(|| Arc::new(Plan::new(seed))).clone());
        *last = Some(plan.clone());
        plan
    })
}

fn id((column, row): (i32, i32)) -> Id {
    (row.rem_euclid(COUNT) * COUNT + column.rem_euclid(COUNT)) as Id
}

/// Where a node would be if they were even.
fn even(column: i32, row: i32) -> Vec2 {
    let along = column as f32 + if row.rem_euclid(2) == 1 { 1.0 } else { 0.5 };
    Vec2::new(along, row as f32 + 0.5) * APART as f32 - AROUND as f32 / 2.0
}

fn beside(node: Id) -> [Id; 6] {
    let (column, row) = (node as i32 % COUNT, node as i32 / COUNT);
    let odd = row % 2;
    [(1, 0), (-1, 0), (odd, 1), (odd - 1, 1), (odd, -1), (odd - 1, -1)].map(|(x, z)| id((column + x, row + z)))
}

/// The nodes that may be within `SMOOTH` of a place.
fn around(q: Vec2) -> impl Iterator<Item = Id> {
    let at = (q + AROUND as f32 / 2.0) / APART as f32;
    let row = at.y.floor() as i32;
    (row - 2..=row + 2).flat_map(move |row| {
        let column = (at.x - if row.rem_euclid(2) == 1 { 0.5 } else { 0.0 }).floor() as i32;
        (column - 2..=column + 2).map(move |column| id((column, row)))
    })
}

/// How the land would like to be somewhere.
#[derive(Clone, Copy)]
struct Wish {
    /// How high over the lakes, less than 0 in the ocean, and how much higher mountains are than that.
    land: f32,
    plain: f32,
    /// How much of a mountain range it's in, 0 to 1.
    range: f32,
    /// How much steeper than usual land is, how steep small rivers may be, and how deep they cut, in blocks.
    steepness: f32,
    steep: f32,
    cut: f32,
}

fn wish(seed: u32, p: Vec2) -> Wish {
    let form = Form::at(seed, p.x, p.y);
    let range = generate::range(seed, p.x, p.y, &form);
    let lowland = smoothstep(-0.3, 0.42, fractal_over(seed ^ 0xE1, p.x, p.y, 2300.0, 3));
    // Here and there, there's a high plain.
    let highland = 26.0 * smoothstep(0.24, 0.4, noise_over(seed ^ 0xE2, p.x, p.y, 3600.0));
    let rise = 2.5 + 33.0 * lowland.powf(1.3) + highland * (1.0 - range) + 10.0 * range;
    let sunk = generate::sunk(seed, p.x, p.y);
    let plain = match range * generate::at_sea(&form, sunk) {
        0.0 => 0.0,
        range => mountains::plain(seed, p.x, p.y, range, &form),
    };
    let land = rise - sunk;
    // Not under mountains, which are high enough.
    let cut = variety::cut(variety::river_deepness(seed, p.x, p.y), land) * (1.0 - range);
    Wish { land, plain, range, steepness: form.steep, steep: STEEP * form.steep + 0.003 * plain, cut }
}

/// Do something for each number up to `count`, in several threads, and return what came of it, in order. Whoever waits for
/// this can't do anything else yet, so unlike in `overview::share`, they don't give way to others.
fn all<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    const MOST_THREADS: usize = 6;
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(MOST_THREADS);
    let each = count.div_ceil(threads).max(1);
    let part = |i: usize| (i * each..((i + 1) * each).min(count)).map(&work).collect::<Vec<_>>();
    std::thread::scope(|scope| {
        let part = &part;
        let threads: Vec<_> = (0..threads).map(|i| scope.spawn(move || part(i))).collect();
        threads.into_iter().flat_map(|t| t.join().expect("planning doesn't panic")).collect()
    })
}

/// Valleys that are easy to get along: from point to point.
type Guides = Vec<[Vec2; 2]>;

/// How far a place is from the nearest of them.
fn off_guides(guides: &Guides, q: Vec2) -> f32 {
    let off = |[a, b]: &[Vec2; 2]| {
        let (to, way) = (short(q - a), *b - *a);
        to.distance(way * (to.dot(way) / way.length_squared()).clamp(0.0, 1.0))
    };
    guides.iter().map(off).fold(f32::INFINITY, f32::min)
}

/// The first place that's well in a lake, on the way to its middle from somewhere.
fn into(lake: &Lake, from: Vec2) -> Vec2 {
    let to = short(lake.middle - from);
    let steps = (to.length() / 4.0) as i32;
    let spots = (0..=steps).map(|i| from + to * i as f32 / steps.max(1) as f32);
    spots.into_iter().find(|&q| lake.away(short(q - lake.middle)) < -4.0).unwrap_or(from + to)
}

/// What's in the way from one node to another.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Free,
    Blocked,
    /// A big lake, so far from the first.
    Lake(Vec2, u16),
}

/// What the ways down are found with.
struct Finder<'a> {
    plan: &'a mut Plan,
    /// How hard it is to get to each node.
    hard: Vec<f32>,
    /// Those that no river comes to.
    blocked: Vec<bool>,
    /// Those from which a way may lead through such a place.
    by_dry: Vec<bool>,
}

impl Plan {
    fn new(seed: u32) -> Self {
        let found = all((COUNT * COUNT) as usize, |i| {
            let (row, column) = (i as i32 / COUNT, i as i32 % COUNT);
            let way = Vec2::from_angle(hash01(seed ^ 0xF1A7, column, row) * TAU);
            let at = short(even(column, row) + way * JITTER * hash01(seed ^ 0xF1A8, column, row).sqrt());
            let wish = wish(seed, at);
            // Where no river can get to, it stays about like that: see `lower_dry`.
            let land = wish.land + wish.cut;
            // Not if mountains may stick out of it.
            let is_sea = land + wish.plain + 3.0 < 0.0;
            let (level, down) = (0.0, Down::Nowhere);
            (Node { at, land, level, down, flow: 0, spring: None, main: None, lake: None, is_sea }, wish)
        });
        let (nodes, wishes): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        let squares = vec![Vec::new(); ((AROUND / SQUARE).pow(2)) as usize];
        let mut plan = Self { seed, nodes, lakes: Vec::new(), squares, craters: Vec::new() };
        let guides = plan.place_huge();
        plan.place_lakes(&guides);
        let hard = |i: usize| {
            let (node, wish) = (&plan.nodes[i], &wishes[i]);
            let rough = 1.0 + 2.2 * hash01(seed ^ 0xF1A9, node.at.x as i32, node.at.y as i32) + wish.plain / 14.0;
            rough * if off_guides(&guides, node.at) < APART as f32 * 0.65 { EASIER } else { 1.0 }
        };
        let hard = all(plan.nodes.len(), hard);
        let by = |far: f32| {
            let dry = plan.dry(far);
            plan.nodes.iter().map(|n| dry(n.at)).collect::<Vec<_>>()
        };
        // As far as the next node at most, and then some.
        let (blocked, by_dry) = (by(0.0), by(2.0 * APART as f32));
        let order = Finder { plan: &mut plan, hard, blocked, by_dry }.find();
        plan.fill(&order, &wishes);
        plan
    }

    /// Whether a place is this close to where no river may go: around where players start, and through craters.
    fn dry(&self, far: f32) -> impl Fn(Vec2) -> bool + use<'_> {
        let start = bend(self.seed, Vec2::ZERO);
        move |q| short(q - start).length() < START + far || craters::is_by(&self.craters, q, 12.0 + far)
    }

    /// The land that nodes would like is close enough for where big things go.
    fn wished(&self, q: Vec2) -> f32 {
        self.nodes[self.nearest(q) as usize].land
    }

    fn nearest(&self, q: Vec2) -> Id {
        let off = |id: &Id| short(self.nodes[*id as usize].at - q).length_squared();
        around(q).min_by(|a, b| off(a).total_cmp(&off(b))).expect("there are some around")
    }

    /// Place huge lakes, and find the valleys of the big rivers to them.
    fn place_huge(&mut self) -> Guides {
        let seed = self.seed;
        let mut guides = Guides::new();
        let count = HUGE.start() + hash(seed ^ 0x4B1, 0, 0) % (HUGE.end() - HUGE.start() + 1);
        for i in 0..400 {
            let random = |salt: i32| hash01(seed ^ 0x4B2, i, salt);
            if self.lakes.len() == count as usize {
                break;
            }
            let middle = ((Vec2::new(random(0), random(1)) - 0.5) * AROUND as f32).floor();
            if variety::wetness(seed, middle.x, middle.y) < HUGE_WET {
                continue;
            }
            let is_land = |q: Vec2| self.wished(short(q)) > 0.0;
            let ring = |far: f32| (0..12).map(move |i| Vec2::from_angle(i as f32 / 12.0 * TAU) * far);
            let is_near = |p: &Placed| short(p.lake.middle - middle).length() < HUGE_APART;
            if self.lakes.iter().any(is_near) || !ring(1300.0).all(|by| is_land(middle + by)) {
                continue;
            }
            let lake = Lake::huge(seed, middle, random(2), hash(seed ^ 0x4B3, i, 0));
            if middle.length() < FROM_START + lake.reach() {
                continue;
            }
            // Where most of its water comes from.
            let ways = (0..8).map(|way| TAU * (random(3) + way as f32 / 8.0));
            let valley = ways
                .map(|way| Self::valley(seed, &lake, way, i))
                .find(|valley: &Guides| valley.iter().flatten().all(|&p| is_land(p) && short(p).length() > 200.0));
            let Some(valley) = valley else { continue };
            guides.extend(valley);
            self.lakes.push(Placed { lake, level: 0.0 });
        }
        guides
    }

    /// The valleys of the river that comes to a huge lake from some way, and of those that join on its way there.
    fn valley(seed: u32, lake: &Lake, way: f32, salt: i32) -> Guides {
        const STEP: f32 = 130.0;
        let mut all = Guides::new();
        let mut count = 0;
        let mut random = || {
            count += 1;
            hash01(seed ^ 0x4B4, salt, count)
        };
        let shore = (0..).map(|i| i as f32 * 20.0).find(|&far| lake.away(Vec2::from_angle(way) * far) > 0.0);
        let mut at = lake.middle + Vec2::from_angle(way) * (shore.unwrap_or(0.0) - 60.0);
        let mut go = |mut at: Vec2, way: f32, far: f32, random: &mut dyn FnMut() -> f32| {
            let (mut heading, mut spots) = (way, vec![at]);
            for _ in 0..(far / STEP) as i32 {
                // It winds, but keeps going that way.
                heading += (random() - 0.5) * 1.1 + (way - heading) * 0.35;
                let to = at + Vec2::from_angle(heading) * STEP;
                all.push([at, to]);
                spots.push(to);
                at = to;
            }
            spots
        };
        // From where the last two meet down, others come in from either side.
        let trunk = go(at, way, TRUNK, &mut random);
        at = trunk[trunk.len() - 1];
        let side = if random() < 0.5 { 1.0 } else { -1.0 };
        let long = |random: f32| ARM * (0.7 + 0.5 * random);
        for turn in [0.45 + 0.3 * random(), -0.45 - 0.3 * random()] {
            let far = long(random());
            go(at, way + side * turn, far, &mut random);
        }
        for (i, from) in [trunk.len() / 3, trunk.len() * 2 / 3].into_iter().enumerate() {
            let turn = side * if i == 0 { 1.05 } else { -0.95 };
            let far = long(random()) * 0.8;
            go(trunk[from], way + turn, far, &mut random);
        }
        all
    }

    /// Place all other lakes that there's room for, and choose where craters are.
    fn place_lakes(&mut self, guides: &Guides) {
        /// Width of the squares that those placed so far are looked up by, in blocks.
        const WIDE: i32 = 1000;
        let seed = self.seed;
        let squares = -AROUND / 2 / lakes::SQUARE..AROUND / 2 / lakes::SQUARE;
        let all = squares.clone().flat_map(|x| squares.clone().map(move |z| (x, z)));
        let all: Vec<_> = all.collect();
        let mut lakes = self::all(all.len(), |i| scattered(seed, all[i].0, all[i].1)).concat();
        // The big ones first, but not the biggest of those, so as not to leave out mostly small ones.
        lakes.sort_unstable_by_key(|l| Reverse((l.is_big(), l.salt)));
        let square = |p: Vec2| ((p + AROUND as f32 / 2.0) / WIDE as f32).floor().as_ivec2();
        let count = AROUND / WIDE;
        let index = |x: i32, z: i32| (z.rem_euclid(count) * count + x.rem_euclid(count)) as usize;
        let mut near: Vec<Vec<u16>> = vec![Vec::new(); (count * count) as usize];
        let huge = self.lakes.len() as u16;
        let mut are_big = true;
        let start = bend(seed, Vec2::ZERO);
        for lake in lakes {
            if are_big && !lake.is_big() {
                are_big = false;
                let lie = |q: Vec2| {
                    let (p, wish) = (unbend(seed, q, None), wish(seed, q));
                    let land = wish.land + wish.cut;
                    let form = Form::at(seed, p.x, p.y);
                    let is_level = generate::range(seed, p.x, p.y, &form) < 0.05;
                    is_level.then(|| land + generate::hills(seed, p.x, p.y, land, &form))
                };
                self.craters = craters::sites(seed, lie, |q| {
                    let away = |p: &Placed| p.lake.smooth(short(q - p.lake.middle));
                    self.lakes.iter().map(away).fold(f32::INFINITY, f32::min).min(off_guides(guides, q))
                });
            }
            // It's quite likely that there's none where the big rivers are, so that's looked at last.
            let (middle, wished) = (lake.middle, self.wished(lake.middle));
            if wished < if lake.is_big() { 1.0 } else { 3.0 } {
                continue;
            }
            let apart = if lake.is_big() { BIG_APART } else { SMALL_APART };
            let has_room = |other: &u16| {
                let other = &self.lakes[usize::from(*other)].lake;
                let off = short(other.middle - middle);
                let apart = apart + 0.3 * (lake.half.min(SWINGS) + other.half.min(SWINGS));
                off.length() > lake.extent + other.extent + apart || lake.apart(other, off) > apart
            };
            let at = square(middle);
            let far = ((lake.extent + 1000.0) / WIDE as f32).ceil() as i32;
            let mut others = (-far..=far).flat_map(|x| (-far..=far).map(move |z| (x, z)));
            if !(0..huge).all(|i| has_room(&i))
                || !others.all(|(x, z)| near[index(at.x + x, at.y + z)].iter().all(has_room))
                || off_guides(guides, middle) < lake.reach() + if lake.is_big() { KEEPS_OFF } else { 90.0 }
                || lake.away(short(start - middle)) < START
                || self.craters.iter().any(|c| c.away(middle) < lake.reach() + 40.0)
            {
                continue;
            }
            let i = self.lakes.len() as u16;
            if !lake.is_big() && !self.moves_to(middle, i) {
                continue;
            }
            near[index(at.x, at.y)].push(i);
            self.lakes.push(Placed { lake, level: 0.0 });
        }
        self.index_lakes();
    }

    /// Move the nearest node to the middle of a smaller lake, if it's not in another yet and nor are those beside it.
    fn moves_to(&mut self, middle: Vec2, lake: u16) -> bool {
        let nearest = self.nearest(middle);
        if beside(nearest).iter().chain([&nearest]).any(|&n| self.nodes[n as usize].lake.is_some()) {
            return false;
        }
        let node = &mut self.nodes[nearest as usize];
        (node.at, node.lake) = (middle, Some(lake));
        true
    }

    fn index_lakes(&mut self) {
        self.squares.iter_mut().for_each(Vec::clear);
        for (i, Placed { lake, .. }) in self.lakes.iter().enumerate() {
            let far = lake.reach() + SHORES;
            let [low, high] = [lake.middle - far, lake.middle + far].map(|p| (p / SQUARE as f32).floor().as_ivec2());
            for (x, z) in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| (x, z))) {
                // Huge ones aren't in every square around them.
                let to = (Vec2::new(x as f32, z as f32) + 0.5) * SQUARE as f32 - lake.middle;
                if lake.smooth(to) < lake.half.min(SWINGS) * 0.5 + SHORES + SQUARE as f32 * 0.75 {
                    self.squares[Self::square(x, z)].push(i as u16);
                }
            }
        }
    }

    fn square(x: i32, z: i32) -> usize {
        let count = AROUND / SQUARE;
        (z.rem_euclid(count) * count + x.rem_euclid(count)) as usize
    }

    /// The lakes that are close to a place, and how far their shores are, less than 0 in them.
    pub fn lakes_by(&self, q: Vec2) -> impl Iterator<Item = (u16, &Placed, f32)> {
        let square = (q / SQUARE as f32).floor().as_ivec2();
        self.squares[Self::square(square.x, square.y)].iter().map(move |&i| {
            let placed = &self.lakes[usize::from(i)];
            (i, placed, placed.lake.away(short(q - placed.lake.middle)))
        })
    }

    /// How high the land is over the lakes, before hills, mountains and the valleys of rivers. It's less than 0 in the ocean.
    pub fn land(&self, q: Vec2) -> f32 {
        let (mut sum, mut total) = (0.0, 0.0);
        for id in around(q) {
            let node = &self.nodes[id as usize];
            let near = 1.0 - short(node.at - q).length_squared() / (SMOOTH * SMOOTH);
            if near > 0.0 {
                sum += near * near * node.land;
                total += near * near;
            }
        }
        sum / total.max(f32::MIN_POSITIVE)
    }

    /// The nodes whose rivers may come within so many blocks of a place.
    pub fn near(&self, q: Vec2, far: f32) -> impl Iterator<Item = Id> + use<> {
        // A river goes on to the next node, and may swing out on the way.
        let far = ((far + 2.0 * APART as f32) / APART as f32).ceil() as i32;
        let at = ((q + AROUND as f32 / 2.0) / APART as f32).floor().as_ivec2();
        let all = move |v: i32| (v - far..=v + far).take(COUNT as usize);
        all(at.y).flat_map(move |row| all(at.x).map(move |column| id((column, row))))
    }

    /// Where the river from a node goes to, from there.
    pub fn way(&self, id: Id) -> Option<Vec2> {
        let node = &self.nodes[id as usize];
        match node.down {
            Down::Nowhere => None,
            Down::Node(down) => Some(short(self.nodes[down as usize].at - node.at)),
            Down::Lake(to) => Some(to),
        }
    }

    /// Decide where springs are, and how high it all is, given the nodes from the lakes up.
    fn fill(&mut self, order: &[Id], wishes: &[Wish]) {
        let seed = self.seed;
        // First as if it rained the same everywhere.
        let mut rain = vec![1.6; self.nodes.len()];
        for &id in order.iter().rev() {
            if let Down::Node(down) = self.nodes[id as usize].down {
                rain[down as usize] += rain[id as usize];
            }
        }
        self.raise(order, wishes, |id| rain[id as usize]);

        let mut has_water = vec![false; self.nodes.len()];
        let spring = |plan: &mut Self, has_water: &mut Vec<bool>, id: Id, tier: Tier| {
            let node = &mut plan.nodes[id as usize];
            let at = unbend(seed, node.at, None).as_ivec2();
            let random = hash01(seed ^ 0x407, id as i32, 0);
            node.spring = Some(tier.heated(geothermal::chance(seed, at.x, at.y), random));
            let mut next = Some(id);
            while let Some(id) = next {
                if std::mem::replace(&mut has_water[id as usize], true) {
                    // It'd be in the middle of a river now.
                    plan.nodes[id as usize].spring = None;
                    break;
                }
                next = if let Down::Node(down) = plan.nodes[id as usize].down { Some(down) } else { None };
            }
        };
        let is_good = |plan: &Self, id: Id| {
            let node = &plan.nodes[id as usize];
            node.level >= HILLS && node.lake.is_none() && node.down != Down::Nowhere
        };
        let springs = |plan: &Self, id: Id| {
            let Vec2 { x, y: z } = plan.nodes[id as usize].at;
            variety::springs(variety::wetness(seed, x, z))
        };
        for &id in order.iter().rev() {
            let random = |salt: u32| hash01(seed ^ salt, id as i32, 0);
            if !has_water[id as usize] && random(0x5B21) < springs(self, id) && is_good(self, id) {
                let tier = match random(0x5B22) {
                    r if r < 0.125 => Tier::Large,
                    r if r < 0.4 => Tier::Medium,
                    _ => Tier::Small,
                };
                spring(self, &mut has_water, id, tier);
            }
        }
        // Lakes that no water comes to yet get a spring farther up, if there's a place for one. Otherwise, there's none.
        let mut ups = vec![Vec::new(); self.nodes.len()];
        for &id in order {
            if let Down::Node(down) = self.nodes[id as usize].down {
                ups[down as usize].push(id);
            }
        }
        // Those that no way down gets to have no nodes by now.
        let mut is_fed: Vec<_> = self.lakes.iter().map(|l| l.lake.is_big()).collect();
        self.nodes.iter().filter_map(|n| n.lake).for_each(|lake| is_fed[usize::from(lake)] = true);
        for &id in order {
            let node = self.nodes[id as usize];
            let Some(lake) = node.lake.filter(|_| !has_water[id as usize]) else { continue };
            let is_outlet = !matches!(node.down, Down::Node(d) if self.nodes[d as usize].lake == node.lake);
            if !is_outlet {
                continue;
            }
            let (mut next, mut found) = (vec![id], None);
            while let Some(up) = next.pop().filter(|_| found.is_none()) {
                found = Some(up).filter(|&up| is_good(self, up));
                next.extend(&ups[up as usize]);
            }
            if let Some(found) = found {
                let is_large = self.lakes[usize::from(lake)].lake.area > lakes::BIG / 3.0;
                spring(self, &mut has_water, found, if is_large { Tier::Medium } else { Tier::Small });
            } else {
                is_fed[usize::from(lake)] = false;
            }
        }
        self.leave_out(&is_fed);

        for &id in order.iter().rev() {
            let node = &mut self.nodes[id as usize];
            node.flow += node.spring.map_or(0, Tier::gives);
            let (down, flow) = (node.down, node.flow);
            if let Down::Node(down) = down.clone()
                && flow > 0
            {
                let most = self.nodes[down as usize].main.map_or(0, |main| self.nodes[main as usize].flow);
                let down = &mut self.nodes[down as usize];
                down.flow += flow;
                if flow > most {
                    down.main = Some(id);
                }
            }
        }
        let flows: Vec<_> = self.nodes.iter().map(|n| n.flow as f32).collect();
        self.raise(order, wishes, |id| flows[id as usize]);
        self.lower_dry(order);
    }

    /// Where no river can get to, as in craters, land would stay as high as it would like to be. Have it no higher than what's
    /// around it, which can only be so high over the water that it's by.
    fn lower_dry(&mut self, order: &[Id]) {
        let mut is_known = vec![false; self.nodes.len()];
        order.iter().for_each(|&id| is_known[id as usize] = !self.nodes[id as usize].is_sea);
        let is_left = |id: &Id| !is_known[*id as usize] && !self.nodes[*id as usize].is_sea;
        let mut left: Vec<Id> = (0..self.nodes.len() as Id).filter(is_left).collect();
        // From the edges in.
        loop {
            let around = |&id: &Id| {
                let known = beside(id).into_iter().filter(|&n| is_known[n as usize]);
                let (sum, count) =
                    known.fold((0.0, 0.0), |(sum, count), n| (sum + self.nodes[n as usize].land, count + 1.0));
                (count > 0.0).then_some((id, sum / count))
            };
            let found: Vec<_> = left.iter().filter_map(around).collect();
            if found.is_empty() {
                break;
            }
            for (id, land) in found {
                let node = &mut self.nodes[id as usize];
                node.land = node.land.min(land);
                is_known[id as usize] = true;
            }
            left.retain(|&id| !is_known[id as usize]);
        }
    }

    /// Forget lakes that aren't fed.
    fn leave_out(&mut self, is_fed: &[bool]) {
        let mut count = 0;
        let now: Vec<_> = is_fed.iter().map(|&is| is.then(|| (count, count += 1).0)).collect();
        let mut fed = is_fed.iter();
        self.lakes.retain(|_| *fed.next().expect("it's for each"));
        self.nodes.iter_mut().for_each(|n| n.lake = n.lake.and_then(|lake| now[usize::from(lake)]));
        self.index_lakes();
    }

    /// Decide how high each node is, from the lakes up, given how much water comes by.
    fn raise(&mut self, order: &[Id], wishes: &[Wish], flow: impl Fn(Id) -> f32) {
        let seed = self.seed;
        for &id in order {
            let node = self.nodes[id as usize];
            let below = match node.down {
                Down::Node(down) => self.nodes[down as usize].level.max(0.0),
                _ => 0.0,
            };
            let is_same =
                matches!(node.down, Down::Node(d) if node.lake.is_some() && self.nodes[d as usize].lake == node.lake);
            let far = self.way(id).map_or(0.0, Vec2::length);
            let wish = wishes[id as usize];
            let level = if is_same || node.is_sea {
                below
            } else {
                let flow = flow(id);
                let least = least_fall(flow);
                let steep = wish.steep / (1.0 + flow / 60.0);
                below + (wish.land + 0.18 * wish.plain - below).clamp(least * far, steep.max(least) * far)
            };
            if let Some(lake) = node.lake {
                self.lakes[usize::from(lake)].level = level;
            }
            // Between rivers, land is higher, but for low plains, which are flat, and under mountains, which are high enough.
            let ridge = (3.0 + 9.0 * hash01(seed ^ 0xE4, id as i32, 0))
                * smoothstep(4.0, 18.0, wish.land)
                * wish.steepness
                * (1.0 - 0.8 * wish.range);
            let node = &mut self.nodes[id as usize];
            node.level = level;
            node.land = match () {
                _ if node.is_sea => wish.land,
                _ if flow(id) < 1.0 => level + ridge + wish.cut,
                _ => level + 1.5 + wish.cut,
            };
        }
    }
}

impl Finder<'_> {
    /// Find the ways down, and return the nodes from the lakes up.
    fn find(&mut self) -> Vec<Id> {
        self.put_in_lakes();
        let seed = self.plan.seed;
        let mut found = vec![false; self.plan.nodes.len()];
        let mut far = vec![f32::INFINITY; self.plan.nodes.len()];
        let mut next = BinaryHeap::new();
        // Far enough apart to compare.
        let key = |far: f32| (far * 16.0) as u64;
        let ways = all(self.plan.nodes.len(), |id| beside(id as Id).map(|to| self.look(id as Id, to)));
        for id in 0..self.plan.nodes.len() as Id {
            if self.plan.nodes[id as usize].is_sea {
                far[id as usize] = 0.0;
                next.push(Reverse((0, id)));
                continue;
            }
            for way in ways[id as usize] {
                let Way::Lake(to, lake) = way else { continue };
                let placed = &self.plan.lakes[usize::from(lake)].lake;
                // Some get more than others.
                let shore = if placed.is_huge() && self.hard[id as usize] >= 1.0 {
                    HUGE_SHORE
                } else if placed.is_huge() {
                    0.0
                } else {
                    900.0 * hash01(seed ^ 0xF1AA, lake.into(), 0).powi(2)
                };
                let from = shore + to.length() * self.hard[id as usize];
                if from < far[id as usize] && !self.blocked[id as usize] {
                    far[id as usize] = from;
                    self.plan.nodes[id as usize].down = Down::Lake(to);
                    next.push(Reverse((key(from), id)));
                }
            }
        }
        let mut order = Vec::new();
        while let Some(Reverse((_, id))) = next.pop() {
            if std::mem::replace(&mut found[id as usize], true) || self.blocked[id as usize] {
                continue;
            }
            // Water in a smaller lake all gets out at one place.
            let mut done = vec![id];
            order.push(id);
            if let Some(lake) = self.plan.nodes[id as usize].lake {
                let mut i = 0;
                while let Some(&at) = done.get(i) {
                    i += 1;
                    for to in beside(at) {
                        if self.plan.nodes[to as usize].lake == Some(lake)
                            && !std::mem::replace(&mut found[to as usize], true)
                        {
                            self.plan.nodes[to as usize].down = Down::Node(at);
                            far[to as usize] = far[id as usize];
                            order.push(to);
                            done.push(to);
                        }
                    }
                }
            }
            for at in done {
                for (i, to) in beside(at).into_iter().enumerate() {
                    let node = &self.plan.nodes[to as usize];
                    if found[to as usize]
                        || self.blocked[to as usize]
                        || node.is_sea
                        || ways[at as usize][i] != Way::Free
                    {
                        continue;
                    }
                    let by = short(node.at - self.plan.nodes[at as usize].at).length() * self.hard[to as usize];
                    let from = far[at as usize] + by;
                    if from < far[to as usize] {
                        far[to as usize] = from;
                        self.plan.nodes[to as usize].down = Down::Node(at);
                        next.push(Reverse((key(from), to)));
                    }
                }
            }
        }
        // What can't be got to has no river, and nor does what's in a big lake.
        for (node, found) in self.plan.nodes.iter_mut().zip(found) {
            if !found {
                (node.down, node.lake) = (Down::Nowhere, None);
                node.land = node.land.max(4.0);
            }
        }
        order
    }

    /// Find which nodes are in lakes. In smaller ones, only those that are together with the one in its middle can be used.
    fn put_in_lakes(&mut self) {
        let middles: Vec<_> =
            (0..self.plan.nodes.len() as Id).filter_map(|id| Some((id, self.plan.nodes[id as usize].lake?))).collect();
        let mut inside = vec![None; self.plan.nodes.len()];
        let mut is_under = vec![false; self.plan.nodes.len()];
        for (id, node) in self.plan.nodes.iter().enumerate() {
            if let Some((lake, placed, _)) = self.plan.lakes_by(node.at).find(|l| l.2 < 0.0) {
                inside[id] = Some(lake);
                self.blocked[id] = true;
                is_under[id] = placed.lake.is_big();
            }
        }
        for (middle, lake) in middles {
            let mut next = vec![middle];
            while let Some(id) = next.pop() {
                self.blocked[id as usize] = false;
                self.plan.nodes[id as usize].lake = Some(lake);
                let is_new = |&to: &Id| inside[to as usize] == Some(lake) && self.blocked[to as usize];
                next.extend(beside(id).into_iter().filter(is_new));
            }
        }
        // Not where it's dry, as in craters, or in a smaller lake, which may be high up.
        for (node, _) in self.plan.nodes.iter_mut().zip(is_under).filter(|(_, is_under)| *is_under) {
            node.land = node.land.min(3.0);
        }
    }

    /// What's between two nodes that are side by side.
    fn look(&self, from: Id, to: Id) -> Way {
        const LOOKS: i32 = 8;
        let [a, b] = [from, to].map(|id| &self.plan.nodes[id as usize]);
        if self.blocked[from as usize] || a.is_sea && b.is_sea {
            return Way::Blocked;
        }
        let off = short(b.at - a.at);
        let dry = self.by_dry[from as usize].then(|| self.plan.dry(0.0));
        for i in 0..=LOOKS {
            let by = off * i as f32 / LOOKS as f32;
            if dry.as_ref().is_some_and(|dry| dry(a.at + by)) {
                return Way::Blocked;
            }
            for (lake, placed, away) in self.plan.lakes_by(short(a.at + by)) {
                if placed.lake.is_big() {
                    if away < CLEAR {
                        return Way::Lake(into(&placed.lake, a.at + by) - a.at, lake);
                    }
                } else if away < CLEAR && a.lake != Some(lake) && b.lake != Some(lake) {
                    return Way::Blocked;
                }
            }
        }
        if self.blocked[to as usize] { Way::Blocked } else { Way::Free }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_where_it_was_once_it_is_bent_and_back() {
        for p in [Vec2::ZERO, Vec2::new(812.0, -4000.5), Vec2::new(-15_990.0, 9000.0)] {
            assert!(unbend(1, bend(1, p), None).distance(p) < 0.1);
        }
    }

    #[test]
    fn it_wraps_around() {
        let world = AROUND as f32;
        assert_eq!(short(Vec2::new(world - 5.0, 3.0 - world)), Vec2::new(-5.0, 3.0));
        for q in [Vec2::new(-world / 2.0, 20.0), Vec2::new(70.0, world / 2.0 - 1.0)] {
            let (mut a, mut b): (Vec<_>, Vec<_>) = (around(q).collect(), around(q + world).collect());
            (a.sort_unstable(), b.sort_unstable());
            assert_eq!(a, b);
        }
    }

    #[test]
    fn nodes_beside_each_other_agree() {
        for node in [0, COUNT as Id - 1, COUNT as Id * 7 + 3, (COUNT * COUNT) as Id - 1] {
            assert!(beside(node).into_iter().all(|other| other != node && beside(other).contains(&node)));
        }
    }

    /// All water gets to a big lake or the ocean, and none is lost on the way.
    #[test]
    fn all_water_gets_down() {
        for seed in 0..3 {
            let plan = plan(seed);
            let (mut springs, mut arrives) = (0, 0);
            for node in plan.nodes.iter() {
                springs += node.spring.map_or(0, Tier::gives);
                match node.down {
                    Down::Node(down) => {
                        let down = &plan.nodes[down as usize];
                        assert!(down.flow >= node.flow && down.level <= node.level || node.flow == 0);
                        assert!(node.flow == 0 || down.spring.is_none(), "no spring is in the middle of a river");
                        arrives += if down.is_sea { node.flow } else { 0 };
                    }
                    Down::Lake(_) => arrives += node.flow,
                    Down::Nowhere => assert!(node.flow == 0 || node.is_sea),
                }
            }
            assert!(springs > 10_000 && springs == arrives, "{springs} {arrives}");
        }
    }

    /// Craters are as high as the land that they're in: neither on a mound, nor all by the level of the lakes.
    #[test]
    fn craters_are_as_high_as_the_land() {
        let mut count = 0;
        for seed in 0..5 {
            let plan = plan(seed);
            let is_dry = |id: Id| craters::is_by(&plan.craters, plan.nodes[id as usize].at, 0.0);
            for id in (0..plan.nodes.len() as Id).filter(|&id| is_dry(id) && !plan.nodes[id as usize].is_sea) {
                let around = beside(id).into_iter().filter(|&n| plan.nodes[n as usize].down != Down::Nowhere);
                let around: Vec<_> = around.map(|n| plan.nodes[n as usize].land).collect();
                let (land, highest) = (plan.nodes[id as usize].land, around.iter().copied().fold(0.0, f32::max));
                let wish = wish(seed, plan.nodes[id as usize].at);
                let lowest = around.iter().copied().fold(wish.land + wish.cut, f32::min);
                count += around.len();
                assert!(
                    around.is_empty() || (lowest - 0.1..highest + 0.1).contains(&land),
                    "{seed}: {land} {around:?}"
                );
            }
        }
        assert!(count > 20, "{count}");
    }

    /// Only the valleys to a huge lake bring it much water.
    #[test]
    fn rivers_from_elsewhere_rarely_get_to_a_huge_lake() {
        for seed in 0..3 {
            let plan = plan(seed);
            let huge: Vec<_> = plan.lakes.iter().filter(|l| l.lake.is_huge()).collect();
            for lake in huge {
                let is_there = |q: Vec2| lake.lake.away(short(q - lake.lake.middle)) < 5.0;
                let gets_there = |n: &&Node| matches!(n.down, Down::Lake(to) if is_there(n.at + to));
                let flows: Vec<_> = plan.nodes.iter().filter(gets_there).map(|n| n.flow).collect();
                let (all, most) = (flows.iter().sum::<u32>(), flows.iter().max().copied().unwrap_or(0));
                assert!(most * 10 > all * 6, "{most} of {all}");
            }
        }
    }

    /// A few big rivers spill into huge lakes, each made of several that are big themselves.
    #[test]
    fn rivers_join_on_the_way_to_a_huge_lake() {
        for seed in 0..4 {
            let plan = plan(seed);
            let huge = plan.lakes.iter().filter(|l| l.lake.is_huge()).count();
            assert!(HUGE.contains(&(huge as u32)), "seed {seed}: {huge}");
            // The most that comes by one place.
            let flows = |least: u32| plan.nodes.iter().filter(move |n| n.flow >= least);
            let mouths = flows(150).filter(|n| matches!(n.down, Down::Lake(_))).count();
            assert!((2..12).contains(&mouths), "seed {seed}: {mouths}");
            let joins = |node: &Node| {
                let Down::Node(down) = node.down else { return false };
                plan.nodes[down as usize].main.is_some_and(|main| !std::ptr::eq(&plan.nodes[main as usize], node))
            };
            let joined = flows(60).filter(|n| joins(n)).count();
            assert!(joined >= huge, "seed {seed}: {joined}");
        }
    }

    #[test]
    fn smaller_lakes_are_all_fed_and_level() {
        for seed in 0..5 {
            let plan = plan(seed);
            let mut fed = vec![false; plan.lakes.len()];
            for node in plan.nodes.iter() {
                if let Some(lake) = node.lake {
                    assert_eq!(node.level, plan.lakes[usize::from(lake)].level);
                    fed[usize::from(lake)] |= node.flow > 0;
                }
            }
            let dry = plan.lakes.iter().zip(fed).filter(|(l, fed)| !fed && !l.lake.is_big()).count();
            assert_eq!(dry, 0, "seed {seed}");
        }
    }
}
