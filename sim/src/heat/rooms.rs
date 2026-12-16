//! Rooms: air with walls around it, which has a temperature of its own, and smoke.

use super::ABSOLUTE_ZERO;
use super::blocks::{Blocks, MARGIN, SWEEP};
use super::flames::{FIRE_HEAT, RADIATED};
use super::passing::{AIR_RESISTANCE, SIDES, lets_air_by, material, passes};
use crate::places::{PlaceSet, Places};
use crate::world::Lookup;
use crate::{ChunkPos, Weather, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// With more blocks of air than this, it's not a room. A large house of two floors with a cellar has about 600.
const MAX_ROOM: usize = 2048;
/// Nor is it with more of what's around it open than this.
const MAX_OPEN: f32 = 0.25;
/// It's remembered that there's no room if what decided that is in at most this many chunks. That's enough for most tunnels
/// and caves with more air than a room can have.
const MOST_LOOKED_AT: i32 = 64;
/// Air is indoors if there's something this near, in blocks, in at least so many of the six directions.
const WALL_REACH: i32 = 8;
const WALLS: usize = 4;
/// How much smoke a fire makes, and how much clears from a room once it can, in blocks of air per second.
const FIRE_SMOKE: f32 = 0.5;
const SMOKE_CLEARS: f32 = 1.0;
/// Heat it takes to warm a block of air by a degree.
const AIR_MASS: f32 = 5.0;
/// The heat that a hole lets through per degree of difference. Each lets through that again for every other, as
/// there's a draft.
const HOLE: f32 = 4.0;
/// How much more that is in wind of 1.
const WIND_DRAFT: f32 = 1.0;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub cells: PlaceSet<IVec3>,
    /// Where it's open to the outdoors: cells of it, and a side of each that is.
    pub holes: Vec<(IVec3, IVec3)>,
    /// What makes smoke: those with flames, engines and tallow candles.
    pub fires: Vec<IVec3>,
    /// How much they make, next to one campfire.
    makes_smoke: f32,
    /// What fires, torches, engines, players and animals in it give off to the air, per second.
    pub(super) heat: f32,
    pub temperature: f32,
    /// How much smoke is in it, in blocks of air, and the cells where that is, or will be.
    pub(super) smoke: f32,
    pub(super) smoky: PlaceSet<IVec3>,
}

impl Room {
    /// Something in it makes this much smoke, next to a campfire.
    pub(super) fn add_smoke(&mut self, from: IVec3, makes: f32) {
        self.fires.push(from);
        self.makes_smoke += makes;
    }

    /// How smoke from a fire in it spreads, until it gets out.
    fn spread(&self, fire: IVec3) -> Spread {
        let outside: PlaceSet<_> = self.holes.iter().map(|&(p, side)| p + side).collect();
        spread(fire, |p| self.cells.contains(&p) || outside.contains(&p), |p| outside.contains(&p), usize::MAX)
    }

    /// The cells that smoke from a fire in it goes through: to where it gathers, or once that's full, to the first one
    /// outside. The second is whether it gets there.
    pub fn smoke_way(&self, fire: IVec3) -> (Vec<IVec3>, bool) {
        let spread = self.spread(fire);
        let is_full = self.smoke > self.smoky.len() as f32 - 0.5;
        match spread.out.filter(|_| is_full) {
            Some(out) => (spread.way_to(out), true),
            None => (spread.way_to(spread.highest()), false),
        }
    }

    /// How thick smoke is in the cells with any, at each height, 0 to 1. It rises, so it fills them from the top.
    pub(super) fn thickness(&self) -> BTreeMap<i32, f32> {
        let mut heights = BTreeMap::<i32, f32>::new();
        for p in &self.smoky {
            *heights.entry(p.y).or_default() += 1.0;
        }
        let mut left = self.smoke;
        for count in heights.values_mut().rev() {
            let here = left.min(*count);
            left -= here;
            *count = here / *count;
        }
        heights
    }

    /// The cells with smoke in them, and how thick it is, 0 to 1.
    pub fn smoke(&self) -> impl Iterator<Item = (IVec3, f32)> {
        let thickness = self.thickness();
        self.smoky.iter().map(move |&p| (p, thickness[&p.y])).filter(|s| s.1 > 0.0)
    }

    /// Fires fill it with smoke, where that can't get out. `before` is where there was some.
    pub(super) fn fill(&mut self, before: impl Iterator<Item = IVec3>, dt: f32) {
        self.smoky = self.fires.iter().flat_map(|&fire| self.spread(fire).trapped()).collect();
        let (most, made) = (self.smoky.len() as f32, self.makes_smoke * FIRE_SMOKE * dt);
        self.smoke = (self.smoke + made).min(most.max(self.smoke - SMOKE_CLEARS * dt));
        if self.smoke > most {
            // It's still clearing.
            self.smoky.extend(before.filter(|p| self.cells.contains(p)));
        }
    }

    /// Heat the air, by what gives off heat in it and by what's around it. The blocks around get the opposite of that in their sweep.
    pub(super) fn sweep(&mut self, world: &World, blocks: &Blocks, weather: &Weather) {
        let mass = AIR_MASS * self.cells.len() as f32;
        // Solved for the temperature afterwards, because air changes too fast to go by the one before.
        let (mut heat, mut loss) = (mass * self.temperature + self.heat * SWEEP, mass);
        for &p in &self.cells {
            for side in SIDES {
                let next = p + side;
                let Some(block) = world.at(next) else { continue };
                let Some(material) = material(block) else { continue };
                let Some(temperature) = blocks.at(next) else { continue };
                let passes = passes(material.resistance(), AIR_RESISTANCE);
                heat += passes * SWEEP * temperature;
                loss += passes * SWEEP;
            }
        }
        let draft = HOLE * self.holes.len() as f32;
        for &(p, side) in &self.holes {
            let outside = p + side;
            let draft = draft * (1.0 + WIND_DRAFT * weather.blowing(outside.as_vec3()));
            heat += draft * SWEEP * world.unheated(weather, outside);
            loss += draft * SWEEP;
        }
        self.temperature = (heat / loss).max(ABSOLUTE_ZERO);
    }
}

/// Whether air is indoors: it mostly has walls, a floor or a roof around it, so it doesn't matter if one has a
/// hole in it.
pub(crate) fn is_indoors(world: &World, p: IVec3) -> bool {
    has_walls(&Lookup::new(world, p), p)
}

fn has_walls(blocks: &Lookup, p: IVec3) -> bool {
    let is_wall = |p| blocks.at(p).is_some_and(|block| material(block).is_some());
    let walled = |side: IVec3| (1..=WALL_REACH).any(|i| is_wall(p + side * i));
    // It's asked all the time, so only as many are looked at as it takes. Most likely, it's open above.
    let (mut walls, mut open) = (0, 0);
    for side in SIDES.into_iter().rev() {
        if walled(side) {
            walls += 1
        } else {
            open += 1
        }
        if walls == WALLS || open > SIDES.len() - WALLS {
            break;
        }
    }
    walls >= WALLS
}

/// The room around a block of air, or else cells there that aren't in one. Its temperature isn't known yet.
pub(super) fn survey(world: &World, start: IVec3) -> Result<Room, PlaceSet<IVec3>> {
    let blocks = &Lookup::new(world, start);
    if !has_walls(blocks, start) {
        return Err(PlaceSet::from_iter([start]));
    }
    let mut room = Room { cells: PlaceSet::from_iter([start]), ..Default::default() };
    let mut queue = VecDeque::from([start]);
    let mut outdoors = PlaceSet::default();
    let (mut walls, mut open) = (0, 0);
    while let Some(p) = queue.pop_front() {
        let Some(here) = blocks.at(p) else { return Err(room.cells) };
        if here.has_flames() {
            room.add_smoke(p, 1.0);
        }
        room.heat += (1.0 - RADIATED) * FIRE_HEAT * here.fire();
        for side in SIDES {
            let next = p + side;
            let Some(block) = blocks.at(next) else { return Err(room.cells) };
            // There's a gap above or below a slab in a wall.
            let beyond = next + side;
            let gap = block.is_slab()
                && side.y == 0
                && blocks.at(beyond).is_some_and(lets_air_by)
                && (outdoors.contains(&beyond) || !has_walls(blocks, beyond));
            if material(block).is_some() && !gap {
                walls += 1;
            } else if room.cells.contains(&next) {
            } else if gap || outdoors.contains(&next) || !has_walls(blocks, next) {
                outdoors.insert(if gap { beyond } else { next });
                open += 1;
                if room.holes.last().is_none_or(|&(last, _)| last != p) {
                    room.holes.push((p, side));
                }
            } else {
                room.cells.insert(next);
                if room.cells.len() > MAX_ROOM {
                    return Err(room.cells);
                }
                queue.push_back(next);
            }
        }
    }
    if open as f32 <= MAX_OPEN * (open + walls) as f32 { Ok(room) } else { Err(room.cells) }
}

/// The chunks that decided what `survey` found, if they were these cells, and their stamps. None if they're many.
fn looked_at(world: &World, cells: &PlaceSet<IVec3>) -> Option<Stamps> {
    // It looks at what's beside them, or past a slab there, and at the walls around that.
    let reach = IVec3::splat(2 + WALL_REACH);
    let first = cells.iter().copied().reduce(IVec3::min)? - reach;
    let last = cells.iter().copied().reduce(IVec3::max)? + reach;
    let (first, last) = (ChunkPos::of_block(first.x, first.z), ChunkPos::of_block(last.x, last.z));
    let all = (first.x..=last.x).flat_map(|x| (first.z..=last.z).map(move |z| ChunkPos::new(x, z)));
    let few = (last.x - first.x + 1) * (last.z - first.z + 1) <= MOST_LOOKED_AT;
    few.then(|| all.map(|pos| (pos, world.chunk(pos).map(|c| c.stamp()))).collect())
}

type Stamps = Vec<(ChunkPos, Option<u64>)>;

/// Where `survey` found no room, so that it isn't asked again until something around there changes. Animals stand at the
/// same places for long.
#[derive(Default)]
pub(super) struct NoRooms {
    last: Places<IVec3, Stamps>,
    pub(super) now: Places<IVec3, Stamps>,
}

impl NoRooms {
    pub(super) fn survey(&mut self, world: &World, start: IVec3) -> Option<Room> {
        if self.now.contains_key(&start) {
            return None;
        }
        let is_same = |(pos, stamp): &(ChunkPos, Option<u64>)| world.chunk(*pos).map(|c| c.stamp()) == *stamp;
        if let Some(stamps) = self.last.remove(&start).filter(|stamps| stamps.iter().all(is_same)) {
            self.now.insert(start, stamps);
            return None;
        }
        match survey(world, start) {
            Ok(room) => Some(room),
            Err(cells) => {
                // It's quick to find out again if it's only that one.
                let stamps = if cells.len() > 1 { looked_at(world, &cells) } else { None };
                stamps.map(|stamps| self.now.insert(start, stamps));
                None
            }
        }
    }

    /// Forget those that weren't asked for since this was last called.
    pub(super) fn pass(&mut self) {
        self.last = std::mem::take(&mut self.now);
    }
}

/// Where smoke went, see `spread`.
pub struct Spread {
    /// In that order.
    cells: Vec<IVec3>,
    /// Where it came from, to each.
    from: Places<IVec3, IVec3>,
    /// Where it got out, if it did. That's the last one.
    pub out: Option<IVec3>,
}

/// Smoke spreads like water, upside down: up if it can, or else along what's over it to the nearest place where it
/// can go up, and down only once there's nowhere else left.
pub fn spread(start: IVec3, is_free: impl Fn(IVec3) -> bool, is_out: impl Fn(IVec3) -> bool, most: usize) -> Spread {
    let mut spread = Spread { cells: Vec::new(), from: Places::default(), out: None };
    spread.from.insert(start, start);
    // By height, and then those found first.
    let mut queue = BTreeMap::from([((-start.y, 0), start)]);
    while let Some((_, p)) = queue.pop_first() {
        spread.cells.push(p);
        if is_out(p) {
            spread.out = Some(p);
            break;
        }
        if spread.cells.len() >= most {
            break;
        }
        for next in SIDES.map(|side| p + side) {
            if !spread.from.contains_key(&next) && is_free(next) {
                queue.insert((-next.y, spread.from.len()), next);
                spread.from.insert(next, p);
            }
        }
    }
    spread
}

impl Spread {
    /// From the start to a cell, with both.
    pub fn way_to(&self, to: IVec3) -> Vec<IVec3> {
        let mut way = vec![to];
        let mut p = to;
        while self.from[&p] != p {
            p = self.from[&p];
            way.push(p);
        }
        way.reverse();
        way
    }

    /// The first of the highest cells it got to, besides where it got out.
    fn highest(&self) -> IVec3 {
        let inside = &self.cells[..self.cells.len() - usize::from(self.out.is_some())];
        inside.iter().copied().min_by_key(|p| -p.y).unwrap_or(self.cells[0])
    }

    /// The cells it fills up: those above where it gets out, or all.
    fn trapped(&self) -> Vec<IVec3> {
        let Some(out) = self.out else { return self.cells.clone() };
        let height = out.y.min(self.from[&out].y);
        self.cells.iter().copied().filter(|&p| p.y > height && p != out).collect()
    }
}

/// Air behind the walls of rooms: the gap in a double wall, the room next door, or just outdoors.
pub(super) fn behind_walls(world: &World, rooms: &[Room]) -> PlaceSet<IVec3> {
    let is_air = |p| world.at(p).is_some_and(lets_air_by);
    let mut found = PlaceSet::default();
    for room in rooms {
        for &p in &room.cells {
            for side in SIDES.into_iter().filter(|&side| !is_air(p + side)) {
                let behind = (2..=MARGIN).map(|i| p + side * i);
                found.extend(behind.filter(|b| is_air(*b) && !room.cells.contains(b)));
            }
        }
    }
    found
}

/// They're made anew each time, so these are the same only if it's the same ones.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Rooms(pub(super) Arc<Vec<Room>>);

impl std::ops::Deref for Rooms {
    type Target = [Room];

    fn deref(&self) -> &[Room] {
        &self.0
    }
}

impl PartialEq for Rooms {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heat::blocks::cells;
    use crate::{Block, made};

    #[test]
    fn logs_and_leaves_are_walls() {
        for wall in [Block::SpruceLog, Block::SpruceLeaves] {
            let mut world = made::world(1, 2);
            let middle = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
            for (x, y, z) in (-2..=2).flat_map(|x| (-2..=2).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
                let d = IVec3::new(x, y, z);
                let is_wall = d.abs().max_element() == 2;
                world.set(middle + d, if is_wall { wall } else { Block::Air });
            }
            let room = survey(&world, middle).unwrap_or_else(|_| panic!("{wall:?} is a wall"));
            assert_eq!((room.cells.len(), room.holes.len()), (27, 0), "{wall:?}");
        }
    }

    #[test]
    fn a_hall_is_a_room_up_to_a_size() {
        let hall = |length: i32| {
            let mut world = made::world(1, 2);
            let first = world.prepare(0, 0).floor().as_ivec3() + IVec3::new(0, 20, -16);
            let size = IVec3::new(8, 8, length);
            for c in cells(-1, length + 1).filter(|c| c.cmple(size).all()) {
                let is_air = c.cmpge(IVec3::ZERO).all() && c.cmplt(size).all();
                world.set(first + c, if is_air { Block::Air } else { Block::Planks });
            }
            survey(&world, first).ok().map(|room| room.cells.len())
        };
        assert_eq!([hall(32), hall(33)], [Some(2048), None]);
    }

    #[test]
    fn its_remembered_that_a_long_tunnel_is_no_room() {
        let world = made::world(1, 0);
        let tunnel = |air: usize| (0..air as i32).map(|i| IVec3::new(i / 6, 40 + i % 3, i / 3 % 2)).collect();
        assert!(looked_at(&world, &tunnel(MAX_ROOM + 1)).is_some());
        assert!(looked_at(&world, &tunnel(MAX_ROOM * 4)).is_none());
    }

    #[test]
    fn where_there_was_no_room_there_is_one_once_its_built() {
        let mut world = made::world(1, 2);
        let middle = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        let shell = cells(-2, 3).filter(|c| c.abs().max_element() == 2);
        // With only one side open, it'd be a room.
        let (sides, walls): (Vec<_>, Vec<_>) = shell.partition(|c| c.x.abs() == 2);
        cells(-8, 9).for_each(|c| world.set(middle + c, Block::Air));
        walls.into_iter().for_each(|c| world.set(middle + c, Block::Planks));
        let mut no_rooms = NoRooms::default();
        for _ in 0..2 {
            no_rooms.pass();
            assert!(no_rooms.survey(&world, middle).is_none());
        }
        assert!(no_rooms.now.contains_key(&middle), "it's not kept");
        sides.into_iter().for_each(|c| world.set(middle + c, Block::Planks));
        no_rooms.pass();
        assert_eq!(no_rooms.survey(&world, middle).map(|room| room.cells.len()), Some(27));
    }
}
