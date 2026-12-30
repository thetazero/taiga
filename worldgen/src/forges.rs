//! Forges that smiths dug into volcanoes, and never left. There's one in each.
//!
//! From a gate high up on the flank, a gallery winds down around the pit, with windows onto the lava and rooms on its other side.
//! At the bottom it ends at a bridge, which goes to an island in the middle of the lake. What they made there still burns.
//!
//! All places are counted from the middle of the volcano, along x and z. What's in one is only blocks, like all of the land: a
//! smith rises from each heap of ashes, and new ones come from the ember heart, see `sim/src/hearts.rs`.

use crate::blocks::{Blocks, square, stairs_up};
use crate::generate::{WATER_LEVEL, bare_ground};
use crate::volcanoes::{self, LAVA, Volcano};
use glam::{IVec2, IVec3, Vec2, Vec3Swizzles};
use std::f32::consts::TAU;
use std::sync::Arc;
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::by_seed::BySeed;
use taiga_matter::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::noise::{Random, hash};

/// Where the gallery is, in blocks from the edge of the pit, and how high.
const GALLERY: [f32; 2] = [4.5, 7.5];
const HIGH: i32 = 4;
/// How far it goes along for each block down, more or less.
const LONG: f32 = 7.0;
/// How high up the gate is, of how high the volcano is.
const GATE: f32 = 0.62;
/// How high the floor of the bridge is over the ocean: there's a block of air under it.
const BRIDGE: i32 = LAVA + 2;
/// How wide the island is, from its middle.
const ISLAND: f32 = 5.5;
/// How far apart windows and lights are in the gallery, in blocks.
const WINDOWS: f32 = 13.0;
const LIGHTS: f32 = 5.0;
/// How many places for rooms are left empty, how thick the rock over one is at least, and how thick between two.
const EMPTY: f32 = 0.12;
const ROOF: i32 = 3;
const APART: i32 = 2;
/// How long the way into the mountain is at most.
const LONGEST: i32 = 70;
/// How many planks of the bridge are gone, but for those in its middle.
const GONE: f32 = 0.3;

pub struct Forge {
    volcano: Volcano,
    /// Where to stand in front of the gate, and the ember heart.
    pub gate: IVec3,
    pub heart: IVec3,
    /// The middle of each room, on its floor, and what it is.
    pub rooms: Vec<(&'static str, IVec3)>,
    blocks: HashMap<(i32, i32), Vec<(i32, Block)>>,
}

/// All that there are, one for each volcano.
fn all(seed: u32) -> Arc<Vec<Forge>> {
    static KNOWN: BySeed<Arc<Vec<Forge>>> = BySeed::new(20);
    KNOWN.get(seed, || Arc::new(volcanoes::all(seed).iter().map(|v| Plan::new(seed, v.clone()).build()).collect()))
}

/// The one in a volcano, if it's by this column.
pub fn by(seed: u32, x: i32, z: i32) -> Option<(Arc<Vec<Forge>>, usize)> {
    if !volcanoes::is_by(seed, x, z) {
        return None;
    }
    let all = all(seed);
    let i = all.iter().position(|forge| forge.volcano.is_by(x, z))?;
    Some((all, i))
}

/// A room, or the way into one: a box of cells, both corners included, and which way it goes into the rock.
#[derive(Clone, Copy, Debug)]
struct Space {
    low: IVec3,
    high: IVec3,
}

impl Space {
    /// This wide to both sides of a line from somewhere this way, so long and so high.
    fn along(from: IVec3, way: IVec3, long: i32, wide: i32, high: i32) -> Self {
        let (side, to) = (IVec3::new(way.z.abs(), 0, way.x.abs()) * wide, from + way * (long - 1));
        Self { low: from.min(to) - side, high: from.max(to) + side + IVec3::Y * (high - 1) }
    }

    fn meets(&self, other: &Self) -> bool {
        self.low.cmple(other.high + APART).all() && other.low.cmple(self.high + APART).all()
    }

    fn cells(self) -> impl Iterator<Item = IVec3> {
        let Self { low, high } = self;
        (low.x..=high.x)
            .flat_map(move |x| (low.z..=high.z).flat_map(move |z| (low.y..=high.y).map(move |y| IVec3::new(x, y, z))))
    }
}

struct Room {
    space: Space,
    /// The first cell in it, in the middle of the side that one comes in from, and the way from there.
    from: IVec3,
    way: IVec3,
    long: i32,
    wide: i32,
}

impl Room {
    /// A cell on its floor, so far in and so far to the side of the middle.
    fn at(&self, far: i32, aside: i32) -> IVec3 {
        self.from + self.way * far + IVec3::new(-self.way.z, 0, self.way.x) * aside
    }
}

/// How long and high a room is, how far it goes to each side, and what's in it.
struct Kind {
    name: &'static str,
    long: i32,
    high: i32,
    wide: i32,
    fill: fn(&mut Blocks, &Room),
}

static KINDS: [Kind; 6] = [
    Kind { name: "smithy", long: 9, high: 5, wide: 4, fill: fill_smithy },
    Kind { name: "lavafall", long: 13, high: 8, wide: 5, fill: fill_lavafall },
    Kind { name: "quarters", long: 11, high: 4, wide: 3, fill: fill_quarters },
    Kind { name: "crucible", long: 11, high: 6, wide: 5, fill: fill_crucible },
    Kind { name: "store", long: 7, high: 4, wide: 3, fill: fill_store },
    Kind { name: "hall", long: 15, high: 6, wide: 5, fill: fill_hall },
];

struct Plan {
    seed: u32,
    volcano: Volcano,
    blocks: Blocks,
    /// Which way out the gate is, by which of the ways, and which way around the gallery goes down.
    out: i32,
    turns: i32,
    /// How high the floors at its top and its bottom are, and how many quarters of a turn it takes.
    top: i32,
    bottom: i32,
    quarters: i32,
    taken: Vec<Space>,
    rooms: Vec<(&'static str, IVec3)>,
}

impl Plan {
    fn new(seed: u32, volcano: Volcano) -> Self {
        let mut random = Random(hash(seed ^ 0xF04E, volcano.middle.x, volcano.middle.y));
        let out = (random.next() * 4.0) as i32 % 4;
        let turns = if random.next() < 0.5 { 1 } else { -1 };
        let bottom = WATER_LEVEL + BRIDGE;
        let top = (WATER_LEVEL + (GATE * volcano.high) as i32).max(bottom + 16);
        let around = TAU * (volcano.pit + GALLERY[0] + 1.5);
        let quarters = (((top - bottom) as f32 * LONG / around * 4.0).round() as i32).max(3);
        let blocks = Blocks { seed, random, all: HashMap::default(), kept: HashSet::default() };
        Self { seed, volcano, blocks, out, turns, top, bottom, quarters, taken: Vec::new(), rooms: Vec::new() }
    }

    fn build(mut self) -> Forge {
        self.dig_gallery();
        let gate = self.dig_gate();
        self.pour_lavafalls();
        self.add_rooms();
        let heart = self.build_island();
        let mut columns: HashMap<_, Vec<_>> = HashMap::default();
        for (p, block) in self.blocks.all {
            columns.entry((p.x, p.z)).or_default().push((p.y, block));
        }
        columns.values_mut().for_each(|column| column.sort_unstable_by_key(|c| c.0));
        Forge { volcano: self.volcano, gate, heart, rooms: self.rooms, blocks: columns }
    }

    fn ground(&self, at: IVec2) -> i32 {
        let at = self.volcano.middle + at;
        bare_ground(self.seed, at.x, at.y)
    }

    /// Which way out it is after so many quarters.
    fn way(&self, quarter: i32) -> IVec3 {
        WAYS[(self.out + self.turns * quarter).rem_euclid(4) as usize]
    }

    /// How far down the gallery a place around the pit is, in turns from the gate, 0 to 1.
    fn turned(&self, at: IVec2) -> f32 {
        let out = self.way(0).xz().as_vec2();
        // `WAYS` go around from the north to the east.
        let angle = out.perp_dot(at.as_vec2()).atan2(out.dot(at.as_vec2())) / TAU;
        (angle * self.turns as f32).rem_euclid(1.0)
    }

    /// The y of the gallery's floor after so many turns.
    fn floor(&self, turned: f32) -> i32 {
        let far = turned * 4.0 / self.quarters as f32;
        self.top - ((self.top - self.bottom) as f32 * far.clamp(0.0, 1.0)).round() as i32
    }

    /// The columns that are between so far and so far from the middle, and how far they are.
    fn ring(from: f32, to: f32) -> impl Iterator<Item = (IVec2, f32)> {
        square(IVec2::ZERO, to.ceil() as i32)
            .map(|at| (at, at.as_vec2().length()))
            .filter(move |(_, far)| (from..to).contains(far))
    }

    fn dig_gallery(&mut self) {
        let edge = self.volcano.pit;
        let [inner, outer] = GALLERY.map(|by| edge + by);
        let around = TAU * (inner + outer) / 2.0;
        // A few steps on at both ends, to stand on.
        let landing = 2.5 / around;
        let last = self.quarters as f32 / 4.0;
        for (at, far) in Self::ring(edge - 4.0, outer + 1.0) {
            let turned = self.turned(at);
            for turned in (-1..=2).map(|lap| turned + lap as f32) {
                if !(-landing..=last + landing).contains(&turned) {
                    continue;
                }
                let floor = self.floor(turned);
                let p = IVec3::new(at.x, floor, at.y);
                let along = turned * around;
                if (inner..outer).contains(&far) {
                    self.blocks.set(p, Block::Basalt);
                    (1..=HIGH).for_each(|y| self.blocks.hollow(p + IVec3::Y * y));
                    let is_middle = (far - (inner + outer) / 2.0).abs() < 0.75;
                    // Lava stands in cracks in the roof, and shines through.
                    let is_light = is_middle && along.rem_euclid(LIGHTS) < 1.0;
                    self.blocks.wall(p + IVec3::Y * (HIGH + 1), if is_light { Block::Lava } else { Block::Basalt });
                    if is_light {
                        self.blocks.wall(p + IVec3::Y * (HIGH + 2), Block::Basalt);
                    }
                } else if far < inner && (0.0..last).contains(&turned) {
                    let off = (along.rem_euclid(WINDOWS) - WINDOWS / 2.0).abs();
                    let is_sill = (inner - 1.0..inner).contains(&far);
                    for y in 0..=HIGH {
                        let is_open = off < 1.6 && (2..HIGH).contains(&y);
                        match () {
                            _ if is_open => self.blocks.hollow(p + IVec3::Y * y),
                            _ if is_sill && off < 2.8 => self.blocks.wall(p + IVec3::Y * y, Block::Obsidian),
                            _ if is_sill => self.blocks.wall(p + IVec3::Y * y, Block::BasaltBricks),
                            _ => (),
                        }
                    }
                }
            }
        }
    }

    /// Where the gallery's outer side is after so many quarters of a turn, on its floor.
    fn side(&self, quarter: i32) -> IVec3 {
        let out = (self.volcano.pit + GALLERY[1]).ceil() as i32;
        (self.way(quarter) * out).with_y(self.floor(quarter as f32 / 4.0) + 1)
    }

    /// From the top of the gallery straight out of the mountain. Returns where to stand in front of it.
    fn dig_gate(&mut self) -> IVec3 {
        let (way, from) = (self.way(0), self.side(0) - self.way(0));
        let aside = IVec3::new(-way.z, 0, way.x);
        let is_out = |plan: &Self, n: i32| {
            (-2..=2).all(|side| plan.ground((from + way * n + aside * side).xz()) < from.y + HIGH)
        };
        let long = (2..LONGEST).find(|&n| is_out(self, n)).unwrap_or(LONGEST);
        // The ground in front of it slopes, so it goes on until that's lower.
        let end = (long..LONGEST).find(|&n| self.ground((from + way * n).xz()) < from.y).unwrap_or(LONGEST) + 2;
        for n in 0..end {
            for side in -2..=2i32 {
                let p = from + way * n + aside * side;
                let is_side = side.abs() == 2;
                if n >= long {
                    // In the open.
                    self.blocks.set(p - IVec3::Y, Block::BasaltBricks);
                    (0..HIGH + 3).for_each(|y| self.blocks.hollow(p + IVec3::Y * y));
                    continue;
                }
                // A frame every few blocks, and all of the last ones.
                let is_frame = n % 6 == 5 || n + 2 >= long;
                self.blocks.wall(p - IVec3::Y, Block::BasaltBricks);
                for y in 0..=HIGH {
                    let block = match () {
                        _ if !is_side && y < HIGH => Block::Air,
                        _ if is_frame => Block::Obsidian,
                        _ => Block::BasaltBricks,
                    };
                    if block == Block::Air {
                        self.blocks.hollow(p + IVec3::Y * y);
                    } else {
                        self.blocks.wall(p + IVec3::Y * y, block);
                    }
                }
                if side == 0 && is_frame && n + 2 < long {
                    self.blocks.set(p + IVec3::Y * HIGH, Block::Lava);
                    self.blocks.set(p + IVec3::Y * (HIGH + 1), Block::Basalt);
                }
            }
        }
        // Fires at the front corners of the terrace, that show from far off.
        for side in [-2, 2] {
            let p = from + way * (end - 1) + aside * side;
            (0..3).for_each(|y| self.blocks.set(p + IVec3::Y * y, if y == 2 { Block::Lava } else { Block::Obsidian }));
        }
        self.taken.push(Space::along(from + way * 2, way, end, 3, HIGH + 3));
        from + way * (long + 1)
    }

    /// Lava runs down the walls of the pit in a few places, between the ways that rooms and the bridge go.
    fn pour_lavafalls(&mut self) {
        let edge = self.volcano.pit;
        let mut falls = Vec::new();
        for i in 0..8 {
            if self.blocks.is_lucky(0.5) {
                falls.push((Vec2::from_angle((i as f32 + 0.5) / 8.0 * TAU), self.blocks.pick(14, 34)));
            }
        }
        for (at, far) in Self::ring(edge - 6.0, edge + 1.5) {
            let fall =
                falls.iter().find(|(way, _)| way.perp_dot(at.as_vec2()).abs() < 1.6 && way.dot(at.as_vec2()) > 0.0);
            let Some((_, high)) = fall else { continue };
            // It comes out of the wall, and runs down on it.
            let (low, top) = (WATER_LEVEL + LAVA, self.ground(at));
            for y in low + 1..=(low + high).min(top) {
                let is_front = y + 1 > top
                    || far < edge - 1.0
                    || self.ground((at.as_vec2() * (1.0 - 1.0 / far)).round().as_ivec2()) < y;
                if is_front {
                    self.blocks.set(IVec3::new(at.x, y, at.y), Block::Lava);
                }
            }
        }
    }

    fn add_rooms(&mut self) {
        // One of each first, and then any.
        let mut left: Vec<&Kind> = Vec::new();
        for quarter in 1..=self.quarters {
            // Its end is where the bridge starts, on the other side.
            if quarter < self.quarters && self.blocks.is_lucky(EMPTY) {
                continue;
            }
            for _ in 0..KINDS.len() {
                if left.is_empty() {
                    left = KINDS.iter().collect();
                }
                let i = self.blocks.pick(0, left.len() as i32 - 1) as usize;
                if self.add_room(quarter, left[i]) {
                    left.swap_remove(i);
                    break;
                }
            }
        }
        // Between those, where the gallery goes across, rooms are farther in.
        for quarter in 0..self.quarters {
            let i = self.blocks.pick(0, KINDS.len() as i32 - 1) as usize;
            self.add_room_between(quarter, &KINDS[i]);
        }
    }

    fn add_room(&mut self, quarter: i32, kind: &'static Kind) -> bool {
        let way = self.way(quarter);
        self.dig_room(self.side(quarter), way, 3, kind)
    }

    /// Halfway to the next quarter, out the way of the one before.
    fn add_room_between(&mut self, quarter: i32, kind: &'static Kind) -> bool {
        let (way, next) = (self.way(quarter), self.way(quarter + 1));
        let far = ((self.volcano.pit + GALLERY[0] + 1.5) * 0.5f32.sqrt()).round() as i32;
        let from = (way * far + next * far).with_y(self.floor((quarter as f32 + 0.5) / 4.0) + 1);
        self.dig_room(from + way * 2, way, 9, kind)
    }

    /// Dig a room this far in from a place in the gallery, if there's enough rock for it.
    fn dig_room(&mut self, from: IVec3, way: IVec3, lead: i32, kind: &'static Kind) -> bool {
        let Kind { name, long, high, wide, fill } = *kind;
        let start = from + way * lead;
        let space = Space::along(start, way, long, wide, high);
        let walls = Space { low: space.low - 1, high: space.high + 1 };
        let is_free = self.taken.iter().all(|other| !walls.meets(other));
        let gallery = self.volcano.pit + GALLERY[1] + 1.0;
        let nearest = IVec2::ZERO.clamp(walls.low.xz(), walls.high.xz());
        let corners = [
            walls.low.xz(),
            walls.high.xz(),
            IVec2::new(walls.low.x, walls.high.z),
            IVec2::new(walls.high.x, walls.low.z),
        ];
        let is_in_rock = corners.iter().all(|&at| self.ground(at) >= walls.high.y + ROOF);
        if !is_free || nearest.as_vec2().length() < gallery || !is_in_rock {
            return false;
        }
        for p in walls.cells() {
            let is_inside = p.cmpge(space.low).all() && p.cmple(space.high).all();
            self.blocks.set(p, if is_inside { Block::Air } else { Block::BasaltBricks });
        }
        // The way there, and through its wall.
        let aside = IVec3::new(-way.z, 0, way.x);
        for (n, side) in (-2..lead).flat_map(|n| (-1..=1).map(move |side| (n, side))) {
            let p = from + way * n + aside * side;
            let is_new = !self.blocks.is_air(p);
            for y in 0..3 {
                self.blocks.hollow(p + IVec3::Y * y);
            }
            if is_new && !self.blocks.is_air(p - IVec3::Y) {
                self.blocks.set(p - IVec3::Y, Block::BasaltBricks);
            }
            if n >= lead - 2 {
                self.blocks.kept.insert(p + way * 2);
            }
        }
        let room = Room { space, from: start, way, long, wide };
        // A light in its roof, wherever nothing better shines.
        for (far, side) in [(long / 4, -wide / 2), (long * 3 / 4, wide / 2)] {
            let p = room.at(far, side) + IVec3::Y * high;
            self.blocks.set(p, Block::Lava);
            self.blocks.set(p + IVec3::Y, Block::Basalt);
        }
        fill(&mut self.blocks, &room);
        self.taken.push(walls);
        self.rooms.push((name, room.at(long / 2, 0)));
        true
    }

    /// An island in the lake with the ember heart on it, and the bridge that goes there. Returns where the heart is.
    fn build_island(&mut self) -> IVec3 {
        let (lava, floor) = (WATER_LEVEL + LAVA, self.bottom);
        let way = self.way(self.quarters);
        let aside = IVec3::new(-way.z, 0, way.x);
        for (at, far) in Self::ring(0.0, ISLAND) {
            for y in lava - 6..=floor {
                let is_rim = far > ISLAND - 1.2;
                let block = if is_rim || self.blocks.is_lucky(0.25) { Block::Obsidian } else { Block::Basalt };
                self.blocks.set(IVec3::new(at.x, y, at.y), block);
            }
            (1..=HIGH + 2).for_each(|y| self.blocks.hollow(IVec3::new(at.x, floor + y, at.y)));
        }
        let start = (self.volcano.pit + GALLERY[0]) as i32 + 1;
        for (n, side) in (ISLAND as i32..=start).flat_map(|n| (-1..=1).map(move |side| (n, side))) {
            let p = (way * n + aside * side).with_y(floor);
            let is_over_lava = (n as f32) < self.volcano.pit - 7.0;
            if side == 0 || !is_over_lava || !self.blocks.is_lucky(GONE) {
                self.blocks.set(p, Block::BasaltBricks);
            }
            (1..=HIGH).for_each(|y| self.blocks.hollow(p + IVec3::Y * y));
        }
        // It stands on a pillar in the middle of the lava.
        let pillar = way * ((ISLAND + self.volcano.pit - 7.0) / 2.0) as i32;
        (lava - 6..floor).for_each(|y| self.blocks.set(pillar.with_y(y), Block::Obsidian));

        let middle = IVec3::Y * (floor + 1);
        self.blocks.set(middle, Block::Obsidian);
        let heart = middle + IVec3::Y;
        self.blocks.set(heart, Block::EmberHeart);
        for (x, z) in [(-3, -3), (-3, 3), (3, -3), (3, 3)] {
            let p = middle + IVec3::new(x, 0, z);
            (0..3).for_each(|y| self.blocks.set(p + IVec3::Y * y, if y == 2 { Block::Lava } else { Block::Obsidian }));
        }
        // What they made with it is behind it, and a chest.
        let behind = middle - way * 3;
        self.blocks.set(behind, Block::BasaltBricks);
        self.blocks.set(behind + IVec3::Y, Block::EmberLantern);
        self.blocks.put(middle - way * 2 + aside * 2, Block::ForemansChest);
        for side in [-2, 2] {
            self.blocks.put(middle + way + aside * side, Block::AshHeap);
        }
        heart
    }
}

/// So many heaps of ashes anywhere on the floor of a room.
fn add_smiths(blocks: &mut Blocks, room: &Room, count: i32) {
    for _ in 0..count {
        let p = room.at(blocks.pick(3, room.long - 2), blocks.pick(1 - room.wide, room.wide - 1));
        blocks.put_near(p, Block::AshHeap);
    }
}

/// Two forges at its end, with what they made beside them.
fn fill_smithy(blocks: &mut Blocks, room: &Room) {
    for side in [-1, 1] {
        let fire = room.at(room.long - 2, side * (room.wide - 1)) + IVec3::Y;
        let holds = if side > 0 { Block::Cast } else { Block::Retort };
        for p in (Space { low: fire - 1, high: fire + 1 }).cells() {
            blocks.hollow(p);
        }
        // Whichever side is open to the room.
        let front = if room.way.z == 0 { -(room.at(0, side).z - room.at(0, 0).z) } else { -room.way.z };
        blocks.forge(fire, front, holds);
    }
    // An anvil: a block of obsidian to strike on.
    blocks.put(room.at(room.long / 2, 0), Block::Obsidian);
    blocks.pile(room.at(room.long / 2, -room.wide), Block::IronIngots);
    blocks.pile(room.at(room.long / 2, room.wide), Block::CopperIngots);
    blocks.put_near(room.at(1, room.wide), Block::OldChest);
    add_smiths(blocks, room, 2);
}

/// Lava comes out of one wall and runs through the floor to the other, with a bridge over it.
fn fill_lavafall(blocks: &mut Blocks, room: &Room) {
    let middle = room.long / 2;
    for (far, side) in (-1..=1).flat_map(|far| (-room.wide..=room.wide).map(move |side| (far, side))) {
        let p = room.at(middle + far, side) - IVec3::Y;
        blocks.set(p - IVec3::Y, Block::Basalt);
        if side.abs() > 1 {
            blocks.set(p, Block::Lava);
        }
        if side == -room.wide {
            let high = room.space.high.y - room.space.low.y;
            (1..=high).for_each(|y| blocks.set(p + IVec3::Y * y, Block::Lava));
        }
    }
    blocks.put(room.at(room.long - 1, 0), Block::OldChest);
    for side in [-3, 3] {
        blocks.put(room.at(room.long - 2, side), Block::AshHeap);
    }
}

/// Where they slept, along both sides.
fn fill_quarters(blocks: &mut Blocks, room: &Room) {
    let aside = room.at(0, 1) - room.at(0, 0);
    for (far, side) in (1..room.long - 1).step_by(3).flat_map(|far| [(far, -1), (far, 1)]) {
        match blocks.pick(0, 5) {
            0 => drop(blocks.put(room.at(far, side * room.wide), Block::AshHeap)),
            1 => blocks.table(room.at(far, side * room.wide), 0.0),
            _ => blocks.bed(room.at(far, side * room.wide), aside * side),
        }
    }
    blocks.put(room.at(room.long - 1, 0), Block::OldChest);
    add_smiths(blocks, room, 1);
}

/// A basin of lava in its floor, that they melted ore in, with pillars around it.
fn fill_crucible(blocks: &mut Blocks, room: &Room) {
    let middle = room.long / 2;
    for off in square(IVec2::ZERO, 3) {
        let p = room.at(middle + off.x, off.y);
        let far = off.abs().max_element();
        if far == 3 {
            // A rim, but for a gap in each side.
            if off.x != 0 && off.y != 0 {
                blocks.set(p, Block::Obsidian);
            }
        } else {
            blocks.set(p - IVec3::Y, Block::Lava);
            blocks.set(p - IVec3::Y * 2, Block::Obsidian);
        }
    }
    blocks.put_near(room.at(room.long - 1, room.wide), Block::OldChest);
    blocks.pile(room.at(room.long - 1, -room.wide), Block::IronIngots);
    for (far, side) in [(1, -room.wide), (room.long - 1, 0)] {
        blocks.put(room.at(far, side), Block::AshHeap);
    }
}

/// Ingots, and chests to put them in.
fn fill_store(blocks: &mut Blocks, room: &Room) {
    for far in 1..room.long {
        for side in [-room.wide, room.wide] {
            let what =
                [Block::CopperIngots, Block::IronIngots, Block::StoneCrate, Block::Air][blocks.pick(0, 3) as usize];
            if what != Block::Air {
                blocks.pile(room.at(far, side), what);
            }
        }
    }
    blocks.put(room.at(room.long - 1, 0), Block::OldChest);
    add_smiths(blocks, room, 1);
}

/// Two rows of fires on stumps, with steps up to a chest at the end, and guards between them.
fn fill_hall(blocks: &mut Blocks, room: &Room) {
    for (far, side) in (2..room.long - 3).step_by(4).flat_map(|far| [(far, -3), (far, 3)]) {
        // Nothing stands on lava, or hangs from a roof.
        for (y, block) in [(0, Block::Obsidian), (1, Block::Obsidian), (2, Block::Lava)] {
            blocks.set(room.at(far, side) + IVec3::Y * y, block);
        }
    }
    for side in -2..=2i32 {
        blocks.set(room.at(room.long - 2, side), stairs_up(Block::StoneStairs, room.way));
        blocks.set(room.at(room.long - 1, side), Block::BasaltBricks);
    }
    blocks.put(room.at(room.long - 1, 0) + IVec3::Y, Block::OldChest);
    for far in [4, 6, 8] {
        blocks.put(room.at(far, 0), Block::AshHeap);
    }
}

impl Forge {
    /// Put what's in a chunk of it there. `tops` are how high the ground is in each column, which is as high as its floor under
    /// the sky after that.
    pub(crate) fn lay(&self, chunk: &mut Chunk, pos: ChunkPos, tops: &mut [i32]) {
        for (cx, cz) in all_columns() {
            let at = self.volcano.off(pos.x * SIZE + cx, pos.z * SIZE + cz).as_ivec2();
            let Some(column) = self.blocks.get(&(at.x, at.y)) else { continue };
            column.iter().for_each(|&(y, block)| chunk.lay(cx, y, cz, block));
            let top = &mut tops[(cx * SIZE + cz) as usize];
            while *top > 0 && !chunk.get(cx, *top, cz).is_solid() {
                *top -= 1;
            }
        }
    }

    /// Whether there's anything of it in a column, counted from the middle.
    #[cfg(test)]
    pub(crate) fn has_column(&self, at: IVec2) -> bool {
        self.blocks.contains_key(&(at.x, at.y))
    }

    /// Whether a tree there would be in the way of its gate.
    pub(crate) fn has_gate_at(&self, x: i32, z: i32) -> bool {
        let gate = self.gate.xz() - self.volcano.off(x, z).as_ivec2();
        gate.abs().max_element() <= 5
    }

    /// Where that is in the world, given where it is from the middle of the volcano.
    pub fn place(&self, p: IVec3) -> IVec3 {
        p + IVec3::new(self.volcano.middle.x, 0, self.volcano.middle.y)
    }

    /// All that it's made of.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, Block)> {
        self.blocks.iter().flat_map(|(&(x, z), column)| column.iter().map(move |&(y, b)| (IVec3::new(x, y, z), b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything can be walked to from the gate, without a jump over lava.
    #[test]
    fn all_of_one_can_be_walked_to_from_its_gate() {
        for forge in (1..3).flat_map(|seed| (0..all(seed).len()).map(move |i| (all(seed), i))) {
            let forge = &forge.0[forge.1];
            let blocks: HashMap<_, _> = forge.blocks().collect();
            let is_open = |p: IVec3| blocks.get(&p).is_some_and(|b| !b.is_solid() && !b.is_lava());
            let stands = |p: IVec3| {
                is_open(p) && is_open(p + IVec3::Y) && blocks.get(&(p - IVec3::Y)).is_some_and(|b| b.is_solid())
            };
            assert!(stands(forge.gate), "{:?}", forge.gate);
            let (mut seen, mut next) = (HashSet::from_iter([forge.gate]), vec![forge.gate]);
            while let Some(from) = next.pop() {
                for p in WAYS.iter().flat_map(|way| [-1, 0, 1].map(|y| from + *way + IVec3::Y * y)) {
                    if stands(p) && seen.insert(p) {
                        next.push(p);
                    }
                }
            }
            let is_by = |p: IVec3| WAYS.iter().any(|way| (-2..=1).any(|y| seen.contains(&(p + *way + IVec3::Y * y))));
            let find =
                |is: fn(Block) -> bool| blocks.iter().filter(move |c| is(*c.1)).map(|c| *c.0).collect::<Vec<_>>();
            let lost: Vec<_> = find(|b| b.is_bone_heap() || b.is_chest()).into_iter().filter(|p| !is_by(*p)).collect();
            assert!(lost.is_empty(), "{lost:?} of {:?}, {:?}", forge.rooms, forge.gate);
            assert!(is_by(forge.heart) && find(|b| b == Block::EmberLantern).len() == 1);
            assert!(forge.rooms.len() >= 3 && find(|b| b == Block::AshHeap).len() >= 5, "{:?}", forge.rooms);
        }
    }

    #[test]
    fn no_two_are_the_same() {
        let all = all(1);
        assert!(all.windows(2).all(|w| w[0].rooms != w[1].rooms));
    }
}
