//! Caves: a few rooms under the ground, with a mouth to walk in by. Few of them go on into the `depths`.
//!
//! The seed alone tells where they are and what shape they have: see `planned` and `Shape`. The ground only tells which way
//! in and how far down that goes, so it's quick to `guess` all caves of the world from roughly how high it is. The land fits
//! them, and not the other way around: soil by them is rock, and no trees grow in their mouths. Only where water would run
//! in, or nobody could walk there, there's none.

use crate::Block;
use crate::dark;
use crate::generate::{self, WATER_LEVEL, bare_ground};
use crate::hash::{HashMap, HashSet};
use crate::noise::{along, mix, noise_in, noise_over, place_hash, place_hash01, smoothstep};
use crate::world::START;
use crate::{rock, stress, torus};
use glam::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

/// Caves are kept apart by having at most one per square cell this wide.
pub(crate) const CELL: i32 = 128;
/// How likely there's one in a cell. So one comes by some every minute or two of walking.
const CHANCE: f32 = 0.15;
/// How far one reaches from its mouth, at most.
const REACH: i32 = 64;
/// How far from its corner its mouth is, at most.
const MOUTHS: i32 = 72;
/// How thick a roof is at least, and how far from the mouth there may be none.
const ROOF: i32 = 2;
const OPEN: f32 = 14.0;
/// How much room there is under the first roof on the way in: enough to get in over the snow.
const ENTRY: i32 = 4;
/// How far from the mouth it's looked at which way is uphill.
const UPHILL: i32 = 6;
/// How far down passages go at most for each block along.
const STEEP: f32 = 0.9;
/// How much farther in the hall is, at most, so that the way there isn't as steep.
const FARTHER: f32 = 6.0;
/// How far from the middle of a room the passages to it are level.
const LEVELS: f32 = 2.5;
/// How far from the mouth one must be able to walk, so that it's not up on a cliff.
const WAY_OUT: i32 = 14;
/// How much dark floor there is at least, or it's no cave.
const FEWEST: usize = 40;
/// How far around it a sleeping bear needs the floor to be level.
const ROOMY: i32 = 1;
/// How far from the middle of a room the floor is level, so that one can lie there.
const LEVEL: f32 = 1.6;
/// How much farther in or out than usual walls are at most, in rooms, in blocks. Then how much farther in and how much
/// farther out in tunnels.
const RAGGED: f32 = 2.2;
const WORN: [f32; 2] = [1.5, 1.3];
/// How much higher or lower than usual ceilings are.
const UNEVEN: f32 = 0.35;
/// How high the floor rises by the walls of rooms, on average, in blocks.
const RISES: f32 = 1.9;

const AROUND: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Part of the floor of a cave.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Floor {
    /// Where one stands on it.
    pub at: IVec3,
    /// Whether fungi grow there.
    pub fungi: bool,
}

/// What's hollow in a column.
#[derive(Clone, Copy, Debug)]
pub struct Hollow {
    /// The lowest and highest y of it.
    pub floor: i32,
    pub ceiling: i32,
    /// Whether there's no roof.
    pub open: bool,
    /// Whether it's too far in for daylight.
    pub dark: bool,
}

impl Hollow {
    /// Whether one can walk from here to a column beside it, and back.
    fn leads_to(&self, other: &Self) -> bool {
        let low = self.floor.max(other.floor);
        (self.floor - other.floor).abs() <= 1 && low < self.ceiling.min(other.ceiling)
    }

    /// Whether light gets from here to a column beside it.
    fn lights(&self, other: &Self) -> bool {
        self.floor <= other.ceiling && other.floor <= self.ceiling
    }
}

/// Find out how far daylight gets in, from the mouth and wherever there's no roof.
pub(crate) fn find_dark(hollows: &mut HashMap<(i32, i32), Hollow>, mouth: (i32, i32)) {
    let mut next: Vec<_> = hollows.iter().filter(|(at, h)| h.open || **at == mouth).map(|(at, _)| *at).collect();
    let mut lit: HashSet<_> = next.iter().copied().collect();
    for _ in 0..dark::LIT {
        let mut on = Vec::new();
        for at in next {
            for to in AROUND.map(|(dx, dz)| (at.0 + dx, at.1 + dz)) {
                if hollows.get(&to).is_some_and(|there| hollows[&at].lights(there)) && lit.insert(to) {
                    on.push(to);
                }
            }
        }
        next = on;
    }
    hollows.iter_mut().for_each(|(at, h)| h.dark = !lit.contains(at));
}

pub struct Cave {
    /// Where to stand in front of it.
    pub mouth: IVec3,
    /// The middle of the floor of its first room, which may be lower. It's a straight way there from the mouth.
    pub hall: IVec3,
    /// The middle of the room that's the farthest in.
    pub back: IVec3,
    /// By x and z.
    pub hollows: HashMap<(i32, i32), Hollow>,
}

impl Cave {
    /// The way in to where a bear sleeps: as far in as there's room to lie.
    pub(crate) fn den(&self) -> Option<Vec<IVec3>> {
        let start = (self.mouth.x, self.mouth.z);
        self.hollows.get(&start)?;
        let mut from = HashMap::from_iter([(start, start)]);
        let mut queue = VecDeque::from([start]);
        let mut bed = None;
        while let Some(p) = queue.pop_front() {
            let here = &self.hollows[&p];
            let mut roomy = (-ROOMY..=ROOMY).flat_map(|dx| (-ROOMY..=ROOMY).map(move |dz| (p.0 + dx, p.1 + dz)));
            let level = |q| self.hollows.get(&q).is_some_and(|h| h.floor == here.floor && !h.open);
            if roomy.all(level) {
                bed = Some(p);
            }
            for next in AROUND.map(|(dx, dz)| (p.0 + dx, p.1 + dz)) {
                if !from.contains_key(&next) && self.hollows.get(&next).is_some_and(|h| here.leads_to(h)) {
                    from.insert(next, p);
                    queue.push_back(next);
                }
            }
        }
        let mut p = bed?;
        let mut way = Vec::new();
        loop {
            way.push(IVec3::new(p.0, self.hollows[&p].floor, p.1));
            if p == start {
                break;
            }
            p = from[&p];
        }
        way.reverse();
        Some(way)
    }
}

impl Cave {
    /// Its floor in a square, where it has a roof.
    pub(crate) fn floors(&self, seed: u32, x: i32, z: i32, width: i32) -> impl Iterator<Item = Floor> {
        let is_in = move |&(&(cx, cz), hollow): &(&(i32, i32), &Hollow)| {
            (x..x + width).contains(&cx) && (z..z + width).contains(&cz) && !hollow.open
        };
        let roofed = self.hollows.iter().filter(is_in);
        roofed.map(move |(&(x, z), h)| {
            let at = IVec3::new(x, h.floor, z);
            Floor { at, fungi: h.dark && dark::bears_fungus(seed, at) }
        })
    }

    /// The same one, as seen from elsewhere around the world.
    pub(crate) fn moved(&self, by: IVec2) -> Self {
        let hollows = self.hollows.iter().map(|(&(x, z), &hollow)| ((x + by.x, z + by.y), hollow)).collect();
        let by = IVec3::new(by.x, 0, by.y);
        Self { mouth: self.mouth + by, hall: self.hall + by, back: self.back + by, hollows }
    }
}

/// Part of a cave: between two points, which are the same for a room.
struct Part {
    ends: [Vec2; 2],
    floors: [i32; 2],
    radius: f32,
    height: f32,
    /// How far from each end it's level.
    level: [f32; 2],
    /// The round ones that a room is made of: their middles, and how wide they are.
    lobes: Vec<(Vec2, f32)>,
}

impl Part {
    /// A room around a point, which isn't round itself, as `random` has it.
    fn room(middle: Vec2, floor: i32, radius: f32, height: f32, random: impl Fn(u32) -> f32) -> Self {
        let turn = random(0) * TAU;
        let lobe = |i: u32| {
            let off = Vec2::from_angle(turn + PI * (i as f32 + 0.6 * random(i + 1))) * (0.45 + 0.3 * random(i + 3));
            (middle + off * radius, radius * (0.5 + 0.3 * random(i + 5)))
        };
        let lobes = vec![(middle, radius * 0.8), lobe(0), lobe(1)];
        Self { ends: [middle; 2], floors: [floor; 2], radius, height, level: [0.0; 2], lobes }
    }

    fn tunnel(ends: [Vec2; 2], floors: [i32; 2], radius: f32, height: f32) -> Self {
        Self { ends, floors, radius, height, level: [LEVELS; 2], lobes: Vec::new() }
    }

    /// How far a column is from the middle of it, and how high the floor is there.
    fn middle(&self, p: Vec2) -> (f32, f32) {
        let along = along(self.ends, p);
        let far = p.distance(self.ends[0].lerp(self.ends[1], along));
        let long = self.ends[0].distance(self.ends[1]);
        let down = ((along * long - self.level[0]) / (long - self.level[0] - self.level[1]).max(1.0)).clamp(0.0, 1.0);
        (far, mix(self.floors.map(|y| y as f32), down).round())
    }

    /// The columns that it may get to.
    fn columns(&self, reach: f32) -> impl Iterator<Item = (i32, i32)> + use<> {
        let low = (self.ends[0].min(self.ends[1]) - reach).floor().as_ivec2();
        let high = (self.ends[0].max(self.ends[1]) + reach).ceil().as_ivec2();
        (low.x..=high.x).flat_map(move |x| (low.y..=high.y).map(move |z| (x, z)))
    }

    /// How far from its middle it gets at most, in blocks.
    fn reach(&self) -> f32 {
        let lobes = self.lobes.iter().map(|(at, wide)| at.distance(self.ends[0]) + wide);
        lobes.fold(self.radius, f32::max) + RAGGED
    }

    /// How far from its middle it's always hollow, so that there's room to walk, and to lie.
    fn kept(&self) -> f32 {
        if self.lobes.is_empty() { self.radius - WORN[0] } else { LEVEL }
    }

    /// What's hollow in a column, if the part gets there.
    fn hollow(&self, seed: u32, x: i32, z: i32) -> Option<(i32, i32)> {
        let p = Vec2::new(x as f32, z as f32);
        let (from_middle, level) = self.middle(p);
        let is_room = !self.lobes.is_empty();
        let kept = self.kept();
        if from_middle > self.reach() {
            return None;
        }
        let rock = rock::Column::new(seed, x, z);
        let high = self.height * (1.0 + UNEVEN * noise_over(seed ^ 0xCA6, p.x, p.y, 6.0));
        // How far up and down it's open, where its walls are so many blocks farther out.
        let open = |ragged: f32| {
            if !is_room {
                let out = from_middle / (self.radius + ragged.clamp(-WORN[0], WORN[1]));
                return (level + (out * out).min(1.0), level + 1.2 * high * arch(out));
            }
            let out = self.lobes.iter().map(|(at, wide)| p.distance(*at) / (wide + ragged)).fold(f32::MAX, f32::min);
            // What came down lies by the walls.
            let heap = (1.0 + noise_over(seed ^ 0xCA8, p.x, p.y, 4.0)) * RISES;
            let floor = level + heap * smoothstep(0.45, 1.1, out) * f32::from(from_middle > LEVEL);
            (floor, level + 1.1 * high * arch(out))
        };
        let is_open = |y: i32| {
            let at = Vec3::new(p.x, y as f32, p.y);
            let ragged = 3.4 * noise_in(seed ^ 0xCA5, at / Vec3::new(5.0, 4.0, 5.0)) - 0.6 * rock::hardness(&rock, y);
            let (floor, ceiling) = open(ragged.clamp(-RAGGED, RAGGED));
            (floor.round() as i32..ceiling.round() as i32).contains(&y)
        };
        let floor = level as i32;
        let whole = (from_middle <= kept).then(|| (floor, floor + self.height as i32 - 1));
        // Up from the lowest of it. There's only that in a column: nothing's over a ledge.
        let most = floor + (self.height * (1.0 + UNEVEN)).ceil() as i32;
        let worn = (floor..=most).find(|&y| is_open(y));
        let worn = worn.map(|low| (low, (low..=most).take_while(|&y| is_open(y)).last().unwrap_or(low)));
        match (whole, worn.filter(|(low, high)| high > low)) {
            (Some(a), Some(b)) => Some((a.0, if b.0 == a.0 { a.1.max(b.1) } else { a.1 })),
            (a, b) => a.or(b),
        }
    }
}

/// How high an arch is so far out, from 1 in the middle to 0 at 1.
fn arch(out: f32) -> f32 {
    (1.0 - out.powf(1.8)).max(0.0).powf(0.7)
}

/// The caves that may reach into a square, given its lowest corner and its width.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Rc<Cave>> {
    const MOST_KEPT: usize = 1024;
    type Found = HashMap<(u32, i32, i32), Option<Rc<Cave>>>;
    thread_local! {
        static FOUND: RefCell<Found> = RefCell::default();
    }
    let cells = |v: i32| (v - REACH).div_euclid(CELL)..=(v + width + REACH).div_euclid(CELL);
    let mut caves = Vec::new();
    FOUND.with_borrow_mut(|found| {
        if found.len() > MOST_KEPT {
            found.clear();
        }
        for (cx, cz) in cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))) {
            caves.extend(found.entry((seed, cx, cz)).or_insert_with(|| find(seed, cx, cz).map(Rc::new)).clone());
        }
    });
    caves
}

/// Where a cave has its mouth, if the seed has one in this cell. There's none right where new players start.
pub(crate) fn planned(seed: u32, cell_x: i32, cell_z: i32) -> Option<IVec2> {
    let corner = IVec2::new(cell_x, cell_z) * CELL;
    let at = corner - torus::laps(corner.x, corner.y);
    if place_hash01(seed ^ 0xCA7E, at.x, at.y) >= CHANCE {
        return None;
    }
    let h = place_hash(seed ^ 0xCA7F, at.x, at.y);
    let by = IVec2::new((h % MOUTHS as u32) as i32, (h / 1024 % MOUTHS as u32) as i32);
    let is_at_start = (at + by - START).as_vec2().length() < 2.0 * OPEN;
    (!is_at_start).then_some(corner + by)
}

/// The cave in a cell, if there is one.
pub(crate) fn find(seed: u32, cell_x: i32, cell_z: i32) -> Option<Cave> {
    let laps = torus::laps(cell_x * CELL, cell_z * CELL);
    if laps != IVec2::ZERO {
        return Some(find(seed, cell_x - laps.x / CELL, cell_z - laps.y / CELL)?.moved(laps));
    }
    let shape = Shape::new(seed, planned(seed, cell_x, cell_z)?, |x, z| bare_ground(seed, x, z));
    let hollows = shape.hollows(seed).filter(|hollows| has_way_out(seed, shape.mouth, hollows))?;
    let Shape { mouth, parts } = shape;
    // The ground may be too low over some of them.
    let middles = parts.iter().filter(|part| !part.lobes.is_empty()).filter_map(|room| {
        let at = room.ends[0].floor().as_ivec2();
        let floor = hollows.get(&(at.x, at.y)).filter(|h| !h.open)?.floor;
        Some(at.extend(floor).xzy())
    });
    let middles: Vec<_> = middles.collect();
    let (hall, back) = (*middles.first()?, *middles.last()?);
    Some(Cave { mouth, hall, back, hollows })
}

/// A cave as it's told of before anyone looks: about where it is, how big and how dark.
pub(crate) struct Guess {
    pub mouth: IVec3,
    /// The squares of `GUESSED` columns each way that are dark, by their lowest corner.
    pub dark: Vec<(IVec2, Dark)>,
}

/// What's dark in all columns of such a square.
#[derive(Clone, Copy)]
pub(crate) struct Dark {
    pub low: i32,
    pub high: i32,
    /// Whether light gets to a column beside it.
    pub mouth: bool,
}

/// How wide those are.
pub(crate) const GUESSED: i32 = 2;
/// How much farther in walls are than if they were even, on average.
const NARROWER: f32 = 0.7;

/// About what the cave in a cell is like, given roughly how high the ground is. It takes microseconds. `None` if there's none.
pub(crate) fn guess(seed: u32, cell_x: i32, cell_z: i32) -> Option<Guess> {
    let mouth = planned(seed, cell_x, cell_z)?;
    // As if the hill went on like it does around the mouth.
    let height = |by: IVec2| generate::rough_height(seed, mouth.x + by.x, mouth.y + by.y);
    let here = height(IVec2::ZERO);
    if here < (WATER_LEVEL + 1) as f32 {
        return None;
    }
    let rise = |by: IVec2| (height(by * UPHILL) - here) / UPHILL as f32;
    let slope = Vec2::new(rise(IVec2::X), rise(IVec2::Y));
    let ground = |x: i32, z: i32| (here + slope.dot((IVec2::new(x, z) - mouth).as_vec2())) as i32;
    let shape = Shape::new(seed, mouth, ground);
    let from = mouth.as_vec2();
    // Light gets in for as far as the way in is open, and then on.
    let way_in = &shape.parts[0];
    let is_roofed = |far: &i32| {
        let p = from + (way_in.ends[1] - from).normalize_or_zero() * *far as f32;
        ground(p.x as i32, p.y as i32) - ROOF - way_in.middle(p).1 as i32 + 1 >= ENTRY
    };
    let lit = (0..OPEN as i32).find(is_roofed).unwrap_or(OPEN as i32) + dark::LIT;
    let mut dark: HashMap<IVec2, Dark> = HashMap::default();
    for part in &shape.parts {
        let wide = part.lobes.iter().map(|(at, wide)| at.distance(part.ends[0]) + wide).fold(part.radius, f32::max);
        let cell = |p: Vec2| (p / GUESSED as f32).floor().as_ivec2();
        let [low, high] = [cell(part.ends[0].min(part.ends[1]) - wide), cell(part.ends[0].max(part.ends[1]) + wide)];
        for corner in (low.x..=high.x).flat_map(|x| (low.y..=high.y).map(move |z| IVec2::new(x, z) * GUESSED)) {
            let p = corner.as_vec2() + (GUESSED - 1) as f32 / 2.0;
            let far = p.distance(from) - lit as f32;
            let is_in = |(at, wide): &(Vec2, f32)| p.distance(*at) < wide - NARROWER;
            let (from_middle, level) = part.middle(p);
            if far > 0.0 && (part.lobes.iter().any(is_in) || part.lobes.is_empty() && from_middle < part.radius) {
                let (low, high) = (level as i32, level as i32 + part.height as i32 - 1);
                let here = dark.entry(corner).or_insert(Dark { low, high, mouth: far < GUESSED as f32 });
                (here.low, here.high) = (here.low.min(low), here.high.max(high));
            }
        }
    }
    // Always in the same order.
    let mut dark: Vec<_> = dark.into_iter().collect();
    dark.sort_unstable_by_key(|(at, _)| (at.x, at.y));
    Some(Guess { mouth: shape.mouth, dark })
}

/// How much the ground has to rise from one side of a mouth to the other before that tells the way in more than the seed does.
const FLAT: f32 = 3.0;

/// Which way is in from a mouth: into the hill, or anywhere if it's flat.
fn way_in(seed: u32, mouth: IVec2, ground: impl Fn(i32, i32) -> i32) -> Vec2 {
    let rise = |by: IVec2| (ground(mouth.x + by.x, mouth.y + by.y) - ground(mouth.x - by.x, mouth.y - by.y)) as f32;
    let anywhere = Vec2::from_angle(place_hash01(seed ^ 0xCA1, mouth.x, mouth.y) * TAU);
    (Vec2::new(rise(IVec2::X * UPHILL), rise(IVec2::Y * UPHILL)) + anywhere * FLAT).normalize_or(anywhere)
}

/// Which way it is from a mouth to the hall, given which way is in.
fn to_hall(seed: u32, mouth: IVec2, inward: Vec2) -> Vec2 {
    Vec2::from_angle(place_hash01(seed ^ 0xCA2, mouth.x, mouth.y) * 0.6 - 0.3).rotate(inward)
}

/// Whether something that grows or lies here would be in the mouth of a cave.
pub(crate) fn opens_at(seed: u32, x: i32, z: i32) -> bool {
    opens_near(seed, x, z, 0.0)
}

/// The same for what reaches this far.
pub(crate) fn opens_near(seed: u32, x: i32, z: i32, reach: f32) -> bool {
    let wide = 7.0 + reach;
    let far = (OPEN + wide) as i32;
    let cells = |v: i32| (v - far - MOUTHS).div_euclid(CELL)..=(v + far).div_euclid(CELL);
    let at = Vec2::new(x as f32, z as f32);
    cells(x).flat_map(|x| cells(z).map(move |z| (x, z))).filter_map(|(x, z)| planned(seed, x, z)).any(|mouth| {
        let from = mouth.as_vec2();
        let way = || to_hall(seed, mouth, way_in(seed, mouth, |x, z| bare_ground(seed, x, z))) * OPEN;
        from.distance(at) < OPEN + wide && {
            let ends = [from, from + way()];
            at.distance(ends[0].lerp(ends[1], along(ends, at))) < wide
        }
    })
}

/// What a cave would be in solid rock.
pub(crate) struct Shape {
    /// Where to stand in front of it.
    pub mouth: IVec3,
    /// The way in, the hall and so on: each passage comes before the room that it leads to.
    parts: Vec<Part>,
}

impl Shape {
    /// The one with its mouth here, given how high the ground is.
    fn new(seed: u32, mouth: IVec2, ground: impl Fn(i32, i32) -> i32) -> Self {
        let random = |salt: u32| place_hash01(seed ^ 0xCA0 ^ (salt << 12), mouth.x, mouth.y);
        let inward = way_in(seed, mouth, &ground);
        let at = mouth.as_vec2();
        let turned = |angle: f32| Vec2::from_angle(angle).rotate(inward);
        let step = |salt: u32| (random(salt) * 3.0) as i32 - 1;
        let floor = ground(mouth.x, mouth.y) + 1;
        let sizes = |size: f32| (5.2 + size * 3.4, 4.5 + size * 3.0);
        let room = |i: u32, middle: Vec2, floor: i32, size: f32| {
            let of_room = |salt: u32| random(20 + 10 * i + salt);
            let (radius, height) = sizes(size);
            Part::room(middle, floor, radius, height, of_room)
        };
        // How high the floor of a room can be, for a roof to fit over it.
        let highest = |middle: Vec2, size: f32| {
            let (radius, height) = sizes(size);
            let around = [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y].map(|by| {
                let p = (middle + by * radius * 0.6).as_ivec2();
                ground(p.x, p.y)
            });
            around.into_iter().min().unwrap_or(floor) - height as i32 - ROOF
        };
        // The same for one that a passage leads to.
        let below = |from: Vec2, level: f32, floor: i32, to: Vec2, size: f32| {
            let down = ((from.distance(to) - level) * STEEP) as i32;
            highest(to, size).max(floor - down)
        };

        // A hall, a room to one side of it, and maybe one more, to the other side or farther in.
        let way = to_hall(seed, mouth, inward);
        let far = 17.0 + random(2) * 3.0;
        let is_steep = |far: &f32| highest(at + way * *far, random(7)) < floor - ((far - LEVELS) * STEEP) as i32;
        let far = [far, far + FARTHER / 2.0].into_iter().find(|far| !is_steep(far)).unwrap_or(far + FARTHER);
        let hall = at + way * far;
        let hall_floor = below(at, LEVELS, floor, hall, random(7)).min(floor);
        let side = if random(3) < 0.5 { 1.0 } else { -1.0 };
        let second = hall + turned(side * (0.5 + random(4) * 0.5)) * (14.0 + random(5) * 3.0);
        let both = 2.0 * LEVELS;
        let second_floor = below(hall, both, hall_floor, second, random(8)).min(hall_floor + step(6));
        let way_in = Part::tunnel([at, hall], [floor, hall_floor], 4.0, 5.0);
        let mut parts = vec![
            Part { level: [0.0, (far - (floor - hall_floor) as f32 / STEEP).max(LEVELS)], ..way_in },
            room(0, hall, hall_floor, random(7)),
            Part::tunnel([hall, second], [hall_floor, second_floor], 3.5, 4.0),
            room(1, second, second_floor, random(8)),
        ];
        let more = match random(9) {
            r if r < 0.35 => Some((hall, hall_floor, -side * (0.7 + random(10) * 0.4))),
            r if r < 0.7 => Some((second, second_floor, side * (random(10) * 0.6 - 0.5))),
            _ => None,
        };
        if let Some((from, from_floor, turn)) = more {
            let (third, size) = (from + turned(turn) * (13.0 + random(11) * 2.0), random(13) * 0.6);
            let third_floor = below(from, both, from_floor, third, size).min(from_floor + step(12));
            parts.push(Part::tunnel([from, third], [from_floor, third_floor], 3.5, 4.0));
            parts.push(room(2, third, third_floor, size));
        }
        Self { mouth: IVec3::new(mouth.x, floor, mouth.y), parts }
    }

    /// What's hollow of it in the land that's there. `None` if water would run in, or if hardly any of it is under the ground.
    fn hollows(&self, seed: u32) -> Option<HashMap<(i32, i32), Hollow>> {
        let mouth = (self.mouth.x, self.mouth.z);
        let mut hollows: HashMap<(i32, i32), Hollow> = HashMap::default();
        let mut in_way: HashSet<(i32, i32)> = HashSet::default();
        // Where one walks, whatever room that leads through.
        let mut paths: HashMap<(i32, i32), i32> = HashMap::default();
        for (i, part) in self.parts.iter().enumerate() {
            for at in part.columns(part.reach()) {
                let Some((floor, ceiling)) = part.hollow(seed, at.0, at.1) else { continue };
                let hollow = hollows.entry(at).or_insert(Hollow { floor, ceiling, open: false, dark: false });
                hollow.floor = hollow.floor.min(floor);
                hollow.ceiling = hollow.ceiling.max(ceiling);
                if i == 0 {
                    in_way.insert(at);
                }
                let (far, level) = part.middle(Vec2::new(at.0 as f32, at.1 as f32));
                if part.lobes.is_empty() && far <= part.kept() {
                    let path = paths.entry(at).or_insert(level as i32);
                    *path = (*path).min(level as i32);
                }
            }
        }
        // Rubble lies by the way in, where that comes down into the hall.
        let way_in = &self.parts[0];
        for (at, hollow) in &mut hollows {
            let (far, level) = way_in.middle(Vec2::new(at.0 as f32, at.1 as f32));
            let rubble = level as i32 - (far - way_in.kept()).ceil().max(0.0) as i32;
            hollow.floor = paths.get(at).copied().unwrap_or(hollow.floor.max(rubble));
            hollow.ceiling = hollow.ceiling.max(paths.get(at).map_or(i32::MIN, |floor| floor + 3));
        }
        let is_mouth = |at: &(i32, i32)| {
            in_way.contains(at) && Vec2::new(at.0 as f32, at.1 as f32).distance(way_in.ends[0]) < OPEN
        };
        hollows.retain(|at, hollow| hollow.fit(seed, *at, is_mouth(at)));
        // Only the mouth is a hole in the ground, and nothing past it.
        let mut open = hollows.clone();
        open.retain(|_, h| h.open);
        keep_reached(&mut open, mouth);
        hollows.retain(|at, h| !h.open || open.contains_key(at));
        keep_reached(&mut hollows, mouth);
        hollows.get(&mouth)?;
        // There's nothing to hold on to out in the open.
        let high = hollows.values().map(|h| h.ceiling).max()? + 1;
        let around =
            hollows.keys().flat_map(|&(x, z)| AROUND.map(|(dx, dz)| (x + dx, z + dz)).into_iter().chain([(x, z)]));
        let around: HashSet<_> = around.collect();
        let outside = around.iter().map(|&at| (at, [bare_ground(seed, at.0, at.1) + 1, high]));
        let spans: Vec<_> = hollows.iter().map(|(&at, h)| (at, [h.floor, h.ceiling])).chain(outside).collect();
        for (at, y) in loose(spans.into_iter()) {
            if let Some(h) = hollows.get_mut(&at).filter(|h| h.ceiling == y - 1) {
                (h.ceiling, h.open) = (y, h.open || bare_ground(seed, at.0, at.1) <= y);
            }
        }
        // Where a roof fell in farther back, trees could be over it.
        if hollows.iter().any(|(at, h)| h.open && !is_mouth(at)) {
            return None;
        }
        // A lake or river over a roof stays where it is, but not beside what's open.
        let is_open = |(x, z): (i32, i32), h: &Hollow| {
            h.open || AROUND.iter().any(|(dx, dz)| solid_ground(seed, x + dx, z + dz) < h.ceiling)
        };
        let open = hollows.iter().filter(|(at, h)| is_open(**at, h)).map(|(at, _)| *at);
        let is_wet = |(x, z): (i32, i32)| {
            generate::is_wet(seed, x, z)
                || AROUND.iter().any(|(dx, dz)| generate::has_water(seed, x + dx, z + dz))
                || generate::under_bridge(seed, x, z).is_some()
        };
        if open.into_iter().any(is_wet) {
            return None;
        }
        find_dark(&mut hollows, mouth);
        (hollows.values().filter(|h| h.dark).count() >= FEWEST).then_some(hollows)
    }
}

/// The y of the highest ground block that nothing is open under: under a bridge of rock, that's the one below.
fn solid_ground(seed: u32, x: i32, z: i32) -> i32 {
    generate::under_bridge(seed, x, z).map_or_else(|| bare_ground(seed, x, z), |[low, _]| low - 1)
}

impl Hollow {
    /// Make room for a roof over it, and walls beside it. Returns whether there's any left. Only where it `may_open`, it's open
    /// if there isn't enough ground for that.
    fn fit(&mut self, seed: u32, (x, z): (i32, i32), may_open: bool) -> bool {
        let here = solid_ground(seed, x, z);
        // One may come in from the side by the mouth.
        let walls = AROUND
            .iter()
            .map(|(dx, dz)| solid_ground(seed, x + dx, z + dz))
            .min()
            .filter(|_| !may_open)
            .unwrap_or(here);
        let ceiling = self.ceiling.min(here - ROOF).min(walls);
        // It may be low there anyway, as by the walls.
        let least = if may_open { ENTRY.min(self.ceiling - self.floor + 1) } else { 2 };
        if ceiling - self.floor + 1 >= least {
            self.ceiling = ceiling;
            return true;
        }
        self.open = may_open && here >= self.floor - 1;
        self.ceiling = self.ceiling.max(here);
        self.open
    }
}

/// Leave rock in all the columns that one can't walk to from here.
fn keep_reached(hollows: &mut HashMap<(i32, i32), Hollow>, from: (i32, i32)) {
    let mut seen = HashSet::from_iter([from]);
    let mut next = vec![from];
    while let Some(p) = next.pop() {
        let Some(&here) = hollows.get(&p) else { continue };
        for to in AROUND.map(|(dx, dz)| (p.0 + dx, p.1 + dz)) {
            if hollows.get(&to).is_some_and(|h| here.leads_to(h)) && seen.insert(to) {
                next.push(to);
            }
        }
    }
    hollows.retain(|at, _| seen.contains(at));
}

/// The rock that would fall from over what's hollow, by the lowest and highest y of that: what's too far from rock that has
/// something under it. The lowest is first.
pub(crate) fn loose(hollow: impl Iterator<Item = ((i32, i32), [i32; 2])>) -> Vec<((i32, i32), i32)> {
    let mut layers: BTreeMap<i32, HashSet<(i32, i32)>> = BTreeMap::new();
    for (at, [low, high]) in hollow {
        (low..=high).for_each(|y| _ = layers.entry(y).or_default().insert(at));
    }
    let (Some((&low, _)), Some((&high, _))) = (layers.first_key_value(), layers.last_key_value()) else {
        return Vec::new();
    };
    let mut loose = Vec::new();
    let mut under = HashSet::default();
    for y in low..=high + 1 {
        let mut here = layers.remove(&y).unwrap_or_default();
        let falls = too_far(&under, &here);
        here.extend(&falls);
        loose.extend(falls.into_iter().map(|at| (at, y)));
        under = here;
    }
    loose
}

/// The columns where rock in a layer would fall, by where that and the layer under it are hollow.
fn too_far(under: &HashSet<(i32, i32)>, here: &HashSet<(i32, i32)>) -> Vec<(i32, i32)> {
    let mut hanging: Vec<_> = under.difference(here).copied().collect();
    let mut held: HashSet<_> = HashSet::default();
    for step in 0..stress::REACH {
        let is_held = |at: &(i32, i32)| {
            let mut beside = AROUND.iter().map(|(dx, dz)| (at.0 + dx, at.1 + dz));
            beside.any(|at| if step == 0 { !under.contains(&at) && !here.contains(&at) } else { held.contains(&at) })
        };
        let (next, rest): (Vec<_>, Vec<_>) = hanging.into_iter().partition(is_held);
        (hanging, held) = (rest, next.into_iter().collect());
    }
    hanging
}

/// Whether one can walk away from the mouth, and back.
fn has_way_out(seed: u32, mouth: IVec3, hollows: &HashMap<(i32, i32), Hollow>) -> bool {
    let mut seen = HashSet::from_iter([(mouth.x, mouth.z)]);
    let mut queue = VecDeque::from([(mouth.x, mouth.z, mouth.y - 1)]);
    while let Some((x, z, y)) = queue.pop_front() {
        if (x - mouth.x).abs().max((z - mouth.z).abs()) >= WAY_OUT {
            return true;
        }
        for (x, z) in AROUND.map(|(dx, dz)| (x + dx, z + dz)) {
            let next = match hollows.get(&(x, z)) {
                Some(hollow) if hollow.open => generate::ground(seed, x, z).min(hollow.floor - 1),
                Some(_) => continue,
                None => generate::ground(seed, x, z),
            };
            if (next - y).abs() <= 1 && seen.insert((x, z)) {
                queue.push_back((x, z, next));
            }
        }
    }
    false
}

/// What the floor of a cave is made of, and what lies on it, but for fungi: see `dark`. In some, it's mostly mud.
pub(crate) fn floor(seed: u32, x: i32, z: i32, muddy: bool) -> (Block, Option<Block>) {
    if muddy {
        let mud = noise_over(seed ^ 0xCAF, x as f32, z as f32, 9.0) > -0.2;
        return (if mud { Block::Mud } else { Block::Stone }, None);
    }
    let gravel = noise_over(seed ^ 0xCAF, x as f32, z as f32, 5.0) > 0.15;
    let chance = if gravel { 0.1 } else { 0.03 };
    let pebbles = place_hash01(seed ^ 0xCAB, x, z) < chance;
    (if gravel { Block::Gravel } else { Block::Stone }, pebbles.then_some(Block::Pebbles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_fall_is_only_what_is_far_from_walls_or_hangs() {
        let square = |wide: i32| (0..wide).flat_map(|x| (0..wide).map(move |z| (x, z))).collect::<HashSet<_>>();
        let none = HashSet::default();
        let reach = stress::REACH;
        assert!(too_far(&square(2 * reach), &none).is_empty());
        assert_eq!(too_far(&square(2 * reach + 1), &none), [(reach, reach)]);
        // A bump in the ceiling.
        let around: HashSet<_> = square(3).into_iter().filter(|&at| at != (1, 1)).collect();
        assert_eq!(too_far(&square(3), &around), [(1, 1)]);
    }

    #[test]
    fn a_bump_in_a_ceiling_is_loose_with_all_of_it_that_hangs() {
        // Two high, over the middle of a room, with a layer that's as low beside it only further up.
        let room = (0..3).flat_map(|x| (0..3).map(move |z| (x, z)));
        let spans = room.map(|at| (at, [0, if at == (1, 1) { 2 } else { 4 }]));
        assert_eq!(loose(spans), [((1, 1), 3), ((1, 1), 4)]);
    }

    #[test]
    fn rooms_are_level_in_the_middle_and_uneven_by_the_walls() {
        let columns = || (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z)));
        let (mut floors, mut ceilings) = (0, 0);
        for seed in 0..20 {
            let room = Part::room(Vec2::ZERO, 60, 5.0, 5.0, |i| place_hash01(seed, i as i32, 0));
            let of = |(x, z): (i32, i32)| room.hollow(seed, x, z);
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z)));
            assert!(around.filter_map(of).filter(|h| h.0 == 60 && h.1 > 62).count() == 9, "one can lie there");
            let all: Vec<_> = columns().filter_map(of).collect();
            let distinct = |of: fn(&(i32, i32)) -> i32| all.iter().map(of).collect::<HashSet<_>>().len();
            floors += distinct(|h| h.0);
            ceilings += distinct(|h| h.1);
        }
        assert!(floors >= 20 * 2 && ceilings >= 20 * 3, "they're boxes: {floors}, {ceilings}");
    }

    /// Its shape in even land that rises this much for each block along x.
    fn shape(seed: u32, rises: f32) -> Shape {
        Shape::new(seed, IVec2::new(7, 9), move |x, _| 80 + (x as f32 * rises) as i32)
    }

    #[test]
    fn one_goes_straight_into_a_slope_and_down_where_it_is_flat() {
        for seed in 0..50 {
            let (flat, steep) = (shape(seed, 0.0), shape(seed, 1.5));
            let hall = |shape: &Shape| shape.parts[1].floors[0] - shape.mouth.y;
            assert_eq!(hall(&steep), 0);
            assert!((-15..-5).contains(&hall(&flat)), "{}", hall(&flat));
            assert!(steep.parts[1].ends[0].x > 15.0, "that's uphill");
            for shape in [flat, steep] {
                for part in shape.parts.iter().filter(|part| part.lobes.is_empty()) {
                    let floors = (0..100).map(|i| part.middle(part.ends[0].lerp(part.ends[1], i as f32 / 99.0)).1);
                    let floors: Vec<_> = floors.collect();
                    assert!(floors.windows(2).all(|two| (two[0] - two[1]).abs() <= 1.0), "{floors:?}");
                }
            }
        }
    }

    #[test]
    fn none_reaches_farther_than_they_are_looked_for() {
        for (seed, rises) in (0..500).flat_map(|seed| [(seed, 0.0), (seed, 0.4)]) {
            let shape = shape(seed, rises);
            let mouth = shape.mouth.xz().as_vec2();
            for part in &shape.parts {
                let far = (part.ends[1] - mouth).abs().max_element() + part.reach();
                assert!(far <= REACH as f32, "seed {seed}: {far}");
            }
        }
    }

    #[test]
    fn it_is_only_open_where_the_ground_is_low() {
        for cave in (0..400).filter_map(|i| find(1, i % 20, i / 20)) {
            for ((x, z), hollow) in cave.hollows.iter().filter(|(_, h)| h.open) {
                let over = bare_ground(1, *x, *z) - hollow.floor;
                assert!(over <= ENTRY + ROOF + 1, "{over} blocks over {x} {z}, of {}", cave.mouth);
            }
        }
    }

    #[test]
    fn no_trees_grow_in_mouths() {
        let caves = (0..400).filter_map(|i| find(1, i % 20, i / 20));
        let open = caves.flat_map(|cave| cave.hollows.into_iter().filter(|(_, h)| h.open).map(|(at, _)| at));
        let open: Vec<_> = open.collect();
        assert!(open.len() > 100, "{}", open.len());
        let bad: Vec<_> = open.iter().filter(|(x, z)| !opens_at(1, *x, *z)).collect();
        assert!(bad.is_empty(), "{} of {}: {bad:?}", bad.len(), open.len());
    }

    #[test]
    fn one_can_walk_there_and_stand_in_the_first_and_last_room() {
        for cave in (0..200).filter_map(|i| find(1, i % 20, i / 20)) {
            assert!(has_way_out(1, cave.mouth, &cave.hollows));
            for at in [cave.hall, cave.back] {
                assert!(cave.hollows.get(&(at.x, at.z)).is_some_and(|h| !h.open && h.floor == at.y), "{at}");
            }
        }
    }

    #[test]
    fn no_boulder_is_cut_through_by_a_mouth() {
        let caves = (0..200).filter_map(|i| find(1, i % 20, i / 20));
        let mut open = caves.flat_map(|cave| cave.hollows.into_iter().filter(|(_, h)| h.open).map(|(at, _)| at));
        assert!(open.all(|(x, z)| generate::boulder_at(1, x, z).is_none()));
    }

    #[test]
    fn nobody_starts_in_a_mouth() {
        assert!((0..500).all(|seed| !opens_at(seed, START.x, START.y)));
    }

    #[test]
    fn what_one_cannot_walk_to_is_left_out() {
        let of = |floor: i32| Hollow { floor, ceiling: floor + 3, open: false, dark: false };
        let mut hollows = HashMap::from_iter([((0, 0), of(5)), ((1, 0), of(6)), ((2, 0), of(8)), ((5, 0), of(5))]);
        keep_reached(&mut hollows, (0, 0));
        assert!(hollows.len() == 2 && hollows.contains_key(&(1, 0)));
    }
}
