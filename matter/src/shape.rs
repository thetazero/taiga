//! How much of its cell each block fills, to the eye: what's drawn, outlined and pointed at.

use crate::FLAT_SIDES;
use crate::block::{AXLE, Bed, Stairs, THIN_LOG, Torch, Turner};
use crate::chairs::SEAT;
use crate::digging::INGOTS;
use crate::driving::driven_from;
use crate::noise::place_hash01;
use crate::rails::{RAIL, Route, Track};
use crate::signs::Sign;
use crate::torches::TorchKind;
use crate::{Berry, Block, Bush};
use glam::{IVec3, Mat3, Vec2, Vec3};
use std::f32::consts::TAU;

/// A box, from corner to corner. From the corner of its cell, unless it says otherwise.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub min: Vec3,
    pub max: Vec3,
    /// Whether some snow lies on top of it when there's snow around it.
    pub capped: bool,
}

/// How high the snow on top of a part is.
pub const CAP: f32 = 0.06;
/// How high the bar of a rack is.
pub const BAR: f32 = 0.86;
/// How far from its middle each upright picture of a plant reaches, along x and z.
pub const CROSS: f32 = 0.45;

impl Part {
    pub const CELL: Self = Self::new(Vec3::ZERO, Vec3::ONE);

    const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max, capped: false }
    }

    /// Between any two opposite corners.
    pub fn between(a: Vec3, b: Vec3) -> Self {
        Self::new(a.min(b), a.max(b))
    }

    /// What's just big enough for both.
    pub fn around(self, other: Self) -> Self {
        Self::new(self.min.min(other.min), self.max.max(other.max))
    }

    pub fn moved(self, by: Vec3) -> Self {
        Self { min: self.min + by, max: self.max + by, ..self }
    }

    /// How far along a ray it begins, and along which axis. None, if that's inside of it.
    pub fn hit(self, from: impl Into<Vec3>, direction: Vec3) -> Option<(f32, Option<usize>)> {
        let from = from.into();
        let (a, b) = ((self.min - from) / direction, (self.max - from) / direction);
        let (nearest, farthest) = (a.min(b), a.max(b));
        let at = nearest.max_element();
        if farthest.min_element() < at.max(0.0) {
            return None;
        }
        Some(if at < 0.0 { (0.0, None) } else { (at, (0..3).find(|&i| nearest[i] == at)) })
    }
}

/// Parts of a block and the layers of snow around it.
pub fn in_snow(mut parts: Vec<Part>, layers: u8) -> Vec<Part> {
    if layers > 0 {
        for part in parts.iter_mut().filter(|part| part.capped) {
            part.max.y += CAP;
        }
        let top = f32::from(layers) / 8.0;
        parts.retain(|part| part.max.y > top);
        let snow = Part::new(Vec3::ZERO, Vec3::new(1.0, top, 1.0));
        // Unless it's all inside of something, like low ice.
        if !parts.iter().any(|part| part.around(snow) == Part { capped: false, ..*part }) {
            parts.push(snow);
        }
    }
    parts
}

/// Whether there's no room around a block in its cell, by itself.
pub fn fills_cell(block: Block) -> bool {
    /// How far from the sides it may still be, as crates are.
    const NEARLY: f32 = 0.02;
    let is_whole = |part: &Part| part.min.max_element() <= NEARLY && part.max.min_element() >= 1.0 - NEARLY;
    parts(block, IVec3::ZERO, |_| Block::Air).iter().any(is_whole)
}

/// The parts of a block at a position. `next` is the block that's some way from it. New blocks fill their cell until
/// it's said here that they don't, and a test compares that with how they're drawn.
pub fn parts(block: Block, at: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let block = block.in_spruce();
    match block {
        Block::Air | Block::Water | Block::ThinIce => vec![],
        _ if block.is_litter() => vec![],
        Block::Fence => fence(next),
        _ if block.is_brick_wall() => brick_wall(next),
        Block::Gate | Block::OpenGate => gate(block == Block::OpenGate, next),
        Block::Rack => rack(next),
        _ if block.is_table() => table(next),
        _ if let Some(back) = block.shelf() => shelf(back, next),
        _ if let Some(stairs) = block.stairs() => Steps::new(stairs, next).parts().into_iter().flatten().collect(),
        _ if block.is_slab() => vec![slab(block)],
        _ if block.is_dug_out() => mound(block == Block::Mound, at, next),
        Block::Stump => stump(),
        _ if block.is_roots() => roots(at, next),
        Block::Mill => mill(driven_from(block, next).is_some()),
        Block::Pot => pot(),
        _ if block.is_lantern() => pale_lantern(),
        _ if block.is_heart() => heart(),
        Block::DragonNest | Block::DragonNest1 => {
            dragon_nest().into_iter().chain(dragon_eggs(block.eggs().unwrap_or(0))).collect()
        }
        _ if block.is_nest() => nest().into_iter().chain(eggs(block.eggs().unwrap_or(0))).collect(),
        _ if let Some(combs) = block.combs() => {
            let (body, combs) = if block.is_beehive() { beehive(combs) } else { hive(combs, next) };
            body.into_iter().chain(combs).collect()
        }
        // Its corners. The boards between them are a bit further in.
        Block::Crate
        | Block::Chest
        | Block::StoneChest
        | Block::IronBoundChest
        | Block::OldChest
        | Block::ForemansChest
        | Block::StoneCrate
        | Block::IronBoundCrate => {
            vec![Part::new(Vec3::new(0.01, 0.0, 0.01), Vec3::splat(0.99))]
        }
        Block::SpiderEggs => spider_eggs(at),
        Block::BoneHeap => bone_heap(at),
        Block::AshHeap => ash_heap(at).into_iter().chain(bone_heap(at).split_off(7)).collect(),
        Block::BonesWithHelmet => {
            let bones = bone_heap(at);
            let helmet = bones.last().map(helmet_on);
            bones.into_iter().chain(helmet.into_iter().flatten()).collect()
        }
        _ if block.ingots().is_some() => ingots(),
        _ if let Some(count) = block.cones() => cones(count, at),
        Block::Web => vec![Part::new(Vec3::ZERO, Vec3::ONE)],
        _ if block.torch().is_some() => block.torch().into_iter().map(torch).collect(),
        _ if block.is_campfire() => campfire(at),
        _ if let Some(axis) = block.rails() => rails(&Track::new(axis, next)),
        Block::Rug => rug(next),
        _ if block.is_animal_bed() => {
            animal_bed(block.large_bed()).into_iter().chain(eggs_on_straw(block.eggs().unwrap_or(0))).collect()
        }
        _ if let Some(turner) = block.turner() => vec![self::turner(turner, block.axis() == IVec3::X)],
        _ if let Some(on) = block.ladder() => ladder(on, next(IVec3::Y).ladder() == Some(on)),
        _ if let Some(on) = block.antlers() => antlers(on),
        _ if let Some(on) = block.tooth() => tooth(on),
        _ if let Some(back) = block.chair() => chair(back),
        _ if let Some(sign) = block.sign() => self::sign(sign),
        _ if block.is_door() => door(block, next),
        Block::Flap => {
            let flap = Flap::new(next);
            flap.frame().into_iter().chain(flap.strips()).collect()
        }
        _ if let Some(trapdoor) = block.trapdoor() => vec![trapdoor.part()],
        _ if let Some(door) = block.forge_door().filter(|d| d.open) => door.parts().to_vec(),
        _ if block.is_thin_log() => {
            let log = Part::new(block.inset(), 1.0 - block.inset());
            std::iter::once(log).chain(arms(block, next).into_iter().map(|arm| arm.2)).collect()
        }
        _ if block.is_plant() => {
            let parts = vec![plant(block, at, next(IVec3::Y))];
            in_snow(parts, block.snowy_grass().unwrap_or(0))
        }
        _ => match block.bed() {
            Some(bed) => self::bed(bed),
            None => vec![Part::new(Vec3::ZERO, Vec3::new(1.0, block.height(), 1.0))],
        },
    }
}

/// How far apart rails are, from middle to middle, and how wide one is. Then how high what they lie on is.
const GAUGE: f32 = 0.62;
const RAIL_WIDE: f32 = 0.08;
const TIE: f32 = 0.06;

/// A box that's turned, from the corner of its cell.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub middle: Vec3,
    /// Along its sides. The last is along the rails.
    pub half: Vec3,
    pub turn: Mat3,
    pub is_rail: bool,
}

/// How far from the middle of the track the inside of wheels is, and the outside: other rails have a gap for that.
const WHEELS: [f32; 2] = [0.2, 0.28];
/// How close rails are to each other that are the same one.
const SAME: f32 = 0.03;
/// Pieces of rail that would be shorter than this are left out.
const SHORTEST: f32 = 0.06;
/// How many pieces a rail is made of at junctions, where some are left out.
const PIECES: usize = 48;

/// How far a place is from the middle of a route, if it's beside that.
fn beside(route: &Route, p: Vec3) -> Option<f32> {
    let from = (p - 0.5).with_y(0.0);
    if !route.is_bend() {
        // One that only gets to the middle of others isn't beyond that.
        let is_there = route.legs[1].to.is_some() || from.dot(route.legs[0].way.as_vec3()) > 0.0;
        return is_there.then(|| from.cross(route.legs[0].way.as_vec3()).length());
    }
    let [a, b] = route.legs.map(|leg| leg.way.as_vec3());
    let from = from - (a + b) / 2.0;
    (from.dot(a) <= 0.0 && from.dot(b) <= 0.0).then(|| (from.length() - 0.5).abs())
}

/// Whether a rail of one of the routes is there at a place on it.
fn has_rail(p: Vec3, n: usize, routes: &[Route]) -> bool {
    let corner = (routes[n].legs[0].way + routes[n].legs[1].way).as_vec3() / 2.0;
    let is_outer = (p - 0.5 - corner).with_y(0.0).length() > 0.5;
    // It's only up to the line that it meets.
    let is_to_side = routes.len() > 1 && routes[n].legs[1].to.is_none();
    routes.iter().enumerate().filter(|&(other, _)| other != n).all(|(other, route)| {
        let Some(far) = beside(route, p) else { return true };
        if is_to_side {
            return far >= WHEELS[1];
        }
        // Two curves only cross each other at the far side, where gaps for both would leave nothing.
        let is_gap = (WHEELS[0]..WHEELS[1]).contains(&far) && !(route.is_bend() && routes[n].is_bend());
        // They start out as the same rail. Of two curves, the inner one's is there all the way.
        let yields = if route.is_bend() && routes[n].is_bend() { is_outer } else { other < n };
        let is_same = yields && (far - GAUGE / 2.0).abs() < SAME;
        !is_gap && !is_same
    })
}

/// Rails, and the ties under them.
pub fn beams(track: &Track) -> Vec<Beam> {
    let mut beams = Vec::new();
    let routes = track.routes();
    for (n, route) in routes.iter().enumerate() {
        for leg in 0..2 {
            if routes.len() > 1 && route.legs[leg].to.is_none() {
                continue;
            }
            // Not quite at the edge, where the sides of snow are.
            let end = if route.legs[leg].to.is_some() { 0.5 } else { 0.48 };
            for side in [-1.0, 1.0] {
                let out = |i: usize| i as f32 * end / PIECES as f32;
                let at = |out: f32| route.place(leg, out) + route.way(leg, out).cross(Vec3::Y) * side * GAUGE / 2.0;
                let is_there = |&i: &usize| has_rail(at((out(i) + out(i + 1)) / 2.0), n, &routes);
                let there: Vec<_> = (0..PIECES).filter(is_there).collect();
                for run in there.chunk_by(|a, b| a + 1 == *b) {
                    let (from, to) = (run[0], run[run.len() - 1] + 1);
                    if at(out(from)).distance(at(out(to))) < SHORTEST {
                        continue;
                    }
                    // In pieces, which are short enough to look like they're bent.
                    let longest = if route.is_bend() { PIECES / 3 } else { PIECES };
                    for a in (from..to).step_by(longest) {
                        beams.push(rail(at(out(a)), at(out(to.min(a + longest))), n));
                    }
                }
            }
            // Others at a junction lie on those of the line that goes through, until they go up from it.
            let outs: &[f32] = match n {
                0 => &[0.125, 0.375],
                _ if route.legs[leg].goes_up() && !route.is_bend() => &[0.375],
                _ => &[],
            };
            for &out in outs {
                let way = route.way(leg, out);
                let along = (way + Vec3::Y * route.slope(leg)).normalize();
                let right = way.cross(Vec3::Y);
                let turn = Mat3::from_cols(right, right.cross(along), -along);
                let half = Vec3::new(0.46, TIE / 2.0, 0.06);
                let middle = route.place(leg, out) + turn.y_axis * TIE / 2.0;
                beams.push(Beam { middle, half, turn, is_rail: false });
            }
        }
    }
    beams
}

/// What's pointed at of what turns, however far around it is: of a wheel, what's in the cell in its middle.
fn turner(turner: Turner, along_x: bool) -> Part {
    let (across, thick) = match turner {
        Turner::Axle => (AXLE / 2.0 * std::f32::consts::SQRT_2, 0.5),
        Turner::WaterWheel => (0.5, 0.37),
        Turner::Windmill => (0.5, 0.25),
        // All of its cell, though it isn't a `Block::turner`.
        Turner::Engine(_) => (0.5, 0.5),
    };
    let half = turned(Vec3::new(thick, across, across), along_x);
    Part::new(0.5 - half, 0.5 + half)
}

/// A piece of rail of one of the routes, between places on the ground.
fn rail(a: Vec3, b: Vec3, route: usize) -> Beam {
    let along = (b - a).normalize();
    let right = along.cross(Vec3::Y).normalize();
    let turn = Mat3::from_cols(right, right.cross(along), -along);
    // Those of others are a bit lower, so that they don't flicker where they cross.
    let low = route as f32 * 0.004;
    let half = Vec3::new(RAIL_WIDE / 2.0, (RAIL - TIE - low) / 2.0, a.distance(b) / 2.0);
    let up = turn.y_axis * ((RAIL + TIE - low) / 2.0);
    Beam { middle: (a + b) / 2.0 + up, half, turn, is_rail: true }
}

/// All of them, or a part of it at a time up a slope.
fn rails(track: &Track) -> Vec<Part> {
    let part = |beam: &Beam| {
        let [a, b, c] = [beam.turn.x_axis, beam.turn.y_axis, beam.turn.z_axis].map(Vec3::abs);
        let reach = a * beam.half.x + b * beam.half.y + c * beam.half.z;
        Part::new(beam.middle - reach, beam.middle + reach)
    };
    let beams = beams(track);
    if track.is_level() {
        return beams.iter().map(part).reduce(Part::around).into_iter().collect();
    }
    beams.iter().map(part).collect()
}

/// The shape of stairs: half of them is whole, and the other half only where they're as high as a block. They turn a
/// corner with those of any material that they meet, the same way up.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Steps {
    pub stairs: Stairs,
    pub corner: Option<Corner>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Corner {
    /// Which way those go up that they meet.
    pub side: IVec3,
    /// Whether they're high on both sides, rather than only where those meet.
    pub inner: bool,
}

impl Steps {
    /// `next` is the block that's some way from them.
    pub fn new(stairs: Stairs, next: impl Fn(IVec3) -> Block) -> Self {
        let meets = |to: IVec3, inner: bool| {
            let there = |to| next(to).stairs();
            let side = there(to).filter(|s| s.upside_down == stairs.upside_down)?.way;
            // Not where they just go on, past the end of others.
            let goes_on = there(if inner { side } else { -side }) == Some(stairs);
            (side.dot(stairs.way) == 0 && !goes_on).then_some(Corner { side, inner })
        };
        Self { stairs, corner: meets(stairs.way, false).or_else(|| meets(-stairs.way, true)) }
    }

    /// Those that are high where these are low.
    fn opposite(self) -> Self {
        Self {
            stairs: Stairs { way: -self.stairs.way, ..self.stairs },
            corner: self.corner.map(|c| Corner { side: -c.side, inner: !c.inner }),
        }
    }

    /// Where they're as high as a block, seen from above.
    fn high(self) -> [Option<Part>; 2] {
        // The part of a cell that's that way from its middle.
        let towards = |way: IVec3| {
            let half = way.as_vec3() / 2.0;
            Part::new(half.max(Vec3::ZERO), Vec3::ONE + half.min(Vec3::ZERO))
        };
        let way = self.stairs.way;
        match self.corner {
            None => [Some(towards(way)), None],
            Some(Corner { side, inner: false }) => [Some(towards(way + side)), None],
            Some(Corner { side, inner: true }) => [Some(towards(way)), Some(towards(side - way))],
        }
    }

    /// Whether they're as high as a block at a point in their cell.
    pub fn is_high(self, at: Vec3) -> bool {
        let within = |part: Part| at.x >= part.min.x && at.x < part.max.x && at.z >= part.min.z && at.z < part.max.z;
        self.high().into_iter().flatten().any(within)
    }

    pub fn parts(self) -> [Option<Part>; 3] {
        let (whole, rest) = if self.stairs.upside_down { (0.5, 0.0) } else { (0.0, 0.5) };
        let half = |part: Part, bottom: f32| Part::new(part.min.with_y(bottom), part.max.with_y(bottom + 0.5));
        let capped = !self.stairs.upside_down;
        let [a, b] = self.high().map(|high| high.map(|part| Part { capped, ..half(part, rest) }));
        [Some(half(Part::CELL, whole)), a, b]
    }

    /// What's left open of the cell.
    pub fn open(self) -> impl Iterator<Item = Part> {
        self.opposite().parts().into_iter().skip(1).flatten().map(|part| Part { capped: false, ..part })
    }
}

/// The half of its cell that a slab fills.
pub fn slab(block: Block) -> Part {
    let bottom = if block.is_top_slab() { 0.5 } else { 0.0 };
    Part::new(Vec3::Y * bottom, Vec3::new(1.0, bottom + 0.5, 1.0))
}

/// The parts of a torch: its stick, and the bark around its end. They're from the middle of its bottom, upright.
const TORCH: [(Vec3, Vec3); 2] = [
    (Vec3::new(-0.045, 0.0, -0.045), Vec3::new(0.045, 0.4, 0.045)),
    (Vec3::new(-0.075, 0.36, -0.075), Vec3::new(0.075, 0.6, 0.075)),
];
/// Of a candle: its wax or tallow, and the wick.
const CANDLE: [(Vec3, Vec3); 2] = [
    (Vec3::new(-0.05, 0.0, -0.05), Vec3::new(0.05, 0.3, 0.05)),
    (Vec3::new(-0.01, 0.3, -0.01), Vec3::new(0.01, 0.34, 0.01)),
];

impl TorchKind {
    pub fn parts(self) -> [(Vec3, Vec3); 2] {
        match self {
            TorchKind::Torch => TORCH,
            TorchKind::Candle | TorchKind::Tallow => CANDLE,
        }
    }

    /// How high its tip is.
    pub fn tip(self) -> f32 {
        self.parts()[1].1.y
    }
}

/// Where the bottom of a torch is in its cell, and how it's turned: it leans away from a wall.
pub fn torch_pose(torch: Torch) -> (Vec3, Mat3) {
    if torch.on.y != 0 {
        return (Vec3::new(0.5, 0.0, 0.5), Mat3::IDENTITY);
    }
    let on = torch.on.as_vec3();
    (Vec3::new(0.5, 0.2, 0.5) + on * 0.44, Mat3::from_axis_angle(on.cross(Vec3::Y), 0.4))
}

/// Round sacs, close together, not the same everywhere.
fn spider_eggs(at: IVec3) -> Vec<Part> {
    let random = |salt: u32| place_hash01(0xE66 ^ salt << 8, at.x, at.z);
    let sac = |i: u32, (x, z): (f32, f32), wide: f32| {
        let (wide, at) = (wide * (0.8 + 0.4 * random(i)), Vec3::new(x, 0.0, z));
        // A lower one that's wider, and a higher one, look round.
        [(wide, 0.12, 0.8), (wide * 0.72, 0.0, 1.0)].map(|(wide, from, to)| {
            let (low, high) = (2.0 * wide * from, 2.2 * wide * to);
            Part::new(at + Vec3::new(-wide, low, -wide), at + Vec3::new(wide, high, wide))
        })
    };
    let sacs = [((0.32, 0.34), 0.16), ((0.72, 0.28), 0.11), ((0.66, 0.68), 0.17), ((0.26, 0.76), 0.1)];
    sacs.into_iter().enumerate().flat_map(|(i, (at, wide))| sac(i as u32, at, wide)).collect()
}

/// A pile of ingots: 5, 4 on those and 3 on top. Each is its foot, and then its top, which is narrower, as they're cast that way.
fn ingots() -> Vec<Part> {
    const ROWS: [u32; 3] = [5, 4, 3];
    const _: () = assert!(ROWS[0] + ROWS[1] + ROWS[2] == INGOTS);
    // Half of how wide and how long one is, how much narrower its top is on each side, how high both are, and how far apart they lie.
    const HALF: Vec2 = Vec2::new(0.085, 0.36);
    const SLOPES: f32 = 0.03;
    const FOOT: f32 = 0.103;
    const HIGH: f32 = 0.171;
    const APART: f32 = 0.193;
    let ingot = |row: usize, i: u32| {
        let middle = Vec2::new(0.5 + (i as f32 - (ROWS[row] - 1) as f32 / 2.0) * APART, 0.5);
        let low = row as f32 * HIGH;
        [(HALF, 0.0, FOOT), (HALF - SLOPES, FOOT, HIGH)].map(|(half, from, to)| {
            let (min, max) = (middle - half, middle + half);
            Part::new(Vec3::new(min.x, low + from, min.y), Vec3::new(max.x, low + to, max.y))
        })
    };
    (0..ROWS.len()).flat_map(|row| (0..ROWS[row]).flat_map(move |i| ingot(row, i))).collect()
}

/// A skull on top of bones that lie every way. Each is a bit off from all others in every direction, so that no sides are in
/// the same plane and flicker: places are on a grid, and all half sizes go into its cells with the same rest.
fn bone_heap(at: IVec3) -> Vec<Part> {
    const GRID: f32 = 0.04;
    // Half of how thick and how long a bone is, and half of how wide the skull is.
    const THIN: f32 = 0.035;
    const LONG: f32 = 0.195;
    const HEAD: f32 = 0.115;
    let random = |salt: u32| place_hash01(0xB07E ^ salt << 8, at.x, at.z);
    // Somewhere this far from the middle, at most.
    let place = |i: u32, salt: u32, far: f32| {
        let cells = ((random(i + salt) - 0.5) * 2.0 * far / GRID).round();
        0.48 + cells * GRID + 0.0036 * i as f32
    };
    let bone = |i: u32| {
        let (x, z) = if random(i + 40) < 0.5 { (LONG, THIN) } else { (THIN, LONG) };
        let low = 0.07 * (i / 4) as f32 + 0.004 * i as f32;
        let (middle, half) = (Vec3::new(place(i, 0, 0.28), low, place(i, 20, 0.28)), Vec3::new(x, 0.0, z));
        Part::new(middle - half, middle + half + Vec3::Y * 0.07)
    };
    let middle = Vec3::new(place(10, 50, 0.12), 0.14, place(10, 51, 0.12));
    let half = Vec3::new(HEAD, 0.0, HEAD);
    let skull = Part::new(middle - half, middle + half + Vec3::Y * 0.24);
    (0..10).map(bone).chain([skull]).collect()
}

/// How many parts of a heap of ashes are the ashes: the first ones. Few bones stick out of those.
pub const ASHES: usize = 3;

fn ash_heap(at: IVec3) -> [Part; ASHES] {
    let off = |salt: u32| (place_hash01(0xA54E ^ salt << 8, at.x, at.z) * 3.0).floor() - 1.0;
    let middle = Vec3::new(8.0 + off(0), 0.0, 8.0 + off(1)) / 16.0;
    // The highest is the narrowest. Each is a bit lower than a layer of snow would be, not to flicker with one.
    [6.0, 4.0, 2.0].map(|half| {
        let out = Vec3::new(half, 0.0, half) / 16.0;
        Part::new(middle - out, middle + out + Vec3::Y * ((8.0 - half) / 32.0 - 0.005))
    })
}

/// How many parts of a heap are its helmet: the last ones.
pub const HELMET_PARTS: usize = 2;

/// The rim and the top of a helmet on a skull that lies there.
fn helmet_on(skull: &Part) -> [Part; HELMET_PARTS] {
    let (low, high) = (skull.min.with_y(skull.max.y - 0.07), skull.max);
    let (out, up) = (Vec3::new(1.0, 0.0, 1.0), Vec3::Y * 0.041);
    [
        Part::new(low - out * 0.055, high.with_y(low.y) + out * 0.055 + up),
        Part::new(low - out * 0.025 + up, high + out * 0.025 + up),
    ]
}

/// Cones that hang on leaves, given what's around those: out of the bottom, and out of the sides, where there's room. They
/// aren't in the way of anything.
pub fn hanging_cones(at: IVec3, around: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let is_free = |to: IVec3| !around(to).is_solid() && !around(to).is_leaves();
    let random = |salt: u32| place_hash01(salt ^ (at.y as u32) << 8, at.x, at.z);
    let cone =
        |middle: Vec3, long: f32| Part::new(middle - Vec3::new(0.08, long, 0.08), middle + Vec3::new(0.08, 0.0, 0.08));
    let mut cones = Vec::new();
    if is_free(IVec3::NEG_Y) {
        for (i, (x, z)) in [(0.25, 0.3), (0.7, 0.65)].into_iter().enumerate() {
            let off = |salt| (random(salt + i as u32) - 0.5) * 0.2;
            cones.push(cone(Vec3::new(x + off(0xC1), 0.02, z + off(0xC3)), 0.28));
        }
    }
    for (i, side) in FLAT_SIDES.into_iter().enumerate().filter(|(_, side)| is_free(*side)) {
        let along = IVec3::new(side.z, 0, side.x).as_vec3() * (random(0xC5 + i as u32) - 0.5) * 0.6;
        let up = 0.45 + 0.4 * random(0xCB + i as u32);
        cones.push(cone(Vec3::new(0.5, up, 0.5) + side.as_vec3() * 0.57 + along, 0.28));
    }
    cones
}

/// Cones that a squirrel hoarded, which lie next to each other and on top, not the same everywhere.
fn cones(count: u8, at: IVec3) -> Vec<Part> {
    let random = |salt: u32| place_hash01(0xC04E ^ salt << 8, at.x, at.z);
    // The middle of each, and whether it lies along x.
    let places =
        [((0.34, 0.0, 0.4), true), ((0.68, 0.0, 0.44), false), ((0.42, 0.0, 0.7), true), ((0.5, 0.15, 0.52), false)];
    let cone = |(i, ((x, y, z), along_x)): (usize, ((f32, f32, f32), bool))| {
        // Not so different that the top of one is level with some layers of snow, which would flicker.
        let size = 0.95 + 0.08 * random(i as u32);
        let turned = if random(i as u32 + 8) < 0.5 { -1.0 } else { 1.0 };
        let middle = Vec3::new(x, y + 0.1 * size, z);
        // How wide it is, from its stalk to its tip.
        let scales = [
            (0.06, -0.17, -0.13),
            (0.1, -0.13, -0.04),
            (0.085, -0.04, 0.0),
            (0.095, 0.0, 0.07),
            (0.065, 0.07, 0.13),
            (0.04, 0.13, 0.18),
        ];
        scales.map(|(half, from, to)| {
            let part = |along: f32, side: f32| {
                let along = along * turned;
                middle + if along_x { Vec3::new(along, side, side) } else { Vec3::new(side, side, along) } * size
            };
            Part::between(part(from, -half), part(to, half))
        })
    };
    places.into_iter().enumerate().take(count.into()).flat_map(cone).collect()
}

/// All around it.
fn torch(torch: Torch) -> Part {
    let (foot, turn) = torch_pose(torch);
    let corners = torch.kind.parts().into_iter().flat_map(|(min, max)| {
        (0..8).map(move |i| Vec3::select(glam::BVec3::new(i & 1 > 0, i & 2 > 0, i & 4 > 0), min, max))
    });
    let part = |p: Vec3| Part::new(p, p);
    corners.map(|p| part(foot + turn * p)).reduce(Part::around).expect("it has corners")
}

/// Grass and reeds, which grow anywhere in their cell.
fn is_loose(block: Block) -> bool {
    block.is_tall_grass()
        || block.snowy_grass().is_some()
        || matches!(block, Block::Sedge | Block::Reeds | Block::ReedsTop)
}

/// How far from the middle of its cell a plant grows.
pub fn plant_shift(block: Block, at: IVec3) -> Vec3 {
    if !is_loose(block) {
        return Vec3::ZERO;
    }
    // Not in rows. Both blocks of it have to meet.
    // Reeds stay in their cell, or they'd hang over the bank.
    let far = if matches!(block, Block::Reeds | Block::ReedsTop) { 0.2 } else { 0.4 };
    let shift = |seed| (place_hash01(seed, at.x, at.z) - 0.5) * far;
    Vec3::new(shift(0x61), 0.0, shift(0x62))
}

/// How high the whole picture of a plant is.
pub fn plant_height(block: Block) -> f32 {
    if is_loose(block) { 1.0 } else { 0.9 }
}

fn plant(block: Block, at: IVec3, above: Block) -> Part {
    // How far from its middle, and how high, its picture is filled, of 8 and 16 pixels.
    let (wide, high) = match block {
        _ if let Some((berry, bush)) = block.bush() => match (berry, bush) {
            (_, Bush::Young) => (4.0, 6.0),
            (Berry::Blueberry, _) | (Berry::Lingonberry, Bush::Dead) => (8.0, 10.0),
            (Berry::Lingonberry, _) => (8.0, 8.0),
            (Berry::Raspberry, _) => (8.0, 14.0),
        },
        Block::Mushroom => (6.0, 10.0),
        Block::CaveFungus => (8.0, 12.0),
        Block::Shrub => (8.0, 6.0),
        Block::Sedge => (7.0, 12.0),
        Block::TallGrass1 => (6.0, 5.0),
        Block::TallGrass2 => (8.0, 10.0),
        Block::TallGrass3 => (7.0, 16.0),
        Block::Buttercup | Block::Harebell => (8.0, 15.0),
        Block::TallGrassTop4 => (6.0, 8.0),
        Block::Reeds => (6.0, 16.0),
        Block::ReedsTop => (6.0, 15.0),
        Block::Barley1 => (6.0, 5.0),
        Block::Barley2 => (7.0, 9.0),
        Block::Barley3 => (7.0, 14.0),
        Block::FrozenBarley => (6.0, 15.0),
        Block::Turnip1 | Block::Cabbage1 => (6.0, 4.0),
        Block::Turnip2 => (6.0, 8.0),
        Block::Cabbage2 => (8.0, 8.0),
        Block::Turnip3 | Block::WildTurnip => (8.0, 12.0),
        Block::FrozenTurnip | Block::Cabbage3 | Block::WildCabbage | Block::FrozenCabbage => (8.0, 10.0),
        Block::RipeCabbage => (8.0, 14.0),
        Block::Flax1 => (6.0, 5.0),
        Block::Flax2 => (7.0, 10.0),
        Block::RipeFlax => (7.0, 16.0),
        Block::FrozenFlax => (7.0, 15.0),
        _ if block.snowy_grass().is_some() && !above.is_grass_top() => (7.0, 16.0),
        _ => (8.0, 16.0),
    };
    let wide = match block {
        // The flat pictures that are seen from above.
        _ if block.is_leafy() => 0.5,
        _ => CROSS * wide / 8.0,
    };
    let high = plant_height(block) * high / 16.0;
    let middle = Vec3::new(0.5, 0.0, 0.5) + plant_shift(block, at);
    Part::new(middle - Vec3::new(wide, 0.0, wide), middle + Vec3::new(wide, high, wide))
}

/// A post, and rails to what's next to it. No top is level with snow around it, which would flicker.
fn fence(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let stacked = next(IVec3::Y).in_spruce() == Block::Fence;
    let top = if stacked { 1.0 } else { 0.97 };
    let post = Part::new(Vec3::new(0.375, 0.0, 0.375), Vec3::new(0.625, top, 0.625));
    let mut parts = vec![Part { capped: !stacked, ..post }];
    for side in FLAT_SIDES {
        let next = next(side);
        if next.in_fence() || next.is_wall() {
            let (side, across) = (side.as_vec3(), (IVec3::ONE - side.abs()).with_y(0).as_vec3() * 0.06);
            for y in [0.33, 0.73] {
                let (a, b) = (Vec3::new(0.5, y, 0.5) + side * 0.125, Vec3::new(0.5, y + 0.15, 0.5) + side * 0.5);
                parts.push(Part { min: a.min(b) - across, max: a.max(b) + across, capped: y > 0.5 });
            }
        }
    }
    parts
}

/// A thick post, and a lower and thinner wall to what's next to it. Where it only runs straight on, and nothing stands
/// on it, there's no post.
fn brick_wall(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let joins = |side: IVec3| next(side).in_fence() || next(side).is_wall();
    let above = next(IVec3::Y);
    // It goes on up to more of it, or holds up what's over it.
    let is_full = above.is_brick_wall() || (above.is_wall() && !above.is_snow());
    // No top is level with snow around it, which would flicker.
    let (post_top, top) = if is_full { (1.0, 1.0) } else { (0.97, 0.86) };
    // How far from the edges of the cell the post and the sides of the wall are.
    let (post, side) = (0.25, 0.3125);
    let part = |x: (f32, f32), z: (f32, f32), top: f32, along_x: bool| {
        let (min, max) = (Vec3::new(x.0, 0.0, z.0), Vec3::new(x.1, top, z.1));
        Part { min: turned(min, along_x), max: turned(max, along_x), capped: !is_full }
    };
    let across = (side, 1.0 - side);
    let [east, west, south, north] = FLAT_SIDES.map(joins);
    let is_straight = east == west && south == north && east != south;
    if is_straight && (above == Block::Air || above.is_brick_wall()) {
        return vec![part((0.0, 1.0), across, top, east)];
    }
    let mut parts = vec![part((post, 1.0 - post), (post, 1.0 - post), post_top, true)];
    for (is_joined, is_far, along_x) in
        [(east, true, true), (west, false, true), (south, true, false), (north, false, false)]
    {
        if is_joined {
            parts.push(part(if is_far { (1.0 - post, 1.0) } else { (0.0, post) }, across, top, along_x));
        }
    }
    parts
}

/// Along x, up, and along z, or with x and z the other way around.
fn turned(v: Vec3, along_x: bool) -> Vec3 {
    if along_x { v } else { Vec3::new(v.z, v.y, v.x) }
}

/// Two posts with a leaf on each, like a fence's rails: closed, or swung out of the way.
fn gate(open: bool, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    // The fence it's in runs along x if that's where most of it is. Or the wall, but snow comes and goes.
    let joins = |side: IVec3| match next(side) {
        next if next.in_fence() => 2,
        next => u8::from(next.is_wall() && !next.is_snow()),
    };
    let along_x = joins(IVec3::X) + joins(IVec3::NEG_X) >= joins(IVec3::Z) + joins(IVec3::NEG_Z);
    let mut parts = Vec::new();
    // From and to where, along the fence, up, and across it.
    let mut add = |along: (f32, f32), up: (f32, f32), across: (f32, f32), capped: bool| {
        let (min, max) = (Vec3::new(along.0, up.0, across.0), Vec3::new(along.1, up.1, across.1));
        parts.push(Part { min: turned(min, along_x), max: turned(max, along_x), capped });
    };
    for far in [false, true] {
        let side = |(a, b): (f32, f32)| if far { (1.0 - b, 1.0 - a) } else { (a, b) };
        // Not quite at the edge, where the sides of snow are.
        add(side((0.005, 0.135)), (0.0, 0.97), (0.41, 0.59), true);
        // How far along the leaf its rails and its end are.
        let leaf = if open { [(0.59, 0.85), (0.85, 0.98)] } else { [(0.135, 0.37), (0.37, 0.49)] };
        for (part, up) in [(leaf[0], (0.33, 0.48)), (leaf[0], (0.73, 0.88)), (leaf[1], (0.33, 0.88))] {
            if open {
                add(side((0.02, 0.12)), up, part, up.1 > 0.5);
            } else {
                add(side(part), up, (0.44, 0.56), up.1 > 0.5);
            }
        }
    }
    parts
}

/// Whether the bar of a rack is along x, rather than z: in line with the racks next to it.
pub fn is_rack_along_x(next: impl Fn(IVec3) -> Block) -> bool {
    let racks = |side: IVec3| [side, -side].into_iter().filter(|&side| next(side).in_spruce() == Block::Rack).count();
    racks(IVec3::X) >= racks(IVec3::Z)
}

/// How high a rug is.
const RUG: f32 = 1.0 / 16.0;
/// How far in each row of pixels begins where a corner of a rug is round, from its edge on, in pixels.
const ROUND: [u8; 4] = [4, 2, 1, 1];

/// Strips from west to east. Those beside it are the same rug, so it's only round at the corners where there are none
/// on either side.
fn rug(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let [east, west, south, north] = FLAT_SIDES.map(|side| next(side) == Block::Rug);
    // Not quite at the edge, where the sides of snow are.
    let edge = |joined: bool| if joined { 0.0 } else { 0.005 };
    let strip = |from: f32, to: f32, inset: [f32; 2]| {
        let (min, max) = (Vec3::new(edge(west) + inset[0], 0.0, from), Vec3::new(1.0 - edge(east) - inset[1], RUG, to));
        Part::new(min, max)
    };
    // At the north, and the same the other way around at the south.
    let rows = ROUND.len() as f32 / 16.0;
    let mut parts = Vec::new();
    for (joined, is_far) in [(north, false), (south, true)] {
        if joined || (west && east) {
            continue;
        }
        let mut row = 0;
        for same in ROUND.chunk_by(|a, b| a == b) {
            let from = if row == 0 { edge(false) } else { row as f32 / 16.0 };
            row += same.len();
            let to = row as f32 / 16.0;
            let inset = [west, east].map(|joined| if joined { 0.0 } else { f32::from(same[0]) / 16.0 });
            parts.push(if is_far { strip(1.0 - to, 1.0 - from, inset) } else { strip(from, to, inset) });
        }
    }
    let end = |joined: bool| if joined || (west && east) { edge(joined) } else { rows };
    parts.push(strip(end(north), 1.0 - end(south), [0.0; 2]));
    parts
}

/// A place in a cell with a wall that's this way: how far out from that, how high, and how far right from the middle.
pub fn out_from(wall: IVec3, out: f32, up: f32, across: f32) -> Vec3 {
    let (way, side) = (wall.as_vec3(), wall.as_vec3().cross(Vec3::Y));
    Vec3::new(0.5, up, 0.5) + way * (0.5 - out) + side * across
}

/// A part from and to such places.
pub fn against(wall: IVec3, out: (f32, f32), up: (f32, f32), across: (f32, f32)) -> Part {
    Part::between(out_from(wall, out.0, up.0, across.0), out_from(wall, out.1, up.1, across.1))
}

/// Two poles and the rungs between them, against a wall. `goes_on` is whether there's more of it above.
fn ladder(on: IVec3, goes_on: bool) -> Vec<Part> {
    let part = |out, up, across| against(on, out, up, across);
    // Its end isn't level with snow around it, which would flicker.
    let top = if goes_on { 1.0 } else { 0.98 };
    let poles = [(-0.38, -0.28), (0.28, 0.38)].map(|across| part((0.02, 0.12), (0.0, top), across));
    let rungs = [0.15, 0.4, 0.65, 0.9].map(|y| part((0.04, 0.1), (y - 0.03, y + 0.03), (-0.28, 0.28)));
    poles.into_iter().chain(rungs).collect()
}

/// What's left of the skull, and on either side of it a flat blade with points along its edge, against a wall.
fn antlers(on: IVec3) -> Vec<Part> {
    let skull = against(on, (0.02, 0.2), (0.06, 0.34), (-0.1, 0.1));
    // Out from the wall, up, and across from the middle.
    const HALF: [[(f32, f32); 3]; 8] = [
        [(0.06, 0.16), (0.22, 0.33), (0.08, 0.22)],
        [(0.08, 0.18), (0.26, 0.7), (0.16, 0.43)],
        [(0.09, 0.17), (0.7, 0.86), (0.17, 0.23)],
        [(0.09, 0.17), (0.7, 0.98), (0.27, 0.33)],
        [(0.09, 0.17), (0.7, 0.92), (0.37, 0.43)],
        [(0.09, 0.17), (0.56, 0.62), (0.43, 0.49)],
        [(0.09, 0.17), (0.38, 0.44), (0.43, 0.49)],
        // In front of the brow.
        [(0.16, 0.36), (0.24, 0.3), (0.14, 0.2)],
    ];
    let sides = [-1.0, 1.0]
        .into_iter()
        .flat_map(|side| HALF.map(|[out, up, (from, to)]| against(on, out, up, (side * from, side * to))));
    std::iter::once(skull).chain(sides).collect()
}

/// How many pieces a tooth is made of, how long it is, and half of how wide it is at its root.
const TOOTH_PIECES: u8 = 9;
const TOOTH_LONG: f32 = 0.82;
const TOOTH_WIDE: f32 = 0.15;

/// It bends to one side, ever more, up from the floor or down against a wall.
fn tooth(on: IVec3) -> Vec<Part> {
    let piece = |i: u8| {
        let [from, to] = [i, i + 1].map(|i| f32::from(i) / f32::from(TOOTH_PIECES));
        let (off, half) = (0.13 * from * from - 0.04, TOOTH_WIDE * (1.0 - from));
        let (across, thick) = ((off - half, off + half), 0.8 * half);
        let [from, to] = [from, to].map(|share| share * TOOTH_LONG);
        if on == IVec3::NEG_Y {
            against(IVec3::NEG_Z, (0.5 - thick, 0.5 + thick), (from, to), across)
        } else {
            against(on, (0.02, 0.02 + 2.0 * thick), (0.92 - to, 0.92 - from), across)
        }
    };
    (0..TOOTH_PIECES).map(piece).collect()
}

/// Legs, a seat, and a back between the two that are longer, which is that way.
fn chair(back: IVec3) -> Vec<Part> {
    let (way, side) = (back.as_vec3(), back.as_vec3().cross(Vec3::Y));
    // From and to where: towards the back, up, and to the side.
    let part = |along: (f32, f32), up: (f32, f32), across: (f32, f32), capped: bool| {
        let at = |along: f32, up: f32, across: f32| Vec3::new(0.5, up, 0.5) + way * along + side * across;
        Part { capped, ..Part::between(at(along.0, up.0, across.0), at(along.1, up.1, across.1)) }
    };
    let legs = [(-0.34, -0.25), (0.25, 0.34)].into_iter().flat_map(|across| {
        [((-0.34, -0.25), (0.0, SEAT - 0.07)), ((0.28, 0.37), (0.0, 0.96))]
            .map(|(along, up)| part(along, up, across, false))
    });
    let seat = part((-0.37, 0.28), (SEAT - 0.07, SEAT), (-0.36, 0.36), true);
    // Thinner than the posts, or they'd flicker.
    let slats = [(0.64, 0.73), (0.8, 0.93)].map(|up| part((0.3, 0.35), up, (-0.25, 0.25), up.1 > 0.9));
    legs.chain([seat]).chain(slats).collect()
}

/// Half of how big the board of a sign is: across, up and thick.
pub const SIGN_BOARD: Vec3 = Vec3::new(0.46, 0.25, 0.04);
/// The same for what's written on, inside of its frame. That's thicker, so that its front sticks out a bit.
pub const SIGN_FACE: Vec3 = Vec3::new(0.435, 0.225, 0.05);
/// Half of how thick its post is.
const SIGN_POST: f32 = 0.05;
/// How many boxes a board that's turned is pointed at as.
const SIGN_PIECES: usize = 8;

/// The middle of the board of a sign, from the corner of its cell, and how it's turned: its front is along z.
pub fn sign_board(sign: Sign) -> (Vec3, Mat3) {
    // Neither is level with snow around it, which would flicker.
    let middle = sign.on.map_or(Vec3::new(0.5, 0.72, 0.5), |on| out_from(on, 0.02 + SIGN_BOARD.z, 0.52, 0.0));
    (middle, Mat3::from_rotation_y(-sign.angle()))
}

/// What a sign stands on, unless it's on a wall.
pub fn sign_post(sign: Sign) -> Option<Part> {
    let top = sign_board(sign).0.y - SIGN_BOARD.y;
    let (min, max) = (0.5 - SIGN_POST, 0.5 + SIGN_POST);
    sign.on.is_none().then(|| Part::new(Vec3::new(min, 0.0, min), Vec3::new(max, top, max)))
}

fn sign(sign: Sign) -> Vec<Part> {
    let (middle, turn) = sign_board(sign);
    let [along, front] = [turn.x_axis, turn.z_axis].map(Vec3::abs);
    let is_straight = along.x.min(along.z) < 0.01;
    let pieces = if is_straight { 1 } else { SIGN_PIECES };
    let half = SIGN_BOARD.x / pieces as f32;
    let reach = along * half + front * SIGN_BOARD.z + Vec3::Y * SIGN_BOARD.y;
    let board = (0..pieces).map(|i| {
        let at = middle + turn.x_axis * ((2 * i + 1) as f32 * half - SIGN_BOARD.x);
        Part::new(at - reach, at + reach)
    });
    board.chain(sign_post(sign)).collect()
}

/// How high the top of a table is. Like that of a crate, it isn't level with snow around it, which would flicker.
pub const TABLE_TOP: f32 = 0.99;

/// A board, and then boards under its edges, and legs. Tables next to each other are one long one.
fn table(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let joins = |side: IVec3| next(side).is_table();
    let (x, z) = ([joins(IVec3::NEG_X), joins(IVec3::X)], [joins(IVec3::NEG_Z), joins(IVec3::Z)]);
    // From one end to the other, this far from those that are free.
    let across =
        |[low, high]: [bool; 2], inset: f32| (if low { 0.0 } else { inset }, if high { 1.0 } else { 1.0 - inset });
    let part =
        |x: (f32, f32), y: (f32, f32), z: (f32, f32)| Part::new(Vec3::new(x.0, y.0, z.0), Vec3::new(x.1, y.1, z.1));
    // Beside the middle of the cell, on either side.
    let beside = |far: bool, from: f32, to: f32| if far { (1.0 - to, 1.0 - from) } else { (from, to) };
    let mut parts = vec![part(across(x, 0.02), (0.87, TABLE_TOP), across(z, 0.02))];
    for far in [false, true] {
        if !z[usize::from(far)] {
            parts.push(part(across(x, 0.1), (0.76, 0.88), beside(far, 0.09, 0.14)));
        }
        if !x[usize::from(far)] {
            parts.push(part(beside(far, 0.09, 0.14), (0.765, 0.88), across(z, 0.1)));
        }
    }
    for (far_x, far_z) in [(false, false), (true, false), (false, true), (true, true)] {
        if !x[usize::from(far_x)] && !z[usize::from(far_z)] {
            parts.push(part(beside(far_x, 0.06, 0.19), (0.0, 0.88), beside(far_z, 0.06, 0.19)));
        }
    }
    parts
}

/// How high the tops of the two boards of a shelf are, and how far they go out from its back.
pub const SHELF_BOARDS: [f32; 2] = [0.07, 0.57];
pub const SHELF_DEPTH: f32 = 0.48;

/// Two boards between two sides. Shelves next to each other are one long one, and so are those over each other.
fn shelf(back: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let right = back.as_vec3().cross(Vec3::Y).as_ivec3();
    let joins = |side: IVec3| next(side).shelf() == Some(back);
    let ends = [if joins(-right) { -0.5 } else { -0.48 }, if joins(right) { 0.5 } else { 0.48 }];
    let boards = SHELF_BOARDS.map(|top| against(back, (0.02, SHELF_DEPTH - 0.01), (top - 0.05, top), ends.into()));
    let top = if joins(IVec3::Y) { 1.0 } else { 0.72 };
    let sides = [(-right, (-0.49, -0.45)), (right, (0.45, 0.49))].into_iter().filter(|(side, _)| !joins(*side));
    boards.into_iter().chain(sides.map(|(_, across)| against(back, (0.01, SHELF_DEPTH), (0.0, top), across))).collect()
}

/// Two posts and a bar.
fn rack(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let along_x = is_rack_along_x(next);
    // Not quite at the edge, where the sides of snow are.
    let posts = [0.005, 0.895].map(|x| (Vec3::new(x, 0.0, 0.44), Vec3::new(x + 0.1, 0.97, 0.56), false));
    // Its ends are inside of the posts, and the snow on it isn't level with that around it. Both would flicker.
    let bar = (Vec3::new(0.015, BAR, 0.46), Vec3::new(0.985, BAR + 0.07, 0.54), true);
    let parts = posts.into_iter().chain([bar]);
    parts.map(|(min, max, capped)| Part { min: turned(min, along_x), max: turned(max, along_x), capped }).collect()
}

/// A heap of dirt, in uneven steps, which goes on into one next to it; or only a little of it. No top is level with
/// snow around it, which would flicker.
fn mound(heap: bool, at: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    // How far from the middle each step reaches, and how high it is.
    let steps: &[(f32, f32)] = match heap {
        true => &[(0.49, 0.11), (0.46, 0.2), (0.4, 0.31), (0.31, 0.43), (0.2, 0.54)],
        false => &[(0.44, 0.04), (0.27, 0.09)],
    };
    let random = |seed: u32, by: f32| (place_hash01(seed, at.x, at.z) - 0.5) * by;
    let joins = |side: IVec3| heap && next(side) == Block::Mound;
    // No two sides are in the same place, nor those of heaps next to each other, which would flicker too: they're all
    // on a grid, but each is off it by as much as no other.
    const GRID: f32 = 0.04;
    let snap = |v: Vec3| (v / GRID).round() * GRID;
    let odd = (at.x + at.z).rem_euclid(2) as f32;
    let middle = snap(Vec3::new(0.5, 0.0, 0.5) + Vec3::new(random(0xD0, 0.2), 0.0, random(0xD1, 0.2)));
    let mut parts = Vec::new();
    for (i, &(wide, high)) in steps.iter().enumerate() {
        let seed = 0xD100 + i as u32 * 8;
        // Without its corners, so that it's round.
        for (j, round) in [(0, Vec3::new(1.0, 0.0, 0.6)), (1, Vec3::new(0.6, 0.0, 1.0))] {
            let reach = |k: u32| round * (wide + random(seed + 2 * j + k, 0.14));
            let step = 2 * i as u32 + j;
            let off = 0.0015 * step as f32 + 0.018 * odd;
            let (mut min, mut max) = (middle - snap(reach(0)) - off, middle + snap(reach(1)) + off);
            // The saddle between two heaps is lower than they are.
            let low = i + 2 < steps.len();
            let past = 0.0015 * (step + 1) as f32;
            for (axis, side) in [(0, IVec3::X), (2, IVec3::Z)] {
                min[axis] = if low && joins(-side) { -past } else { min[axis].max(GRID - off) };
                max[axis] = if low && joins(side) { 1.0 + past } else { max[axis].min(1.0 - GRID + off) };
            }
            max.y = high - j as f32 * 0.02 - odd * 0.004;
            parts.push(Part { min: min.with_y(0.0), max, capped: heap && i + 1 == steps.len() });
        }
    }
    parts
}

/// Gnawed to a blunt point.
fn stump() -> Vec<Part> {
    let steps = [(0.27, 0.16), (0.22, 0.29), (0.16, 0.41), (0.09, 0.53)];
    let part = |(wide, high): (f32, f32)| {
        Part::new(Vec3::new(0.5 - wide, 0.0, 0.5 - wide), Vec3::new(0.5 + wide, high, 0.5 + wide))
    };
    steps.map(part).to_vec()
}

/// Where other thin logs end at the side of one, it reaches out to them, so that limbs that turn or go up aren't in pieces:
/// which way, to which log, and the part that's there.
pub fn arms(block: Block, next: impl Fn(IVec3) -> Block) -> Vec<(IVec3, Block, Part)> {
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    let across = sides.into_iter().filter(|side| side.abs() != block.axis());
    let ends_here = across.map(|side| (side, next(side))).filter(|(side, b)| b.is_thin_log() && b.axis() == side.abs());
    let half = THIN_LOG / 2.0;
    let arm = |side: IVec3| {
        let (out, thick) = (side.as_vec3(), (IVec3::ONE - side.abs()).as_vec3() * half);
        Part::between(0.5 + out * half - thick, 0.5 + out * 0.5 + thick)
    };
    ends_here.map(|(side, log)| (side, log, arm(side))).collect()
}

/// The roots at the foot of a trunk: one that gets lower away from it, and a thinner one beside that. Without the trunk, what's
/// left of them lies there.
fn roots(at: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let sides = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let Some(trunk) = sides.into_iter().find(|&side| next(side).is_full_log()) else {
        return vec![Part::new(Vec3::new(0.2, 0.0, 0.2), Vec3::new(0.8, 0.15, 0.8))];
    };
    let random = |salt| place_hash01(salt, at.x, at.z);
    let middle = 0.3 * (random(0x4007) - 0.5);
    let way = if random(0x4008) < 0.5 { -1.0 } else { 1.0 };
    let long = 0.8 + 0.2 * random(0x4009);
    let steps = [(0.22, 0.8, 0.27), (0.45, 0.52, 0.22), (0.7, 0.3, 0.17), (1.0, 0.14, 0.12)];
    let big = steps.map(|(out, high, half)| ((0.0, out * long), high, (middle - half, middle + half)));
    let small = [(0.25, 0.3, 0.09), (0.55, 0.15, 0.07)].map(|(out, high, half)| {
        let middle = middle + way * 0.3;
        ((0.0, out), high, (middle - half, middle + half))
    });
    big.into_iter().chain(small).map(|(out, high, along)| against(trunk, out, (0.0, high), along)).collect()
}

/// The wheel on a mill that an axle drives: how far its teeth reach from its middle, and its bottom and top.
pub const MILL_WHEEL: (f32, f32, f32) = (0.47, 0.7, 0.79);

/// Two round stones on top of each other, with a hole for the grain and a handle: two parts of each stone, and one of
/// each of the others. If an axle drives it, the last two are a post and the wheel on it.
pub fn mill(is_driven: bool) -> Vec<Part> {
    let part = |x: f32, z: f32, from: f32, to: f32| {
        Part::new(Vec3::new(0.5 - x, from, 0.5 - z), Vec3::new(0.5 + x, to, 0.5 + z))
    };
    let [top, turns] = if is_driven {
        let (radius, bottom, high) = MILL_WHEEL;
        [part(0.05, 0.05, 0.4, high + 0.05), part(radius, radius, bottom, high)]
    } else {
        [part(0.07, 0.07, 0.4, 0.425), part(0.03, 0.03, 0.41, 0.64).moved(Vec3::X * 0.2)]
    };
    vec![
        // Not quite as high as each other, which would flicker.
        part(0.44, 0.3, 0.0, 0.22),
        part(0.3, 0.44, 0.0, 0.215),
        part(0.34, 0.23, 0.22, 0.42),
        part(0.23, 0.34, 0.22, 0.415),
        top,
        turns,
    ]
}

/// Where the hollows of a cast are: their bottom and top, and the middles of two in a row and half their width.
pub const HOLLOW: (f32, f32) = (0.28, 0.4);
pub const HOLLOWS: [f32; 2] = [0.32, 0.68];
pub const HOLLOW_HALF: f32 = 0.14;

/// From the bottom up: its foot, its belly, which is widest in the middle, its neck, and a lid with a knob.
fn pot() -> Vec<Part> {
    let ring = |half: f32, bottom: f32, top: f32| {
        Part::new(Vec3::new(0.5 - half, bottom, 0.5 - half), Vec3::new(0.5 + half, top, 0.5 + half))
    };
    vec![
        ring(0.26, 0.0, 0.1),
        ring(0.36, 0.1, 0.22),
        ring(0.42, 0.22, 0.56),
        ring(0.35, 0.56, 0.7),
        ring(0.26, 0.7, 0.8),
        ring(0.32, 0.8, 0.88),
        ring(0.08, 0.88, 0.97),
    ]
}

/// What shines in it is first, then its foot, its lid and the posts between them. None ends where a layer of snow does,
/// which is every two sixteenths, or they'd flicker.
pub fn pale_lantern() -> Vec<Part> {
    let part = |min: [f32; 3], max: [f32; 3]| Part::new(Vec3::from(min) / 16.0, Vec3::from(max) / 16.0);
    let mut parts = vec![
        part([5.5, 1.0, 5.5], [10.5, 9.0, 10.5]),
        part([4.0, 0.0, 4.0], [12.0, 1.0, 12.0]),
        part([4.0, 9.0, 4.0], [12.0, 11.0, 12.0]),
        part([6.0, 11.0, 6.0], [10.0, 13.0, 10.0]),
    ];
    let ends = [(4.0, 5.0), (11.0, 12.0)];
    parts.extend(ends.into_iter().flat_map(|x| ends.map(|z| part([x.0, 1.0, z.0], [x.1, 9.0, z.1]))));
    parts
}

/// What shines, and then the rock around it, which has split along the middle of each side.
pub fn heart() -> Vec<Part> {
    let part = |min: Vec3, max: Vec3| Part::new(min / 16.0, max / 16.0);
    let mut parts = vec![part(Vec3::splat(1.5), Vec3::splat(14.5))];
    // Each corner is a bit bigger or smaller than the others.
    for (i, big) in [6.5, 5.0, 5.5, 6.0, 5.0, 6.5, 6.0, 4.5].into_iter().enumerate() {
        let at = Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2 & 1) as f32);
        let min = at * (16.0 - big);
        parts.push(part(min, min + big));
    }
    parts
}

/// A bowl of twigs: its bottom, and a rim without corners.
pub fn nest() -> Vec<Part> {
    let part = |x: (f32, f32), y: f32, z: (f32, f32)| Part::new(Vec3::new(x.0, 0.0, z.0), Vec3::new(x.1, y, z.1));
    let (across, near, far) = ((0.3, 0.7), (0.17, 0.28), (0.72, 0.83));
    let mut parts = vec![part((0.25, 0.75), 0.09, (0.25, 0.75))];
    for side in [near, far] {
        parts.extend([part(side, 0.22, across), part(across, 0.22, side)]);
        for other in [(0.23, 0.35), (0.65, 0.77)] {
            let side = if side == near { (0.23, 0.35) } else { (0.65, 0.77) };
            parts.push(part(side, 0.2, other));
        }
    }
    parts
}

/// A nest of bees, against a trunk, and the combs of honey that hang out of it.
pub fn hive(combs: u8, next: impl Fn(IVec3) -> Block) -> (Vec<Part>, Vec<Part>) {
    let sides = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let trunk = sides.into_iter().find(|&side| next(side).is_full_log()).unwrap_or(IVec3::NEG_Z);
    // From the trunk out, up, and along it.
    let part = |out: (f32, f32), y: (f32, f32), along: (f32, f32)| {
        let place = |out: f32, y: f32, along: f32| {
            let (way, across) = (trunk.as_vec3(), IVec3::new(trunk.z, 0, trunk.x).abs().as_vec3());
            Vec3::new(0.5, y, 0.5) + way * (0.5 - out) + across * (along - 0.5)
        };
        Part::between(place(out.0, y.0, along.0), place(out.1, y.1, along.1))
    };
    let body = vec![
        part((0.01, 0.4), (0.82, 0.95), (0.25, 0.75)),
        part((0.01, 0.6), (0.42, 0.82), (0.12, 0.88)),
        part((0.01, 0.5), (0.3, 0.42), (0.2, 0.8)),
    ];
    let places = [0.5, 0.3, 0.7].into_iter().zip([0.06, 0.12, 0.1]);
    let combs =
        places.take(combs.into()).map(|(along, low)| part((0.06, 0.44), (low, 0.3), (along - 0.05, along + 0.05)));
    (body, combs.collect())
}

/// A box for bees under a roof, and the combs of honey that are seen through gaps between its boards.
pub fn beehive(combs: u8) -> (Vec<Part>, Vec<Part>) {
    let around = |from: f32, to: f32, inset: f32| {
        Part::new(Vec3::new(inset, from, inset), Vec3::new(1.0 - inset, to, 1.0 - inset))
    };
    // The way in is under the lowest board.
    let mut body = vec![around(0.0, 0.1, 0.06), around(0.86, 0.99, 0.01)];
    let floors = [0.1, 0.35, 0.6];
    body.extend(floors.map(|y| around(y + 0.06, y + 0.26, 0.1)));
    let gaps = floors.into_iter().enumerate();
    let (full, empty): (Vec<_>, Vec<_>) = gaps.partition(|(i, _)| *i < combs.into());
    body.extend(empty.into_iter().map(|(_, y)| around(y, y + 0.06, 0.16)));
    (body, full.into_iter().map(|(_, y)| around(y, y + 0.06, 0.13)).collect())
}

/// Those in a nest.
pub fn eggs(count: u8) -> impl Iterator<Item = Part> {
    let places = [(0.43, 0.44), (0.57, 0.55), (0.56, 0.41), (0.42, 0.58)];
    places
        .into_iter()
        .take(count.into())
        .map(|(x, z)| Part::new(Vec3::new(x - 0.05, 0.09, z - 0.05), Vec3::new(x + 0.05, 0.21, z + 0.05)))
}

/// Pieces of ice around a dragon's egg, some of them higher.
pub fn dragon_nest() -> Vec<Part> {
    let pieces = [0.3, 0.18, 0.36, 0.22, 0.28, 0.16, 0.34, 0.24].into_iter().enumerate();
    let pieces = pieces.map(|(i, high)| {
        let way = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 8.0);
        let (at, half) = (0.5 + way * 0.37, 0.12);
        Part::new(Vec3::new(at.x - half, 0.0, at.y - half), Vec3::new(at.x + half, high, at.y + half))
    });
    pieces.chain([Part::new(Vec3::new(0.2, 0.0, 0.2), Vec3::new(0.8, 0.08, 0.8))]).collect()
}

/// The one in there, if there is one. It's in slices, each of them without corners.
pub fn dragon_eggs(count: u8) -> impl Iterator<Item = Part> {
    let slices = [(0.16, 0.08), (0.24, 0.14), (0.28, 0.24), (0.25, 0.49), (0.2, 0.64), (0.13, 0.76), (0.07, 0.83)];
    let ends = slices.into_iter().skip(1).map(|s| s.1).chain([0.88]);
    let slices = slices.into_iter().zip(ends).filter(move |_| count > 0);
    slices.flat_map(|((wide, from), to)| {
        // Beside each other, as faces in the same place would flicker.
        let near = 0.8 * wide;
        [((-wide, wide), (-near, near)), ((-near, near), (-wide, -near)), ((-near, near), (near, wide))]
            .map(|(x, z)| Part::new(Vec3::new(0.5 + x.0, from, 0.5 + z.0), Vec3::new(0.5 + x.1, to, 0.5 + z.1)))
    })
}

/// Half of a bed: the board at its end, the frame, and the blanket; and at the head, the mattress and the pillow.
pub fn bed(bed: Bed) -> Vec<Part> {
    let (way, side) = (bed.way.as_vec3(), bed.way.as_vec3().cross(Vec3::Y));
    // From and to where, from this half's foot end to its head end, up, and how far to both sides.
    let part = |along: (f32, f32), up: (f32, f32), wide: f32| {
        let at = |along: f32, up: f32, across: f32| Vec3::new(0.5, up, 0.5) + way * (along - 0.5) + side * across;
        Part::between(at(along.0, up.0, -wide), at(along.1, up.1, wide))
    };
    let top = Block::Bed.height();
    // Not quite at the edge, where the sides of snow are.
    if bed.is_head {
        vec![
            part((0.91, 0.98), (0.0, 0.9), 0.48),
            part((0.0, 0.91), (0.14, 0.3), 0.46),
            part((0.0, 0.4), (0.26, top), 0.47),
            part((0.0, 0.91), (0.3, 0.47), 0.43),
            part((0.48, 0.86), (0.47, 0.59), 0.32),
        ]
    } else {
        vec![
            part((0.02, 0.09), (0.0, 0.66), 0.48),
            part((0.09, 1.0), (0.14, 0.3), 0.46),
            part((0.09, 1.0), (0.26, top), 0.47),
        ]
    }
}

/// A bed for an animal: the straw, and the low boards around it. A large one goes on in the next cell, that way.
pub fn animal_bed(to_other: Option<IVec3>) -> Vec<Part> {
    let along = to_other.unwrap_or(IVec3::X).as_vec3();
    let across = along.cross(Vec3::Y);
    // From the middle: how far it goes toward the other half, if there's one, and how far to all other sides.
    let (half, high) = if to_other.is_some() { (0.47, 0.24) } else { (0.4, 0.2) };
    let end = if to_other.is_some() { 0.5 } else { half };
    let part = |to: (f32, f32), up: f32, aside: (f32, f32)| {
        let at = |to: f32, up: f32, aside: f32| Vec3::new(0.5, up, 0.5) + along * to + across * aside;
        Part::between(at(to.0, 0.0, aside.0), at(to.1, up, aside.1))
    };
    let inside = half - BOARD;
    let mut parts = vec![
        part((-inside, if to_other.is_some() { end } else { inside }), high - 0.07, (-inside, inside)),
        part((-half, end), high, (-half, -inside)),
        part((-half, end), high, (inside, half)),
        // Lower, so that they don't flicker at the corners.
        part((-half, -inside), high - 0.02, (-inside, inside)),
    ];
    if to_other.is_none() {
        parts.push(part((inside, half), high - 0.02, (-inside, inside)));
    }
    parts
}

/// Those in a small one.
pub fn eggs_on_straw(count: u8) -> impl Iterator<Item = Part> {
    let up = Vec3::Y * 0.03;
    eggs(count).map(move |part| Part::new(part.min + up, part.max + up))
}

/// How thick the boards of those are.
const BOARD: f32 = 0.07;

/// How a door hangs.
pub struct Hung {
    pub open: bool,
    /// Whether it's an upper half, or a lower one with an upper one on it.
    pub is_top: bool,
    pub has_top: bool,
    /// The directions along the wall it's in, and through it.
    pub along: IVec3,
    pub out: IVec3,
    /// Whether the hinges are on the far side.
    mirrored: bool,
}

impl Hung {
    pub fn new(block: Block, next: impl Fn(IVec3) -> Block) -> Self {
        let is_top = block.is_door_top();
        let has_top = !is_top && next(IVec3::Y).is_door_top();
        let other = match () {
            _ if is_top => IVec3::NEG_Y,
            _ if has_top => IVec3::Y,
            _ => IVec3::ZERO,
        };
        // The wall it's in runs along x if that's where most of it is. Snow comes and goes.
        let walls = |side: IVec3| {
            let cells = [side, -side, side + other, other - side].into_iter().map(&next);
            cells.filter(|b| b.is_door() || (b.is_wall() && !b.is_snow())).count()
        };
        let along_x = walls(IVec3::X) >= walls(IVec3::Z);
        let (along, out) = if along_x { (IVec3::X, IVec3::Z) } else { (IVec3::Z, IVec3::X) };
        // Of two doors side by side, each hangs on its own side.
        let mirrored = next(-along).is_door() && !next(along).is_door();
        Self { open: block.is_open_door(), is_top, has_top, along, out, mirrored }
    }

    /// Between two points that are so far from the hinges to the latch, up, and through the wall.
    pub fn place(&self, a: Vec3, b: Vec3) -> Part {
        let place = |v: Vec3| {
            let a = if self.mirrored { 1.0 - v.x } else { v.x };
            self.along.as_vec3() * a + Vec3::Y * v.y + self.out.as_vec3() * v.z
        };
        Part::between(place(a), place(b))
    }

    /// The same for the leaf as if it were closed: how far from the hinges, up, and out from the middle of the boards.
    pub fn place_on_leaf(&self, a: Vec3, b: Vec3) -> Part {
        let leaf = |v: Vec3| match self.open {
            // What's on it isn't quite where the side of the frame is.
            true => Vec3::new(0.165 + v.z, v.y, 0.08 + v.x),
            false => Vec3::new(0.08 + v.x, v.y, 0.5 + v.z),
        };
        self.place(leaf(a), leaf(b))
    }

    /// Which way its latch is from its hinges, when it's closed.
    pub fn to_latch(&self) -> Vec3 {
        self.along.as_vec3() * if self.mirrored { -1.0 } else { 1.0 }
    }

    /// Whether a leaf that swings shut turns from z to x, rather than from x to z.
    pub fn turns_to_x(&self) -> bool {
        (self.along == IVec3::X) != self.mirrored
    }

    /// Where the hinges are.
    pub fn hinge(&self) -> Vec3 {
        self.place_on_leaf(Vec3::ZERO, Vec3::ZERO).min
    }

    /// How high in the cell the leaf begins and ends.
    pub fn bottom_and_top(&self) -> (f32, f32) {
        (if self.is_top { 0.0 } else { 0.03 }, if self.has_top { 1.0 } else { 0.91 })
    }

    /// How far the frame is from the edges of the cell. An open one isn't quite there, where the sides of snow are.
    pub fn edge(&self) -> f32 {
        if self.open { 0.01 } else { 0.0 }
    }

    /// How high the frame is. The same goes for its top.
    pub fn end(&self) -> f32 {
        if self.open && !self.has_top { 0.995 } else { 1.0 }
    }
}

/// How thick half of a door's leaf is.
pub const LEAF: f32 = 0.05;

/// The frame and the leaf.
fn door(block: Block, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let hung = Hung::new(block, next);
    let ((bottom, top), from) = (hung.bottom_and_top(), hung.edge());
    let frame = |x: (f32, f32), y: (f32, f32)| hung.place(Vec3::new(x.0, y.0, from), Vec3::new(x.1, y.1, 1.0 - from));
    let (side, end) = (from / 2.0, hung.end());
    let mut parts = vec![frame((side, 0.08), (0.0, end)), frame((0.92, 1.0 - side), (0.0, end))];
    if !hung.has_top {
        parts.push(frame((0.08, 0.92), (top, end)));
    }
    if !hung.is_top {
        parts.push(frame((0.08, 0.92), (0.0, bottom)));
    }
    parts.push(hung.place_on_leaf(Vec3::new(0.0, bottom, -LEAF), Vec3::new(0.84, top, LEAF)));
    parts
}

/// An animal flap: a hole through a wall, with strips of hide that hang in it.
pub struct Flap {
    hung: Hung,
}

impl Flap {
    /// How wide the posts at the sides of the hole are, and how high it is, from the sill. Without that, one would see
    /// that the ground under it isn't drawn.
    const POST: f32 = 0.14;
    const SILL: f32 = 0.04;
    const HIGH: f32 = 0.9;
    const STRIPS: usize = 4;

    pub fn new(next: impl Fn(IVec3) -> Block) -> Self {
        Self { hung: Hung::new(Block::Flap, next) }
    }

    /// The direction through the wall it's in.
    pub fn out(&self) -> IVec3 {
        self.hung.out
    }

    /// The posts, and what's over and under the hole.
    pub fn frame(&self) -> [Part; 4] {
        let (left, right) = (Self::POST, 1.0 - Self::POST);
        [
            ((0.0, left), (0.0, 1.0)),
            ((right, 1.0), (0.0, 1.0)),
            ((left, right), (Self::HIGH, 1.0)),
            ((left, right), (0.0, Self::SILL)),
        ]
        .map(|(x, y)| self.hung.place(Vec3::new(x.0, y.0, 0.0), Vec3::new(x.1, y.1, 1.0)))
    }

    /// They overlap, every other one in front of those next to it.
    pub fn strips(&self) -> [Part; Self::STRIPS] {
        const LAP: f32 = 0.02;
        const THICK: f32 = 0.03;
        let wide = (1.0 - 2.0 * Self::POST) / Self::STRIPS as f32;
        std::array::from_fn(|i| {
            let from = Self::POST + wide * i as f32;
            let (a, b) = (if i == 0 { 0.0 } else { LAP }, if i + 1 == Self::STRIPS { 0.0 } else { LAP });
            let z = 0.5 - THICK * (i % 2) as f32;
            // Some are a bit shorter.
            let bottom = Self::SILL + [0.01, 0.05, 0.02, 0.06][i];
            self.hung.place(Vec3::new(from - a, bottom, z), Vec3::new(from + wide + b, Self::HIGH, z + THICK))
        })
    }
}

/// A stone or a log of a campfire: a box that's turned, and then moved.
pub struct FirePiece {
    pub is_log: bool,
    pub half_width: Vec3,
    /// How far up it goes before it's turned.
    pub from: f32,
    pub to: f32,
    pub turn: Mat3,
    /// From the middle of the cell's bottom.
    pub place: Vec3,
    /// For anything else that's random about it: 4 and up for a log, 5 and up for a stone.
    pub seed: u32,
}

/// Something random about a campfire.
pub fn fire_random(at: IVec3, seed: u32, from: f32, to: f32) -> f32 {
    from + (to - from) * place_hash01(seed, at.x, at.z)
}

/// A ring of stones, with logs that lean together in it.
pub fn fire_pieces(at: IVec3) -> Vec<FirePiece> {
    const STONES: u32 = 10;
    const LOGS: u32 = 6;
    let between = |seed: u32, from: f32, to: f32| fire_random(at, seed, from, to);
    let stones = (0..STONES).map(|i| {
        let seed = 0xCA00 + i * 8;
        let turn = Mat3::from_rotation_y((i as f32 + between(seed, -0.15, 0.15)) / STONES as f32 * TAU);
        // Not as high as a layer of snow, which would flicker.
        let half =
            Vec3::new(between(seed + 1, 0.075, 0.11), between(seed + 2, 0.0695, 0.1), between(seed + 3, 0.06, 0.08));
        FirePiece {
            is_log: false,
            half_width: half.with_y(0.0),
            from: -half.y,
            to: half.y,
            turn: turn * Mat3::from_rotation_y(between(seed + 4, -0.25, 0.25)),
            // Those next to each other aren't as deep in the ground.
            place: turn * Vec3::new(0.0, half.y - 0.01 + 0.002 * (i % 2) as f32, 0.385),
            seed,
        }
    });
    let logs = (0..LOGS).map(|i| {
        let seed = 0xCB00 + i * 8;
        let around = Mat3::from_rotation_y((i as f32 + between(seed, -0.2, 0.2)) / LOGS as f32 * TAU);
        let wide = between(seed + 2, 0.038, 0.052);
        FirePiece {
            is_log: true,
            half_width: Vec3::new(wide, 0.0, wide),
            from: 0.0,
            to: between(seed + 3, 0.46, 0.58),
            // They pass each other at the top.
            turn: around * Mat3::from_rotation_z(between(seed + 1, 0.12, 0.25)) * Mat3::from_rotation_x(-0.72),
            place: around * Vec3::new(0.0, 0.03, 0.33),
            seed,
        }
    });
    stones.chain(logs).collect()
}

/// The ring, and what sticks out of it.
fn campfire(at: IVec3) -> Vec<Part> {
    let pieces = fire_pieces(at);
    let corners = |piece: &FirePiece| -> Vec<Vec3> {
        let corner = |i: usize| {
            let side = |bit: usize| if i & bit > 0 { 1.0 } else { -1.0 };
            let y = if i & 4 > 0 { piece.to } else { piece.from };
            let p = piece.half_width * Vec3::new(side(1), 0.0, side(2)) + Vec3::Y * y;
            Vec3::new(0.5, 0.0, 0.5) + piece.place + piece.turn * p
        };
        (0..8).map(corner).collect()
    };
    let bounds = |points: &[Vec3]| {
        let of = |from: Vec3, f: fn(Vec3, Vec3) -> Vec3| points.iter().copied().fold(from, f);
        Part::new(of(Vec3::MAX, Vec3::min), of(Vec3::MIN, Vec3::max))
    };
    let stones: Vec<_> = pieces.iter().filter(|p| !p.is_log).flat_map(corners).collect();
    let mut ring = bounds(&stones);
    ring.min.y = 0.0;
    // The edges of the logs, from where they leave the ring.
    let logs = pieces.iter().filter(|p| p.is_log).map(corners);
    let above: Vec<_> = logs
        .flat_map(|c| (0..4).map(move |i| (c[i], c[i + 4])))
        .filter(|(_, top)| top.y > ring.max.y)
        .flat_map(|(foot, top)| [foot.lerp(top, (ring.max.y - foot.y) / (top.y - foot.y)), top])
        .collect();
    let mut pile = bounds(&above);
    pile.min.y = ring.max.y;
    vec![ring, pile]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barley_is_as_high_as_it_looks() {
        let stages = [(Block::Barley1, 5.0), (Block::Barley2, 9.0), (Block::Barley3, 14.0), (Block::RipeBarley, 16.0)];
        for (block, pixels) in stages {
            let part = parts(block, IVec3::ZERO, |_| Block::Air)[0];
            let top = 0.9 * pixels / 16.0;
            assert!(part.min.y == 0.0 && (part.max.y - top).abs() < 0.05, "{block:?}: {part:?}");
        }
    }

    #[test]
    fn what_turns_lies_along_its_axis() {
        let size = |block| {
            let part = parts(block, IVec3::ZERO, |_| Block::Air)[0];
            part.max - part.min
        };
        let (along_z, along_x) = (size(Block::Axle), size(Block::AxleX));
        assert!(along_z.z == 1.0 && along_z.x < 0.5, "{along_z}");
        assert!(along_x.x == 1.0 && along_x.z < 0.5, "{along_x}");
    }

    /// At which corners a rug is round that has others on these sides: northwest, northeast, southwest, southeast.
    fn round_corners(beside: &[IVec3]) -> [bool; 4] {
        let next = |to| if beside.contains(&to) { Block::Rug } else { Block::Air };
        let parts = parts(Block::Rug, IVec3::ZERO, next);
        let covers =
            |x: f32, z: f32| parts.iter().any(|p| (p.min.x..p.max.x).contains(&x) && (p.min.z..p.max.z).contains(&z));
        assert!(covers(0.5, 0.02) && covers(0.5, 0.98) && covers(0.02, 0.5) && covers(0.98, 0.5), "{beside:?}");
        [(0.02, 0.02), (0.98, 0.02), (0.02, 0.98), (0.98, 0.98)].map(|(x, z)| !covers(x, z))
    }

    #[test]
    fn rugs_are_round_only_at_outer_corners() {
        let (east, west, south, north) = (IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z);
        assert_eq!(round_corners(&[]), [true; 4]);
        assert_eq!(round_corners(&[east]), [true, false, true, false]);
        assert_eq!(round_corners(&[north]), [false, false, true, true]);
        assert_eq!(round_corners(&[east, south]), [true, false, false, false]);
        assert_eq!(round_corners(&[east, west]), [false; 4]);
        assert_eq!(round_corners(&[north, south]), [false; 4]);
        assert_eq!(round_corners(&[east, west, north, south]), [false; 4]);
        // One that only touches it at a corner is another rug.
        assert_eq!(round_corners(&[east + south]), [true; 4]);
    }

    #[test]
    fn rugs_go_on_up_to_each_other() {
        let bounds = |beside: IVec3| {
            let next = |to| if to == beside { Block::Rug } else { Block::Air };
            parts(Block::Rug, IVec3::ZERO, next).into_iter().reduce(Part::around).unwrap()
        };
        for side in FLAT_SIDES {
            let (part, way) = (bounds(side), side.as_vec3());
            let reach = |way: Vec3| ((part.max - 0.5) * way).max((part.min - 0.5) * way).element_sum();
            assert_eq!(reach(way), 0.5, "{side}");
            assert!(reach(-way) < 0.5, "{side}");
        }
    }

    /// How many quarters of a cell with stairs are as high as a block, after checking that half of it is whole, the right
    /// way up. Also whether the quarter that's this way from the middle is.
    fn high(steps: Steps, towards: IVec3) -> (usize, bool) {
        let filled: [bool; 8] = std::array::from_fn(|i| {
            let at = Vec3::new((i / 2 % 2) as f32, (i / 4) as f32, (i % 2) as f32) / 2.0 + 0.25;
            steps.parts().into_iter().flatten().any(|part| at.cmpgt(part.min).all() && at.cmplt(part.max).all())
        });
        let (lower, upper) = filled.split_at(4);
        let (whole, rest) = if steps.stairs.upside_down { (upper, lower) } else { (lower, upper) };
        assert_eq!(whole, [true; 4]);
        let quarter = usize::from(towards.x > 0) * 2 + usize::from(towards.z > 0);
        (rest.iter().filter(|&&is| is).count(), rest[quarter])
    }

    /// They wrap around both kinds of corners, whatever they're made of, as long as they're the same way up.
    #[test]
    fn stairs_turn_corners() {
        const WAYS: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
        const KINDS: [Block; 3] = [Block::Stairs, Block::ClayStairs, Block::StoneStairs];
        let kinds = || KINDS.into_iter().flat_map(|a| KINDS.map(|b| (a, b)));
        for (i, upside_down, (kind, other)) in
            (0..4).flat_map(|i| [false, true].into_iter().flat_map(move |u| kinds().map(move |k| (i, u, k))))
        {
            for (way, side) in [(WAYS[i], WAYS[(i + 1) % 4]), (WAYS[i], WAYS[(i + 3) % 4])] {
                let stairs = Stairs { way, upside_down };
                let own = kind.put_as(stairs);
                let across = other.put_as(Stairs { way: side, upside_down });
                let flipped = other.put_as(Stairs { way: side, upside_down: !upside_down });
                let looks = |beside: &[(IVec3, Block)], towards| {
                    let next = |to| beside.iter().find(|b| b.0 == to).map_or(Block::Air, |b| b.1);
                    high(Steps::new(stairs, next), towards)
                };
                // Alone, where they go on past the end of the others, and by those that are the other way up.
                for beside in
                    [&[][..], &[(way, across), (-side, own)], &[(-way, across), (side, own)], &[(way, flipped)]]
                {
                    assert_eq!(looks(beside, way + side), (2, true), "{own:?} {beside:?}");
                    assert_eq!(looks(beside, side - way), (2, false), "{own:?} {beside:?}");
                }
                assert_eq!(looks(&[(way, across)], way + side), (1, true), "outer: {own:?} {across:?}");
                assert_eq!(looks(&[(-way, across)], side - way), (3, true), "inner: {own:?} {across:?}");
                assert_eq!(looks(&[(-way, across)], -side - way), (3, false));
            }
        }
    }
}
