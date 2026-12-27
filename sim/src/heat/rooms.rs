//! Rooms: air with walls around it, which has a temperature of its own, and smoke. Only blocks decide what's a room, so that's
//! remembered until they change: see `Surveys`. Which of them are simulated is up to `Heat::tick`.

use super::ABSOLUTE_ZERO;
use super::blocks::{Blocks, MARGIN, SWEEP};
use super::passing::{AIR_RESISTANCE, SIDES, lets_air_by, material, passes};
use crate::hash::HashMap;
use crate::places::{PlaceSet, Places};
use crate::sun::feels_like;
use crate::world::Lookup;
use crate::{Block, ChunkPos, Weather, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// Any bigger, and it's not a room.
const MAX_ROOM: usize = 512;
/// Nor is it with more of what's around it open than this.
const MAX_OPEN: f32 = 0.25;
/// Air is indoors if there's something this near, in blocks, in at least so many of the six directions.
const WALL_REACH: i32 = 8;
const WALLS: usize = 4;
/// Among how many chunks a place is still remembered.
const MOST_CHUNKS: usize = 64;
/// How many times heat passes until a place is forgotten, unless it's asked for.
const KEPT: u32 = 20;
/// How much smoke a campfire makes, and how much each hole that it gets to lets out, in blocks of air per second.
const FIRE_SMOKE: f32 = 0.5;
const HOLE_CLEARS: f32 = 1.0;
/// Through how many blocks of a roof the sun warms a room.
pub(super) const THICKEST_ROOF: i32 = 4;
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
    pub(super) makes_smoke: f32,
    /// What fires, torches, engines, players and animals in it give off to the air, per second.
    pub(super) heat: f32,
    pub temperature: f32,
    /// How much warmer that is than the air would be with nothing to heat it, in degrees. It doesn't matter why: ice in a cellar
    /// and the sun on a roof count too.
    #[serde(skip)]
    pub(super) extra: f32,
    /// How much smoke is in it, in blocks of air, and the cells where that is, or will be.
    pub(super) smoke: f32,
    pub(super) smoky: PlaceSet<IVec3>,
}

impl Room {
    /// The room around a cell, if there's air in it, also if it isn't simulated. That's only its cells and holes.
    pub fn around(world: &World, start: IVec3) -> Option<Self> {
        world.at(start).filter(|&block| lets_air_by(block)).and_then(|_| survey(world, start).ok())
    }

    /// Something in it makes this much smoke, next to a campfire.
    pub(super) fn add_smoke(&mut self, from: IVec3, makes: f32) {
        if !self.fires.contains(&from) {
            self.fires.push(from);
        }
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
        let is_full = self.smoke > spread.trapped().len() as f32 - 0.5;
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

    /// Fires fill it with smoke, which stays where it can't get out. `before` is where there was some.
    pub(super) fn fill(&mut self, before: impl Iterator<Item = IVec3>, dt: f32) {
        let before: Vec<_> = before.filter(|p| self.cells.contains(p)).collect();
        let (mut trapped, mut been) = (PlaceSet::default(), PlaceSet::default());
        // How low it gets, or the holes that it goes to first.
        let mut lowest = before.iter().map(|p| p.y).min().unwrap_or(i32::MAX);
        for &p in self.fires.iter().chain(&before) {
            // From there it goes the same way.
            if been.contains(&p) {
                continue;
            }
            let spread = self.spread(p);
            lowest = lowest.min(spread.out_at().unwrap_or(i32::MAX));
            trapped.extend(spread.trapped());
            been.extend(spread.cells);
        }
        let ways = self.holes.iter().filter(|&&(p, side)| p.y.min(p.y + side.y) >= lowest).count();
        let most = trapped.len() as f32;
        let smoke = smoke_after(self.smoke, self.makes_smoke, ways, most, dt);
        self.smoke = smoke.min(self.cells.len() as f32);
        self.smoky = trapped;
        if self.smoke > most {
            // It's still clearing.
            self.smoky.extend(before);
        }
        if self.smoke > self.smoky.len() as f32 {
            // More is made than gets out, so it backs up.
            self.smoky = self.cells.clone();
        }
    }

    /// The same smoke in the same cells, and nothing else: what's kept of it while its land isn't there.
    pub(super) fn only_smoke(&self) -> Self {
        let smoky = self.smoke().map(|s| s.0).collect();
        Self { cells: self.cells.clone(), smoke: self.smoke, smoky, ..Self::default() }
    }

    /// Whether all the land that decides what room this is is there.
    pub(super) fn is_there(&self, world: &World) -> bool {
        chunks_around(&self.cells).is_some_and(|mut all| all.all(|pos| world.chunk(pos).is_some()))
    }

    /// How much of its smoke is in another that has some of its cells now. None gets lost to blocks that were placed in it.
    pub(super) fn smoke_for(&self, world: &World, room: &Room) -> f32 {
        let shared = self.cells.intersection(&room.cells).count();
        if shared == 0 {
            return 0.0;
        }
        let is_air = |p: &&IVec3| world.at(**p).is_some_and(|b| material(b).is_none());
        self.smoke * shared as f32 / self.cells.iter().filter(is_air).count().max(shared) as f32
    }

    /// Heat the air, by what gives off heat in it and by what's around it. The blocks around get the opposite of that in their sweep.
    /// `sunlit` is the heat that blocks get from the sun, and `next_door` how warm it is `beyond_doors` of rooms.
    pub(super) fn sweep(
        &mut self,
        world: &World,
        blocks: &Blocks,
        sunlit: &Places<IVec3, f32>,
        next_door: &Places<IVec3, f32>,
        weather: &Weather,
    ) {
        let mass = AIR_MASS * self.cells.len() as f32;
        // Solved for the temperature afterwards, because air changes too fast to go by the one before.
        let (mut heat, mut loss) = (mass * self.temperature + self.heat * SWEEP, mass);
        for &p in &self.cells {
            for side in SIDES {
                let next = p + side;
                let Some(block) = world.at(next) else { continue };
                let Some(material) = material(block) else { continue };
                let simulated = blocks.at(next);
                // A roof gets warm in the sun also if it isn't simulated.
                let sun = if simulated.is_none() && side == IVec3::Y { sun_through(world, sunlit, next) } else { None };
                let sun = sun.map_or(0.0, |(_, warmer)| warmer);
                let temperature = simulated.unwrap_or_else(|| world.unheated(weather, next) + sun);
                let temperature = if block.is_any_ice() { temperature.min(0.0) } else { temperature };
                let passes = passes(material.resistance(), AIR_RESISTANCE);
                heat += passes * SWEEP * temperature;
                loss += passes * SWEEP;
            }
        }
        let draft = HOLE * self.holes.len() as f32;
        for &(p, side) in &self.holes {
            let outside = p + side;
            let draft = draft * (1.0 + WIND_DRAFT * weather.blowing(outside.as_vec3()));
            let next_door = next_door.get(&(outside + side)).filter(|_| is_open_door(world.at(outside)));
            heat += draft * SWEEP * next_door.copied().unwrap_or_else(|| world.unheated(weather, outside));
            loss += draft * SWEEP;
        }
        self.temperature = (heat / loss).max(ABSOLUTE_ZERO);
        let usual = self.cells.iter().map(|&p| world.unheated(weather, p)).sum::<f32>() / self.cells.len() as f32;
        self.extra = self.temperature - usual;
    }
}

/// How warm it is in rooms right beyond the open doors of others.
pub(super) fn beyond_doors(world: &World, rooms: &[Room]) -> Places<IVec3, f32> {
    let holes = rooms.iter().flat_map(|r| &r.holes).filter(|&&(p, side)| is_open_door(world.at(p + side)));
    let beyond = holes.map(|&(p, side)| p + side * 2);
    let warmth = |p: &IVec3| rooms.iter().find(|r| r.cells.contains(p)).map(|r| r.temperature);
    beyond.filter_map(|p| Some((p, warmth(&p)?))).collect()
}

/// The block that the sun shines on over a roof, from the lowest block of that, and about how much warmer that makes the
/// lowest. How warm the ground is has the sun in it already.
pub(super) fn sun_through(world: &World, sunlit: &Places<IVec3, f32>, roof: IVec3) -> Option<(IVec3, f32)> {
    for i in 0..THICKEST_ROOF {
        let p = roof + IVec3::Y * i;
        if world.at(p).is_none_or(lets_air_by) || world.ground_at(p).is_some() {
            return None;
        }
        if let Some(&heat) = sunlit.get(&p) {
            return Some((p, feels_like(heat) / (i + 1) as f32));
        }
    }
    None
}

/// How much smoke there is after a while, if something makes so much, next to a campfire, and it gets to so many holes. They
/// don't let out the last `most` of it.
fn smoke_after(smoke: f32, makes: f32, holes: usize, most: f32, dt: f32) -> f32 {
    let smoke = smoke + makes * FIRE_SMOKE * dt;
    smoke.min(most.max(smoke - HOLE_CLEARS * holes as f32 * dt))
}

/// Whether air is indoors: it mostly has walls, a floor or a roof around it, so it doesn't matter if one has a
/// hole in it.
pub(crate) fn is_indoors(world: &World, p: IVec3) -> bool {
    has_walls(&Lookup::new(world), p)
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

/// Whether air gets past a block over or under it.
fn is_half(block: Block) -> bool {
    block.is_slab() || block.is_shut_trapdoor()
}

/// Whether rooms are the same with one block as with another there.
pub(crate) fn is_same_wall(a: Block, b: Block) -> bool {
    lets_air_by(a) == lets_air_by(b) && is_half(a) == is_half(b) && a.is_open_door() == b.is_open_door()
}

/// An open door is where a room ends, and a hole in it: what's beyond may be a porch, or another room.
fn is_open_door(block: Option<Block>) -> bool {
    block.is_some_and(Block::is_open_door)
}

/// The room around a block of air, or else cells there that aren't in one. That's only its cells and holes.
fn survey(world: &World, start: IVec3) -> Result<Room, PlaceSet<IVec3>> {
    survey_until(world, start, |_| false)
}

/// The same, but it's also done once it gets to a cell of which it's known that it isn't in a room: then none are that it
/// came through.
fn survey_until(world: &World, start: IVec3, mut is_known: impl FnMut(IVec3) -> bool) -> Result<Room, PlaceSet<IVec3>> {
    let blocks = &Lookup::new(world);
    if is_open_door(blocks.at(start)) || !has_walls(blocks, start) {
        return Err(PlaceSet::from_iter([start]));
    }
    let mut room = Room { cells: PlaceSet::from_iter([start]), ..Default::default() };
    let mut queue = VecDeque::from([start]);
    let mut outdoors = PlaceSet::default();
    let (mut walls, mut open) = (0, 0);
    while let Some(p) = queue.pop_front() {
        if blocks.at(p).is_none() {
            return Err(room.cells);
        }
        for side in SIDES {
            let next = p + side;
            let Some(block) = blocks.at(next) else { return Err(room.cells) };
            // There's a gap above or below a slab or a trapdoor in a wall. All this asks of blocks is in `is_same_wall`.
            let beyond = next + side;
            let gap = is_half(block)
                && side.y == 0
                && blocks.at(beyond).is_some_and(lets_air_by)
                && (outdoors.contains(&beyond) || !has_walls(blocks, beyond));
            let is_door = is_open_door(Some(block));
            if material(block).is_some() && !gap {
                walls += 1;
            } else if room.cells.contains(&next) {
            } else if gap || is_door || outdoors.contains(&next) || !has_walls(blocks, next) {
                outdoors.insert(if gap { beyond } else { next });
                open += 1;
                if room.holes.last().is_none_or(|&(last, _)| last != p) {
                    room.holes.push((p, side));
                }
            } else {
                room.cells.insert(next);
                if room.cells.len() > MAX_ROOM || is_known(next) {
                    return Err(room.cells);
                }
                queue.push_back(next);
            }
        }
    }
    if open as f32 <= MAX_OPEN * (open + walls) as f32 { Ok(room) } else { Err(room.cells) }
}

/// The chunks that decided what `survey` found, if they were these cells, and their `Chunk::walls`. None if they're many.
fn looked_at(world: &World, cells: &PlaceSet<IVec3>) -> Option<Stamps> {
    let all: Vec<_> = chunks_around(cells)?.collect();
    (all.len() <= MOST_CHUNKS).then(|| all.into_iter().map(|pos| (pos, world.chunk(pos).map(|c| c.walls()))).collect())
}

/// The chunks that `survey` looks at to find these cells.
fn chunks_around(cells: &PlaceSet<IVec3>) -> Option<impl Iterator<Item = ChunkPos>> {
    // It looks at what's beside them, or past a slab there, and at the walls around that.
    let reach = IVec3::splat(2 + WALL_REACH);
    let first = cells.iter().copied().reduce(IVec3::min)? - reach;
    let last = cells.iter().copied().reduce(IVec3::max)? + reach;
    let (first, last) = (ChunkPos::of_block(first.x, first.z), ChunkPos::of_block(last.x, last.z));
    Some((first.x..=last.x).flat_map(move |x| (first.z..=last.z).map(move |z| ChunkPos::new(x, z))))
}

type Stamps = Vec<(ChunkPos, Option<u64>)>;

/// What's a room and what isn't, so that it isn't asked again until something around there changes. Animals stay around the
/// same places for long, and wherever one goes in the same air, that's the same room, or isn't one either.
#[derive(Default, Clone)]
pub(super) struct Surveys {
    /// By number.
    all: HashMap<u32, Surveyed>,
    /// Which of them each cell is in. If it's in two, that's one of those.
    of: Places<IVec3, u32>,
    last: u32,
}

/// The cells of a room, or those that `survey` came through before it knew that they aren't one.
#[derive(Clone)]
struct Surveyed {
    cells: PlaceSet<IVec3>,
    /// If it's a room.
    holes: Option<Vec<(IVec3, IVec3)>>,
    /// Without any, it's only known until the next `pass`.
    stamps: Option<Stamps>,
    /// How many times `pass` was called since it was last asked for, if it was still the same then.
    unasked: u32,
}

impl Surveys {
    /// The room around a block of air. What's in it and its temperature aren't known yet.
    pub(super) fn room(&mut self, world: &World, start: IVec3) -> Option<Room> {
        let i = self.known(world, start).unwrap_or_else(|| self.survey(world, start));
        let Surveyed { cells, holes, .. } = &self.all[&i];
        Some(Room { cells: cells.clone(), holes: holes.clone()?, ..Room::default() })
    }

    /// Look at the blocks around there, and remember what it is.
    fn survey(&mut self, world: &World, start: IVec3) -> u32 {
        let mut beside = None;
        let is_no_room = |p| {
            beside = self.known(world, p).filter(|i| self.all[i].holes.is_none());
            beside.is_some()
        };
        let (cells, holes) = match survey_until(world, start, is_no_room) {
            Ok(room) => (room.cells, Some(room.holes)),
            Err(cells) => (cells, None),
        };
        let mut stamps = looked_at(world, &cells);
        if let Some(i) = beside {
            // It's only as sure as what that's beside.
            stamps = stamps.zip(self.all[&i].stamps.as_ref()).map(|(mut stamps, more)| {
                let more: Vec<_> = more.iter().filter(|s| !stamps.contains(s)).copied().collect();
                stamps.extend(more);
                stamps
            });
        }
        let stamps = stamps.filter(|s| s.len() <= MOST_CHUNKS);
        self.last = self.last.wrapping_add(1);
        cells.iter().for_each(|p| _ = self.of.insert(*p, self.last));
        self.all.insert(self.last, Surveyed { cells, holes, stamps, unasked: 0 });
        self.last
    }

    /// The one that a cell is in, if it's still the same.
    fn known(&mut self, world: &World, p: IVec3) -> Option<u32> {
        let i = *self.of.get(&p)?;
        let known = self.all.get_mut(&i).expect("cells are forgotten with it");
        // Nothing changes until it's `pass`ed.
        if known.unasked > 0 && !known.is_same(world) {
            self.forget(i);
            return None;
        }
        known.unasked = 0;
        Some(i)
    }

    fn forget(&mut self, i: u32) {
        let Some(old) = self.all.remove(&i) else { return };
        for p in old.cells.iter().filter(|p| self.of.get(p) == Some(&i)).collect::<Vec<_>>() {
            self.of.remove(p);
        }
    }

    /// Some time went by. Forget those that weren't asked for in a while.
    pub(super) fn pass(&mut self) {
        self.all.values_mut().for_each(|known| known.unasked += 1);
        let old: Vec<_> = self.all.iter().filter(|(_, known)| known.unasked > KEPT).map(|(i, _)| *i).collect();
        old.into_iter().for_each(|i| self.forget(i));
    }
}

impl Surveyed {
    /// Whether nothing changed around it since.
    fn is_same(&self, world: &World) -> bool {
        let is_same = |(pos, stamp): &(ChunkPos, Option<u64>)| world.chunk(*pos).map(|c| c.walls()) == *stamp;
        self.stamps.as_ref().is_some_and(|stamps| stamps.iter().all(is_same))
    }
}

/// The rooms that are simulated, and which of them each cell is in.
#[derive(Default)]
pub(super) struct Found {
    pub(super) rooms: Vec<Room>,
    pub(super) of: Places<IVec3, usize>,
}

impl Found {
    pub(super) fn at(&self, p: IVec3) -> Option<usize> {
        self.of.get(&p).copied()
    }

    /// The room that a cell is in, which is simulated from now on.
    pub(super) fn add(&mut self, surveys: &mut Surveys, world: &World, p: IVec3) -> Option<&mut Room> {
        let i = match self.at(p) {
            Some(i) => i,
            None => {
                let room = surveys.room(world, p)?;
                self.of.extend(room.cells.iter().map(|&p| (p, self.rooms.len())));
                self.rooms.push(room);
                self.rooms.len() - 1
            }
        };
        Some(&mut self.rooms[i])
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

    /// How high up it gets out, if it does.
    fn out_at(&self) -> Option<i32> {
        self.out.map(|out| out.y.min(self.from[&out].y))
    }

    /// The cells it fills up: those above where it gets out, or all.
    fn trapped(&self) -> Vec<IVec3> {
        let (Some(out), Some(height)) = (self.out, self.out_at()) else { return self.cells.clone() };
        self.cells.iter().copied().filter(|&p| p.y > height && p != out).collect()
    }
}

/// Air behind the walls and open doors of rooms: the gap in a double wall, the room next door, or just outdoors.
pub(super) fn behind_walls(world: &World, rooms: &[Room]) -> PlaceSet<IVec3> {
    let is_air = |p| world.at(p).is_some_and(lets_air_by);
    let mut found = PlaceSet::default();
    for room in rooms {
        for &p in &room.cells {
            for side in SIDES.into_iter().filter(|&side| !is_air(p + side) || is_open_door(world.at(p + side))) {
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

    /// A closed room in mid-air, 3 blocks in each direction, and its middle.
    fn closed() -> (World, IVec3) {
        let mut world = made::world(1, 2);
        let middle = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        cells(-8, 9).for_each(|c| world.set(middle + c, Block::Air));
        let shell = cells(-2, 3).filter(|c| c.abs().max_element() == 2);
        shell.for_each(|c| world.set(middle + c, Block::Planks));
        (world, middle)
    }

    #[test]
    fn a_room_ends_at_an_open_door_even_if_theres_a_porch() {
        let (mut world, middle) = closed();
        let door = middle + IVec3::X * 2;
        // It has a floor, a roof, and a wall at one side.
        for (x, z) in (1..4).flat_map(|x| (-2..3).map(move |z| (x, z))) {
            [-2, 2].map(|y| world.set(door + IVec3::new(x, y, z), Block::Planks));
        }
        (-1..2).for_each(|y| (1..4).for_each(|x| world.set(door + IVec3::new(x, y, 2), Block::Planks)));
        assert!(is_indoors(&world, door + IVec3::X), "it would be in the room");
        let mut room = |bottom: Block, top: Block| {
            world.set(door - IVec3::Y, bottom);
            world.set(door, top);
            let room = Room::around(&world, middle).expect("it's a room");
            (room.cells.len(), room.holes.len())
        };
        assert_eq!(room(Block::Door, Block::DoorTop), (27, 0));
        assert_eq!(room(Block::OpenDoor, Block::OpenDoorTop), (27, 2));
    }

    #[test]
    fn a_room_is_around_air_but_not_around_a_block_in_its_wall() {
        let (world, middle) = closed();
        assert_eq!(Room::around(&world, middle).map(|room| room.cells.len()), Some(27));
        assert_eq!(Room::around(&world, middle + IVec3::X * 2), None);
    }

    /// What's left after a minute in that room, with a hole there, of so much smoke, and how low that gets.
    fn left(smoke: f32, makes: f32, holes: &[IVec3]) -> (f32, Option<i32>) {
        let (mut world, middle) = closed();
        holes.iter().for_each(|&hole| world.set(middle + hole, Block::Air));
        let mut room = survey(&world, middle).unwrap_or_else(|_| panic!("it's a room"));
        if makes > 0.0 {
            room.add_smoke(middle - IVec3::Y, makes);
        }
        room.smoke = smoke;
        room.smoky = if smoke > 0.0 { room.cells.clone() } else { PlaceSet::default() };
        for _ in 0..240 {
            let before: Vec<_> = room.smoke().map(|s| s.0).collect();
            room.fill(before.into_iter(), 0.25);
        }
        (room.smoke, room.smoke().map(|(p, _)| p.y - middle.y).min())
    }

    #[test]
    fn smoke_stays_until_it_has_a_way_out() {
        let (roof, floor) = (IVec3::Y * 2, IVec3::new(2, -1, 0));
        assert_eq!(left(27.0, 0.0, &[]), (27.0, Some(-1)));
        assert_eq!(left(5.0, 0.0, &[]), (5.0, Some(1)), "under the ceiling");
        assert_eq!(left(27.0, 0.0, &[roof]), (0.0, None));
        assert_eq!(left(27.0, 0.0, &[floor]), (18.0, Some(0)), "only what's as low as the hole gets out");
    }

    #[test]
    fn what_burns_more_needs_more_holes() {
        let roof = [IVec3::Y * 2, IVec3::new(1, 2, 0)];
        assert_eq!(left(0.0, 1.0, &roof[..1]), (0.0, None));
        assert!(left(0.0, 4.0, &roof[..1]).0 > 20.0, "it backs up");
        assert_eq!(left(0.0, 4.0, &roof), (0.0, None));
        let made = |makes| smoke_after(0.0, makes, 0, 100.0, 1.0);
        assert_eq!(made(4.0), 4.0 * made(1.0));
    }

    #[test]
    fn blocks_placed_in_smoke_take_none_of_it() {
        let (mut world, middle) = closed();
        let mut old = survey(&world, middle).unwrap_or_else(|_| panic!("it's a room"));
        old.smoke = 13.0;
        world.set(middle + 1, Block::Planks);
        let room = survey(&world, middle).unwrap_or_else(|_| panic!("it's still a room"));
        assert_eq!((room.cells.len(), old.smoke_for(&world, &room)), (26, 13.0));
    }

    #[test]
    fn plants_are_no_walls() {
        assert!(is_same_wall(Block::Shrub, Block::Air) && is_same_wall(Block::Moss, Block::Needles));
        assert!(!is_same_wall(Block::Planks, Block::Air) && !is_same_wall(Block::Door, Block::OpenDoor));
        assert!(!is_same_wall(Block::Planks, Block::Slab));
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
        let mut surveys = Surveys::default();
        for _ in 0..2 {
            surveys.pass();
            assert!(surveys.room(&world, middle).is_none());
        }
        assert!(surveys.of.contains_key(&middle), "it's not kept");
        assert!(surveys.of.contains_key(&(middle + IVec3::X)), "nor is what's beside it");
        sides.into_iter().for_each(|c| world.set(middle + c, Block::Planks));
        surveys.pass();
        assert_eq!(surveys.room(&world, middle).map(|room| room.cells.len()), Some(27));
    }

    #[test]
    fn what_opens_into_no_room_is_none_until_its_closed() {
        let mut world = made::world(1, 2);
        world.prepare(0, 0);
        // A passage that's too long for a room.
        let start = IVec3::new(-26, made::GROUND + 40, 4);
        let long = MAX_ROOM as i32 / 9 + 10;
        for (_, y, z) in cells(-2, 3).map(|c| (c.x, c.y, c.z)).filter(|c| c.0 == 0) {
            let is_wall = y.abs() == 2 || z.abs() == 2;
            (-1..=long)
                .for_each(|x| world.set(start + IVec3::new(x, y, z), if is_wall { Block::Planks } else { Block::Air }));
        }
        let end = |world: &mut World, x: i32| {
            let sides = cells(-1, 2).filter(|c| c.x == 0);
            sides.for_each(|c| world.set(start + c + IVec3::X * x, Block::Planks));
        };
        end(&mut world, -1);
        let mut surveys = Surveys::default();
        surveys.pass();
        assert!(surveys.room(&world, start + IVec3::X * (long - 1)).is_none());
        assert!(!surveys.of.contains_key(&start), "that's too far");
        assert!(surveys.room(&world, start).is_none());
        let beside = surveys.of[&start];
        assert!(surveys.all[&beside].cells.len() < MAX_ROOM / 2, "it stopped where it's known");
        // That wall is far from where it was asked first.
        end(&mut world, 12);
        surveys.pass();
        assert_eq!(surveys.room(&world, start).map(|room| room.cells.len()), Some(12 * 9));
    }

    #[test]
    fn a_room_is_remembered_until_its_walls_change() {
        let (mut world, middle) = closed();
        let mut surveys = Surveys::default();
        let mut ask = |world: &World| {
            surveys.pass();
            let room = surveys.room(world, middle).expect("it's a room");
            (surveys.last, room.holes.len())
        };
        assert_eq!([ask(&world), ask(&world)], [(1, 0); 2]);
        world.set(middle - IVec3::Y, Block::LitCampfire);
        assert_eq!(ask(&world), (1, 0), "it's the same room, with a fire");
        world.set(middle - IVec3::Y, Block::Air);
        assert_eq!(ask(&world), (1, 0));
        world.set(middle + IVec3::Y * 2, Block::Air);
        assert_eq!(ask(&world), (2, 1));
    }
}
