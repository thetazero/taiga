//! Old mines: a way into a hillside, down to rooms where miners lived and smelted, and tunnels from there that follow the ore
//! there is. There are none where players start, and the farther north, the more there are.
//!
//! What's in them is only blocks, like all of the land. A miner rises from each heap of bones, so what's cleared
//! stays cleared, and nobody has to remember it.

use crate::boulders;
use crate::caves;
use crate::depths;
use crate::generate::{bare_ground, has_water, is_wet};
use crate::{coal, copper, iron};
use glam::{IVec2, IVec3, Vec3Swizzles};
use std::sync::{Arc, Mutex, OnceLock};
use taiga_matter::Block;
use taiga_matter::block::WAYS;
use taiga_matter::chunk::{Chunk, ChunkPos, SIZE, all_columns};
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::latitude::latitude;
use taiga_matter::noise::{Random, place_hash, place_hash01, smoothstep};
use taiga_matter::torus::{self, AROUND};

/// There's at most one in each square cell this wide.
const CELL: i32 = 800;
const _: () = assert!(AROUND % CELL == 0);
/// How likely one is planned in a cell in the farthest north, and between which latitudes that goes up from nothing. Where the
/// ground doesn't fit, there's none after all.
const MOST: f32 = 0.9;
const NORTH: [f32; 2] = [0.15, 0.95];
/// How many places in a cell are tried. Most aren't by a hillside, which is quickly told.
const TRIES: usize = 150;
/// How far one reaches from its mouth, at most, along x and z.
const REACH: i32 = 96;

/// How far it goes into the hill before it goes down, how much higher than its floor the ground is by then, and how uneven it
/// may be in front of it: they made that level.
const LEVEL: i32 = 9;
const UPHILL: i32 = 5;
const UNEVEN: i32 = 2;
/// How far nothing grows around the mouth: as far as the hill is cut away over it.
const CLEAR: i32 = LEVEL;
/// How deep the floor of the rooms is under the ground at the mouth, and how high up it is at least: over the galleries of deep
/// caves.
const DEEP: i32 = 12;
const LOWEST: i32 = 45;
/// How much ground there is over the roofs, at least.
const COVER: i32 = 2;

/// How far apart the middles of rooms are, how far their walls are from there, and how high they are.
const APART: i32 = 16;
const ROOMS: [i32; 2] = [4, 5];
const HIGH: i32 = 4;
/// The smelter is this big, so that one can walk around its forges.
const SMELTER: i32 = 5;
/// How high its chimney sticks out of the hill, under its cap: snow gets deep there.
const CHIMNEY: i32 = 3;
/// The same of passages, which are three wide.
const NARROW: i32 = 1;
const LOW: i32 = 3;
/// How far apart the props in them are.
const PROPS: i32 = 4;
/// How many rooms there are, how likely two that are next to each other have a passage more than they need, and how often it's
/// tried to add one.
const COUNT: [usize; 2] = [6, 9];
const LOOPS: f32 = 0.25;
const ADDS: usize = 80;

/// How many tunnels go after ore, how long each is, and how much ore is seen in all of them together, at least: nobody dug
/// where there's none.
const TUNNELS: usize = 5;
const LONG: [i32; 2] = [10, 26];
const WORTH_IT: usize = 12;

/// How likely each room has so many miners, from none on, and how many wait at the end of a tunnel.
const GUARDS: [f32; 3] = [0.2, 0.5, 0.3];
const DIGGERS: usize = 2;
/// How many of them still have their helmet, 0 to 1: about two in a mine.
const HELMETS: f32 = 0.1;
/// How many keep to the smelter, for its metal, and how many nuggets they dropped there, at most.
const SMELTERS: usize = 3;
const NUGGETS: usize = 8;
/// And how many lie around what they found in the end.
const LAST: usize = 5;
/// The highest steps of the hill that are cut away to go on with the roof of the way in.
const STEPS: i32 = 2;
/// How much of the floors is rubble, how many bricks have cracked, and how likely each block of the roof of the hut is gone.
const RUBBLE: f32 = 0.12;
const CRACKED: f32 = 0.25;
const RUINED: f32 = 0.55;
/// How likely there's a lamp left on a table, and by a tunnel.
const LAMPS: f32 = 0.6;

/// What a room was for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Use {
    Hall,
    Quarters,
    Kitchen,
    Smelter,
    Stores,
    /// What they dug for in the end, and found. It's rough rock, and what holds them together is the strongest there.
    Heart,
}

/// By how far they are from the way in. Any more are quarters, but for the last.
const USES: [Use; 5] = [Use::Hall, Use::Quarters, Use::Kitchen, Use::Smelter, Use::Stores];

pub struct Mine {
    /// Where to stand in front of it, and where it goes into the hill.
    pub door: IVec3,
    pub mouth: IVec3,
    /// The top of its chimney, which lets the smoke of the forges out.
    pub chimney: IVec3,
    /// What it's made of, by x and z, with the air in it.
    blocks: HashMap<(i32, i32), Vec<(i32, Block)>>,
}

/// How likely one is planned in a cell with its middle at this z.
fn chance(z: i32) -> f32 {
    MOST * smoothstep(NORTH[0], NORTH[1], -latitude(z as f32))
}

/// Those that may reach into a square, given its lowest corner and its width. Each stays in its own cell.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Arc<Mine>> {
    let cells = |v: i32| v.div_euclid(CELL)..=(v + width - 1).div_euclid(CELL);
    cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))).filter_map(|(cx, cz)| in_cell(seed, cx, cz)).collect()
}

/// Whether what grows here would be in the way of its mouth.
pub(crate) fn stands_at(seed: u32, x: i32, z: i32) -> bool {
    let is_close = |mouth: IVec2| (mouth - IVec2::new(x, z)).abs().max_element() <= CLEAR;
    let cell = IVec2::new(x, z).div_euclid(IVec2::splat(CELL));
    // All trees ask this, and it takes long to plan a mine: so only where its mouth may be.
    has_luck(seed, cell * CELL)
        && mouths(seed, cell * CELL).any(|(at, random)| is_close(at) && Builder::new(seed, at, random).is_some())
        && in_cell(seed, cell.x, cell.y).is_some_and(|mine| is_close(mine.mouth.xz()))
}

/// Whether there's one in a cell, if it has a place for it.
fn has_luck(seed: u32, corner: IVec2) -> bool {
    place_hash01(seed ^ 0x314E, corner.x, corner.y) < chance(corner.y + CELL / 2)
}

/// Where the mouth of the one in a cell may be, and the luck that the rest of it has there. The first that has a place for it is it.
fn mouths(seed: u32, corner: IVec2) -> impl Iterator<Item = (IVec2, Random)> {
    let mut random = Random(place_hash(seed ^ 0x314F, corner.x, corner.y));
    (0..TRIES).map(move |_| {
        let mut along = || random.between(REACH as f32, (CELL - REACH) as f32) as i32;
        let at = corner + IVec2::new(along(), along());
        (at, random.clone())
    })
}

/// The one in a cell, if there is one. Finding out takes a while, so all threads share it.
fn in_cell(seed: u32, cell_x: i32, cell_z: i32) -> Option<Arc<Mine>> {
    let corner = IVec2::new(cell_x, cell_z) * CELL;
    // Most of the world has none, so that's told first.
    if !has_luck(seed, corner) {
        return None;
    }
    const MOST_KEPT: usize = 128;
    type Found = HashMap<(u32, i32, i32), Arc<OnceLock<Option<Arc<Mine>>>>>;
    static FOUND: Mutex<Option<Found>> = Mutex::new(None);
    let slot = {
        let mut found = FOUND.lock().unwrap();
        let found = found.get_or_insert_default();
        if found.len() > MOST_KEPT {
            found.clear();
        }
        found.entry((seed, cell_x, cell_z)).or_default().clone()
    };
    let find = || {
        let laps = torus::laps(corner.x, corner.y);
        if laps != IVec2::ZERO {
            let there = in_cell(seed, cell_x - laps.x / CELL, cell_z - laps.y / CELL)?;
            return Some(Arc::new(there.moved(laps)));
        }
        mouths(seed, corner).find_map(|(at, random)| Builder::new(seed, at, random)?.build().map(Arc::new))
    };
    slot.get_or_init(find).clone()
}

fn random_up_to(random: &mut Random, count: usize) -> usize {
    ((random.next() * count as f32) as usize).min(count - 1)
}

fn random_in(random: &mut Random, [least, most]: [usize; 2]) -> usize {
    least + random_up_to(random, most - least + 1)
}

impl Mine {
    /// How it's seen from some other way around the world.
    fn moved(&self, by: IVec2) -> Self {
        let by3 = IVec3::new(by.x, 0, by.y);
        let blocks = self.blocks.iter().map(|(&(x, z), column)| ((x + by.x, z + by.y), column.clone()));
        let [door, mouth, chimney] = [self.door, self.mouth, self.chimney].map(|p| p + by3);
        Self { door, mouth, chimney, blocks: blocks.collect() }
    }

    /// Put what's in a chunk of it there. `tops` are how high the ground is in each column, which is as high as its roof or
    /// floor under the sky after that.
    pub(crate) fn lay(&self, chunk: &mut Chunk, pos: ChunkPos, tops: &mut [i32]) {
        for (cx, cz) in all_columns() {
            let Some(column) = self.blocks.get(&(pos.x * SIZE + cx, pos.z * SIZE + cz)) else { continue };
            column.iter().for_each(|&(y, block)| chunk.lay(cx, y, cz, block));
            let top = &mut tops[(cx * SIZE + cz) as usize];
            while *top > 0 && !chunk.get(cx, *top, cz).is_solid() {
                *top -= 1;
            }
        }
    }

    /// Whether a tree there would be in the way of its chimney, or stand on it.
    pub(crate) fn has_chimney_at(&self, x: i32, z: i32) -> bool {
        (self.chimney.xz() - IVec2::new(x, z)).abs().max_element() <= 2
    }

    /// All that it's made of.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, Block)> {
        self.blocks.iter().flat_map(|(&(x, z), column)| column.iter().map(move |&(y, b)| (IVec3::new(x, y, z), b)))
    }

    /// Where there are blocks like this.
    pub fn find(&self, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
        let mut found: Vec<_> = self.blocks().filter(|c| is(c.1)).map(|c| c.0).collect();
        found.sort_by_key(|p| (p.x, p.y, p.z));
        found
    }
}

struct Room {
    at: IVec2,
    /// From its middle to its walls.
    half: i32,
    /// To how many others there's a passage.
    links: usize,
    used: Use,
}

/// One that goes after ore.
struct Tunnel {
    from: IVec2,
    way: IVec2,
    long: i32,
}

struct Builder {
    seed: u32,
    random: Random,
    mouth: IVec2,
    /// Into the hill.
    way: IVec2,
    /// The y of the ground at the mouth, and of the floors of rooms.
    ground: i32,
    floor: i32,
    rooms: Vec<Room>,
    /// Which of those have a passage between them.
    links: Vec<[usize; 2]>,
    tunnels: Vec<Tunnel>,
    blocks: HashMap<IVec3, Block>,
}

impl Builder {
    /// If it's at the foot of a hillside.
    fn new(seed: u32, mouth: IVec2, random: Random) -> Option<Self> {
        let ground = bare_ground(seed, mouth.x, mouth.y);
        if ground + 1 - DEEP < LOWEST {
            return None;
        }
        let up = |way: &IVec2| bare_ground(seed, mouth.x + way.x * LEVEL, mouth.y + way.y * LEVEL);
        let way = WAYS.map(|way| way.xz()).into_iter().max_by_key(up)?;
        let floor = ground + 1 - DEEP;
        let over = |along: i32, aside: i32| {
            let at = mouth + way * along + way.perp() * aside;
            bare_ground(seed, at.x, at.y) - ground
        };
        if over(LEVEL, 0) < UPHILL || over(-3, 0).abs() > UNEVEN {
            return None;
        }
        let covered = [-NARROW - 1, NARROW + 1].iter().all(|&side| over(LEVEL, side) >= UPHILL);
        let mut front = (-5..=0).flat_map(|a| (-NARROW - 1..=NARROW + 1).map(move |b| (a, b)));
        let is_free = |p: IVec2| !is_wet(seed, p.x, p.y) && boulders::at(seed, p.x, p.y).is_none();
        if !covered
            || !front.all(|(along, aside)| over(along, aside).abs() <= UNEVEN)
            || !square(mouth, CLEAR).step_by(2).all(is_free)
            || caves::opens_near(seed, mouth.x, mouth.y, CLEAR as f32)
        {
            return None;
        }
        let (rooms, links, tunnels, blocks) = (Vec::new(), Vec::new(), Vec::new(), HashMap::default());
        Some(Self { seed, random, mouth, way, ground, floor, rooms, links, tunnels, blocks })
    }

    /// Whether there's enough ground over something with walls this far from its middle, and a roof this high up.
    fn is_covered(&self, at: IVec2, half: i32, roof: i32) -> bool {
        let is_under =
            |p: IVec2| caves::solid_ground(self.seed, p.x, p.y) >= roof + COVER && !has_water(self.seed, p.x, p.y);
        // Every other column, up to all of its edges.
        let mut off = (-half..=half).step_by(2).flat_map(|x| (-half..=half).step_by(2).map(move |z| IVec2::new(x, z)));
        off.all(|off| is_under(at + off))
    }

    fn build(mut self) -> Option<Mine> {
        let hollows = self.hollows_around();
        // The stairs end in front of the first room.
        let half = random_in(&mut self.random, ROOMS.map(|v| v as usize)) as i32;
        let first = self.mouth + self.way * (LEVEL + DEEP + half + 1);
        let stands = (LEVEL..LEVEL + DEEP).all(|k| {
            let at = self.mouth + self.way * k;
            self.is_covered(at, NARROW + 1, self.step_at(k) + LOW + 1)
                && square(at, NARROW + 1).all(|p| !hollows.contains(&(p.x, p.y)))
        });
        if !stands || !self.fits(first, half, &hollows) {
            return None;
        }
        self.rooms.push(Room { at: first, half, links: 1, used: Use::Hall });
        self.add_rooms(&hollows);
        if self.rooms.len() < COUNT[0] || !self.pick_uses(&hollows) || !self.follow_ore(&hollows) {
            return None;
        }
        for i in 0..self.rooms.len() {
            self.build_room(i);
        }
        for [a, b] in self.links.clone() {
            let [a, b] = [self.rooms[a].at, self.rooms[b].at];
            let way = (b - a).signum();
            self.dig(a, way, (b - a).abs().max_element(), true);
        }
        for i in 0..self.tunnels.len() {
            let Tunnel { from, way, long } = self.tunnels[i];
            self.dig(from, way, long, false);
        }
        self.build_way_in();
        self.build_hut();
        let chimney = self.build_chimney()?;
        self.furnish();
        let to3 = |p: IVec2| IVec3::new(p.x, self.ground + 1, p.y);
        let (door, mouth) = (to3(self.mouth - self.way * 3), to3(self.mouth));
        let mut blocks: HashMap<_, Vec<_>> = HashMap::default();
        for (p, block) in self.blocks {
            blocks.entry((p.x, p.z)).or_default().push((p.y, block));
        }
        blocks.values_mut().for_each(|column| column.sort_unstable_by_key(|c| c.0));
        Some(Mine { door, mouth, chimney, blocks })
    }

    /// The y of the floor's top block, so far along from the mouth.
    fn step_at(&self, along: i32) -> i32 {
        (self.ground - (along - LEVEL).max(0)).max(self.floor - 1)
    }

    /// How much ore there is right around a column at the height of the rooms.
    fn ore_at(&self, at: IVec2) -> usize {
        let (x, z) = (at.x, at.y);
        let top = self.floor + LOW;
        let all =
            [iron::ore(self.seed, x, z, top), copper::ore(self.seed, x, z, top), coal::seams(self.seed, x, z, top)];
        all.iter().flatten().filter(|y| (self.floor..top).contains(y)).count()
    }

    /// Pick where tunnels go: where the most ore is seen in their walls, and in what was dug out. Returns whether there's enough.
    fn follow_ore(&mut self, hollows: &HashSet<(i32, i32)>) -> bool {
        let mut known: HashMap<IVec2, usize> = HashMap::default();
        let mut found = Vec::new();
        for (i, way) in (0..self.rooms.len()).flat_map(|i| WAYS.map(|way| (i, way.xz()))) {
            let Room { at, half, .. } = self.rooms[i];
            let is_free = |p: IVec2| {
                let mut rooms = self.rooms.iter().enumerate();
                let off = p - self.mouth;
                let by_stairs = off.dot(self.way) < LEVEL + DEEP && off.dot(self.way.perp()).abs() < 2 * NARROW + 3;
                !by_stairs && rooms.all(|(j, r)| j == i || (r.at - p).abs().max_element() > r.half + NARROW + 1)
            };
            let (mut seen, mut best) = (0, (0, 0));
            for along in half + 1..=half + LONG[1] {
                let p = at + way * along;
                if !is_free(p) || !self.fits(p, NARROW + 1, hollows) {
                    break;
                }
                let across = (-NARROW - 1..=NARROW + 1).map(|side| p + way.perp() * side);
                let here: usize = across.map(|p| *known.entry(p).or_insert_with(|| self.ore_at(p))).sum();
                seen += here;
                // They gave up where it ended.
                if here > 0 && along >= half + LONG[0] {
                    best = (seen, along);
                }
            }
            found.push((best.0, i, Tunnel { from: at, way, long: best.1 }));
        }
        found.retain(|f| f.0 > 0);
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        found.truncate(TUNNELS);
        let worth_it = found.iter().map(|f| f.0).sum::<usize>() >= WORTH_IT;
        self.tunnels = found.into_iter().map(|f| f.2).collect();
        worth_it
    }

    /// The columns around that are hollow at the height of its rooms, or at that of the stairs, along those: their walls would be
    /// in the way there.
    fn hollows_around(&self) -> HashSet<(i32, i32)> {
        let (corner, width) = (self.mouth - REACH, 2 * REACH);
        let is_in_way = |(x, z): (i32, i32), [low, high]: [i32; 2]| {
            let off = IVec2::new(x, z) - self.mouth;
            let (along, aside) = (off.dot(self.way), off.dot(self.way.perp()));
            let by_stairs = (LEVEL - 2..LEVEL + DEEP + 2).contains(&along) && aside.abs() <= NARROW + 1;
            let floor = if by_stairs { self.step_at(along) + 1 } else { self.floor };
            low <= floor + HIGH + 1 && high >= floor - 2
        };
        let caves = caves::near(self.seed, corner.x, corner.y, width);
        let caves = caves.iter().flat_map(|c| c.hollows.iter().map(|(&at, h)| (at, [h.floor, h.ceiling])));
        let deep = depths::near(self.seed, corner.x, corner.y, width);
        let deep =
            deep.iter().flat_map(|s| s.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s))));
        caves.chain(deep).filter(|&(at, span)| is_in_way(at, span)).map(|(at, _)| at).collect()
    }

    fn fits(&self, at: IVec2, half: i32, hollows: &HashSet<(i32, i32)>) -> bool {
        let off = (at - self.mouth).abs().max_element();
        off + half + 1 < REACH
            && self.is_covered(at, half, self.floor + HIGH)
            && square(at, half + 1).all(|p| !hollows.contains(&(p.x, p.y)))
    }

    /// Each next to one that there is, on a grid.
    fn add_rooms(&mut self, hollows: &HashSet<(i32, i32)>) {
        let wanted = random_in(&mut self.random, COUNT);
        for _ in 0..ADDS {
            if self.rooms.len() >= wanted {
                break;
            }
            let from = random_up_to(&mut self.random, self.rooms.len());
            let way = WAYS[random_up_to(&mut self.random, WAYS.len())].xz();
            let half = random_in(&mut self.random, ROOMS.map(|v| v as usize)) as i32;
            let at = self.rooms[from].at + way * APART;
            // Nor under the stairs.
            let is_back = (at - self.mouth).dot(self.way) < LEVEL + DEEP + half;
            let between = self.rooms[from].at + way * APART / 2;
            let is_free = self.rooms.iter().all(|r| r.at != at);
            if !is_back && is_free && self.fits(at, half, hollows) && self.fits(between, NARROW + 1, hollows) {
                self.rooms.push(Room { at, half, links: 0, used: Use::Quarters });
                self.link(from, self.rooms.len() - 1);
            }
        }
        for (a, b) in (0..self.rooms.len()).flat_map(|a| (0..a).map(move |b| (a, b))) {
            let [at, to] = [self.rooms[a].at, self.rooms[b].at];
            let is_beside = (at - to).abs().element_sum() == APART && !self.links.contains(&[b, a]);
            if is_beside && self.random.next() < LOOPS && self.fits((at + to) / 2, NARROW + 1, hollows) {
                self.link(b, a);
            }
        }
    }

    fn link(&mut self, a: usize, b: usize) {
        self.links.push([a, b]);
        self.rooms[a].links += 1;
        self.rooms[b].links += 1;
    }

    /// Put something somewhere, unless it's hollow already.
    fn wall(&mut self, p: IVec3, block: Block) {
        self.blocks.entry(p).or_insert(block);
    }

    /// Returns whether there's a place for each: the smelter has to be big.
    fn pick_uses(&mut self, hollows: &HashSet<(i32, i32)>) -> bool {
        let first = self.rooms[0].at;
        let mut near: Vec<_> = (0..self.rooms.len()).collect();
        near.sort_by_key(|&i| ((self.rooms[i].at - first).abs().element_sum(), self.rooms[i].at.x, self.rooms[i].at.y));
        let last = near.len() - 1;
        for (n, &i) in near.iter().enumerate() {
            self.rooms[i].used = if n == last { Use::Heart } else { USES.get(n).copied().unwrap_or(Use::Quarters) };
        }
        let is_big = |i: &usize| {
            let at = self.rooms[*i].at;
            // A boulder would close its chimney.
            self.fits(at, SMELTER, hollows) && square(at, 2).all(|p| boulders::at(self.seed, p.x, p.y).is_none())
        };
        let Some(smelter) =
            near[1..last].iter().copied().filter(is_big).min_by_key(|&i| self.rooms[i].used != Use::Smelter)
        else {
            return false;
        };
        let used = self.rooms[smelter].used;
        self.rooms.iter_mut().filter(|r| r.used == Use::Smelter).for_each(|r| r.used = used);
        (self.rooms[smelter].used, self.rooms[smelter].half) = (Use::Smelter, SMELTER);
        true
    }

    /// A shaft of bricks from the roof of the smelter up through the hill, for the smoke. Its cap keeps the snow out. Returns its
    /// top.
    fn build_chimney(&mut self) -> Option<IVec3> {
        let at = self.rooms.iter().find(|r| r.used == Use::Smelter)?.at;
        let hill = square(at, 1).map(|p| bare_ground(self.seed, p.x, p.y)).max()?;
        let top = hill + CHIMNEY;
        for off in square(IVec2::ZERO, 1) {
            let is_corner = off.abs() == IVec2::ONE;
            for y in self.floor + HIGH..=top + 1 {
                let is_open = off == IVec2::ZERO || (y == top && !is_corner);
                let block = match () {
                    _ if y > top => Block::StoneSlab,
                    _ if is_open => Block::Air,
                    _ if self.random.next() < CRACKED => Block::CrackedStoneBricks,
                    _ => Block::StoneBricks,
                };
                self.blocks.insert(IVec3::new(at.x + off.x, y, at.y + off.y), block);
            }
        }
        Some(IVec3::new(at.x, top, at.y))
    }

    /// Its walls, its floor and its roof, with air in between, and posts in its corners that hold up beams.
    fn build_room(&mut self, i: usize) {
        let Room { at, half, used, .. } = self.rooms[i];
        for off in square(IVec2::ZERO, half) {
            let p = |y: i32| IVec3::new(at.x + off.x, self.floor + y, at.y + off.y);
            let (inner, is_wall) = (half - 1, off.abs().max_element() == half);
            let is_corner = off.abs() == IVec2::splat(inner);
            let cells: Vec<_> = (-1..=HIGH).map(p).collect();
            for (y, p) in (-1..).zip(cells) {
                if used == Use::Heart {
                    // It's round, and higher in the middle.
                    let is_in =
                        off.length_squared() < half * half && y < HIGH && (off.abs().max_element() < 3 || y < LOW);
                    if y < 0 {
                        self.wall(p, Block::Stone);
                    } else if is_in {
                        self.blocks.insert(p, Block::Air);
                    }
                    continue;
                }
                let is_open = !is_wall && (0..HIGH).contains(&y);
                if is_open {
                    let beam = y == HIGH - 1 && off.y.abs() == inner;
                    let block = match (is_corner, beam) {
                        (true, false) => Block::DeadLog,
                        (_, true) => Block::DeadLog.turned(IVec3::X),
                        _ => Block::Air,
                    };
                    self.blocks.insert(p, block);
                } else {
                    let (luck, wooden) = (self.random.next(), matches!(used, Use::Quarters | Use::Kitchen));
                    let block = match y {
                        -1 if !is_wall && luck < RUBBLE => Block::Gravel,
                        -1 if !is_wall && wooden => Block::DeadPlanks,
                        _ if luck < CRACKED => Block::CrackedStoneBricks,
                        _ => Block::StoneBricks,
                    };
                    self.wall(p, block);
                }
            }
        }
    }

    /// A cell so far along the way from the mouth, so far to the side, and this high.
    fn cell(&self, along: i32, aside: i32, y: i32) -> IVec3 {
        let at = self.mouth + self.way * along + self.way.perp() * aside;
        IVec3::new(at.x, y, at.y)
    }

    /// A passage through the rock, propped up with wood, from the middle of a room: what's in its way stays as it is, but for the
    /// rock. One with rails has them all along.
    fn dig(&mut self, from: IVec2, way: IVec2, long: i32, railed: bool) {
        let rails = rails_along(way);
        for along in 0..=long {
            for aside in -NARROW..=NARROW {
                let at = from + way * along + way.perp() * aside;
                let in_room = self.rooms.iter().any(|r| (r.at - at).abs().max_element() < r.half);
                if in_room {
                    continue;
                }
                for y in 0..LOW {
                    self.blocks.insert(IVec3::new(at.x, self.floor + y, at.y), Block::Air);
                }
                let gone = self.random.next() < RUBBLE;
                self.wall(IVec3::new(at.x, self.floor - 1, at.y), if gone { Block::Gravel } else { Block::Stone });
                // The end of the line is where they stopped.
                if aside == 0 && (railed || along < long - 2) {
                    self.blocks.insert(IVec3::new(at.x, self.floor, at.y), rails);
                }
                if along % PROPS == 2 && along < long {
                    self.prop(IVec3::new(at.x, self.floor, at.y), way, aside);
                }
            }
        }
    }

    /// A part of a frame of wood around a passage that goes this way: posts at its sides, and a beam over it, in what would be rock.
    fn prop(&mut self, p: IVec3, way: IVec2, aside: i32) {
        let across = way.perp();
        self.blocks.insert(p + IVec3::Y * LOW, Block::DeadLog.turned(IVec3::new(across.x, 0, across.y)));
        if aside.abs() == NARROW {
            let out = IVec3::new(across.x, 0, across.y) * aside.signum();
            (0..=LOW).for_each(|y| _ = self.blocks.insert(p + out + IVec3::Y * y, Block::DeadLog));
        }
    }

    /// In from the hillside, level at first, and then down to the first room.
    fn build_way_in(&mut self) {
        // They go up towards the light.
        let up = IVec3::new(-self.way.x, 0, -self.way.y);
        let turned = WAYS.iter().position(|&way| way == up).unwrap_or(0);
        let stairs = Block::StoneStairs.plus(turned as u8);
        for along in -5..=LEVEL + DEEP + 1 {
            let step = self.step_at(along);
            for aside in -NARROW..=NARROW {
                let floor = self.cell(along, aside, step);
                let goes_down = along > LEVEL && step >= self.floor;
                self.blocks.insert(floor, if goes_down { stairs } else { Block::Gravel });
                (1..=1 + UNEVEN).for_each(|down| self.wall(floor - IVec3::Y * down, Block::Stone));
                let high = if along < 0 { LOW + 2 } else { LOW + i32::from(goes_down) };
                for y in 1..=high {
                    self.blocks.insert(floor + IVec3::Y * y, Block::Air);
                }
                if (0..LEVEL).contains(&along) && along % 3 == 0 {
                    self.prop(floor + IVec3::Y, self.way, aside);
                }
                if aside == 0 && (-1..LEVEL).contains(&along) {
                    self.blocks.insert(floor + IVec3::Y, rails_along(self.way));
                }
            }
        }
        self.board_over();
        // It's seen at night, too, and that something is still in there.
        let lamp = self.cell(LEVEL - 1, NARROW, self.ground + 1);
        self.blocks.insert(lamp, Block::PaleLantern);
        // What they dug out lies beside it.
        let (heap, high) = (self.cell(-4, -6, 0), 3);
        for off in square(IVec2::ZERO, high) {
            let at = heap.xz() + off;
            let over = high - off.abs().element_sum() + i32::from(self.random.next() < 0.3);
            let ground = bare_ground(self.seed, at.x, at.y);
            for y in ground + 1..=ground + over.max(0) {
                let block = if self.random.next() < 0.7 { Block::Gravel } else { Block::Stone };
                self.blocks.insert(IVec3::new(at.x, y, at.y), block);
            }
        }
    }

    /// Put boards around the way in for as long as it sticks out of the hill, or it'd fill with snow.
    fn board_over(&mut self) {
        for (along, aside) in (0..=LEVEL).flat_map(|a| (-NARROW - 1..=NARROW + 1).map(move |b| (a, b))) {
            let is_side = aside.abs() > NARROW;
            // Little steps where the roof meets the hill would each get a drift of their own, like towers.
            let roof = self.cell(along, aside, self.ground + LOW + 1);
            let hill = bare_ground(self.seed, roof.x, roof.z);
            if hill - roof.y <= STEPS {
                for y in roof.y + 1..=hill {
                    self.blocks.insert(IVec3::new(roof.x, y, roof.z), Block::Air);
                }
            }
            for up in if is_side { 1 } else { LOW + 1 }..=LOW + 1 {
                let p = self.cell(along, aside, self.ground + up);
                if bare_ground(self.seed, p.x, p.z) < p.y {
                    self.wall(p, Block::DeadPlanks);
                }
            }
        }
    }

    /// The hut in front of it, of which half has fallen in. It's left out where the ground is too steep.
    fn build_hut(&mut self) {
        const HALF: i32 = 2;
        const WALLS: i32 = 3;
        let middle = self.cell(-4, 6, 0).xz();
        if !square(middle, HALF).all(|p| (bare_ground(self.seed, p.x, p.y) - self.ground).abs() <= UNEVEN) {
            return;
        }
        for off in square(IVec2::ZERO, HALF) {
            let at = middle + off;
            let sides = off.abs().cmpeq(IVec2::splat(HALF));
            // Its door is to the way in, where that's not uphill.
            let is_door = off == -self.way.perp() * HALF;
            let leans = off.dot(self.way.perp());
            // The far side fell in.
            let high = if leans > 0 { WALLS - leans - i32::from(self.random.next() < 0.5) } else { WALLS };
            for y in self.ground - UNEVEN..=self.ground + WALLS + 1 {
                let up = y - self.ground;
                let block = match up {
                    ..=0 => Block::DeadPlanks,
                    _ if sides.all() && up <= high => Block::DeadLog,
                    _ if sides.any() && up <= high && !(is_door && up <= 2) => Block::DeadPlanks,
                    _ if up == WALLS + 1 && leans <= 0 && (sides.any() || self.random.next() >= RUINED) => {
                        Block::DeadPlanks
                    }
                    _ => Block::Air,
                };
                self.blocks.insert(IVec3::new(at.x, y, at.y), block);
            }
        }
    }

    /// Put something on the floor of a room, so far from its middle, if nothing's there yet.
    fn put(&mut self, at: IVec2, block: Block) -> bool {
        let p = IVec3::new(at.x, self.floor, at.y);
        let is_free = self.blocks.get(&p) == Some(&Block::Air);
        let has_floor = self.blocks.get(&(p - IVec3::Y)).is_some_and(|b| b.is_solid());
        if is_free && has_floor {
            self.blocks.insert(p, block);
        }
        is_free && has_floor
    }

    /// What's left of what they lived with, and of them.
    fn furnish(&mut self) {
        for i in 0..self.rooms.len() {
            let Room { at, half, used, .. } = self.rooms[i];
            // There are posts in the corners. The middle, and the ways from there to its sides, stay free.
            let corners = [IVec2::new(1, 1), IVec2::new(-1, 1), IVec2::new(-1, -1), IVec2::new(1, -1)];
            let far = half - 1;
            // Beside a post, along x, and along z.
            let by_x = |corner: IVec2| at + IVec2::new(corner.x * (far - 1), corner.y * far);
            let by_z = |corner: IVec2| at + IVec2::new(corner.x * far, corner.y * (far - 1));
            match used {
                Use::Hall => {
                    self.put_table(by_x(corners[0]), 1.0);
                    self.pile(by_x(corners[1]), Block::DeadPlanks);
                    self.pile(by_z(corners[2]), Block::Gravel);
                    self.put(by_z(corners[3]), Block::DeadChair.put_to(IVec3::X));
                }
                Use::Quarters => {
                    for corner in corners {
                        self.put_bed(by_z(corner), IVec3::new(corner.x, 0, 0));
                    }
                    self.put_table(by_x(corners[0]), LAMPS);
                    self.put(by_x(corners[2]), Block::DeadChair.put_to(IVec3::NEG_X));
                    self.put(by_x(corners[1]), Block::OldChest);
                }
                Use::Kitchen => {
                    if self.put(by_x(corners[0]), Block::Campfire) {
                        self.over(by_x(corners[0]), 1, Block::DeadRack);
                    }
                    self.pile(by_z(corners[0]), Block::DeadPlanks);
                    self.put(by_x(corners[1]), Block::Pot);
                    self.put(by_z(corners[1]), Block::DeadTable);
                    let table = at + corners[2] * 2;
                    self.put_table(table, 1.0);
                    self.put(table - IVec2::X, Block::DeadChair.put_to(IVec3::NEG_X));
                    self.put(table + IVec2::X, Block::DeadChair.put_to(IVec3::X));
                    self.put(by_x(corners[3]), Block::DeadTable);
                }
                Use::Smelter => {
                    self.put_forge(at + corners[0] * 2, -1, Block::Cast);
                    self.put_forge(at + corners[2] * 2, 1, Block::Retort);
                    self.light(by_x(corners[1]));
                    self.pile(by_x(corners[3]), Block::Clay);
                    // What they made is still there: by the lamp, so that it's seen from the door.
                    self.put(at + corners[1] * 2, Block::IronIngots);
                    self.put(by_z(corners[1]), Block::CopperIngots);
                    self.put(by_z(corners[3]), Block::IronIngots);
                    self.scatter(at, half - 2, NUGGETS, &[Block::IronNugget, Block::CopperNugget]);
                }
                Use::Stores => {
                    // What they dug up last, and never got to smelt.
                    self.pile(at + corners[0] * 2, Block::IronOre);
                    self.pile(by_x(corners[0]), Block::IronOre);
                    self.pile(by_z(corners[0]), Block::CopperOre);
                    self.pile(by_x(corners[1]), Block::DeadPlanks);
                    self.pile(by_z(corners[1]), Block::DeadPlanks);
                    self.pile(by_x(corners[3]), Block::DeadLog);
                    self.pile(by_x(corners[2]), Block::Clay);
                    self.light(by_z(corners[3]));
                    self.put(by_z(corners[2]), Block::OldChest);
                }
                Use::Heart => {
                    self.put_heart(at);
                    self.put(at + corners[2] * 2, Block::ForemansChest);
                }
            }
            let luck = self.random.next();
            let up_to = GUARDS.iter().scan(0.0, |sum, share| {
                *sum += share;
                Some(*sum)
            });
            let guards = up_to.take_while(|sum| luck >= *sum).count().min(GUARDS.len() - 1);
            let guards = match used {
                // Nobody waits right at the stairs, and somebody does by what's worth something.
                Use::Hall => 0,
                Use::Kitchen => guards,
                Use::Heart => LAST,
                Use::Smelter => SMELTERS,
                Use::Stores => guards.max(2),
                _ => guards.max(1),
            };
            let mut left = guards;
            for _ in 0..guards * 6 {
                let inside = (half - 2) as f32 + 0.99;
                let along = |random: &mut Random| random.between(-inside, inside) as i32;
                let off = IVec2::new(along(&mut self.random), along(&mut self.random));
                left -= usize::from(left > 0 && self.put_miner(at + off));
            }
        }
        for i in 0..self.tunnels.len() {
            let Tunnel { from, way, long } = self.tunnels[i];
            for n in 0..DIGGERS as i32 {
                self.put_miner(from + way * (long - n) + way.perp() * (n * 2 - 1));
            }
            if self.random.next() < LAMPS {
                self.put(from + way * (long - long / 4) + way.perp(), Block::PaleLantern);
            }
        }
    }

    /// What's left of a miner, which only seldom has a helmet: there's no other way to get one.
    fn put_miner(&mut self, at: IVec2) -> bool {
        let bones = if self.random.next() < HELMETS { Block::BonesWithHelmet } else { Block::BoneHeap };
        self.put(at, bones)
    }

    /// So many of some things lying about, this far from the middle of a room at most.
    fn scatter(&mut self, at: IVec2, far: i32, count: usize, blocks: &[Block]) {
        for i in 0..count {
            let far = far as f32 + 0.99;
            let off = [0, 1].map(|_| self.random.between(-far, far) as i32);
            self.put(at + IVec2::from(off), blocks[i % blocks.len()]);
        }
    }

    /// What they found: pale light in a mound of rubble.
    fn put_heart(&mut self, at: IVec2) {
        for off in square(IVec2::ZERO, 1) {
            let is_middle = off == IVec2::ZERO;
            self.put(at + off, if is_middle || off.x != 0 && off.y != 0 { Block::Gravel } else { Block::PaleLantern });
        }
        self.over(at, 1, Block::PaleLantern);
    }

    /// A few blocks of something, on top of each other.
    fn pile(&mut self, at: IVec2, block: Block) {
        if self.put(at, block) && self.random.next() < 0.6 {
            self.over(at, 1, block);
        }
    }

    /// This likely, with a lamp on it.
    fn put_table(&mut self, at: IVec2, lamp: f32) {
        if self.put(at, Block::DeadTable) && self.random.next() < lamp {
            self.over(at, 1, Block::PaleLantern);
        }
    }

    /// Something so far over the floor, if there's room.
    fn over(&mut self, at: IVec2, up: i32, block: Block) {
        let p = IVec3::new(at.x, self.floor + up, at.y);
        if self.blocks.get(&p) == Some(&Block::Air) {
            self.blocks.insert(p, block);
        }
    }

    /// A light on a stump of a pillar.
    fn light(&mut self, at: IVec2) {
        if self.put(at, Block::StoneBricks) {
            self.over(at, 1, Block::PaleLantern);
        }
    }

    /// One with its head there, that way from its foot.
    fn put_bed(&mut self, head: IVec2, way: IVec3) {
        if self.put(head - way.xz(), Block::of_bed(false, way)) {
            self.put(head, Block::of_bed(true, way));
        }
    }

    /// Where they smelted: a fire in a cube of clay, or it wouldn't get hot enough. In the middle of its sides are bellows, what the
    /// fire heats, and a door to light it through, to this side along z.
    fn put_forge(&mut self, fire: IVec2, front: i32, holds: Block) {
        for (off, up) in square(IVec2::ZERO, 1).flat_map(|off| [-1, 0, 1].map(|up| (off, up))) {
            let block = match (off.x, off.y, up) {
                (0, 0, 0) => Block::Campfire,
                (-1, 0, 0) => Block::Bellows,
                (1, 0, 0) => holds,
                (0, z, 0) if z == front => Block::ForgeDoor.put_to(IVec3::NEG_Z * front),
                _ => Block::Clay,
            };
            self.blocks.insert(IVec3::new(fire.x + off.x, self.floor + up, fire.y + off.y), block);
        }
    }
}

/// Rails that go this way, or back.
fn rails_along(way: IVec2) -> Block {
    if way.x == 0 { Block::Rails } else { Block::RailsX }
}

/// All columns that are at most this far from one along x and z.
fn square(middle: IVec2, half: i32) -> impl Iterator<Item = IVec2> + Clone {
    (-half..=half).flat_map(move |x| (-half..=half).map(move |z| middle + IVec2::new(x, z)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunks::generate_new;
    use std::sync::LazyLock;

    /// Some in the far north.
    fn some() -> &'static [Arc<Mine>] {
        static SOME: LazyLock<Vec<Arc<Mine>>> = LazyLock::new(|| near(1, -3200, -8800, 2400));
        assert!(SOME.len() > 1, "{}", SOME.len());
        &SOME
    }

    #[test]
    fn there_are_more_the_farther_north_and_none_at_the_start_or_in_the_south() {
        let rows = [0, -2000, -4000, -6000, -8000].map(chance);
        assert!(rows[0] == 0.0 && rows[1..].is_sorted_by(|a, b| a < b), "{rows:?}");
        assert!([1000, 4000, 8000, 12_000].iter().all(|&z| chance(z) == 0.0));
        assert!(near(1, -1000, 0, 4000).is_empty());
        assert!(some().len() > 1, "{}", some().len());
    }

    #[test]
    fn each_is_the_same_from_the_other_way_around_the_world() {
        let mine = &some()[0];
        let there = near(1, mine.mouth.x + AROUND, mine.mouth.z, 1);
        let same = there.iter().find(|d| d.mouth == mine.mouth + IVec3::X * AROUND).expect("it's there too");
        assert_eq!(same.blocks.len(), mine.blocks.len());
    }

    /// Every miner can be walked to from the mouth.
    #[test]
    fn all_of_one_can_be_walked_to_from_its_mouth() {
        for mine in some() {
            // What isn't its own is rock.
            let at = |p: IVec3| {
                let column = mine.blocks.get(&(p.x, p.z))?;
                column.iter().find(|c| c.0 == p.y).map(|c| c.1)
            };
            let is_open = |p: IVec3| at(p).is_some_and(|b| !b.is_solid());
            let stands = |p: IVec3| is_open(p) && is_open(p + IVec3::Y) && !is_open(p - IVec3::Y);
            assert!(stands(mine.mouth), "{:?}", mine.mouth);
            let (mut seen, mut next) = (HashSet::from_iter([mine.mouth]), vec![mine.mouth]);
            while let Some(from) = next.pop() {
                for p in WAYS.iter().flat_map(|way| [-1, 0, 1].map(|y| from + *way + IVec3::Y * y)) {
                    if stands(p) && seen.insert(p) {
                        next.push(p);
                    }
                }
            }
            let bones = mine.find(Block::is_bone_heap);
            assert!(bones.len() >= 8, "{bones:?}");
            assert!(bones.iter().all(|p| seen.contains(p)), "{:?}", mine.mouth);
        }
    }

    #[test]
    fn the_hill_has_no_little_steps_by_the_roof_of_the_way_in() {
        for mine in some() {
            let way = (mine.mouth - mine.door).signum().xz();
            let roof = mine.mouth.y + LOW;
            for (along, aside) in (0..=LEVEL).flat_map(|a| (-NARROW - 1..=NARROW + 1).map(move |b| (a, b))) {
                let at = mine.mouth.xz() + way * along + way.perp() * aside;
                let hill = bare_ground(1, at.x, at.y);
                let blocks = mine.blocks.get(&(at.x, at.y)).map_or(&[][..], |b| b);
                let is_cut = (roof + 1..=hill).all(|y| blocks.contains(&(y, Block::Air)));
                assert!(is_cut || hill > roof + STEPS, "{at} {hill} {roof}");
            }
        }
    }

    #[test]
    fn what_they_smelted_and_what_they_did_not_get_to_is_still_there() {
        for mine in some() {
            let count = |is: fn(Block) -> bool| mine.find(is).len();
            let stacks = count(|b| b.ingots().is_some());
            let nuggets = count(|b| matches!(b, Block::IronNugget | Block::CopperNugget));
            assert!(stacks == 3 && nuggets >= 2, "{}: {stacks} {nuggets}", mine.mouth);
        }
    }

    #[test]
    fn each_has_one_chest_of_the_foreman_and_old_ones_besides() {
        for mine in some() {
            let count = |block: Block| mine.find(|b| b == block).len();
            let (foremans, old) = (count(Block::ForemansChest), count(Block::OldChest));
            assert!(foremans == 1 && old >= 2, "{}: {foremans} {old}", mine.mouth);
        }
    }

    #[test]
    fn whoever_slept_there_had_a_table_too() {
        for mine in some() {
            let count = |is: fn(Block) -> bool| mine.find(is).len();
            // One in the hall and three in the kitchen. There are four beds of two blocks in each of the quarters.
            let (tables, beds) = (count(|b| b == Block::DeadTable) - 4, count(|b| b.bed().is_some()));
            assert_eq!(tables, beds / 8, "{}", mine.mouth);
        }
    }

    #[test]
    fn few_miners_have_a_helmet_but_most_mines_have_one() {
        let count = |mine: &Mine, is: fn(Block) -> bool| mine.find(is).len() as f32;
        let all: f32 = some().iter().map(|mine| count(mine, Block::is_bone_heap)).sum();
        let helmets: f32 = some().iter().map(|mine| count(mine, |b| b == Block::BonesWithHelmet)).sum();
        assert!(helmets > 0.0 && helmets < all / 4.0, "{helmets} of {all}");
        assert!((1.5..3.0).contains(&(all / some().len() as f32 * HELMETS)));
    }

    #[test]
    fn trees_keep_away_from_its_mouth_and_only_there() {
        for mouth in some().iter().map(|mine| mine.mouth) {
            let stands = |off: i32| stands_at(1, mouth.x + off, mouth.z - off);
            assert!(stands(0) && stands(CLEAR) && !stands(CLEAR + 1), "{mouth}");
        }
    }

    #[test]
    fn rails_lead_on_to_the_next() {
        let mine = &some()[0];
        for (block, on) in [(Block::Rails, IVec3::Z), (Block::RailsX, IVec3::X)] {
            let all = mine.find(|b| b == block);
            let goes_on = |p: &&IVec3| all.contains(&(**p + on)) || all.contains(&(**p - on));
            assert_eq!(all.iter().filter(goes_on).count(), all.len(), "{block:?}");
        }
    }

    #[test]
    fn each_has_a_forge_and_beds_and_ore_in_its_walls() {
        for mine in some() {
            let has = |block: Block| !mine.find(|b| b == block).is_empty();
            assert!([Block::Bellows, Block::Cast, Block::Retort, Block::Pot].into_iter().all(has), "{:?}", mine.mouth);
            assert!(!mine.find(|b| b.bed().is_some()).is_empty(), "{:?}", mine.mouth);
        }
    }

    #[test]
    fn smoke_gets_out_through_the_chimney_and_no_snow_gets_in() {
        for mine in some() {
            let blocks: HashMap<_, _> = mine.blocks().collect();
            let top = mine.chimney;
            let shaft = (mine.mouth.y..=top.y).map(|y| IVec3::new(top.x, y, top.z));
            assert!(shaft.clone().count() > 3 && shaft.clone().all(|p| blocks[&p] == Block::Air), "{top}");
            assert!(WAYS.iter().all(|&way| blocks[&(top + way)] == Block::Air) && blocks[&(top + IVec3::Y)].is_slab());
            assert!(top.y > bare_ground(1, top.x, top.z), "{top}");
            assert!(square(top.xz(), 2).all(|p| boulders::at(1, p.x, p.y).is_none()), "{top}");
        }
    }

    #[test]
    fn it_is_in_the_land_with_nothing_in_the_way_in() {
        let mine = &some()[0];
        let IVec3 { x, y, z } = mine.mouth;
        let pos = ChunkPos::of_block(x, z);
        let chunk = generate_new(1, pos);
        let column = |y| chunk.get(x - pos.x * SIZE, y, z - pos.z * SIZE);
        assert!((y..y + LOW).all(|y| !column(y).is_solid()) && column(y - 1).is_solid(), "{:?}", mine.mouth);
    }
}
