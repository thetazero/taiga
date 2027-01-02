//! How much of its cell each block fills, to the eye: what's drawn, outlined and pointed at.

use crate::FLAT_SIDES;
use crate::block::{AXLE, Bed, Stairs, THIN_LOG, Torch, Turner};
use crate::chairs::SEAT;
use crate::driving::driven_from;
use crate::noise::place_hash01;
use crate::rails::{RAIL, Route, Track};
use crate::signs::Sign;
use crate::torches::TorchKind;
use crate::{Berry, Block, Bush};
use glam::{IVec3, Mat3, Vec3};
use std::f32::consts::FRAC_PI_2;

/// A box, from corner to corner. From the corner of its cell, unless it says otherwise.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub min: Vec3,
    pub max: Vec3,
    /// Whether some snow lies on top of it when there's snow around it.
    pub capped: bool,
}

/// How big a pixel is: blocks are made of whole ones.
pub const PIXEL: f32 = 1.0 / 16.0;

/// How high the snow on top of a part is.
pub const CAP: f32 = PIXEL;
/// How high the bar of a rack is.
pub const BAR: f32 = 14.0 * PIXEL;
/// How far from its middle each upright picture of a plant reaches, along x and z.
pub const CROSS: f32 = 0.45;

impl Part {
    pub const CELL: Self = Self::new(Vec3::ZERO, Vec3::ONE);

    pub(crate) const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max, capped: false }
    }

    /// The same, in pixels.
    pub(crate) fn pixels(min: [f32; 3], max: [f32; 3]) -> Self {
        Self::new(Vec3::from(min) * PIXEL, Vec3::from(max) * PIXEL)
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
        let top = f32::from(layers) / 8.0;
        parts.retain(|part| part.max.y > top);
        for part in parts.iter_mut().filter(|part| part.capped) {
            part.max.y += CAP;
        }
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
    /// How far from the sides it may still be, as chests are.
    const NEARLY: f32 = PIXEL;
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
        _ if block.is_dug_out() => mound(block.is_mound(), at, next),
        Block::Stump => stump(),
        _ if block.is_roots() => roots(at, next),
        Block::Mill => mill(driven_from(block, next).is_some()).into_iter().map(|(_, part)| part).collect(),
        Block::Pot => pot(),
        Block::PotOfWater => pot_of_water().to_vec(),
        _ if block.is_lantern() => pale_lantern(),
        _ if block.is_heart() => heart(),
        _ if let Some((_, count)) = block.ingots() => crate::ingots::stack(count),
        Block::DragonNest | Block::DragonNest1 => {
            dragon_nest().into_iter().chain(dragon_eggs(block.eggs().unwrap_or(0))).collect()
        }
        _ if block.is_nest() => nest().into_iter().chain(eggs(block.eggs().unwrap_or(0), NEST_FLOOR)).collect(),
        _ if let Some(combs) = block.combs() => {
            let (body, combs) = if block.is_beehive() { beehive(combs) } else { hive(combs, next) };
            body.into_iter().chain(combs).collect()
        }
        // Its corners, or the straps around it. The boards between them are a bit further in.
        // Those of wooden and stone chests are only in front and at the back.
        Block::Chest | Block::StoneChest | Block::OldChest => vec![Part::pixels([1.0, 0.0, 0.0], [15.0, 16.0, 16.0])],
        Block::Crate | Block::IronBoundChest | Block::ForemansChest | Block::StoneCrate | Block::IronBoundCrate => {
            vec![Part::CELL]
        }
        Block::SpiderEggs => spider_eggs(at),
        Block::BoneHeap => bone_heap(at),
        Block::AshHeap => bones_on(ash_heap(at).to_vec(), 7, at),
        Block::BonesWithHelmet => {
            let bones = bone_heap(at);
            let helmet = bones.last().map(helmet_on);
            bones.into_iter().chain(helmet.into_iter().flatten()).collect()
        }
        _ if let Some(count) = block.cones() => cones(count, at),
        Block::Web => vec![Part::new(Vec3::ZERO, Vec3::ONE)],
        _ if block.torch().is_some() => block.torch().into_iter().map(torch).collect(),
        _ if block.is_campfire() => campfire(),
        _ if let Some(axis) = block.rails() => rails(&Track::new(axis, next)),
        Block::Rug => rug(next),
        _ if block.is_animal_bed() => {
            animal_bed(block.large_bed()).into_iter().chain(eggs_on_straw(block.eggs().unwrap_or(0))).collect()
        }
        _ if let Some(turner) = block.turner() => vec![self::turner(turner, block.axis() == IVec3::X)],
        _ if let Some(on) = block.ladder() => ladder(on),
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

/// How far apart rails are, from middle to middle. They're a pixel wide.
pub const GAUGE: f32 = 11.0 * PIXEL;
/// Half of how long the ties under them are, and of how wide.
const TIE: (f32, f32) = (7.0 * PIXEL, PIXEL);

/// How far from the middle of the track the inside of wheels is, and the outside: other rails have a gap for that.
const WHEELS: [f32; 2] = [0.25, 0.3125];

/// How far a place is from the middle of a route.
fn across(route: &Route, p: Vec3) -> f32 {
    let from = (p - 0.5).with_y(0.0);
    let [a, b] = route.legs.map(|leg| leg.way.as_vec3());
    if route.is_bend() { (from.distance((a + b) / 2.0) - 0.5).abs() } else { from.cross(a).length() }
}

/// Whether a rail of one of the routes isn't left out at a place on it, for what's on the others.
fn has_rail(p: Vec3, n: usize, routes: &[Route]) -> bool {
    routes.iter().enumerate().filter(|&(other, _)| other != n).all(|(_, route)| {
        // Two curves only cross each other at the far side, where gaps for both would leave nothing.
        let both_bend = route.is_bend() && routes[n].is_bend();
        both_bend || !(WHEELS[0]..WHEELS[1]).contains(&across(route, p))
    })
}

/// Rails, and the ties under them, each with whether it's a rail. They bend and go up in steps of a pixel.
pub fn rail_boxes(track: &Track) -> Vec<(Part, bool)> {
    let routes = track.routes();
    let mut pixels = Pixels::default();
    for (n, route) in routes.iter().enumerate() {
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let p = Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5) * PIXEL;
            let (leg, out) = route.nearest(p);
            // How far up it goes from this pixel to the next, and how high the ground is there, in pixels.
            let rise = route.slope(leg).abs();
            let ground = |out: f32| route.place(leg, out).y / PIXEL;
            let far = across(route, p);
            if (far - GAUGE / 2.0).abs() < PIXEL / 2.0 && has_rail(p, n, &routes) {
                let top = ground(out) + rise / 2.0 - rise.min(1.0) + RAIL / PIXEL;
                // From the ties up. Each step of a slope goes down past the top of the last, or they'd only meet at an edge.
                pixels.fill([x, z], ((top - 2.0 - rise).max(1.0), top), true);
            }
            // Around a bend, it's less far along the inside.
            let corner = (route.legs[0].way + route.legs[1].way).as_vec3() / 2.0;
            let long = if route.is_bend() { (p - 0.5).with_y(0.0).distance(corner) * FRAC_PI_2 } else { 1.0 };
            let tie = [0.125, 0.375].into_iter().find(|tie| (out - tie).abs() * long < TIE.1 && far < TIE.0);
            // Others at a junction lie on the ties of the line that goes through.
            if let Some(tie) = tie.filter(|_| n == 0) {
                let bottom = ground(tie) - 2.0 * rise;
                pixels.fill([x, z], (bottom, bottom + 1.0), false);
            }
        }
    }
    pixels.boxes()
}

/// The pixels of a cell that rails and ties fill, and whether it's a rail. Slopes end a bit over the top of it.
struct Pixels([[[Option<bool>; 16]; Self::HIGH]; 16]);

impl Default for Pixels {
    fn default() -> Self {
        Self([[[None; 16]; Self::HIGH]; 16])
    }
}

impl Pixels {
    const HIGH: usize = 19;

    fn fill(&mut self, [x, z]: [usize; 2], (from, to): (f32, f32), is_rail: bool) {
        for y in from.round() as usize..to.round() as usize {
            // Where a tie is in the way of a rail, the rail goes through.
            let pixel = &mut self.0[x][y][z];
            *pixel = Some(is_rail || *pixel == Some(true));
        }
    }

    /// As few boxes as is simple, which only meet.
    fn boxes(mut self) -> Vec<(Part, bool)> {
        let mut boxes = Vec::new();
        for (x, y, z) in (0..16).flat_map(|x| (0..Self::HIGH).flat_map(move |y| (0..16).map(move |z| (x, y, z)))) {
            let Some(is_rail) = self.0[x][y][z] else { continue };
            let is_same = |x: usize, z: usize| self.0[x][y][z] == Some(is_rail);
            let far_x = (x..16).find(|&x| !is_same(x, z)).unwrap_or(16);
            let far_z = (z..16).find(|&z| !(x..far_x).all(|x| is_same(x, z))).unwrap_or(16);
            for column in &mut self.0[x..far_x] {
                column[y][z..far_z].fill(None);
            }
            let [min, max] = [[x, y, z], [far_x, y + 1, far_z]].map(|p| p.map(|v| v as f32));
            boxes.push((Part::pixels(min, max), is_rail));
        }
        boxes
    }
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

/// All of them, or a part of it at a time up a slope.
fn rails(track: &Track) -> Vec<Part> {
    let parts = rail_boxes(track).into_iter().map(|(part, _)| part);
    if track.is_level() { parts.reduce(Part::around).into_iter().collect() } else { parts.collect() }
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

/// A part of a torch, `wide` and `deep`, from one height to another, in pixels. From the middle of its bottom, upright.
const fn torch_part(wide: [f32; 2], deep: [f32; 2], up: [f32; 2]) -> (Vec3, Vec3) {
    (
        Vec3::new(wide[0] * PIXEL, up[0] * PIXEL, deep[0] * PIXEL),
        Vec3::new(wide[1] * PIXEL, up[1] * PIXEL, deep[1] * PIXEL),
    )
}

/// The parts of a torch: its stick, and then the bark around its end, which has no corners.
const TORCH: [(Vec3, Vec3); 4] = [
    torch_part([-1.0, 1.0], [-1.0, 1.0], [0.0, 7.0]),
    torch_part([-2.0, 2.0], [-1.0, 1.0], [7.0, 11.0]),
    torch_part([-1.0, 1.0], [-2.0, -1.0], [7.0, 11.0]),
    torch_part([-1.0, 1.0], [1.0, 2.0], [7.0, 11.0]),
];
/// Of a candle: its wax or tallow, and the wick in the middle of that.
const CANDLE: [(Vec3, Vec3); 2] =
    [torch_part([-1.5, 1.5], [-1.5, 1.5], [0.0, 5.0]), torch_part([-0.5, 0.5], [-0.5, 0.5], [5.0, 6.0])];

impl TorchKind {
    /// What it's held by, and then its end, which burns.
    pub fn parts(self) -> &'static [(Vec3, Vec3)] {
        match self {
            TorchKind::Torch => &TORCH,
            TorchKind::Candle | TorchKind::Tallow => &CANDLE,
        }
    }

    /// How far its middle is from where pixels meet: a candle is 3 wide, so that its wick is in the middle.
    pub fn aside(self) -> Vec3 {
        match self {
            TorchKind::Torch => Vec3::ZERO,
            TorchKind::Candle | TorchKind::Tallow => Vec3::new(0.5, 0.0, 0.5) * PIXEL,
        }
    }

    /// How high its tip is.
    pub fn tip(self) -> f32 {
        self.parts()[1].1.y
    }
}

/// How high the tip of a torch on a wall is, in pixels. There has to be room for its flame under a ceiling.
const TORCH_TIP: f32 = 12.0;

/// Where the middle of the bottom of a torch is in its cell. It's upright, also on a wall.
pub fn torch_foot(torch: Torch) -> Vec3 {
    let middle = match torch.on.y {
        0 => out_from(torch.on, 3.0 * PIXEL, TORCH_TIP * PIXEL - torch.kind.tip(), 0.0),
        _ => Vec3::new(0.5, 0.0, 0.5),
    };
    middle + torch.kind.aside()
}

/// What holds one on a wall: an arm to the stick of a torch, or one that a candle stands on.
pub fn torch_holder(torch: Torch) -> Option<Part> {
    if torch.on.y != 0 {
        return None;
    }
    if torch.kind == TorchKind::Torch {
        return Some(against_in_pixels(torch.on, (0.0, 2.0), (3.0, 5.0), (-1.0, 1.0)));
    }
    let foot = torch_foot(torch);
    let ((min, max), wall) = (torch.kind.parts()[0], out_from(torch.on, 0.0, foot.y, 0.0));
    Some(Part::new(foot + min - Vec3::Y * PIXEL, foot + max.with_y(0.0)).around(Part::new(wall, wall)))
}

/// One of so many whole numbers from 0 on, at random by place.
fn pick(seed: u32, at: IVec3, of: u32) -> f32 {
    (place_hash01(seed, at.x, at.z) * of as f32).floor()
}

/// Round sacs, close together, not the same everywhere.
fn spider_eggs(at: IVec3) -> Vec<Part> {
    // The middle of each, half of how wide it is, and by how much more it may be, in pixels.
    let sacs = [((5.0, 5.0), 2.0, 2), ((12.0, 4.0), 2.0, 1), ((11.0, 11.0), 2.0, 2), ((4.0, 12.0), 2.0, 1)];
    let sac = |(i, ((x, z), wide, more)): (usize, ((f32, f32), f32, u32))| {
        let wide = wide + pick(0xE66 ^ (i as u32) << 8, at, more);
        // Its bottom and its top are narrower, which looks round.
        [(wide - 1.0, 0.0, 1.0), (wide, 1.0, 2.0 * wide - 1.0), (wide - 1.0, 2.0 * wide - 1.0, 2.0 * wide)]
            .map(|(half, from, to)| Part::pixels([x - half, from, z - half], [x + half, to, z + half]))
    };
    sacs.into_iter().enumerate().flat_map(sac).collect()
}

/// Bones that lie every way, some on others, and a skull on top.
fn bone_heap(at: IVec3) -> Vec<Part> {
    bones_on(Vec::new(), 0, at)
}

/// The bones of a heap from this one on, on what's already there.
fn bones_on(mut heap: Vec<Part>, first: u32, at: IVec3) -> Vec<Part> {
    // How big they are, in pixels, and how far from the middle they lie, at most.
    const LONG: Vec3 = Vec3::new(6.0, 1.0, 1.0);
    const SKULL: Vec3 = Vec3::splat(4.0);
    // Each comes to lie at the lowest of so many places.
    const PLACES: u32 = 4;
    let random = |salt: u32| place_hash01(0xB07E ^ salt << 8, at.x, at.z);
    let from = |salt: u32, size: f32, far: f32| ((16.0 - size) / 2.0 + (random(salt) * 2.0 - 1.0) * far).round();
    for i in first..11 {
        let (size, far) = match i {
            10 => (SKULL, 2.0),
            _ if random(i) < 0.5 => (LONG, 4.5),
            _ => (Vec3::new(LONG.z, LONG.y, LONG.x), 4.5),
        };
        let lies = |place: u32| {
            let salt = 20 + 2 * (i * PLACES + place);
            let min = Vec3::new(from(salt, size.x, far), 0.0, from(salt + 1, size.z, far));
            let part = Part::new(min * PIXEL, (min + size) * PIXEL);
            let is_under = |p: &&Part| [0, 2].into_iter().all(|a| p.min[a] < part.max[a] && part.min[a] < p.max[a]);
            part.moved(Vec3::Y * heap.iter().filter(is_under).map(|p| p.max.y).fold(0.0, f32::max))
        };
        heap.extend((0..PLACES).map(lies).min_by(|a, b| a.min.y.total_cmp(&b.min.y)));
    }
    heap
}

/// How many parts of a heap of ashes are the ashes: the first ones. Few bones stick out of those.
pub const ASHES: usize = 3;

fn ash_heap(at: IVec3) -> [Part; ASHES] {
    let off = |salt: u32| (place_hash01(0xA54E ^ salt << 8, at.x, at.z) * 3.0).floor() - 1.0;
    let (x, z) = (8.0 + off(0), 8.0 + off(1));
    // The highest is the narrowest. None is as high as layers of snow are, not to flicker with those.
    [(6.0, 0.0, 1.0), (4.0, 1.0, 3.0), (2.0, 3.0, 5.0)]
        .map(|(half, from, to)| Part::pixels([x - half, from, z - half], [x + half, to, z + half]))
}

/// How many parts of a heap are its helmet: the last ones.
pub const HELMET_PARTS: usize = 2;

/// The rim and the top of a helmet on a skull that lies there.
fn helmet_on(skull: &Part) -> [Part; HELMET_PARTS] {
    let (low, high) = (skull.min.with_y(skull.max.y), skull.max);
    let (out, up) = (Vec3::new(PIXEL, 0.0, PIXEL), Vec3::Y * PIXEL);
    [Part::new(low - out, high + out + up), Part::new(low + up, high + up * 2.0)]
}

/// Cones that hang on leaves, given what's around those: out of the bottom, and out of the sides, where there's room. They
/// aren't in the way of anything.
pub fn hanging_cones(at: IVec3, around: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let is_free = |to: IVec3| !around(to).is_solid() && !around(to).is_leaves();
    let random = |salt: u32, of: u32| pick(salt ^ (at.y as u32) << 8, at, of);
    // From its top corner, 3 pixels wide and 4 long.
    let cone = |top: Vec3| Part::pixels((top - Vec3::Y * 4.0).to_array(), (top + Vec3::new(3.0, 0.0, 3.0)).to_array());
    let mut cones = Vec::new();
    if is_free(IVec3::NEG_Y) {
        for (i, (x, z)) in [(2.0, 3.0), (9.0, 8.0)].into_iter().enumerate() {
            cones.push(cone(Vec3::new(x + random(0xC1 + i as u32, 4), 0.0, z + random(0xC3 + i as u32, 4))));
        }
    }
    for (i, side) in FLAT_SIDES.into_iter().enumerate().filter(|(_, side)| is_free(*side)) {
        let along = 2.0 + random(0xC5 + i as u32, 10);
        let up = 7.0 + random(0xCB + i as u32, 7);
        // Right outside of the cell.
        let out = |way: i32| match way {
            0 => along,
            1.. => 16.0,
            _ => -3.0,
        };
        cones.push(cone(Vec3::new(out(side.x), up, out(side.z))));
    }
    cones
}

/// Cones that a squirrel hoarded, which lie next to each other and on top, not the same everywhere.
fn cones(count: u8, at: IVec3) -> Vec<Part> {
    // The corner of each, in pixels, and whether it lies along x.
    let places =
        [([2.0, 0.0, 5.0], true), ([9.0, 0.0, 4.0], false), ([4.0, 0.0, 10.0], true), ([5.0, 3.0, 5.0], false)];
    let cone = |(i, (corner, along_x)): (usize, ([f32; 3], bool))| {
        // Its scales, between its stalk, which is shorter, and its tip: from and to where, and how far that's in from the sides.
        let mut pieces = [(0.0, 1.0, 1.0), (1.0, 4.0, 0.0), (4.0, 6.0, 1.0)];
        if pick(0xC04E ^ (i as u32) << 8, at, 2) == 0.0 {
            pieces = pieces.map(|(from, to, inset)| (6.0 - to, 6.0 - from, inset));
        }
        pieces.map(|(from, to, inset)| {
            let place = |along: f32, side: f32| Vec3::from(corner) + turned(Vec3::new(along, side, side), along_x);
            Part::pixels(place(from, inset).to_array(), place(to, 3.0 - inset).to_array())
        })
    };
    places.into_iter().enumerate().take(count.into()).flat_map(cone).collect()
}

/// All around it.
fn torch(torch: Torch) -> Part {
    let foot = torch_foot(torch);
    let parts = torch.kind.parts().iter().map(|&(min, max)| Part::new(foot + min, foot + max));
    parts.chain(torch_holder(torch)).reduce(Part::around).expect("it has parts")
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
        Block::SmallClover => (6.0, 6.0),
        Block::Clover => (8.0, 10.0),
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

/// From where to where the two rails of fences and gates are, in pixels.
const RAILS: [(f32, f32); 2] = [(6.0, 9.0), (12.0, 15.0)];

/// A post, and rails to what's next to it.
fn fence(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let post = Part::pixels([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]);
    let mut parts = vec![Part { capped: next(IVec3::Y) == Block::Air, ..post }];
    for side in FLAT_SIDES {
        let next = next(side);
        if next.in_fence() || next.is_wall() {
            for (nth, up) in RAILS.into_iter().enumerate() {
                let rail = against(side, (0.0, 6.0 * PIXEL), (up.0 * PIXEL, up.1 * PIXEL), (-PIXEL, PIXEL));
                parts.push(Part { capped: nth == 1, ..rail });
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
    let top = if is_full { 1.0 } else { 14.0 * PIXEL };
    // Snow lies on it, but not up in what's over it.
    let is_open = above == Block::Air;
    // How far from the edges of the cell the post and the sides of the wall are.
    let (post, side) = (0.25, 0.3125);
    let part = |x: (f32, f32), z: (f32, f32), top: f32, along_x: bool| {
        let (min, max) = (Vec3::new(x.0, 0.0, z.0), Vec3::new(x.1, top, z.1));
        Part { min: turned(min, along_x), max: turned(max, along_x), capped: is_open || top < 1.0 }
    };
    let across = (side, 1.0 - side);
    let [east, west, south, north] = FLAT_SIDES.map(joins);
    let is_straight = east == west && south == north && east != south;
    if is_straight && (above == Block::Air || above.is_brick_wall()) {
        return vec![part((0.0, 1.0), across, top, east)];
    }
    let mut parts = vec![part((post, 1.0 - post), (post, 1.0 - post), 1.0, true)];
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
    let is_open = next(IVec3::Y) == Block::Air;
    let mut parts = Vec::new();
    // From and to where, along the fence, up, and across it, in pixels.
    let mut add = |along: (f32, f32), up: (f32, f32), across: (f32, f32), capped: bool| {
        let Part { min, max, .. } = Part::pixels([along.0, up.0, across.0], [along.1, up.1, across.1]);
        parts.push(Part { min: turned(min, along_x), max: turned(max, along_x), capped });
    };
    for far in [false, true] {
        let side = |(a, b): (f32, f32)| if far { (16.0 - b, 16.0 - a) } else { (a, b) };
        add(side((0.0, 2.0)), (0.0, 16.0), (6.0, 10.0), is_open);
        // How far along the leaf its rails and its end are.
        let leaf = if open { [(10.0, 14.0), (14.0, 16.0)] } else { [(2.0, 6.0), (6.0, 8.0)] };
        for (part, up) in [(leaf[0], RAILS[0]), (leaf[0], RAILS[1]), (leaf[1], (RAILS[0].0, RAILS[1].1))] {
            if open {
                add(side((0.0, 2.0)), up, part, up.1 > 9.0);
            } else {
                add(side(part), up, (7.0, 9.0), up.1 > 9.0);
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
    let strip = |from: f32, to: f32, inset: [f32; 2]| {
        Part::new(Vec3::new(inset[0], 0.0, from), Vec3::new(1.0 - inset[1], RUG, to))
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
            let from = row as f32 / 16.0;
            row += same.len();
            let to = row as f32 / 16.0;
            let inset = [west, east].map(|joined| if joined { 0.0 } else { f32::from(same[0]) / 16.0 });
            parts.push(if is_far { strip(1.0 - to, 1.0 - from, inset) } else { strip(from, to, inset) });
        }
    }
    let end = |joined: bool| if joined || (west && east) { 0.0 } else { rows };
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

/// The same, in pixels.
fn against_in_pixels(wall: IVec3, out: (f32, f32), up: (f32, f32), across: (f32, f32)) -> Part {
    let [out, up, across] = [out, up, across].map(|(from, to)| (from * PIXEL, to * PIXEL));
    against(wall, out, up, across)
}

/// Two poles and the rungs between them, against a wall.
fn ladder(on: IVec3) -> Vec<Part> {
    let part = |out, up, across| against_in_pixels(on, out, up, across);
    let poles = [(-6.0, -4.0), (4.0, 6.0)].map(|across| part((0.0, 2.0), (0.0, 16.0), across));
    let rungs = [2.0, 6.0, 10.0, 14.0].map(|y| part((0.0, 1.0), (y, y + 1.0), (-4.0, 4.0)));
    poles.into_iter().chain(rungs).collect()
}

/// What's left of the skull, and on either side of it a flat blade with points along its edge, against a wall.
fn antlers(on: IVec3) -> Vec<Part> {
    let skull = against_in_pixels(on, (0.0, 3.0), (1.0, 5.0), (-2.0, 2.0));
    // Out from the wall, up, and across from the middle.
    const HALF: [[(f32, f32); 3]; 7] = [
        [(1.0, 3.0), (4.0, 11.0), (2.0, 7.0)],
        [(1.0, 3.0), (11.0, 14.0), (2.0, 3.0)],
        [(1.0, 3.0), (11.0, 16.0), (4.0, 5.0)],
        [(1.0, 3.0), (11.0, 15.0), (6.0, 7.0)],
        [(1.0, 3.0), (9.0, 10.0), (7.0, 8.0)],
        [(1.0, 3.0), (6.0, 7.0), (7.0, 8.0)],
        // In front of the brow.
        [(3.0, 6.0), (4.0, 5.0), (2.0, 3.0)],
    ];
    let sides = [-1.0, 1.0]
        .into_iter()
        .flat_map(|side| HALF.map(|[out, up, (from, to)]| against_in_pixels(on, out, up, (side * from, side * to))));
    std::iter::once(skull).chain(sides).collect()
}

/// It bends to one side, ever more, up from the floor or down against a wall.
fn tooth(on: IVec3) -> Vec<Part> {
    // From its root on: from and to where, how far across, and half of how thick it is.
    const PIECES: [((f32, f32), (f32, f32), f32); 5] = [
        ((0.0, 2.0), (-3.0, 2.0), 2.0),
        ((2.0, 5.0), (-2.0, 2.0), 2.0),
        ((5.0, 8.0), (-1.0, 2.0), 1.0),
        ((8.0, 11.0), (0.0, 2.0), 1.0),
        ((11.0, 13.0), (1.0, 2.0), 1.0),
    ];
    let piece = |((from, to), across, thick): ((f32, f32), (f32, f32), f32)| {
        if on == IVec3::NEG_Y {
            against_in_pixels(IVec3::NEG_Z, (8.0 - thick, 8.0 + thick), (from, to), across)
        } else {
            against_in_pixels(on, (0.0, 2.0 * thick), (15.0 - to, 15.0 - from), across)
        }
    };
    PIECES.map(piece).to_vec()
}

/// Legs, a seat, and a back between the two that are longer, which is that way.
fn chair(back: IVec3) -> Vec<Part> {
    let (way, side) = (back.as_vec3(), back.as_vec3().cross(Vec3::Y));
    // From and to where, in pixels: towards the back, up, and to the side.
    let part = |along: (f32, f32), up: (f32, f32), across: (f32, f32), capped: bool| {
        let at =
            |along: f32, up: f32, across: f32| Vec3::new(0.5, up * PIXEL, 0.5) + (way * along + side * across) * PIXEL;
        let [from, to] = [at(along.0, up.0, across.0), at(along.1, up.1, across.1)];
        Part { capped, ..Part::between(from, to) }
    };
    let legs = [(-6.0, -4.0), (4.0, 6.0)].into_iter().flat_map(|across| {
        [((-6.0, -4.0), (0.0, SEAT / PIXEL - 2.0)), ((4.0, 6.0), (0.0, 15.0))]
            .map(|(along, up)| part(along, up, across, false))
    });
    let seat = part((-6.0, 4.0), (SEAT / PIXEL - 2.0, SEAT / PIXEL), (-6.0, 6.0), true);
    let slats = [(10.0, 11.0), (12.0, 14.0)].map(|up| part((4.0, 5.0), up, (-4.0, 4.0), up.1 > 11.0));
    legs.chain([seat]).chain(slats).collect()
}

/// Half of how big the board of a sign is: across, up and thick.
pub const SIGN_BOARD: Vec3 = Vec3::new(8.0 * PIXEL, 5.0 * PIXEL, PIXEL);
/// The same for what's written on, inside of its frame.
pub const SIGN_FACE: Vec3 = Vec3::new(7.0 * PIXEL, 4.0 * PIXEL, PIXEL);

/// The middle of the board of a sign, from the corner of its cell, and how it's turned: its front is along z.
pub fn sign_board(sign: Sign) -> (Vec3, Mat3) {
    let middle = sign.on.map_or(Vec3::new(0.5, 11.0 * PIXEL, 0.5), |on| out_from(on, SIGN_BOARD.z, 0.5, 0.0));
    (middle, Mat3::from_rotation_y(-sign.angle()))
}

/// What a sign stands on, unless it's on a wall.
pub fn sign_post(sign: Sign) -> Option<Part> {
    sign.on.is_none().then(|| Part::pixels([7.0, 0.0, 7.0], [9.0, 6.0, 9.0]))
}

fn sign(sign: Sign) -> Vec<Part> {
    let (middle, turn) = sign_board(sign);
    let reach = (turn * SIGN_BOARD).abs();
    std::iter::once(Part::new(middle - reach, middle + reach)).chain(sign_post(sign)).collect()
}

/// How high the top of a table is.
pub const TABLE_TOP: f32 = 1.0;

/// A board, and then boards under its edges, and legs. Tables next to each other are one long one.
fn table(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let joins = |side: IVec3| next(side).is_table();
    let (x, z) = ([joins(IVec3::NEG_X), joins(IVec3::X)], [joins(IVec3::NEG_Z), joins(IVec3::Z)]);
    // From one end to the other, this far from those that are free. All of it is in pixels.
    let across =
        |[low, high]: [bool; 2], inset: f32| (if low { 0.0 } else { inset }, if high { 16.0 } else { 16.0 - inset });
    let part = |x: (f32, f32), y: (f32, f32), z: (f32, f32)| Part::pixels([x.0, y.0, z.0], [x.1, y.1, z.1]);
    // Beside the middle of the cell, on either side.
    let beside = |far: bool, from: f32, to: f32| if far { (16.0 - to, 16.0 - from) } else { (from, to) };
    let mut parts = vec![part((0.0, 16.0), (14.0, 16.0), (0.0, 16.0))];
    for far in [false, true] {
        if !z[usize::from(far)] {
            parts.push(part(across(x, 3.0), (12.0, 14.0), beside(far, 1.0, 2.0)));
        }
        if !x[usize::from(far)] {
            parts.push(part(beside(far, 1.0, 2.0), (12.0, 14.0), across(z, 3.0)));
        }
    }
    for (far_x, far_z) in [(false, false), (true, false), (false, true), (true, true)] {
        if !x[usize::from(far_x)] && !z[usize::from(far_z)] {
            parts.push(part(beside(far_x, 1.0, 3.0), (0.0, 14.0), beside(far_z, 1.0, 3.0)));
        }
    }
    parts
}

/// How high the tops of the two boards of a shelf are, and how far they go out from its back.
pub const SHELF_BOARDS: [f32; 2] = [PIXEL, 9.0 * PIXEL];
pub const SHELF_DEPTH: f32 = 0.5;

/// Two boards between two sides. Shelves next to each other are one long one, and so are those over each other.
fn shelf(back: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let right = back.as_vec3().cross(Vec3::Y).as_ivec3();
    let joins = |side: IVec3| next(side).shelf() == Some(back);
    let ends = [if joins(-right) { -0.5 } else { PIXEL - 0.5 }, if joins(right) { 0.5 } else { 0.5 - PIXEL }];
    let boards = SHELF_BOARDS.map(|top| against(back, (0.0, SHELF_DEPTH - PIXEL), (top - PIXEL, top), ends.into()));
    let top = if joins(IVec3::Y) { 1.0 } else { 12.0 * PIXEL };
    let sides =
        [(-right, (-0.5, PIXEL - 0.5)), (right, (0.5 - PIXEL, 0.5))].into_iter().filter(|(side, _)| !joins(*side));
    boards.into_iter().chain(sides.map(|(_, across)| against(back, (0.0, SHELF_DEPTH), (0.0, top), across))).collect()
}

/// Two posts and a bar.
fn rack(next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let along_x = is_rack_along_x(next);
    let posts = [0.0, 14.0].map(|x| Part::pixels([x, 0.0, 7.0], [x + 2.0, 16.0, 9.0]));
    let bar = Part { capped: true, ..Part::pixels([2.0, BAR / PIXEL, 7.0], [14.0, BAR / PIXEL + 1.0, 9.0]) };
    let parts = posts.into_iter().chain([bar]);
    parts.map(|part| Part { min: turned(part.min, along_x), max: turned(part.max, along_x), ..part }).collect()
}

/// Something round, as wide as from `min` to `max`: without its corners, which are that big. In pixels.
fn round(min: [f32; 3], max: [f32; 3], [x, z]: [(f32, f32); 2]) -> [Part; 3] {
    let (near, far) = (min[2] + z.0, max[2] - z.1);
    [
        Part::pixels([min[0], min[1], near], [max[0], max[1], far]),
        Part::pixels([min[0] + x.0, min[1], min[2]], [max[0] - x.1, max[1], near]),
        Part::pixels([min[0] + x.0, min[1], far], [max[0] - x.1, max[1], max[2]]),
    ]
}

/// A heap of dirt, in uneven steps, which goes on into one next to it; or only a little of it.
fn mound(heap: bool, at: IVec3, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    // How far from the middle each step reaches, and how high it is, in pixels.
    let steps: &[(f32, f32)] = match heap {
        true => &[(7.0, 2.0), (6.0, 3.0), (5.0, 5.0), (4.0, 6.0), (3.0, 8.0)],
        false => &[(6.0, 1.0), (3.0, 2.0)],
    };
    // A pixel less, as much, or one more.
    let random = |seed: u32| pick(seed, at, 3) - 1.0;
    let joins = |side: IVec3| heap && next(side).is_mound();
    let middle = [8.0 + random(0xD0), 8.0 + random(0xD1)];
    let mut parts = Vec::new();
    // Every step is on the one below it.
    let (mut low, mut high, mut bottom) = ([0.0; 2], [16.0f32; 2], 0.0);
    // Where the corners left out of the one below end.
    let mut cut = [(0.0f32, 16.0f32); 2];
    for (i, &(wide, top)) in steps.iter().enumerate() {
        let seed = 0xD100 + i as u32 * 8;
        let mut corners = [(0.0, 0.0); 2];
        for (axis, side) in [IVec3::X, IVec3::Z].into_iter().enumerate() {
            // The saddle between two heaps is lower than they are.
            let goes_on = [-side, side].map(|side| i + 2 < steps.len() && joins(side));
            let reach = [0, 1].map(|end| wide + random(seed + 2 * axis as u32 + end));
            low[axis] = if goes_on[0] { 0.0 } else { (middle[axis] - reach[0]).max(low[axis]) };
            high[axis] = if goes_on[1] { 16.0 } else { (middle[axis] + reach[1]).min(high[axis]) };
            let corner = |goes_on: bool| if goes_on { 0.0 } else { (wide / 3.0).floor() };
            // At least what's left out below, or pixels would hang in the air there.
            corners[axis] =
                (corner(goes_on[0]).max(cut[axis].0 - low[axis]), corner(goes_on[1]).max(high[axis] - cut[axis].1));
            cut[axis] = (low[axis] + corners[axis].0, high[axis] - corners[axis].1);
        }
        let step = round([low[0], bottom, low[1]], [high[0], top, high[1]], corners);
        // It has no corners to leave out where it goes on.
        let is_there = |part: &Part| (part.max - part.min).min_element() > 0.0;
        let capped = heap && i + 1 == steps.len();
        parts.extend(step.into_iter().filter(is_there).map(|part| Part { capped, ..part }));
        bottom = top;
    }
    parts
}

/// Gnawed to a blunt point.
fn stump() -> Vec<Part> {
    let steps = [(4.0, 0.0, 3.0), (3.0, 3.0, 5.0), (2.0, 5.0, 7.0), (1.0, 7.0, 8.0)];
    let part =
        |(wide, from, to): (f32, f32, f32)| Part::pixels([8.0 - wide, from, 8.0 - wide], [8.0 + wide, to, 8.0 + wide]);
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
        return vec![Part::pixels([3.0, 0.0, 3.0], [13.0, 2.0, 13.0])];
    };
    let middle = pick(0x4007, at, 5) - 2.0;
    let way = if pick(0x4008, at, 2) == 0.0 { -1.0 } else { 1.0 };
    let end = 13.0 + pick(0x4009, at, 4);
    // From and to how far out, how high, and half of how wide, in pixels.
    let big = [(0.0, 4.0, 13.0, 4.0), (4.0, 7.0, 8.0, 3.0), (7.0, 11.0, 5.0, 3.0), (11.0, end, 2.0, 2.0)]
        .map(|(from, to, high, half)| ((from, to), high, (middle - half, middle + half)));
    let small = [(0.0, 4.0, 5.0), (4.0, 9.0, 2.0)].map(|(from, to, high)| {
        let middle = middle + way * 5.0;
        ((from, to), high, (middle - 1.0, middle + 1.0))
    });
    let parts = big.into_iter().chain(small);
    parts.map(|(out, high, along)| against_in_pixels(trunk, out, (0.0, high), along)).collect()
}

/// The wheel on a mill that an axle drives: how far its teeth reach from its middle, and its bottom and top.
pub const MILL_WHEEL: (f32, f32, f32) = (0.47, 0.7, 0.79);

/// What a part of a mill is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MillPart {
    Lower,
    Upper,
    /// Where the grain goes in.
    Hole,
    /// Its handle.
    Wood,
    /// Of one that an axle drives: the post that the upper stone turns with, and the wheel on it.
    Driven,
}

/// Two round stones on top of each other, with a hole for the grain and a handle.
pub fn mill(is_driven: bool) -> Vec<(MillPart, Part)> {
    // From the middle, in pixels.
    let part = |x: (f32, f32), up: (f32, f32), z: (f32, f32)| {
        Part::pixels([8.0 + x.0, up.0, 8.0 + z.0], [8.0 + x.1, up.1, 8.0 + z.1])
    };
    // Without its corners, it's round.
    let ends = |near: f32, far: f32, up: (f32, f32)| [(-far, -near), (near, far)].map(|z| part((-near, near), up, z));
    let (low, high) = ((0.0, 4.0), (4.0, 7.0));
    let lower = std::iter::once(part((-7.0, 7.0), low, (-5.0, 5.0))).chain(ends(5.0, 7.0, low));
    let mut parts: Vec<_> = lower.map(|part| (MillPart::Lower, part)).collect();
    let upper = ends(4.0, 5.0, high).into_iter();
    if is_driven {
        let (radius, bottom, top) = MILL_WHEEL;
        let (radius, bottom, top) = (radius / PIXEL, bottom / PIXEL, top / PIXEL);
        let upper = upper.chain([part((-5.0, 5.0), high, (-4.0, 4.0))]);
        parts.extend(upper.map(|part| (MillPart::Upper, part)));
        parts.push((MillPart::Driven, part((-1.0, 1.0), (7.0, top + 1.0), (-1.0, 1.0))));
        parts.push((MillPart::Driven, part((-radius, radius), (bottom, top), (-radius, radius))));
    } else {
        // Around the hole.
        let around = [
            part((-5.0, -1.0), high, (-4.0, 4.0)),
            part((1.0, 5.0), high, (-4.0, 4.0)),
            part((-1.0, 1.0), high, (-4.0, -1.0)),
            part((-1.0, 1.0), high, (1.0, 4.0)),
        ];
        parts.extend(upper.chain(around).map(|part| (MillPart::Upper, part)));
        parts.push((MillPart::Hole, part((-1.0, 1.0), (4.0, 5.0), (-1.0, 1.0))));
        parts.push((MillPart::Wood, part((3.0, 4.0), (7.0, 10.0), (0.0, 1.0))));
    }
    parts
}

/// From the bottom up: its foot, its belly, which is widest in the middle, its neck, and a lid with a knob.
fn pot() -> Vec<Part> {
    let ring = |half: f32, bottom: f32, top: f32| {
        Part::pixels([8.0 - half, bottom, 8.0 - half], [8.0 + half, top, 8.0 + half])
    };
    vec![
        ring(4.0, 0.0, 2.0),
        ring(6.0, 2.0, 4.0),
        ring(7.0, 4.0, 9.0),
        ring(6.0, 9.0, 11.0),
        ring(4.0, 11.0, 13.0),
        ring(5.0, 13.0, 14.0),
        ring(1.0, 14.0, 16.0),
    ]
}

/// How high the water in a pot is, in pixels, and how far its edge is from the middle.
pub const POT_WATER: (f32, f32) = (11.0, 4.0);

pub fn water_in_pot() -> Part {
    let (top, wide) = POT_WATER;
    Part::pixels([8.0 - wide, top - 1.0, 8.0 - wide], [8.0 + wide, top, 8.0 + wide])
}

/// The same without its lid, open enough to see what's in it: its foot, its belly, what the water stands on, and its rim.
fn pot_of_water() -> [Part; 8] {
    let ring = |half: f32, bottom: f32, top: f32| {
        Part::pixels([8.0 - half, bottom, 8.0 - half], [8.0 + half, top, 8.0 + half])
    };
    let rim = |x: (f32, f32), z: (f32, f32)| Part::pixels([x.0, 10.0, z.0], [x.1, 13.0, z.1]);
    [
        ring(4.0, 0.0, 2.0),
        ring(6.0, 2.0, 4.0),
        ring(7.0, 4.0, 9.0),
        ring(6.0, 9.0, 10.0),
        rim((3.0, 13.0), (3.0, 4.0)),
        rim((3.0, 13.0), (12.0, 13.0)),
        rim((3.0, 4.0), (4.0, 12.0)),
        rim((12.0, 13.0), (4.0, 12.0)),
    ]
}

/// What a pot over a fire stands on, from its own cell down to the ground beside the fire: four legs, a frame and two bars.
pub fn pot_stand() -> [Part; 10] {
    let part = |x: (f32, f32), y: (f32, f32), z: (f32, f32)| Part::pixels([x.0, y.0, z.0], [x.1, y.1, z.1]);
    let (near, far, all, between) = ((1.0, 2.0), (14.0, 15.0), (1.0, 15.0), (2.0, 14.0));
    let (legs, top) = ((-16.0, -1.0), (-1.0, 0.0));
    [
        part(near, legs, near),
        part(near, legs, far),
        part(far, legs, near),
        part(far, legs, far),
        part(all, top, near),
        part(all, top, far),
        part(near, top, between),
        part(far, top, between),
        part(between, top, (5.0, 6.0)),
        part(between, top, (10.0, 11.0)),
    ]
}

/// What shines in it is first, then its foot, its lid and the posts between them.
pub fn pale_lantern() -> Vec<Part> {
    let part = Part::pixels;
    let mut parts = vec![
        part([5.0, 1.0, 5.0], [11.0, 9.0, 11.0]),
        part([4.0, 0.0, 4.0], [12.0, 1.0, 12.0]),
        part([4.0, 9.0, 4.0], [12.0, 11.0, 12.0]),
        part([6.0, 11.0, 6.0], [10.0, 13.0, 10.0]),
    ];
    let ends = [(4.0, 5.0), (11.0, 12.0)];
    parts.extend(ends.into_iter().flat_map(|x| ends.map(|z| part([x.0, 1.0, z.0], [x.1, 9.0, z.1]))));
    parts
}

/// How many parts of a heart are what shines: the first ones.
pub const HEART_CORE: usize = 7;

/// What shines, and then the rock around it, which has split along the middle of each side. They only meet, so what shines is in
/// slices, a bit further in than the rock.
pub fn heart() -> Vec<Part> {
    let (split, halves) = ((6.0, 10.0), [(1.0, 6.0), (10.0, 15.0)]);
    let part = |x: (f32, f32), y: (f32, f32), z: (f32, f32)| Part::pixels([x.0, y.0, z.0], [x.1, y.1, z.1]);
    let mut parts = vec![part((1.0, 15.0), split, (1.0, 15.0))];
    for y in halves {
        parts.push(part(split, y, (1.0, 15.0)));
        parts.extend(halves.map(|x| part(x, y, split)));
    }
    // Some corners are a bit bigger than others.
    for (i, big) in [6.0, 5.0, 5.0, 6.0, 5.0, 6.0, 6.0, 5.0].into_iter().enumerate() {
        let min = [i & 1, i >> 1 & 1, i >> 2 & 1].map(|at| at as f32 * (16.0 - big));
        parts.push(Part::pixels(min, min.map(|v| v + big)));
    }
    parts
}

/// How high the bottom of a nest is, in pixels.
pub const NEST_FLOOR: f32 = 1.0;

/// A bowl of twigs: its bottom, and a rim without corners.
pub fn nest() -> Vec<Part> {
    let part = |x: (f32, f32), y: f32, z: (f32, f32)| Part::pixels([x.0, 0.0, z.0], [x.1, y, z.1]);
    let (across, near, far) = ((5.0, 11.0), (3.0, 5.0), (11.0, 13.0));
    let mut parts = vec![part(across, NEST_FLOOR, across)];
    for side in [near, far] {
        parts.extend([part(side, 3.0, across), part(across, 3.0, side)]);
    }
    let corners = [(4.0, 5.0), (11.0, 12.0)];
    parts.extend(corners.into_iter().flat_map(|x| corners.map(|z| part(x, 3.0, z))));
    parts
}

/// A nest of bees, against a trunk, and the combs of honey that hang out of it.
pub fn hive(combs: u8, next: impl Fn(IVec3) -> Block) -> (Vec<Part>, Vec<Part>) {
    let sides = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];
    let trunk = sides.into_iter().find(|&side| next(side).is_full_log()).unwrap_or(IVec3::NEG_Z);
    // From the trunk out, up, and along it, in pixels.
    let part = |out: (f32, f32), y: (f32, f32), along: (f32, f32)| {
        let place = |out: f32, y: f32, along: f32| {
            let [out, y, along] = [out, y, along].map(|v| v * PIXEL);
            let (way, across) = (trunk.as_vec3(), IVec3::new(trunk.z, 0, trunk.x).abs().as_vec3());
            Vec3::new(0.5, y, 0.5) + way * (0.5 - out) + across * (along - 0.5)
        };
        Part::between(place(out.0, y.0, along.0), place(out.1, y.1, along.1))
    };
    let body = vec![
        part((0.0, 6.0), (13.0, 15.0), (4.0, 12.0)),
        part((0.0, 10.0), (7.0, 13.0), (2.0, 14.0)),
        part((0.0, 8.0), (5.0, 7.0), (3.0, 13.0)),
    ];
    let places = [7.0, 4.0, 10.0].into_iter().zip([1.0, 3.0, 2.0]);
    let combs = places.take(combs.into()).map(|(along, low)| part((1.0, 7.0), (low, 5.0), (along, along + 2.0)));
    (body, combs.collect())
}

/// A box for bees under a roof, and the combs of honey that are seen through gaps between its boards.
pub fn beehive(combs: u8) -> (Vec<Part>, Vec<Part>) {
    let around = |from: f32, to: f32, inset: f32| Part::pixels([inset, from, inset], [16.0 - inset, to, 16.0 - inset]);
    // The way in is under the lowest board.
    let mut body = vec![around(0.0, 2.0, 1.0), around(14.0, 16.0, 0.0)];
    let floors = [2.0, 6.0, 10.0];
    body.extend(floors.map(|y| around(y + 1.0, y + 4.0, 2.0)));
    let gaps = floors.into_iter().enumerate();
    let (full, empty): (Vec<_>, Vec<_>) = gaps.partition(|(i, _)| *i < combs.into());
    body.extend(empty.into_iter().map(|(_, y)| around(y, y + 1.0, 4.0)));
    (body, full.into_iter().map(|(_, y)| around(y, y + 1.0, 2.0)).collect())
}

/// Those in a nest, that far up, in pixels.
pub fn eggs(count: u8, up: f32) -> impl Iterator<Item = Part> {
    let places = [(5.0, 6.0), (9.0, 8.0), (8.0, 5.0), (6.0, 9.0)];
    places.into_iter().take(count.into()).map(move |(x, z)| Part::pixels([x, up, z], [x + 2.0, up + 2.0, z + 2.0]))
}

/// Pieces of ice around a dragon's egg, some of them higher.
pub fn dragon_nest() -> Vec<Part> {
    // The middle of each, and how high it is.
    let pieces = [
        ((14.0, 8.0), 5.0),
        ((12.0, 12.0), 3.0),
        ((8.0, 14.0), 6.0),
        ((4.0, 12.0), 4.0),
        ((2.0, 8.0), 5.0),
        ((4.0, 4.0), 3.0),
        ((8.0, 2.0), 6.0),
        ((12.0, 4.0), 4.0),
    ];
    let pieces = pieces.map(|((x, z), high)| Part::pixels([x - 2.0, 0.0, z - 2.0], [x + 2.0, high, z + 2.0]));
    pieces.into_iter().chain(round([4.0, 0.0, 4.0], [12.0, 1.0, 12.0], [(2.0, 2.0); 2])).collect()
}

/// The one in there, if there is one. It's in slices, each of them without corners.
pub fn dragon_eggs(count: u8) -> impl Iterator<Item = Part> {
    // Half of how wide each is, from where to where, and how big its corners are.
    let slices = [
        (3.0, (1.0, 2.0), 1.0),
        (4.0, (2.0, 4.0), 2.0),
        (4.0, (4.0, 9.0), 1.0),
        (3.0, (9.0, 12.0), 1.0),
        (2.0, (12.0, 14.0), 1.0),
    ];
    let slices = slices.into_iter().filter(move |_| count > 0);
    slices.flat_map(|(half, (from, to), corner)| {
        round([8.0 - half, from, 8.0 - half], [8.0 + half, to, 8.0 + half], [(corner, corner); 2])
    })
}

/// Half of a bed: the board at its end, the frame, and the blanket; and at the head, the mattress and the pillow.
pub fn bed(bed: Bed) -> Vec<Part> {
    let (way, side) = (bed.way.as_vec3(), bed.way.as_vec3().cross(Vec3::Y));
    // From and to where, from this half's foot end to its head end, up, and how far to both sides, in pixels.
    let part = |along: (f32, f32), up: (f32, f32), wide: f32| {
        let at = |along: f32, up: f32, across: f32| {
            Vec3::new(0.5, up * PIXEL, 0.5) + (way * (along - 8.0) + side * across) * PIXEL
        };
        Part::between(at(along.0, up.0, -wide), at(along.1, up.1, wide))
    };
    let top = Block::Bed.height() / PIXEL;
    if bed.is_head {
        vec![
            part((15.0, 16.0), (0.0, 14.0), 8.0),
            part((0.0, 15.0), (2.0, 5.0), 7.0),
            part((0.0, 6.0), (5.0, top), 8.0),
            part((6.0, 15.0), (5.0, 8.0), 7.0),
            part((8.0, 14.0), (8.0, 10.0), 5.0),
        ]
    } else {
        vec![part((0.0, 1.0), (0.0, 11.0), 8.0), part((1.0, 16.0), (2.0, 5.0), 7.0), part((1.0, 16.0), (5.0, top), 8.0)]
    }
}

/// A bed for an animal: the straw, and the low boards around it. A large one goes on in the next cell, that way.
pub fn animal_bed(to_other: Option<IVec3>) -> Vec<Part> {
    let along = to_other.unwrap_or(IVec3::X).as_vec3();
    let across = along.cross(Vec3::Y);
    // From the middle: how far it goes toward the other half, if there's one, and how far to all other sides.
    let (half, high) = if to_other.is_some() { (7.0 * PIXEL, 4.0 * PIXEL) } else { (6.0 * PIXEL, STRAW + PIXEL) };
    let end = if to_other.is_some() { 0.5 } else { half };
    let part = |to: (f32, f32), up: f32, aside: (f32, f32)| {
        let at = |to: f32, up: f32, aside: f32| Vec3::new(0.5, up, 0.5) + along * to + across * aside;
        Part::between(at(to.0, 0.0, aside.0), at(to.1, up, aside.1))
    };
    let inside = half - BOARD;
    let mut parts = vec![
        part((-inside, if to_other.is_some() { end } else { inside }), high - PIXEL, (-inside, inside)),
        part((-half, end), high, (-half, -inside)),
        part((-half, end), high, (inside, half)),
        part((-half, -inside), high, (-inside, inside)),
    ];
    if to_other.is_none() {
        parts.push(part((inside, half), high, (-inside, inside)));
    }
    parts
}

/// Those in a small one.
pub fn eggs_on_straw(count: u8) -> impl Iterator<Item = Part> {
    eggs(count, STRAW / PIXEL)
}

/// How high the straw in a small one is, and how thick the boards around it are.
const STRAW: f32 = 2.0 * PIXEL;
const BOARD: f32 = PIXEL;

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
            // The ledge on it is right at the side of the frame.
            true => Vec3::new(FRAME + LEAF + LEDGE + v.z, v.y, FRAME + v.x),
            false => Vec3::new(FRAME + v.x, v.y, 0.5 + v.z),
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
        (if self.is_top { 0.0 } else { FRAME }, if self.has_top { 1.0 } else { 1.0 - FRAME })
    }

    /// The frame around the leaf, for so much of the thickness of the wall.
    pub fn frame(&self, (from, to): (f32, f32)) -> Vec<Part> {
        let part = |x: (f32, f32), y: (f32, f32)| self.place(Vec3::new(x.0, y.0, from), Vec3::new(x.1, y.1, to));
        let far = 1.0 - FRAME;
        let mut parts = vec![part((0.0, FRAME), (0.0, 1.0)), part((far, 1.0), (0.0, 1.0))];
        if !self.has_top {
            parts.push(part((FRAME, far), (far, 1.0)));
        }
        if !self.is_top {
            parts.push(part((FRAME, far), (0.0, FRAME)));
        }
        parts
    }
}

/// How thick the frame of a door is.
const FRAME: f32 = PIXEL;
/// How thick half of a door's leaf is, how wide it is, and how thick the ledge on either side is.
pub const LEAF: f32 = PIXEL;
pub const LEAF_WIDE: f32 = 1.0 - 2.0 * FRAME;
pub const LEDGE: f32 = PIXEL;

/// The frame and the leaf.
fn door(block: Block, next: impl Fn(IVec3) -> Block) -> Vec<Part> {
    let hung = Hung::new(block, next);
    let (bottom, top) = hung.bottom_and_top();
    let mut parts = hung.frame((0.0, 1.0));
    parts.push(hung.place_on_leaf(Vec3::new(0.0, bottom, -LEAF), Vec3::new(LEAF_WIDE, top, LEAF)));
    parts
}

/// An animal flap: a hole through a wall, with strips of hide that hang in it.
pub struct Flap {
    hung: Hung,
}

impl Flap {
    /// How wide the posts at the sides of the hole are, and how high it is, from the sill. Without that, one would see
    /// that the ground under it isn't drawn.
    const POST: f32 = 2.0 * PIXEL;
    const SILL: f32 = PIXEL;
    const HIGH: f32 = 14.0 * PIXEL;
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
        const LAP: f32 = PIXEL;
        const THICK: f32 = PIXEL;
        let wide = (1.0 - 2.0 * Self::POST) / Self::STRIPS as f32;
        std::array::from_fn(|i| {
            let from = Self::POST + wide * i as f32;
            let (a, b) = (if i == 0 { 0.0 } else { LAP }, if i + 1 == Self::STRIPS { 0.0 } else { LAP });
            let z = 0.5 - THICK * (i % 2) as f32;
            // Some are a bit shorter.
            let bottom = Self::SILL + [0.0, PIXEL, 0.0, PIXEL][i];
            self.hung.place(Vec3::new(from - a, bottom, z), Vec3::new(from + wide + b, Self::HIGH, z + THICK))
        })
    }
}

/// What a part of a campfire is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FirePart {
    Ash,
    Stone,
    /// The feet of logs, and the rest of them, which is burnt.
    Bark,
    Burnt,
}

/// A ring of stones that don't touch, with ash in it, and burnt logs that climb in steps to the middle.
pub fn fire_parts() -> Vec<(FirePart, Part)> {
    // From the corner of each stone to the other, seen from above.
    const STONES: [[f32; 4]; 8] = [
        [6.0, 1.0, 10.0, 3.0],
        [11.0, 2.0, 14.0, 5.0],
        [13.0, 6.0, 15.0, 10.0],
        [11.0, 11.0, 14.0, 14.0],
        [6.0, 13.0, 10.0, 15.0],
        [2.0, 11.0, 5.0, 14.0],
        [1.0, 6.0, 3.0, 10.0],
        [2.0, 2.0, 5.0, 5.0],
    ];
    let stones = STONES.map(|[x, z, to_x, to_z]| (FirePart::Stone, Part::pixels([x, 0.0, z], [to_x, FIRE_RING, to_z])));
    let ash = round([3.0, 0.0, 3.0], [13.0, 1.0, 13.0], [(2.0, 2.0); 2]);
    // The steps of a log from the west, and of one from the north, which ends below it. None is level with
    // snow, whose layers are 2 pixels high: that would flicker.
    let west = [
        (FirePart::Bark, [3.0, 1.0, 6.0], [5.0, 3.0, 8.0]),
        (FirePart::Burnt, [5.0, 2.0, 6.0], [7.0, 5.0, 8.0]),
        (FirePart::Burnt, [7.0, 2.0, 6.0], [9.0, 7.0, 8.0]),
    ];
    let north = [
        (FirePart::Bark, [8.0, 1.0, 3.0], [10.0, 3.0, 5.0]),
        (FirePart::Burnt, [8.0, 2.0, 5.0], [10.0, 5.0, 6.0]),
        (FirePart::Burnt, [9.0, 2.0, 6.0], [10.0, 5.0, 8.0]),
    ];
    // And what has fallen off between them.
    let fallen = [(FirePart::Burnt, [5.0, 1.0, 4.0], [7.0, 3.0, 6.0])];
    // The same from the other side.
    let logs = west.into_iter().chain(north).chain(fallen).flat_map(|(kind, min, max)| {
        let across = Part::pixels([16.0 - max[0], min[1], 16.0 - max[2]], [16.0 - min[0], max[1], 16.0 - min[2]]);
        [(kind, Part::pixels(min, max)), (kind, across)]
    });
    ash.map(|part| (FirePart::Ash, part)).into_iter().chain(stones).chain(logs).collect()
}

/// How high the ring of stones is, in pixels.
const FIRE_RING: f32 = 3.0;

/// The ring, and what sticks out of it.
fn campfire() -> Vec<Part> {
    vec![Part::pixels([1.0, 0.0, 1.0], [15.0, FIRE_RING, 15.0]), Part::pixels([5.0, FIRE_RING, 5.0], [11.0, 7.0, 11.0])]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_a_campfire_is_level_with_snow() {
        for (kind, part) in fire_parts() {
            assert_eq!(part.max.y / PIXEL % 2.0, 1.0, "{kind:?}");
        }
    }

    /// Each of the two rails, also where they bend or go up, and on to the ones in the next cell.
    #[test]
    fn rails_are_in_one_piece() {
        let ways = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
        let pairs = ways.into_iter().flat_map(|a| ways.map(|b| (a, b))).filter(|(a, b)| a != b);
        let climbs = [(0, 0), (1, 0), (1, 1), (1, -1), (0, -1)];
        for ((a, b), up) in pairs.flat_map(|pair| climbs.map(|up| (pair, up))) {
            // Only straight ones climb.
            if a != -b && up != (0, 0) {
                continue;
            }
            let is_rail = |to: IVec3| to == a + IVec3::Y * up.0 || to == b + IVec3::Y * up.1;
            let next = |to: IVec3| {
                if is_rail(to) { Block::Rails.rails_along(to.with_y(0).abs()) } else { Block::Air }
            };
            let track = Track::new(a.abs(), next);
            assert_eq!(track.legs.iter().filter(|leg| leg.to.is_some()).count(), 2);
            let mut left: std::collections::HashSet<IVec3> = Default::default();
            for (part, _) in rail_boxes(&track).into_iter().filter(|(_, is_rail)| *is_rail) {
                let [min, max] = [part.min, part.max].map(|p| (p / PIXEL).round().as_ivec3());
                left.extend(
                    (min.x..max.x).flat_map(|x| {
                        (min.y..max.y).flat_map(move |y| (min.z..max.z).map(move |z| IVec3::new(x, y, z)))
                    }),
                );
            }
            for (way, up) in [(a, up.0), (b, up.1)].into_iter().filter(|leg| leg.1 >= 0) {
                let is_at_end = |p: &&IVec3| p.y == 1 + 16 * up && (**p * 2 + 1 - 16).dot(way) == 15;
                assert_eq!(left.iter().filter(is_at_end).count(), 2, "{a} {b} {up:?} at {way}");
            }
            let mut pieces = 0;
            while let Some(&first) = left.iter().next() {
                pieces += 1;
                left.remove(&first);
                let mut open = vec![first];
                while let Some(p) = open.pop() {
                    let beside = (-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec3::new(x, 0, z)));
                    for q in beside.chain([IVec3::Y, IVec3::NEG_Y]).map(|to| p + to) {
                        if left.remove(&q) {
                            open.push(q);
                        }
                    }
                }
            }
            assert_eq!(pieces, 2, "{a} {b} {up:?}");
        }
    }

    /// Whether there's a part right under a pixel.
    fn is_held(parts: &[Part], x: i32, y: f32, z: i32) -> bool {
        let p = (Vec3::new(x as f32, 0.0, z as f32) + 0.5) * PIXEL;
        parts.iter().any(|part| {
            part.max.y == y && (part.min.x..part.max.x).contains(&p.x) && (part.min.z..part.max.z).contains(&p.z)
        })
    }

    /// The pixels at the bottom of a part.
    fn pixels_of(part: &Part) -> impl Iterator<Item = (i32, i32)> + use<> {
        let [x, z] = [(part.min.x, part.max.x), (part.min.z, part.max.z)]
            .map(|(from, to)| (from / PIXEL) as i32..(to / PIXEL) as i32);
        x.flat_map(move |x| z.clone().map(move |z| (x, z)))
    }

    #[test]
    fn no_dirt_of_a_heap_hangs_in_the_air() {
        for (i, heap) in (0..400).flat_map(|i| [(i, true), (i, false)]) {
            let next = |side: IVec3| if i % 4 == 0 && side == IVec3::X { Block::Mound } else { Block::Air };
            let parts = mound(heap, IVec3::new(i, 60, i * 7), next);
            for part in parts.iter().filter(|part| part.min.y > 0.0) {
                assert!(pixels_of(part).all(|(x, z)| is_held(&parts, x, part.min.y, z)), "{i} {heap}: {part:?}");
            }
        }
    }

    #[test]
    fn the_cone_on_top_lies_on_the_others() {
        for i in 0..64 {
            let parts = cones(4, IVec3::new(i, 60, i * 7));
            let (below, top) = parts.split_at(9);
            let is_on = |part: &Part| pixels_of(part).any(|(x, z)| is_held(below, x, part.min.y, z));
            assert!(top.iter().any(is_on), "{i}");
        }
    }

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
            assert_eq!((reach(way), reach(-way)), (0.5, 0.5), "{side}");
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
