//! Dungeons: rooms and passages of stone brick under the ground, with a ruined tower over the stairs down to them. There are
//! none where players start, and the farther north, the more there are.
//!
//! What's in them is only blocks, like all of the land. A skeleton rises once from each heap of bones, and what's in an old
//! chest is decided as it's opened: so what's cleared stays cleared, and nobody has to remember it.

use crate::boulders;
use crate::caves;
use crate::depths;
use crate::generate::{bare_ground, is_wet};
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
/// How many places in a cell are tried.
const TRIES: usize = 12;
/// How far one reaches from its tower, at most, along x and z.
const REACH: i32 = 96;

/// From the middle of the tower to its walls, how high those are over the ground, and how uneven that may be.
const TOWER: i32 = 4;
const WALLS: i32 = 6;
const UNEVEN: i32 = 1;
/// How far nothing grows around it, from its middle.
const CLEAR: i32 = TOWER + 3;
/// How deep the floor of the rooms is under the ground at the tower, and how high up it is at least: over the galleries of
/// deep caves.
const DEEP: i32 = 14;
const LOWEST: i32 = 45;
/// How much ground there is over the roofs, at least.
const COVER: i32 = 2;

/// How far apart the middles of rooms are, how far their walls are from there, and how high they are.
const APART: i32 = 16;
const ROOMS: [i32; 2] = [4, 6];
const HIGH: i32 = 5;
/// The same of passages, which are three wide.
const NARROW: i32 = 1;
const LOW: i32 = 3;
/// How many rooms there are, how likely two that are next to each other have a passage more than they need, and how often it's
/// tried to add one.
const COUNT: [usize; 2] = [6, 11];
const LOOPS: f32 = 0.25;
const ADDS: usize = 80;

/// How many chests there are, and how many of the other rooms have a light.
const CHESTS: [usize; 2] = [2, 4];
const LIT: f32 = 0.35;
/// How likely each room has so many skeletons, from none on. Those with a chest have one more.
const GUARDS: [f32; 3] = [0.2, 0.5, 0.3];
/// How many bricks are gone from the top of the tower, and how much of the floors is rubble.
const RUINED: f32 = 0.45;
const RUBBLE: f32 = 0.08;

pub struct Dungeon {
    /// Where to stand in front of its door.
    pub door: IVec3,
    /// The middle of its tower, on the floor.
    pub tower: IVec3,
    /// What it's made of, by x and z, with the air in it.
    blocks: HashMap<(i32, i32), Vec<(i32, Block)>>,
}

/// How likely one is planned in a cell with its middle at this z.
fn chance(z: i32) -> f32 {
    MOST * smoothstep(NORTH[0], NORTH[1], -latitude(z as f32))
}

/// Those that may reach into a square, given its lowest corner and its width. Each stays in its own cell.
pub fn near(seed: u32, x: i32, z: i32, width: i32) -> Vec<Arc<Dungeon>> {
    let cells = |v: i32| v.div_euclid(CELL)..=(v + width - 1).div_euclid(CELL);
    cells(x).flat_map(|cx| cells(z).map(move |cz| (cx, cz))).filter_map(|(cx, cz)| in_cell(seed, cx, cz)).collect()
}

/// Whether what grows here would be in the way of a tower.
pub(crate) fn stands_at(seed: u32, x: i32, z: i32) -> bool {
    let is_close = |d: &Arc<Dungeon>| (d.tower.x - x).abs().max((d.tower.z - z).abs()) <= CLEAR;
    near(seed, x, z, 1).iter().any(is_close)
}

/// The one in a cell, if there is one. Finding out takes a while, so all threads share it.
fn in_cell(seed: u32, cell_x: i32, cell_z: i32) -> Option<Arc<Dungeon>> {
    let corner = IVec2::new(cell_x, cell_z) * CELL;
    // Most of the world has none, so that's told first.
    if place_hash01(seed ^ 0xD064, corner.x, corner.y) >= chance(corner.y + CELL / 2) {
        return None;
    }
    const MOST_KEPT: usize = 128;
    type Found = HashMap<(u32, i32, i32), Arc<OnceLock<Option<Arc<Dungeon>>>>>;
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
        let mut random = Random(place_hash(seed ^ 0xD065, corner.x, corner.y));
        (0..TRIES).find_map(|_| {
            let mut along = || random.between(REACH as f32, (CELL - REACH) as f32) as i32;
            let at = corner + IVec2::new(along(), along());
            let way = WAYS[random_up_to(&mut random, WAYS.len())].xz();
            Builder::new(seed, at, way, random.clone())?.build().map(Arc::new)
        })
    };
    slot.get_or_init(find).clone()
}

fn random_up_to(random: &mut Random, count: usize) -> usize {
    ((random.next() * count as f32) as usize).min(count - 1)
}

fn random_in(random: &mut Random, [least, most]: [usize; 2]) -> usize {
    least + random_up_to(random, most - least + 1)
}

impl Dungeon {
    /// How it's seen from some other way around the world.
    fn moved(&self, by: IVec2) -> Self {
        let by3 = IVec3::new(by.x, 0, by.y);
        let blocks = self.blocks.iter().map(|(&(x, z), column)| ((x + by.x, z + by.y), column.clone()));
        Self { door: self.door + by3, tower: self.tower + by3, blocks: blocks.collect() }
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

    /// Where there are blocks like this.
    pub fn find(&self, is: impl Fn(Block) -> bool) -> Vec<IVec3> {
        let cells = self.blocks.iter().flat_map(|(&(x, z), column)| column.iter().map(move |&(y, b)| (x, y, z, b)));
        let mut found: Vec<_> = cells.filter(|c| is(c.3)).map(|(x, y, z, _)| IVec3::new(x, y, z)).collect();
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
}

struct Builder {
    seed: u32,
    random: Random,
    tower: IVec2,
    /// From the door to the back of the tower, and on down the stairs.
    way: IVec2,
    /// The y of the ground at the tower, and of the floors of rooms.
    ground: i32,
    floor: i32,
    rooms: Vec<Room>,
    /// Which of those have a passage between them.
    links: Vec<[usize; 2]>,
    blocks: HashMap<IVec3, Block>,
}

impl Builder {
    /// If a tower can stand here.
    fn new(seed: u32, tower: IVec2, way: IVec2, random: Random) -> Option<Self> {
        let ground = bare_ground(seed, tower.x, tower.y);
        let floor = ground - DEEP;
        if floor < LOWEST {
            return None;
        }
        // The door opens to level ground.
        let mut around = square(tower, CLEAR).step_by(2);
        let is_level = |p: IVec2| (bare_ground(seed, p.x, p.y) - ground).abs() <= UNEVEN;
        let is_free = |p: IVec2| is_level(p) && !is_wet(seed, p.x, p.y) && boulders::at(seed, p.x, p.y).is_none();
        if !around.all(is_free) || caves::opens_near(seed, tower.x, tower.y, CLEAR as f32) {
            return None;
        }
        let (rooms, links, blocks) = (Vec::new(), Vec::new(), HashMap::default());
        Some(Self { seed, random, tower, way, ground, floor, rooms, links, blocks })
    }

    /// Whether there's enough ground over something with walls this far from its middle, and a roof this high up.
    fn is_covered(&self, at: IVec2, half: i32, roof: i32) -> bool {
        let is_under = |p: IVec2| bare_ground(self.seed, p.x, p.y) >= roof + COVER && !is_wet(self.seed, p.x, p.y);
        square(at, half).step_by(3).all(is_under)
    }

    fn build(mut self) -> Option<Dungeon> {
        let hollows = self.hollows_around();
        // The stairs start in the tower, and end in front of the first room.
        let half = random_in(&mut self.random, ROOMS.map(|v| v as usize)) as i32;
        let first = self.tower + self.way * (DEEP + half + 1);
        let runs = (TOWER + 1..DEEP).map(|k| (self.tower + self.way * k, self.ground - k + 2 + LOW));
        let stands = runs.into_iter().all(|(at, roof)| self.is_covered(at, NARROW + 1, roof.min(self.ground - COVER)));
        if !stands || !self.fits(first, half, &hollows) {
            return None;
        }
        self.rooms.push(Room { at: first, half, links: 1 });
        self.add_rooms(&hollows);
        if self.rooms.len() < COUNT[0] {
            return None;
        }
        for i in 0..self.rooms.len() {
            let Room { at, half, .. } = self.rooms[i];
            self.hollow_out(at - half, at + half, self.floor, HIGH);
        }
        for [a, b] in self.links.clone() {
            let [a, b] = [self.rooms[a].at, self.rooms[b].at];
            self.hollow_out(a.min(b) - NARROW - 1, a.max(b) + NARROW + 1, self.floor, LOW);
        }
        self.build_stairs();
        self.build_tower();
        self.furnish();
        let to3 = |p: IVec2| IVec3::new(p.x, self.ground + 1, p.y);
        let (door, tower) = (to3(self.tower - self.way * (TOWER + 1)), to3(self.tower));
        let mut blocks: HashMap<_, Vec<_>> = HashMap::default();
        for (p, block) in self.blocks {
            blocks.entry((p.x, p.z)).or_default().push((p.y, block));
        }
        blocks.values_mut().for_each(|column| column.sort_unstable_by_key(|c| c.0));
        Some(Dungeon { door, tower, blocks })
    }

    /// The columns around that are hollow at the height of its rooms: their walls would be in the way there.
    fn hollows_around(&self) -> HashSet<(i32, i32)> {
        let (corner, width) = (self.tower - REACH, 2 * REACH);
        let is_in_way = |[low, high]: [i32; 2]| low <= self.floor + HIGH + 1 && high >= self.floor - 1;
        let caves = caves::near(self.seed, corner.x, corner.y, width);
        let caves = caves.iter().flat_map(|c| c.hollows.iter().map(|(&at, h)| (at, [h.floor, h.ceiling])));
        let deep = depths::near(self.seed, corner.x, corner.y, width);
        let deep =
            deep.iter().flat_map(|s| s.hollows.iter().flat_map(|(&at, spans)| spans.iter().map(move |&s| (at, s))));
        caves.chain(deep).filter(|(_, span)| is_in_way(*span)).map(|(at, _)| at).collect()
    }

    fn fits(&self, at: IVec2, half: i32, hollows: &HashSet<(i32, i32)>) -> bool {
        let off = (at - self.tower).abs().max_element();
        off + half < REACH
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
            let is_back = (at - self.tower).dot(self.way) < DEEP + half;
            let between = self.rooms[from].at + way * APART / 2;
            let is_free = self.rooms.iter().all(|r| r.at != at);
            if !is_back && is_free && self.fits(at, half, hollows) && self.fits(between, NARROW + 1, hollows) {
                self.rooms.push(Room { at, half, links: 0 });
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

    /// Put bricks somewhere, unless it's hollow already.
    fn wall(&mut self, p: IVec3) {
        self.blocks.entry(p).or_insert(Block::StoneBricks);
    }

    /// Air from one corner to the other, without the walls, that are on the edge of that, and a floor and a roof.
    fn hollow_out(&mut self, from: IVec2, to: IVec2, floor: i32, high: i32) {
        for (x, z) in (from.x..=to.x).flat_map(|x| (from.y..=to.y).map(move |z| (x, z))) {
            let is_wall = x == from.x || x == to.x || z == from.y || z == to.y;
            for y in floor - 1..=floor + high {
                let p = IVec3::new(x, y, z);
                if is_wall || y < floor || y == floor + high {
                    self.wall(p);
                } else {
                    self.blocks.insert(p, Block::Air);
                }
            }
        }
    }

    /// A cell so far along the way from the middle of the tower, so far to the side, and this high.
    fn cell(&self, along: i32, aside: i32, y: i32) -> IVec3 {
        let at = self.tower + self.way * along + self.way.perp() * aside;
        IVec3::new(at.x, y, at.y)
    }

    /// Down from the back half of the tower to the first room.
    fn build_stairs(&mut self) {
        // They go up towards the door.
        let up = IVec3::new(-self.way.x, 0, -self.way.y);
        let turned = WAYS.iter().position(|&way| way == up).unwrap_or(0);
        let stairs = Block::StoneStairs.plus(turned as u8);
        for along in 0..=DEEP + 1 {
            let step = self.ground - along;
            for aside in -NARROW - 1..=NARROW + 1 {
                let is_wall = aside.abs() > NARROW;
                let step = step.max(self.floor - 1);
                for y in step - 1..=step + LOW + 2 {
                    let p = self.cell(along, aside, y);
                    if is_wall || y < step || y == step + LOW + 2 {
                        // The tower has its own walls.
                        if y <= self.ground {
                            self.wall(p);
                        }
                    } else if y == step {
                        self.blocks.insert(p, if step >= self.floor { stairs } else { Block::StoneBricks });
                    } else {
                        self.blocks.insert(p, Block::Air);
                    }
                }
            }
        }
    }

    /// Four walls with a door, ragged at the top, and without a roof: that's how it's seen from afar.
    fn build_tower(&mut self) {
        let square = -TOWER..=TOWER;
        for (along, aside) in square.clone().flat_map(|a| square.clone().map(move |b| (a, b))) {
            let is_wall = along.abs() == TOWER || aside.abs() == TOWER;
            let is_corner = along.abs() == TOWER && aside.abs() == TOWER;
            let is_door = along == -TOWER && aside.abs() <= NARROW;
            // Down to solid ground, wherever that's lower.
            for y in self.ground - 2 * UNEVEN..=self.ground {
                let p = self.cell(along, aside, y);
                self.wall(p);
            }
            let lost = |random: &mut Random| (0..WALLS).take_while(|_| random.next() < RUINED).count() as i32;
            let high = if is_corner { WALLS + 1 } else { WALLS - lost(&mut self.random) };
            for y in 1..=WALLS + 1 {
                let is_brick = is_wall && y <= high && !(is_door && y <= LOW);
                // What's over the door is whole, or it would hang in the air.
                let is_brick = is_brick || is_door && y == LOW + 1;
                let p = self.cell(along, aside, self.ground + y);
                self.blocks.insert(p, if is_brick { Block::StoneBricks } else { Block::Air });
            }
        }
        // Nothing's in front of the door.
        for (along, aside) in (1..=2).flat_map(|a| (-NARROW..=NARROW).map(move |b| (a, b))) {
            for y in 1..=LOW {
                let p = self.cell(-TOWER - along, aside, self.ground + y);
                self.blocks.insert(p, Block::Air);
            }
        }
        for aside in [-1, 1] {
            // It's seen at night, too, and over the snow that lies in there.
            for (y, block) in [(1, Block::StoneBricks), (2, Block::StoneBricks), (3, Block::PaleLantern)] {
                let p = self.cell(-TOWER + 1, aside * (TOWER - 1), self.ground + y);
                self.blocks.insert(p, block);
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

    /// Pillars, rubble, lights, chests, and those that guard them.
    fn furnish(&mut self) {
        let floors: Vec<_> = self.rooms.iter().flat_map(|r| square(r.at, r.half - 1)).collect();
        for at in floors {
            if self.random.next() < RUBBLE {
                self.blocks.insert(IVec3::new(at.x, self.floor - 1, at.y), Block::Gravel);
            }
        }
        // Those that are the farthest from the stairs, at the ends first.
        let first = self.rooms[0].at;
        let mut far: Vec<usize> = (1..self.rooms.len()).collect();
        far.sort_by_key(|&i| (self.rooms[i].links, -(self.rooms[i].at - first).abs().element_sum(), i));
        far.truncate(random_in(&mut self.random, CHESTS));
        for i in 0..self.rooms.len() {
            let Room { at, half, .. } = self.rooms[i];
            let has_chest = far.contains(&i);
            if half == ROOMS[1] {
                for corner in [IVec2::new(-1, -1), IVec2::new(-1, 1), IVec2::new(1, -1), IVec2::new(1, 1)] {
                    let p = at + corner * 3;
                    (0..HIGH)
                        .for_each(|y| _ = self.blocks.insert(IVec3::new(p.x, self.floor + y, p.y), Block::StoneBricks));
                }
            }
            if has_chest {
                self.put(at, Block::OldChest);
            }
            if i == 0 || !has_chest && self.random.next() < LIT {
                // On a stump of a pillar, in a corner.
                let side = |random: &mut Random| if random.next() < 0.5 { -1 } else { 1 };
                let corner = IVec2::new(side(&mut self.random), side(&mut self.random)) * (half - 1);
                if self.put(at + corner, Block::StoneBricks) {
                    let p = at + corner;
                    self.blocks.insert(IVec3::new(p.x, self.floor + 1, p.y), Block::PaleLantern);
                }
            }
            let luck = self.random.next();
            let up_to = GUARDS.iter().scan(0.0, |sum, share| {
                *sum += share;
                Some(*sum)
            });
            let guards = up_to.take_while(|sum| luck >= *sum).count();
            // Nobody waits right at the stairs.
            let guards = if i == 0 { 0 } else { guards.min(GUARDS.len() - 1) + usize::from(has_chest) };
            for _ in 0..guards {
                let inside = (half - 1) as f32 + 0.99;
                let along = |random: &mut Random| random.between(-inside, inside) as i32;
                let off = IVec2::new(along(&mut self.random), along(&mut self.random));
                self.put(at + off, Block::BoneHeap);
            }
        }
    }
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
    fn some() -> &'static [Arc<Dungeon>] {
        static SOME: LazyLock<Vec<Arc<Dungeon>>> = LazyLock::new(|| near(1, -1600, -8800, 1600));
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
        let dungeon = &some()[0];
        let there = near(1, dungeon.tower.x + AROUND, dungeon.tower.z, 1);
        let same = there.iter().find(|d| d.tower == dungeon.tower + IVec3::X * AROUND).expect("it's there too");
        assert_eq!(same.blocks.len(), dungeon.blocks.len());
    }

    /// Every chest and every skeleton can be walked to from the door, and has a floor.
    #[test]
    fn all_of_one_can_be_walked_to_from_its_door() {
        for dungeon in some() {
            let at = |p: IVec3| {
                let column = dungeon.blocks.get(&(p.x, p.z))?;
                column.iter().find(|c| c.0 == p.y).map(|c| c.1)
            };
            let is_open = |p: IVec3| at(p).is_some_and(|b| !b.is_solid());
            let stands =
                |p: IVec3| is_open(p) && is_open(p + IVec3::Y) && at(p - IVec3::Y).is_some_and(|b| b.is_solid());
            let start = WAYS
                .iter()
                .map(|way| dungeon.tower + *way * 2)
                .find(|&p| stands(p))
                .expect("one can stand in the tower");
            let (mut seen, mut next) = (HashSet::from_iter([start]), vec![start]);
            while let Some(from) = next.pop() {
                for p in WAYS.iter().flat_map(|way| [-1, 0, 1].map(|y| from + *way + IVec3::Y * y)) {
                    if stands(p) && seen.insert(p) {
                        next.push(p);
                    }
                }
            }
            let (chests, bones) = (dungeon.find(|b| b == Block::OldChest), dungeon.find(|b| b == Block::BoneHeap));
            assert!((CHESTS[0]..=CHESTS[1]).contains(&chests.len()) && bones.len() >= 3, "{chests:?} {bones:?}");
            assert!(bones.iter().all(|p| seen.contains(p)), "{:?}", dungeon.tower);
            assert!(chests.iter().all(|p| WAYS.iter().any(|way| seen.contains(&(*p + *way)))), "{:?}", dungeon.tower);
        }
    }

    #[test]
    fn it_is_in_the_land_with_nothing_growing_in_its_tower() {
        let dungeon = &some()[0];
        let IVec3 { x, y, z } = dungeon.tower;
        let chunk = generate_new(1, ChunkPos::of_block(x, z));
        for (cx, cz) in all_columns() {
            let pos = ChunkPos::of_block(x, z);
            let (ox, oz) = (pos.x * SIZE + cx, pos.z * SIZE + cz);
            if (ox - x).abs() < TOWER && (oz - z).abs() < TOWER {
                let over = (y..y + WALLS).map(|y| chunk.get(cx, y, cz));
                assert!(
                    over.into_iter().all(|b| matches!(b, Block::Air | Block::PaleLantern | Block::StoneBricks)),
                    "{ox} {oz}"
                );
            }
        }
    }
}
