//! Where lakes are, and their shapes. Ponds and big lakes are of one kind here: they're scattered at random, in clumps,
//! and the bigger, the rarer.
//!
//! Those of at least `BIG` are big lakes, at `WATER_LEVEL`. Each is the middle of a basin, which is all land that's
//! closer to it than to other big lakes. Smaller ones are hollows in higher land, which rivers fill: see `rivers`.

use crate::generate::{self, WATER_LEVEL};
use crate::hash::HashMap;
use crate::noise::{fractal, fractal_over, hash, hash01, smoothstep};
use crate::torus::{laps, wrap_cell};
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, RwLock};

/// The area from which on a lake is big, in blocks: it takes any amount of water, and its level never changes.
pub const BIG: f32 = 20_000.0;
/// The areas of the smallest and the biggest, roughly.
const AREAS: (f32, f32) = (450.0, 160_000.0);
/// How much rarer bigger ones are: of those with twice the area, there are 2 to the power of this times fewer.
const RARER: f32 = 0.8;
/// How many there are in a square, on average, before those without room are left out.
const COUNT: f32 = 19.0;
/// Width of the squares that they're scattered in, in blocks. It's not seen: they're anywhere in those.
const SQUARE: f32 = 500.0;
/// How much land there's at least between big lakes, and between smaller ones, in blocks.
const BIG_APART: f32 = 85.0;
const APART: f32 = 45.0;
/// How far out of a smaller lake land is shaped by it, in blocks.
const REACH: f32 = 60.0;
/// How far over big lakes smaller ones are at least, in blocks.
const LOWEST: f32 = 9.0;
/// How much land around one may rise and fall.
const STEEPEST: f32 = 17.0;
/// Width of the squares that lakes are looked up by, in blocks.
const LOOKUP: i32 = 128;

type Id = (i32, i32);

/// Part of a lake: from one circle to another.
#[derive(Clone, Copy)]
struct Part {
    ends: [Vec2; 2],
    radii: [f32; 2],
}

#[derive(Clone)]
struct Lake {
    middle: Vec2,
    parts: Vec<Part>,
    /// How far from the middle it gets at most.
    extent: f32,
    /// Roughly, in blocks.
    area: f32,
    /// How wide it is, from the middle to a side.
    half: f32,
    salt: u32,
}

impl Lake {
    /// One of about this area.
    fn new(seed: u32, middle: Vec2, area: f32, salt: u32) -> Self {
        let mut count = 0;
        let mut random = || {
            count += 1;
            hash01(salt, count, 0x1A5E)
        };
        // Arms and the like make it bigger than it'd be as a circle.
        let radius = 0.92 * (area / PI).sqrt();
        // From round to long.
        let long = 1.0 + 3.0 * random().powf(1.5);
        let half = 0.8 * radius / long.sqrt();
        // Long ones mostly lie the same way as others around.
        let lies = fractal_over(seed ^ 0x1A61, middle.x, middle.y, 2600.0, 2) * TAU;
        let way = lies + (random() - 0.5) * 1.5;
        let mut parts = Vec::new();
        // Half of it each way from the middle, bending.
        let bend = (random() - 0.5) * 1.1;
        let mut spots = vec![(middle, way)];
        for side in [0.0, PI] {
            let (mut at, mut heading, mut wide) = (middle, way + side, half);
            for _ in 0..3 {
                heading += if side == 0.0 { bend } else { -bend * random() } + (random() - 0.5) * 0.8;
                let to = at + Vec2::from_angle(heading) * radius * (0.1 + 0.26 * long.sqrt());
                let end = half * (0.4 + 0.75 * random());
                parts.push(Part { ends: [at, to], radii: [wide, end] });
                (at, wide) = (to, end);
                spots.push((at, heading));
            }
        }
        // Arms off to the sides.
        for _ in 0..(random() * 4.0) as usize {
            let (at, heading) = spots[(random() * spots.len() as f32) as usize % spots.len()];
            let side = if random() < 0.5 { -1.0 } else { 1.0 };
            let heading = heading + side * (0.6 + 1.0 * random());
            let to = at + Vec2::from_angle(heading) * radius * (0.7 + 0.8 * random());
            parts.push(Part { ends: [at, to], radii: [half * 0.5, half * (0.15 + 0.3 * random())] });
        }
        let far = |p: &Part| (0..2).map(|i| p.ends[i].distance(middle) + p.radii[i]).fold(0.0, f32::max);
        let extent = parts.iter().map(far).fold(0.0, f32::max);
        Self { middle, parts, extent, area, half, salt }
    }

    /// The same one, from farther around the world.
    fn moved(&self, by: Vec2) -> Self {
        let mut lake = self.clone();
        lake.middle += by;
        lake.parts.iter_mut().flat_map(|p| &mut p.ends).for_each(|end| *end += by);
        lake
    }

    fn is_big(&self) -> bool {
        self.area >= BIG
    }

    /// How far a point is from it, less than 0 inside, before its shore is ragged.
    fn smooth(&self, p: Vec2) -> f32 {
        let away = |part: &Part| {
            let [a, b] = part.ends;
            let along = ((p - a).dot(b - a) / (b - a).length_squared().max(0.01)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, along)) - (part.radii[0] + (part.radii[1] - part.radii[0]) * along)
        };
        self.parts.iter().map(away).fold(f32::INFINITY, f32::min)
    }

    /// The same once it is, with bays and headlands.
    fn away(&self, p: Vec2, smooth: f32) -> f32 {
        let near = smoothstep(2.5, 0.5, smooth / self.half);
        if near == 0.0 {
            return smooth;
        }
        let scale = (self.half * 1.3).clamp(14.0, 150.0);
        let p = p - self.middle;
        smooth + near * 0.75 * self.half * fractal(self.salt, p.x / scale, p.y / scale, 4)
    }
}

/// A smaller lake.
#[derive(Clone)]
struct Hollow {
    lake: Lake,
    /// The y of its surface.
    level: f32,
}

impl Hollow {
    fn moved(&self, by: Vec2) -> Self {
        Self { lake: self.lake.moved(by), level: self.level }
    }

    fn far(&self) -> f32 {
        self.lake.extent + self.lake.half * 0.5 + REACH
    }

    fn shape(&self, p: Vec2, height: f32) -> f32 {
        let smooth = self.lake.smooth(p);
        if smooth > REACH + self.lake.half * 0.5 {
            return height;
        }
        let away = self.lake.away(p, smooth);
        if away < 0.0 {
            let deep = 2.2 + 5.0 * (self.lake.area / BIG).sqrt();
            return self.level - 0.6 - deep * smoothstep(0.0, -self.lake.half.min(22.0), away);
        }
        let steeper = (away / 14.0).powi(3);
        let lowest = self.level + 0.8 - 0.35 * (away - 10.0).max(0.0) - steeper;
        height.clamp(lowest, self.level + 1.2 + 0.35 * away + steeper)
    }
}

/// What `find` finds in one of the squares, which may be around the world.
fn all_around<T>(
    seed: u32,
    (x, z): (i32, i32),
    find: impl Fn(u32, i32, i32) -> Arc<Vec<Arc<T>>>,
    moved: impl Fn(&T, Vec2) -> T,
) -> Arc<Vec<Arc<T>>> {
    let (near_x, near_z) = (wrap_cell(x, SQUARE as i32), wrap_cell(z, SQUARE as i32));
    let found = find(seed, near_x, near_z);
    if (near_x, near_z) == (x, z) {
        return found;
    }
    let by = Vec2::new((x - near_x) as f32, (z - near_z) as f32) * SQUARE;
    Arc::new(found.iter().map(|t| Arc::new(moved(t, by))).collect())
}

type Square<T> = HashMap<(u32, i32, i32), Arc<Vec<T>>>;

/// What's in a square, remembered for all threads.
fn known<T>(known: &RwLock<Option<Square<T>>>, key: (u32, i32, i32), find: impl Fn() -> Vec<T>) -> Arc<Vec<T>> {
    const MOST_KEPT: usize = 20_000;
    if let Some(found) = known.read().unwrap().as_ref().and_then(|known| known.get(&key)) {
        return found.clone();
    }
    let found = Arc::new(find());
    let mut known = known.write().unwrap();
    let known = known.get_or_insert_default();
    if known.len() > MOST_KEPT {
        known.clear();
    }
    known.entry(key).or_insert(found).clone()
}

/// All lakes that might be in a square.
fn scattered(seed: u32, x: i32, z: i32) -> Vec<Lake> {
    let mut count = 0;
    let mut random = || {
        count += 1;
        hash01(seed ^ 0x1A7E ^ hash(count, 1, 0), x, z)
    };
    let mut lakes = Vec::new();
    // In clumps: this many of them where they're the densest.
    let most = COUNT * CLUMPS;
    let (least, power) = (AREAS.0.powf(-RARER), -1.0 / RARER);
    for _ in 0..most as usize {
        let at = (Vec2::new(x as f32, z as f32) + Vec2::new(random(), random())) * SQUARE;
        // So that it's exactly as far from things as seen from around the world.
        let at = (at * 8.0).floor() / 8.0;
        let clump = fractal_over(seed ^ 0x1A7F, at.x, at.y, 1500.0, 3);
        let (is_here, size) = (random() * CLUMPS < (clump * 5.0 - 0.6).exp(), random());
        if is_here {
            let area = (least - size * (least - AREAS.1.powf(-RARER))).powf(power);
            let salt = hash(seed ^ 0x1A80, at.x as i32, at.y as i32);
            lakes.push(Lake::new(seed, at, area, salt));
        }
    }
    lakes
}

/// How many times more lakes there are where they're the densest than on average, at most.
const CLUMPS: f32 = 5.0;

fn around(x: i32, z: i32, far: i32) -> impl Iterator<Item = (i32, i32)> {
    (-far..=far).flat_map(move |dx| (-far..=far).map(move |dz| (x + dx, z + dz)))
}

/// The big lakes in a square.
fn big(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Lake>>> {
    all_around(seed, (x, z), big_here, Lake::moved)
}

fn big_here(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Lake>>> {
    static CANDIDATES: RwLock<Option<Square<Arc<Lake>>>> = RwLock::new(None);
    static BIG: RwLock<Option<Square<Arc<Lake>>>> = RwLock::new(None);
    let find = |seed, x, z| {
        known(&CANDIDATES, (seed, x, z), || {
            scattered(seed, x, z).into_iter().filter(Lake::is_big).map(Arc::new).collect()
        })
    };
    let candidates = |x, z| all_around(seed, (x, z), find, Lake::moved);
    known(&BIG, (seed, x, z), || {
        // Not the biggest come first, so as not to leave out mostly small ones.
        let others: Vec<_> = around(x, z, 3).flat_map(|(x, z)| candidates(x, z).to_vec()).collect();
        let has_room = |lake: &&Arc<Lake>| {
            !others.iter().any(|o| {
                // They're ragged besides.
                let apart =
                    || o.parts.iter().flat_map(|p| p.ends).map(|e| lake.smooth(e)).fold(f32::INFINITY, f32::min);
                let close = BIG_APART + o.half * 1.2 + lake.half * 0.5;
                o.salt > lake.salt && o.middle.distance(lake.middle) < o.extent + lake.extent + close && apart() < close
            })
        };
        candidates(x, z).iter().filter(has_room).cloned().collect()
    })
}

/// The smaller lakes in a square.
fn hollows(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Hollow>>> {
    all_around(seed, (x, z), hollows_here, Hollow::moved)
}

fn hollows_here(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Hollow>>> {
    static CANDIDATES: RwLock<Option<Square<Arc<Hollow>>>> = RwLock::new(None);
    static HOLLOWS: RwLock<Option<Square<Arc<Hollow>>>> = RwLock::new(None);
    let find = |seed, x, z| {
        known(&CANDIDATES, (seed, x, z), || {
            let small = scattered(seed, x, z).into_iter().filter(|l| !l.is_big());
            small.filter_map(|lake| hollow(seed, lake).map(Arc::new)).collect()
        })
    };
    let candidates = |x, z| all_around(seed, (x, z), find, Hollow::moved);
    known(&HOLLOWS, (seed, x, z), || {
        let others: Vec<_> = around(x, z, 1).flat_map(|(x, z)| candidates(x, z).to_vec()).collect();
        let has_room = |hollow: &&Arc<Hollow>| {
            let lake = &hollow.lake;
            !others.iter().any(|o| {
                let o = &o.lake;
                let apart =
                    || o.parts.iter().flat_map(|p| p.ends).map(|e| lake.smooth(e)).fold(f32::INFINITY, f32::min);
                let close = APART + o.half * 1.4 + lake.half * 0.4;
                o.salt > lake.salt && o.middle.distance(lake.middle) < o.extent + lake.extent + close && apart() < close
            })
        };
        candidates(x, z).iter().filter(has_room).cloned().collect()
    })
}

/// Fit a smaller lake into the land, if it does.
fn hollow(seed: u32, lake: Lake) -> Option<Hollow> {
    let basin = basin(seed, lake.middle.x, lake.middle.y);
    // All of it has to be in the same one.
    if basin.inside < lake.extent * 0.8 + 15.0 {
        return None;
    }
    let mut heights = Vec::new();
    for i in 0..20 {
        let way = Vec2::from_angle(i as f32 / 20.0 * TAU);
        let mut p = lake.middle;
        while lake.away(p, lake.smooth(p)) < 0.0 {
            p += way * 3.0;
        }
        heights.push(generate::lie_without_hollows(seed, p.x, p.y) - WATER_LEVEL as f32);
    }
    heights.sort_by(f32::total_cmp);
    let (low, high) = (heights[0], heights[heights.len() - 1]);
    // Neither low nor high for where it is.
    let level = heights[5] - 1.0;
    let fits = low > LOWEST - 1.0 && level > LOWEST && level < 75.0 && high - low < STEEPEST + lake.half * 0.25;
    fits.then_some(Hollow { level: WATER_LEVEL as f32 + level, lake })
}

/// The basin that a column is in.
#[derive(Clone, Copy)]
pub(crate) struct Basin {
    /// The middle of its lake, before land is warped.
    pub id: Id,
    /// How far the lake's shore is, in blocks, less than 0 in the lake.
    pub shore: f32,
    /// How far the edge of the basin is, in blocks, roughly.
    pub inside: f32,
    /// How deep the lake is, and how far from its shore it gets so deep, in blocks.
    pub deep: f32,
    pub deepens: f32,
}

fn warp(seed: u32, p: Vec2) -> Vec2 {
    let bend = |salt| fractal_over(seed ^ salt, p.x, p.y, 420.0, 3) * 110.0;
    Vec2::new(bend(0x2B), bend(0x2C))
}

fn id(lake: &Lake) -> Id {
    (lake.middle.x.floor() as i32, lake.middle.y.floor() as i32)
}

/// Where the middle of a basin's lake really is.
pub(crate) fn middle(seed: u32, id: Id) -> Vec2 {
    let aim = Vec2::new(id.0 as f32, id.1 as f32);
    let mut at = aim;
    for _ in 0..12 {
        at = at.lerp(aim - warp(seed, at), 0.7);
    }
    at
}

/// The big lakes that can be the closest or the second closest from anywhere in a square of `LOOKUP`.
fn closest(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Lake>>> {
    static CLOSEST: RwLock<Option<Square<Arc<Lake>>>> = RwLock::new(None);
    known(&CLOSEST, (seed, x, z), || {
        let p = (Vec2::new(x as f32, z as f32) + 0.5) * LOOKUP as f32;
        let corner = LOOKUP as f32 * std::f32::consts::FRAC_1_SQRT_2;
        let (square_x, square_z) = ((p.x / SQUARE).floor() as i32, (p.y / SQUARE).floor() as i32);
        // How far they reach out of the square that they're in.
        let out = 700.0;
        let mut far = 2;
        loop {
            let lakes = around(square_x, square_z, far).flat_map(|(x, z)| big(seed, x, z).to_vec());
            let mut lakes: Vec<_> = lakes.map(|l| (l.smooth(p), l)).collect();
            lakes.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(second) = lakes.get(1).map(|l| l.0)
                && second + 2.0 * corner + out < far as f32 * SQUARE
            {
                lakes.retain(|l| l.0 <= second + 2.0 * corner);
                return lakes.into_iter().map(|l| l.1).collect();
            }
            far += 1;
        }
    })
}

/// The smaller lakes that shape land in a square of `LOOKUP`.
fn hollows_by(seed: u32, x: i32, z: i32) -> Arc<Vec<Arc<Hollow>>> {
    static BY: RwLock<Option<Square<Arc<Hollow>>>> = RwLock::new(None);
    known(&BY, (seed, x, z), || {
        let p = (Vec2::new(x as f32, z as f32) + 0.5) * LOOKUP as f32;
        let (square_x, square_z) = ((p.x / SQUARE).floor() as i32, (p.y / SQUARE).floor() as i32);
        let near = |h: &Arc<Hollow>| h.lake.middle.distance(p) < h.far() + LOOKUP as f32;
        around(square_x, square_z, 1).flat_map(|(x, z)| hollows(seed, x, z).to_vec()).filter(near).collect()
    })
}

/// What's looked up, remembered by this thread for where it was last.
fn last<T>(last: &Last<T>, p: Vec2, seed: u32, find: fn(u32, i32, i32) -> Arc<Vec<T>>) -> Arc<Vec<T>> {
    let square = |v: f32| (v.floor() as i32).div_euclid(LOOKUP);
    let key = (seed, square(p.x), square(p.y));
    if let Some(found) = last.borrow().iter().find(|l| l.0 == key) {
        return found.1.clone();
    }
    let found = find(seed, key.1, key.2);
    let mut last = last.borrow_mut();
    if last.len() >= 6 {
        last.remove(0);
    }
    last.push((key, found.clone()));
    found
}

type Last<T> = RefCell<Vec<((u32, i32, i32), Arc<Vec<T>>)>>;

pub(crate) fn basin(seed: u32, x: f32, z: f32) -> Basin {
    let laps = laps(x.floor() as i32, z.floor() as i32);
    if laps == IVec2::ZERO {
        return basin_here(seed, x, z);
    }
    let basin = basin_here(seed, x - laps.x as f32, z - laps.y as f32);
    Basin { id: (basin.id.0 + laps.x, basin.id.1 + laps.y), ..basin }
}

fn basin_here(seed: u32, x: f32, z: f32) -> Basin {
    thread_local! {
        static LAST: Last<Arc<Lake>> = RefCell::default();
    }
    let p = Vec2::new(x, z);
    let p = p + warp(seed, p);
    let lakes = LAST.with(|l| last(l, p, seed, closest));
    let (mut nearest, mut lake, mut second) = (f32::INFINITY, &lakes[0], f32::INFINITY);
    for other in lakes.iter() {
        let distance = other.smooth(p);
        if distance < nearest {
            second = nearest;
            (nearest, lake) = (distance, other);
        } else {
            second = second.min(distance);
        }
    }
    Basin {
        id: id(lake),
        shore: lake.away(p, nearest),
        inside: (second - nearest) / 2.0,
        deep: 8.0 + 4.0 * smoothstep(BIG, AREAS.1, lake.area),
        deepens: (lake.half * 0.7).clamp(16.0, 50.0),
    }
}

/// Make hollows for smaller lakes in land that's this high.
pub(crate) fn shape(seed: u32, x: f32, z: f32, height: f32) -> f32 {
    thread_local! {
        static LAST: Last<Arc<Hollow>> = RefCell::default();
    }
    let p = Vec2::new(x, z);
    LAST.with(|l| last(l, p, seed, hollows_by)).iter().fold(height, |height, hollow| hollow.shape(p, height))
}

/// The middles of the smaller lakes in a basin, and their areas. It's all between two corners.
pub(crate) fn middles(seed: u32, basin_id: Id, low: Vec2, high: Vec2) -> Vec<(Vec2, f32)> {
    let square = |v: f32| (v / SQUARE).floor() as i32;
    let squares = (square(low.x)..=square(high.x)).flat_map(|x| (square(low.y)..=square(high.y)).map(move |z| (x, z)));
    let all = squares.flat_map(|(x, z)| hollows(seed, x, z).to_vec()).map(|h| (h.lake.middle, h.lake.area));
    all.filter(|(p, _)| basin(seed, p.x, p.y).id == basin_id).collect()
}

/// The basins around a column, in no order.
pub(crate) fn basins(seed: u32, x: i32, z: i32) -> Vec<Id> {
    const FAR: f32 = 1800.0;
    let p = Vec2::new(x as f32, z as f32);
    let (square_x, square_z) = ((p.x / SQUARE).floor() as i32, (p.y / SQUARE).floor() as i32);
    let lakes = around(square_x, square_z, 4).flat_map(|(x, z)| big(seed, x, z).to_vec());
    lakes.filter(|l| l.middle.distance(p) < FAR).map(|l| id(&l)).collect()
}
