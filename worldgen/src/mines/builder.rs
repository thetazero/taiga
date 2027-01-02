//! Where the rooms of a mine are, and the ways between them. It knows nothing of what any of them is like inside.

use super::blocks::{Blocks, between, square};
use super::links::{End, HALF, HIGH, Link, bend, descend};
use super::rooms::{self, Room, Walls};
use super::way_in::WayIn;
use super::{Mine, REACH};
use crate::generate::{bare_ground, has_water};
use crate::{boulders, caves, coal, copper, depths, iron};
use glam::{IVec2, IVec3, Vec3Swizzles};
use taiga_matter::hash::{HashMap, HashSet};
use taiga_matter::noise::Random;

/// How many rooms there are: some mines are small, and few are huge.
const COUNT: [i32; 2] = [7, 17];
/// How much deeper than the mouth the first room is, how much deeper than that the last is for each room there is, and the lowest
/// it can be.
const FIRST: i32 = 10;
const DEEPER: f32 = 3.2;
const LOWEST: i32 = 12;
/// How much ground there is over roofs, at least.
const COVER: i32 = 2;
/// How much rock is left between rooms, along each axis, and how far apart they are at most when it's tried first.
const APART: IVec3 = IVec3::new(5, 4, 5);
const FAR: i32 = 4;
/// How often it's tried to place a room, and a way.
const PLACES: i32 = 60;
const WAYS_TRIED: i32 = 50;
/// How likely two rooms near each other have a way between them that they don't need, and how near that is.
const LOOPS: f32 = 0.3;
const NEAR: i32 = 34;
/// How many tunnels end where they stopped digging, how long those are, and how many places are tried for each: they went where
/// the most ore was.
const ENDS: [i32; 2] = [2, 5];
const LONG: [i32; 2] = [9, 20];
const TRIED: i32 = 12;
/// How high its chimney sticks out of the hill, under its cap: snow gets deep there.
const CHIMNEY: i32 = 3;
/// And how long it is at most: nobody builds one through a whole mountain.
const LONGEST: i32 = 30;

/// A box of cells, both corners included.
#[derive(Clone, Copy, Debug)]
struct Space {
    low: IVec3,
    high: IVec3,
}

impl Space {
    fn meets(&self, other: &Self, apart: IVec3) -> bool {
        self.low.cmple(other.high + apart).all() && other.low.cmple(self.high + apart).all()
    }
}

struct Plan {
    seed: u32,
    random: Random,
    way_in: WayIn,
    rooms: Vec<Room>,
    links: Vec<Link>,
    /// What nothing else may go through: the way in and chimneys.
    taken: Vec<Space>,
    /// The y of the floors of ways, by column.
    floors: HashMap<IVec2, Vec<i32>>,
    /// How high the ground is, once it's known.
    ground: HashMap<IVec2, i32>,
    /// What's hollow already there.
    hollows: HashMap<(i32, i32), Vec<[i32; 2]>>,
}

/// The mine with its mouth there, if there's a place for one.
pub(super) fn build(seed: u32, mouth: IVec2, random: Random) -> Option<Mine> {
    let way_in = WayIn::find(seed, mouth)?;
    let end = way_in.end().at;
    let from = way_in.cell(-6, 0, way_in.ground);
    // The walls of a house are farther out.
    let around = IVec3::new(HALF + 2, 1, HALF + 2);
    let taken = vec![Space { low: from.min(end) - around, high: from.max(end) + around + IVec3::Y * HIGH }];
    let (rooms, links, floors, ground) = (Vec::new(), Vec::new(), HashMap::default(), HashMap::default());
    let hollows = hollows_around(seed, mouth);
    let mut plan = Plan { seed, random, way_in, rooms, links, taken, floors, ground, hollows };
    (plan.place_rooms() && plan.place_links()).then_some(())?;
    plan.add_ends();
    plan.finish()
}

fn hollows_around(seed: u32, mouth: IVec2) -> HashMap<(i32, i32), Vec<[i32; 2]>> {
    let (corner, width) = (mouth - REACH, 2 * REACH);
    let mut all: HashMap<_, Vec<_>> = HashMap::default();
    for cave in caves::near(seed, corner.x, corner.y, width) {
        cave.hollows.iter().for_each(|(&at, h)| all.entry(at).or_default().push([h.floor, h.ceiling]));
    }
    for system in depths::near(seed, corner.x, corner.y, width) {
        system.hollows.iter().for_each(|(&at, spans)| all.entry(at).or_default().extend(spans.iter().copied()));
    }
    all
}

/// Which rooms there are, with how deep each is, from the top to the bottom.
fn pick_rooms(random: &mut Random) -> Vec<(&'static rooms::Kind, f32)> {
    // The lower of two, so that there are more small ones.
    let count = between(random, COUNT[0], COUNT[1]).min(between(random, COUNT[0], COUNT[1])) as usize;
    let mut picked: Vec<_> = rooms::KINDS.iter().filter(|kind| kind.needed).collect();
    let mut more: Vec<_> = rooms::KINDS.iter().flat_map(|kind| std::iter::repeat_n(kind, kind.more)).collect();
    while picked.len() < count && !more.is_empty() {
        picked.push(more.swap_remove(between(random, 0, more.len() as i32 - 1) as usize));
    }
    // There are two halls at most, and the second isn't at the top.
    let mut halls = 0;
    let mut all: Vec<_> = picked
        .into_iter()
        .map(|kind| {
            let is_other_hall = kind.deep == [0.0, 0.0] && std::mem::replace(&mut halls, 1) > 0;
            (kind, if is_other_hall { random.between(0.2, 0.7) } else { random.between(kind.deep[0], kind.deep[1]) })
        })
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

impl Plan {
    fn ground(&mut self, at: IVec2) -> i32 {
        let seed = self.seed;
        *self.ground.entry(at).or_insert_with(|| caves::solid_ground(seed, at.x, at.y))
    }

    fn is_in_reach(&self, at: IVec2, half: IVec2) -> bool {
        ((at - self.way_in.mouth).abs() + half).max_element() < REACH - 2
    }

    // 1. The rooms.

    /// From the top to the bottom, each near one of the last. Returns whether all are there that it can't do without.
    fn place_rooms(&mut self) -> bool {
        let picked = pick_rooms(&mut self.random);
        let top = self.way_in.ground + 1 - FIRST;
        let bottom = (top - (DEEPER * picked.len() as f32) as i32).max(LOWEST);
        for (kind, deep) in picked {
            let y = top - ((top - bottom) as f32 * deep).round() as i32;
            let room = (0..PLACES).find_map(|n| self.place_room(kind, deep, y, n));
            match room {
                Some(room) => self.add_room(room),
                None if kind.needed && !self.rooms.iter().any(|r| r.kind.name == kind.name) => return false,
                None => (),
            }
        }
        true
    }

    /// Somewhere near one of the last, farther off the more often it was tried.
    fn place_room(&mut self, kind: &'static rooms::Kind, deep: f32, y: i32, n: i32) -> Option<Room> {
        let random = &mut self.random;
        let [least, most] = kind.size;
        let mut size = IVec3::from([0, 1, 2].map(|i| between(random, least[i], most[i])));
        if kind.smokes {
            // Its middle is one.
            size |= IVec3::new(1, 0, 1);
        }
        let (near, clear) = match self.rooms.len() {
            0 => {
                let end = self.way_in.end();
                (end.at + end.way * (FIRST + 4), 0)
            }
            count => {
                let i = between(random, (count as i32 - 3).max(0), count as i32 - 1) as usize;
                let room = &self.rooms[i];
                (room.middle(), room.size.x.max(room.size.z) / 2 + size.x.max(size.z) / 2 + APART.x)
            }
        };
        let turn = random.between(0.0, std::f32::consts::TAU);
        let far = (clear + between(random, 0, FAR + n / 2)) as f32;
        let middle = near + IVec3::new((turn.cos() * far) as i32, 0, (turn.sin() * far) as i32);
        let room = Room { kind, low: (middle - size / 2).with_y(y), size, deep };
        self.fits(&room).then_some(room)
    }

    fn fits(&mut self, room: &Room) -> bool {
        let space = space_of(room);
        let is_apart = self.rooms.iter().all(|other| !space.meets(&space_of(other), APART))
            && self.taken.iter().all(|other| !space.meets(other, APART - 2));
        if !is_apart || !self.is_in_reach(room.middle().xz(), room.size.xz() / 2) {
            return false;
        }
        let roof = space.high.y + 1;
        let (xs, zs) = (space.low.x - 1..=space.high.x + 1, space.low.z - 1..=space.high.z + 1);
        for at in xs.flat_map(|x| zs.clone().map(move |z| IVec2::new(x, z))) {
            // The ground hardly changes from one column to the next.
            let is_asked = (at.x + at.y) % 3 == 0;
            if is_asked && (self.ground(at) < roof + COVER || has_water(self.seed, at.x, at.y)) {
                return false;
            }
            let is_hit = |[low, high]: &[i32; 2]| *low <= roof && *high >= space.low.y - 1;
            if self.hollows.get(&(at.x, at.y)).is_some_and(|spans| spans.iter().any(is_hit)) {
                return false;
            }
        }
        let Some(chimney) = room.kind.smokes.then(|| self.chimney(room)) else { return true };
        // A boulder would close it.
        let top = chimney.high.xz() - 1;
        chimney.high.y - chimney.low.y <= LONGEST
            && square(top, 2).all(|p| boulders::at(self.seed, p.x, p.y).is_none())
            && self.rooms.iter().all(|other| !chimney.meets(&space_of(other), IVec3::ONE))
            && self.taken.iter().all(|other| !chimney.meets(other, IVec3::ONE * 4))
    }

    /// From the roof of a room to over the hill.
    fn chimney(&self, room: &Room) -> Space {
        let at = room.middle();
        let hill = square(at.xz(), 1).map(|p| bare_ground(self.seed, p.x, p.y)).max().unwrap_or(at.y);
        let around = IVec3::new(1, 0, 1);
        Space { low: at.with_y(room.low.y + room.size.y) - around, high: at.with_y(hill + CHIMNEY + 1) + around }
    }

    fn add_room(&mut self, room: Room) {
        if room.kind.smokes {
            let chimney = self.chimney(&room);
            self.taken.push(chimney);
        }
        self.rooms.push(room);
    }

    // 2. The ways between them.

    /// Each room to the nearest above it that there's a way to, and a few more. What can't be reached is left out. Returns
    /// whether all are left that it can't do without.
    fn place_links(&mut self) -> bool {
        let way_in = End { door: self.way_in.end(), walls: Walls::Wood, deep: 0.0 };
        let Some(first) = self.find_link(way_in, None, 0) else { return false };
        self.add_link(first);
        let mut linked = vec![vec![false; self.rooms.len()]; self.rooms.len()];
        let mut is_reached = vec![false; self.rooms.len()];
        is_reached[0] = true;
        for i in 1..self.rooms.len() {
            let mut near: Vec<_> = (0..i).filter(|&j| is_reached[j]).collect();
            near.sort_by_key(|&j| self.distance(i, j));
            if let Some((j, link)) = near.into_iter().take(4).find_map(|j| Some((j, self.link_rooms(j, i)?))) {
                self.add_link(link);
                (is_reached[i], linked[i][j]) = (true, true);
            }
        }
        // There's only one way to the last.
        let last = self.rooms.len() - 1;
        for (i, j) in (0..last).flat_map(|i| (0..i).map(move |j| (i, j))) {
            let is_wanted = is_reached[i] && is_reached[j] && !linked[i][j] && self.distance(i, j) < NEAR;
            if is_wanted
                && self.random.next() < LOOPS
                && let Some(link) = self.link_rooms(j, i)
            {
                self.add_link(link);
            }
        }
        let mut kept = is_reached.iter();
        self.rooms.retain(|_| *kept.next().unwrap());
        rooms::KINDS.iter().filter(|k| k.needed).all(|k| self.rooms.iter().any(|r| r.kind.name == k.name))
    }

    /// How far apart two are, and twice as far for how much one is over the other.
    fn distance(&self, i: usize, j: usize) -> i32 {
        let off = (self.rooms[i].middle() - self.rooms[j].middle()).abs();
        off.x + off.z + 2 * off.y
    }

    fn link_rooms(&mut self, from: usize, to: usize) -> Option<Link> {
        (0..WAYS_TRIED / 10).find_map(|_| {
            let door = self.door(from);
            self.find_link(door, Some(from), to)
        })
    }

    fn door(&mut self, i: usize) -> End {
        let room = &self.rooms[i];
        End { door: (room.kind.door)(room, &mut self.random), walls: room.kind.walls, deep: room.deep }
    }

    /// The shortest of the ways tried from a doorway to a room that are free, if there is one.
    fn find_link(&mut self, from: End, room: Option<usize>, to: usize) -> Option<Link> {
        let ways = (0..WAYS_TRIED).filter_map(|n| {
            let end = self.door(to);
            let [start, down] = [from.door.at, end.door.at - from.door.at];
            // If it's steep, it takes a detour.
            let short = down.y.abs() - down.x.abs() - down.z.abs();
            let wander = 1 + n / 8 + (short / 2).max(0);
            let columns = bend(from.door, end.door, wander, &mut self.random)?;
            let path = descend(&columns, start.y, end.door.at.y, &mut self.random)?;
            let skips = [room, Some(to)];
            self.is_free(&path, skips).then_some(Link { path, from, to: Some(end) })
        });
        ways.min_by_key(|link| link.path.len())
    }

    /// Whether nothing's in the way but caves and water, which it goes straight through, and there's ground over it. It may be next
    /// to these rooms at its ends.
    fn is_free(&mut self, path: &[IVec3], ends: [Option<usize>; 2]) -> bool {
        const LEAD: usize = 3;
        let around = IVec3::new(HALF, 1, HALF);
        // Nothing else is anywhere along a shaft, or one would fall into it.
        let is_shaft_free = path.windows(2).filter(|w| w[0].xz() == w[1].xz()).all(|w| {
            let heights = w[0].y.min(w[1].y) - HIGH - 2..=w[0].y.max(w[1].y) + HIGH + 2;
            let shaft = Space { low: w[0].min(w[1]) - around, high: w[0].max(w[1]) + around };
            let is_apart = |other: &Space| !shaft.meets(other, IVec3::ONE);
            square(w[0].xz(), HALF + 1)
                .all(|at| !self.floors.get(&at).is_some_and(|ys| ys.iter().any(|y| heights.contains(y))))
                && self.rooms.iter().all(|room| is_apart(&space_of(room)))
                && self.taken.iter().all(is_apart)
        });
        is_shaft_free
            && path.iter().enumerate().all(|(n, &p)| {
                let space = Space { low: p - around, high: p + around + IVec3::Y * (HIGH - 1) };
                let near = [n < LEAD, n + LEAD >= path.len()];
                let is_apart = self.rooms.iter().enumerate().all(|(i, room)| {
                    let is_end = (0..2).any(|e| ends[e] == Some(i) && near[e]);
                    is_end || !space.meets(&space_of(room), IVec3::ONE)
                });
                let from_mouth = ends[0].is_none() && n < LEAD + 3;
                let taken = if from_mouth { &self.taken[1..] } else { &self.taken[..] };
                let is_apart = is_apart && taken.iter().all(|other| !space.meets(other, IVec3::ONE));
                // Two that cross are at the same height, or well apart.
                let crosses = |y: &i32| (1..=HIGH + 2).contains(&(y - p.y).abs());
                let columns = square(p.xz(), HALF);
                let is_apart = is_apart
                    && columns.clone().all(|at| !self.floors.get(&at).is_some_and(|ys| ys.iter().any(crosses)))
                    && self.is_in_reach(p.xz(), IVec2::splat(HALF + 1));
                is_apart && p.y > LOWEST / 2 && columns.step_by(4).all(|at| self.ground(at) > p.y + HIGH)
            })
    }

    fn add_link(&mut self, link: Link) {
        for w in link.path.windows(2) {
            // A shaft is in the way of all heights.
            let [low, high] = [w[0].y.min(w[1].y), w[0].y.max(w[1].y)];
            for at in square(w[0].xz(), HALF).chain(square(w[1].xz(), HALF)) {
                let floors = self.floors.entry(at).or_default();
                (low..=high)
                    .filter(|y| !floors.contains(y))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .for_each(|y| floors.push(y));
            }
        }
        self.links.push(link);
    }

    /// Tunnels that end in the rock, where the most ore is.
    fn add_ends(&mut self) {
        for _ in 0..between(&mut self.random, ENDS[0], ENDS[1]) {
            let mut best: Option<(usize, Link)> = None;
            for _ in 0..TRIED {
                let i = between(&mut self.random, 0, self.rooms.len() as i32 - 1) as usize;
                if self.rooms[i].deep >= 1.0 {
                    continue;
                }
                let from = self.door(i);
                let mut path = vec![from.door.at];
                let mut way = from.door.way;
                for n in 1..between(&mut self.random, LONG[0], LONG[1]) {
                    if n % 6 == 5 && self.random.next() < 0.5 {
                        let side = super::blocks::side_of(from.door.way);
                        way = if way != from.door.way { from.door.way } else { side };
                    }
                    path.push(path[path.len() - 1] + way);
                }
                let ore = path.iter().map(|&p| self.ore_at(p)).sum();
                // Rooms are only next to its start.
                let is_best = best.as_ref().is_none_or(|b| b.0 < ore);
                if is_best && self.is_free(&path, [Some(i), None]) {
                    best = Some((ore, Link { path, from, to: None }));
                }
            }
            if let Some((_, link)) = best {
                self.add_link(link);
            }
        }
    }

    /// How much ore there is in the walls beside a cell.
    fn ore_at(&self, p: IVec3) -> usize {
        let (x, z, top) = (p.x, p.z, p.y + HIGH);
        let all =
            [iron::ore(self.seed, x, z, top), copper::ore(self.seed, x, z, top), coal::seams(self.seed, x, z, top)];
        all.iter().flatten().filter(|y| (p.y..top).contains(y)).count()
    }

    // 3. Each builds itself.

    fn finish(self) -> Option<Mine> {
        let Self { seed, random, way_in, rooms, links, .. } = self;
        let mut blocks = Blocks { seed, random, all: HashMap::default(), kept: HashSet::default() };
        rooms.iter().for_each(|room| room.dig(&mut blocks));
        links.iter().for_each(|link| link.dig(&mut blocks));
        way_in.build(&mut blocks);
        let smelter = rooms.iter().find(|room| room.kind.smokes)?;
        let from = smelter.middle().with_y(smelter.low.y + smelter.size.y - 1);
        let hill = square(from.xz(), 1).map(|p| bare_ground(seed, p.x, p.y)).max()?;
        let chimney = from.with_y(hill + CHIMNEY);
        blocks.chimney(from + IVec3::Y, chimney.y);
        blocks.hollow(from);
        rooms.iter().for_each(|room| room.fill(&mut blocks));
        // Something always waits at the end of a tunnel.
        for link in links.iter().filter(|link| link.to.is_none()) {
            blocks.miner(link.path[link.path.len() - 2]);
        }
        let door = way_in.cell(-3, 0, way_in.ground + 1);
        let mouth = way_in.cell(0, 0, way_in.ground + 1);
        let mut columns: HashMap<_, Vec<_>> = HashMap::default();
        for (p, block) in blocks.all {
            columns.entry((p.x, p.z)).or_default().push((p.y, block));
        }
        columns.values_mut().for_each(|column| column.sort_unstable_by_key(|c| c.0));
        let rooms = rooms.iter().map(|room| (room.kind.name, room.middle())).collect();
        Some(Mine { door, mouth, chimney, is_house: way_in.is_house, blocks: columns, rooms })
    }
}

fn space_of(room: &Room) -> Space {
    Space { low: room.low, high: room.low + room.size - 1 }
}
