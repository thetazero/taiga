//! Rooms: air with walls around it, which has a temperature of its own, and smoke. Only blocks decide what's a room, so that's
//! remembered until they change: see `Surveys`. Which of them are simulated is up to `Heat::tick`.

use super::ABSOLUTE_ZERO;
use super::blocks::{Blocks, MARGIN, SWEEP};
use crate::hash::HashMap;
use crate::places::{PlaceSet, Places};
use crate::sun::feels_like;
use crate::{Block, ChunkPos, Weather, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use taiga_chunks::lookup::Lookup;
use taiga_matter::SIDES;
use taiga_matter::passing::{AIR_RESISTANCE, is_half, lets_air_by, material, passes};

/// Any bigger, and it's not a room.
pub(super) const MAX_ROOM: usize = 512;
/// How many blocks of air an opening may have for a room to end there, like a doorway or a window. A bigger one to the
/// outdoors means that it isn't a room.
const SMALL_OPENING: usize = 4;
/// Nor is it if small openings add up to more of what's around it than this.
const MAX_OPEN: f32 = 0.17;
/// Where it's wider than this, in blocks across, a small opening always ends a room.
const WIDEST_DIVIDED: usize = 64;
/// Fewer blocks of air than this are a nook, like a doorway: it's in the room that it opens into, if there's one.
const SMALLEST_SPACE: usize = 8;
/// With more than this, it's a porch: an open door to it is as good as one to the outdoors.
const MAX_OPEN_BEYOND_DOOR: f32 = 0.1;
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
pub(super) const AIR_MASS: f32 = 5.0;
/// The heat that a hole lets through per degree of difference. An open door is two.
const HOLE: f32 = 4.0;
/// How many more rooms are simulated because open doors lead to them from one that is.
const MOST_BEYOND: usize = 8;
/// How much more that is in wind of 1.
const WIND_DRAFT: f32 = 1.0;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub cells: PlaceSet<IVec3>,
    /// Where it's open to the outdoors: cells of it, and a side of each that is.
    pub holes: Vec<(IVec3, IVec3)>,
    /// Where it's open to other rooms, through open doors and small openings: cells of it, and those of the others that they
    /// touch.
    pub doors: Vec<(IVec3, IVec3)>,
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
    /// Open doors join it to so much that no smoke gathers in it, as if it were no room.
    pub(super) too_big: bool,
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

    /// These as one, as far as smoke goes: open doors between them don't hold that up. `None` if that's too big for smoke
    /// to gather in.
    pub(super) fn joined(rooms: &[Self], which: &[usize]) -> Option<Self> {
        let rooms = || which.iter().map(|&i| &rooms[i]);
        if rooms().any(|room| room.too_big) {
            return None;
        }
        // They may have been found from both sides of the seam.
        let first = *rooms().next()?.cells.iter().next()?;
        let by = |p: &IVec3| crate::torus::near(*p, first);
        let mut all = Self::default();
        for room in rooms() {
            all.cells.extend(room.cells.iter().map(by));
            all.holes.extend(room.holes.iter().map(|(p, side)| (by(p), *side)));
            all.fires.extend(room.fires.iter().map(by));
            all.makes_smoke += room.makes_smoke;
            all.smoke += room.smoke;
            all.smoky.extend(room.smoky.iter().map(by));
        }
        // What's beyond the others isn't simulated.
        let others = rooms().flat_map(|room| &room.doors).filter(|(_, beyond)| !all.cells.contains(beyond));
        all.holes.extend(others.map(|(p, beyond)| (by(p), *beyond - *p)));
        Some(all)
    }

    /// The same, of all that open doors join to the one around a cell.
    pub(super) fn joined_at(rooms: &[Self], p: IVec3) -> Option<Self> {
        let at = |p: IVec3| rooms.iter().position(|r| r.cells.contains(&p));
        let i = at(p)?;
        Self::joined(rooms, &all_joined(rooms, at).into_iter().find(|all| all.contains(&i))?)
    }

    /// Take the part of that smoke that's in this one.
    pub(super) fn take_from(&mut self, joined: &Self, thickness: &BTreeMap<i32, f32>) {
        self.smoky = joined.smoky.intersection(&self.cells).copied().collect();
        self.smoke = self.smoky.iter().map(|p| thickness[&p.y]).sum();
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
    /// `sunlit` is the heat that blocks get from the sun.
    /// `next_door` is how warm the air is that `doors` lead to.
    pub(super) fn sweep(
        &mut self,
        world: &World,
        blocks: &Blocks,
        sunlit: &Places<IVec3, f32>,
        next_door: &NextDoor,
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
        for &(p, side) in &self.holes {
            let outside = p + side;
            let draft = HOLE * (1.0 + WIND_DRAFT * weather.blowing(outside.as_vec3()));
            heat += draft * SWEEP * world.unheated(weather, outside);
            loss += draft * SWEEP;
        }
        // It's a hole like any other, but with that room's air beyond.
        for (p, beyond) in &self.doors {
            // It may not be simulated.
            let there = next_door.get(beyond).and_then(|all| all.iter().find(|(side, _)| *side == *p - *beyond));
            let temperature = there.map(|t| t.1).unwrap_or_else(|| world.unheated(weather, *beyond));
            heat += HOLE * SWEEP * temperature;
            loss += HOLE * SWEEP;
        }
        self.temperature = (heat / loss).max(ABSOLUTE_ZERO);
        let usual = self.cells.iter().map(|&p| world.unheated(weather, p)).sum::<f32>() / self.cells.len() as f32;
        self.extra = self.temperature - usual;
    }
}

/// All rooms, by which of them open doors join. Each is in one of these. `at` is which of them a cell is in.
pub(super) fn all_joined(rooms: &[Room], at: impl Fn(IVec3) -> Option<usize>) -> Vec<Vec<usize>> {
    // Where three meet at a door, only one of them has it, so not each has a way to all that have one to it.
    let mut beside = vec![Vec::new(); rooms.len()];
    for (i, room) in rooms.iter().enumerate() {
        for j in room.doors.iter().filter_map(|&(_, beyond)| at(beyond)) {
            beside[i].push(j);
            beside[j].push(i);
        }
    }
    let mut is_done = vec![false; rooms.len()];
    let mut all = Vec::new();
    for first in 0..rooms.len() {
        if std::mem::replace(&mut is_done[first], true) {
            continue;
        }
        let mut joined = vec![first];
        let mut next = 0;
        while let Some(&i) = joined.get(next) {
            joined.extend(beside[i].iter().filter(|&&j| !std::mem::replace(&mut is_done[j], true)));
            next += 1;
        }
        all.push(joined);
    }
    all
}

/// How warm the air is that the `doors` of rooms lead to, by the cell on that side, and which side of it the door is to. Where
/// three meet at a door, two of them have the same cell there.
type NextDoor = Places<IVec3, Vec<(IVec3, f32)>>;

pub(super) fn beyond_doors(rooms: &[Room]) -> NextDoor {
    let mut all = NextDoor::default();
    for (room, &(p, beyond)) in rooms.iter().flat_map(|room| room.doors.iter().map(move |door| (room, door))) {
        all.entry(p).or_default().push((beyond - p, room.temperature));
    }
    all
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
    has_walls(&Lookup::new(&world.chunks), p)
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

/// The room around a block of air, or else cells there that aren't in one. That's only its cells and holes.
fn survey(world: &World, start: IVec3) -> Result<Room, PlaceSet<IVec3>> {
    survey_until(world, start, &mut |_| false).0
}

/// The same, but it's also done once it gets to a cell of which it's known that it isn't in a room: then none are that it
/// came through. And what it looked at beyond open doors that isn't in the room.
fn survey_until(
    world: &World,
    start: IVec3,
    is_known: &mut dyn FnMut(IVec3) -> bool,
) -> (Result<Room, PlaceSet<IVec3>>, PlaceSet<IVec3>) {
    let blocks = &Lookup::new(&world.chunks);
    let mut beyond = PlaceSet::default();
    if is_open_door(blocks.at(start)) {
        // If there's a room on both sides, it's in one of them.
        for side in SIDES.into_iter().filter(|side| side.y == 0) {
            // There may be more doors right behind it.
            let past = (1..=MAX_DOORS).map(|i| start + side * i).find(|&p| !is_open_door(blocks.at(p)));
            let Some(beside) = past else { continue };
            if blocks.at(beside).is_some_and(lets_air_by) {
                let (found, more) = survey_until(world, beside, &mut |_| false);
                beyond.extend(more);
                match found {
                    Ok(room) if room.cells.contains(&start) => return (Ok(room), beyond),
                    Ok(Room { cells, .. }) | Err(cells) => beyond.extend(cells),
                }
            }
        }
        return (Err(PlaceSet::from_iter([start])), beyond);
    }
    let mut looked_at = PlaceSet::default();
    let part = match part_around(blocks, start, is_known, &mut looked_at) {
        Ok(part) => part,
        Err(cells) => return (Err(cells), looked_at),
    };
    let is_porch = |part: &Part| part.open > MAX_OPEN_BEYOND_DOOR;
    let is_closed = !is_porch(&part);
    let mut room = Room { cells: part.cells, holes: part.holes, doors: part.ways, ..Default::default() };
    let mut others = PlaceSet::default();
    for (p, side) in part.doors {
        let door = p + side;
        let Some(other) = (1..=MAX_DOORS).map(|i| door + side * i).find(|&p| !is_open_door(blocks.at(p))) else {
            continue;
        };
        if blocks.at(other).is_some_and(|b| !lets_air_by(b)) {
            continue;
        }
        let between = (0..MAX_DOORS).map(|i| door + side * i).take_while(|&p| p != other);
        if room.cells.contains(&other) {
            // It stands in the middle of it.
            room.cells.extend(between);
            continue;
        }
        if !others.contains(&other) && !beyond.contains(&other) {
            match part_around(blocks, other, &mut |_| false, &mut looked_at) {
                Ok(found) if is_closed && !is_porch(&found) => others.extend(found.cells),
                Ok(Part { cells, .. }) | Err(cells) => beyond.extend(cells),
            }
        }
        if !others.contains(&other) {
            room.holes.push((p, side));
        } else if side.max_element() > 0 {
            // The door has to be in one of the two.
            room.cells.extend(between);
            room.doors.push((other - side, other));
        } else {
            room.doors.push((p, door));
        }
    }
    beyond.extend(others);
    beyond.extend(looked_at);
    (Ok(room), beyond)
}

/// How many open doors right behind each other are looked through.
const MAX_DOORS: i32 = 4;

/// An open door. That ends a room, but lets air by.
fn is_open_door(block: Option<Block>) -> bool {
    block.is_some_and(Block::is_open_door)
}

/// A room, without what's beyond its open doors.
struct Part {
    cells: PlaceSet<IVec3>,
    holes: Vec<(IVec3, IVec3)>,
    /// Small openings to other rooms, like the `doors` of a room.
    ways: Vec<(IVec3, IVec3)>,
    /// Cells beside open doors, and the side that each is on.
    doors: Vec<(IVec3, IVec3)>,
    /// How much of what's around it is open, 0 to 1.
    open: f32,
}

/// Air up to small openings and open doors, or nooks that are only joined to each other.
#[derive(Default)]
struct Space {
    cells: PlaceSet<IVec3>,
    /// Where it's open to others: cells of it, and those of the others that they touch.
    beyond: Vec<(IVec3, IVec3)>,
    /// It's too big for a room, or has a big opening to the outdoors. Then these are only some of its cells.
    is_outdoors: bool,
}

impl Space {
    fn is_nook(&self) -> bool {
        !self.is_outdoors && self.cells.len() < SMALLEST_SPACE
    }
}

/// Whether air goes on in a block, up to open doors.
fn is_free(blocks: &Lookup, p: IVec3) -> bool {
    blocks.at(p).is_some_and(|block| material(block).is_none() && !block.is_open_door())
}

/// Whether air is outdoors for sure: it has no roof, nor walls around it. Where one can see out several ways in a room, like
/// between a door and a window and under a hole in the roof, there are walls around the air beside that.
fn is_in_the_open(blocks: &Lookup, p: IVec3) -> bool {
    let has_roof = (1..=WALL_REACH).any(|y| blocks.at(p + IVec3::Y * y).is_some_and(|block| material(block).is_some()));
    !has_roof
        && !has_walls(blocks, p)
        && !SIDES.iter().any(|side| is_free(blocks, p + side) && has_walls(blocks, p + side))
}

/// How many cells next to each other in the plane across `side` are like this one, up to one more than a small opening has.
fn count_across(p: IVec3, side: IVec3, is_like: impl Fn(IVec3) -> bool) -> usize {
    let mut found = vec![p];
    let mut next = 0;
    while let Some(&at) = found.get(next) {
        for way in SIDES.into_iter().filter(|way| way.dot(side) == 0) {
            if !found.contains(&(at + way)) && is_like(at + way) {
                found.push(at + way);
                if found.len() > SMALL_OPENING {
                    return found.len();
                }
            }
        }
        next += 1;
    }
    found.len()
}

/// Whether there are only pillars between a cell of air and the next, and no wall: several gaps, which take up half of the way
/// across or more.
fn is_among_pillars(blocks: &Lookup, p: IVec3, side: IVec3) -> bool {
    let mut across = vec![p];
    let mut next = 0;
    while let Some(&at) = across.get(next) {
        for way in SIDES.into_iter().filter(|way| way.dot(side) == 0) {
            if !across.contains(&(at + way)) && is_free(blocks, at + way) {
                across.push(at + way);
            }
        }
        if across.len() > WIDEST_DIVIDED {
            return false;
        }
        next += 1;
    }
    let gaps = across.iter().filter(|&&q| is_free(blocks, q + side)).count();
    let gap = count_across(p + side, side, |q| is_free(blocks, q));
    gaps > gap && gaps * 2 >= across.len()
}

/// Whether there's a small opening between two cells of air, whichever of them is asked about.
fn is_small_opening(blocks: &Lookup, p: IVec3, side: IVec3) -> bool {
    let next = p + side;
    let width = |p| count_across(p, side, |q| is_free(blocks, q));
    let (here, there) = (width(p), width(next));
    if here != there {
        let (wider, side) = if here > there { (p, side) } else { (next, -side) };
        return !is_among_pillars(blocks, wider, side);
    }
    // A hole in a sloped roof is as wide as the outdoors, but what's outside has no walls.
    let is_walled = has_walls(blocks, p);
    if is_walled == has_walls(blocks, next) {
        return false;
    }
    let (inside, out) = if is_walled { (p, side) } else { (next, -side) };
    let is_open = |q| is_free(blocks, q) && is_free(blocks, q + out) && has_walls(blocks, q);
    let opening = count_across(inside, side, is_open);
    opening <= SMALL_OPENING && opening < width(inside)
}

/// The spaces around somewhere, each found once.
struct Spaces<'a, 'w> {
    blocks: &'a Lookup<'w>,
    found: Vec<Space>,
}

impl Spaces<'_, '_> {
    /// All air that no small opening divides, up to so many blocks of it. With more, it's outdoors.
    fn undivided(&self, start: IVec3, most: usize, is_known: &mut dyn FnMut(IVec3) -> bool) -> Space {
        let mut space = Space { cells: PlaceSet::from_iter([start]), ..Space::default() };
        space.is_outdoors = is_in_the_open(self.blocks, start);
        let mut queue = VecDeque::from([start]);
        while let Some(p) = queue.pop_front().filter(|_| !space.is_outdoors) {
            for next in SIDES.map(|side| p + side) {
                if space.is_outdoors {
                    // Whoever asks goes by the last cell that `is_known` was asked about.
                    break;
                }
                if self.blocks.at(next).is_none() {
                    space.is_outdoors = true;
                } else if !is_free(self.blocks, next) || space.cells.contains(&next) {
                } else if is_small_opening(self.blocks, p, next - p) {
                    space.beyond.push((p, next));
                } else {
                    space.cells.insert(next);
                    space.is_outdoors |=
                        space.cells.len() > most || is_known(next) || is_in_the_open(self.blocks, next);
                    queue.push_back(next);
                }
            }
        }
        space
    }

    /// The space that a cell is in.
    fn find(&mut self, start: IVec3, is_known: &mut dyn FnMut(IVec3) -> bool) -> usize {
        if let Some(i) = self.found.iter().position(|space| space.cells.contains(&start)) {
            return i;
        }
        let mut space = self.undivided(start, MAX_ROOM, is_known);
        if space.is_nook() {
            // Nooks beside each other are one space, as around a pillar in a small room.
            let mut left = std::mem::take(&mut space.beyond);
            while let Some((p, next)) = left.pop() {
                if space.cells.contains(&next) {
                    continue;
                }
                let other = self.undivided(next, SMALLEST_SPACE - 1, &mut |_| false);
                if !other.is_outdoors {
                    space.cells.extend(other.cells);
                    left.extend(other.beyond);
                    space.is_outdoors |= space.cells.len() > MAX_ROOM;
                    if space.is_outdoors {
                        break;
                    }
                } else {
                    space.beyond.push((p, next));
                }
            }
        }
        self.found.push(space);
        self.found.len() - 1
    }

    fn at(&mut self, p: IVec3) -> usize {
        self.find(p, &mut |_| false)
    }

    /// How much of what's around a space is open to the outdoors, 0 to 1, also through nooks.
    fn open(&mut self, i: usize) -> f32 {
        let beyond = self.found[i].beyond.clone();
        let is_open = |(_, next): &&(IVec3, IVec3)| {
            let other = self.at(*next);
            let through = if self.found[other].is_nook() { self.found[other].beyond.clone() } else { Vec::new() };
            self.found[other].is_outdoors
                || through.into_iter().any(|(_, next)| {
                    let last = self.at(next);
                    self.found[last].is_outdoors
                })
        };
        let open = beyond.iter().filter(is_open).count();
        let cells = &self.found[i].cells;
        let sides = cells.iter().flat_map(|&p| SIDES.map(|side| (p, side)));
        let walls = sides.filter(|&(p, side)| !is_free(self.blocks, p + side));
        let (gaps, walls): (Vec<_>, Vec<_>) = walls.partition(|&(p, side)| is_gap(self.blocks, p, side));
        let open = open + gaps.len();
        open as f32 / (open + walls.len()).max(1) as f32
    }

    fn is_closed(&mut self, i: usize) -> bool {
        !self.found[i].is_outdoors && self.open(i) <= MAX_OPEN
    }

    /// The space whose room a space is in: that's its own, or for a nook, one that it opens into. If there are several, it's
    /// always the same of them.
    fn room_of(&mut self, i: usize) -> Option<usize> {
        if self.found[i].is_nook() {
            let beyond = self.found[i].beyond.clone();
            let others: Vec<_> = beyond.into_iter().map(|(_, next)| self.at(next)).collect();
            let rooms = others.into_iter().filter(|&other| self.is_closed(other)).collect::<Vec<_>>();
            let first = |&i: &usize| self.found[i].cells.iter().map(|p| p.to_array()).min();
            if let Some(room) = rooms.into_iter().min_by_key(first) {
                return Some(room);
            }
        }
        self.is_closed(i).then_some(i)
    }
}

/// Whether air gets past a slab or a trapdoor in a wall to the outdoors, above or below it. All that rooms ask of blocks is in
/// `is_same_wall`.
fn is_gap(blocks: &Lookup, p: IVec3, side: IVec3) -> bool {
    let beyond = p + side * 2;
    side.y == 0
        && blocks.at(p + side).is_some_and(is_half)
        && blocks.at(beyond).is_some_and(lets_air_by)
        && !has_walls(blocks, beyond)
}

/// The room around a cell, or else cells there that aren't in one. It ends at small openings and open doors, whatever is
/// beyond, so nothing that's built outside of it matters. All cells that it looked at are added to `looked_at`.
fn part_around(
    blocks: &Lookup,
    start: IVec3,
    is_known: &mut dyn FnMut(IVec3) -> bool,
    looked_at: &mut PlaceSet<IVec3>,
) -> Result<Part, PlaceSet<IVec3>> {
    let mut spaces = Spaces { blocks, found: Vec::new() };
    let first = spaces.find(start, is_known);
    let part = spaces.room_of(first).map(|room| spaces.part(room));
    looked_at.extend(spaces.found.iter().flat_map(|space| &space.cells).copied());
    part.ok_or_else(|| std::mem::take(&mut spaces.found[first].cells))
}

impl Spaces<'_, '_> {
    /// The room that a space is, with its nooks.
    fn part(&mut self, room: usize) -> Part {
        let mut cells = self.found[room].cells.clone();
        for (_, next) in self.found[room].beyond.clone() {
            let nook = self.at(next);
            if self.found[nook].is_nook() && self.room_of(nook) == Some(room) {
                cells.extend(self.found[nook].cells.iter().copied());
            }
        }
        let (mut holes, mut ways, mut doors) = (Vec::<(IVec3, IVec3)>::new(), Vec::new(), Vec::new());
        for &p in &cells {
            for side in SIDES {
                let next = p + side;
                if self.blocks.at(next).is_some_and(Block::is_open_door) {
                    doors.push((p, side));
                    continue;
                }
                if cells.contains(&next) || !is_free(self.blocks, next) && !is_gap(self.blocks, p, side) {
                    continue;
                }
                let other = if is_free(self.blocks, next) { self.at(next) } else { room };
                if other != room && self.room_of(other).is_some() {
                    ways.push((p, next));
                } else if holes.last().is_none_or(|&(last, _)| last != p) {
                    holes.push((p, side));
                }
            }
        }
        Part { cells, holes, ways, doors, open: self.open(room) }
    }
}

/// The chunks that decided what `survey` found, if they were these cells, and their `Chunk::walls`. None if they're many.
fn looked_at(world: &World, cells: &PlaceSet<IVec3>) -> Option<Stamps> {
    let all: Vec<_> = chunks_around(cells)?.collect();
    (all.len() <= MOST_CHUNKS).then(|| all.into_iter().map(|pos| (pos, world.chunk(pos).map(|c| c.walls()))).collect())
}

/// The chunks that `survey` looks at to find these cells.
fn chunks_around(cells: &PlaceSet<IVec3>) -> Option<impl Iterator<Item = ChunkPos>> {
    // It looks at what's beside them, past a slab there, or across an opening, and at the walls around that.
    let reach = IVec3::splat(SMALL_OPENING as i32 + 1 + WALL_REACH);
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
    doors: Vec<(IVec3, IVec3)>,
    /// Without any, it's only known until the next `pass`.
    stamps: Option<Stamps>,
    /// How many times `pass` was called since it was last asked for, if it was still the same then.
    unasked: u32,
}

impl Surveys {
    /// The room around a block of air. What's in it and its temperature aren't known yet.
    pub(super) fn room(&mut self, world: &World, start: IVec3) -> Option<Room> {
        let i = self.known(world, start).unwrap_or_else(|| self.survey(world, start));
        let Surveyed { cells, holes, doors, .. } = &self.all[&i];
        Some(Room { cells: cells.clone(), holes: holes.clone()?, doors: doors.clone(), ..Room::default() })
    }

    /// Whether open doors join these to so much that it's too big for a room. That doesn't depend on what's simulated.
    pub(super) fn are_too_big<'a>(&mut self, world: &World, rooms: impl Iterator<Item = &'a Room>) -> bool {
        let (mut cells, mut beyond) = (PlaceSet::default(), Vec::new());
        for room in rooms {
            cells.extend(room.cells.iter().copied());
            beyond.extend(room.doors.iter().map(|door| door.1));
        }
        while cells.len() <= MAX_ROOM {
            let Some(p) = beyond.pop() else { return false };
            if !cells.contains(&p)
                && let Some(room) = self.room(world, p)
            {
                cells.extend(room.cells);
                beyond.extend(room.doors.iter().map(|door| door.1));
            }
        }
        true
    }

    /// Look at the blocks around there, and remember what it is.
    fn survey(&mut self, world: &World, start: IVec3) -> u32 {
        let mut beside = None;
        let mut is_no_room = |p| {
            beside = self.known(world, p).filter(|i| self.all[i].holes.is_none());
            beside.is_some()
        };
        let (found, beyond) = survey_until(world, start, &mut is_no_room);
        let (cells, holes, doors) = match found {
            Ok(room) => (room.cells, Some(room.holes), room.doors),
            Err(cells) => (cells, None, Vec::new()),
        };
        let mut stamps = looked_at(world, &cells.iter().chain(&beyond).copied().collect());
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
        self.all.insert(self.last, Surveyed { cells, holes, doors, stamps, unasked: 0 });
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
                let mut room = surveys.room(world, p)?;
                // Two rooms may both have the open door that they meet at. It's in one of them.
                room.cells.retain(|p| !self.of.contains_key(p));
                self.of.extend(room.cells.iter().map(|&p| (p, self.rooms.len())));
                self.rooms.push(room);
                self.rooms.len() - 1
            }
        };
        Some(&mut self.rooms[i])
    }

    /// Those beyond the open doors of each are simulated too, and those beyond theirs, up to so many.
    pub(super) fn add_beyond_doors(&mut self, surveys: &mut Surveys, world: &World) {
        for first in 0..self.rooms.len() {
            let before = self.rooms.len();
            let mut next = first;
            while next < self.rooms.len() {
                for (_, beyond) in self.rooms[next].doors.clone() {
                    if self.rooms.len() < before + MOST_BEYOND {
                        self.add(surveys, world, beyond);
                    }
                }
                // Then those that it just added.
                next = if next == first { before } else { next + 1 };
            }
        }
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
    use crate::ranks::Sorts;
    use crate::{Block, made};
    use taiga_matter::passing::is_same_wall;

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

    /// Put a door at the bottom of two blocks.
    fn put_door(world: &mut World, bottom: IVec3, is_open: bool) {
        let door = if is_open { [Block::OpenDoor, Block::OpenDoorTop] } else { [Block::Door, Block::DoorTop] };
        (0..).zip(door).for_each(|(y, block)| world.set(bottom + IVec3::Y * y, block));
    }

    fn size(world: &World, p: IVec3) -> Option<(usize, usize)> {
        Room::around(world, p).map(|room| (room.cells.len(), room.holes.len()))
    }

    #[test]
    fn a_porch_is_not_in_the_room_behind_its_open_door() {
        let (mut world, middle) = closed();
        let door = middle + IVec3::new(2, -1, 0);
        // It has a floor, a roof, and a wall at one side.
        for (x, z) in (1..4).flat_map(|x| (-2..3).map(move |z| (x, z))) {
            [-1, 3].map(|y| world.set(door + IVec3::new(x, y, z), Block::Planks));
        }
        (0..3).for_each(|y| (1..4).for_each(|x| world.set(door + IVec3::new(x, y, 2), Block::Planks)));
        assert!(is_indoors(&world, door + IVec3::X), "it would be in the room");
        put_door(&mut world, door, false);
        assert_eq!(size(&world, middle), Some((27, 0)));
        put_door(&mut world, door, true);
        assert_eq!(size(&world, middle), Some((27, 2)));
        assert_eq!(size(&world, door), None);
    }

    #[test]
    fn rooms_end_at_open_doors_and_know_what_is_beyond() {
        // A hall of 2 blocks between the room and the outdoors.
        let (mut world, middle) = closed();
        let inner = middle + IVec3::new(2, -1, 0);
        for (x, y) in (1..3).flat_map(|x| (-1..3).map(move |y| (x, y))) {
            (-1..2).for_each(|z| world.set(inner + IVec3::new(x, y, z), Block::Planks));
        }
        let hall = inner + IVec3::X;
        [hall, hall + IVec3::Y].map(|p| world.set(p, Block::Air));
        for x in 3..12 {
            (0..60).for_each(|y| (-9..10).for_each(|z| world.set(inner + IVec3::new(x, y, z), Block::Air)));
        }
        let mut found = |inner_open: bool, outer_open: bool| {
            put_door(&mut world, inner, inner_open);
            put_door(&mut world, inner + IVec3::X * 2, outer_open);
            [middle, hall].map(|p| {
                let mut room = Room::around(&world, p).expect("it's a room");
                room.doors.sort_by_rank(|(p, _)| p.y);
                (room.cells.len(), room.holes.len(), room.doors)
            })
        };
        // The inner door is in the bigger room.
        let up = |p: IVec3| [p, p + IVec3::Y];
        let out: Vec<_> = up(inner).into_iter().map(|p| (p, p + IVec3::X)).collect();
        let back: Vec<_> = out.iter().map(|&(a, b)| (b, a)).collect();
        assert_eq!(found(false, true), [(27, 0, vec![]), (2, 2, vec![])]);
        for (outer_open, holes) in [(false, 0), (true, 2)] {
            assert_eq!(found(true, outer_open), [(29, 0, out.clone()), (2, holes, back.clone())]);
        }
    }

    #[test]
    fn each_of_two_open_doors_right_behind_each_other_is_in_a_room() {
        // The wall between two rooms is 2 blocks thick.
        let (mut world, middle) = closed();
        let other = middle + IVec3::X * 5;
        for c in super::super::blocks::cells(-2, 3) {
            world.set(other + c, if c.abs().max_element() == 2 { Block::Planks } else { Block::Air });
        }
        let doors = [2, 3].map(|x| middle + IVec3::new(x, -1, 0));
        doors.iter().for_each(|&door| put_door(&mut world, door, true));
        for p in [middle, doors[0], doors[1]] {
            assert_eq!(size(&world, p), Some((27 + 4, 0)), "{p}");
        }
        assert_eq!(size(&world, other), Some((27, 0)));
    }

    #[test]
    fn three_rooms_that_meet_at_a_door_are_joined_once() {
        // One is west of it, one south, and one both east and north.
        let (mut world, west) = closed();
        let door = west + IVec3::new(2, -1, 0);
        let (east, south) = (west + IVec3::X * 4, door + IVec3::new(0, 1, 2));
        for c in cells(-2, 3) {
            world.set(east + c, if c.abs().max_element() == 2 { Block::Planks } else { Block::Air });
        }
        for c in cells(-2, 3).filter(|c| c.x.abs() < 2 && c.z > -2) {
            let is_wall = c.x != 0 || c.y.abs() == 2 || c.z == 2;
            world.set(south + c, if is_wall { Block::Planks } else { Block::Air });
        }
        for y in 0..2 {
            world.set(door + IVec3::new(0, y, -1), Block::Air);
            world.set(door + IVec3::new(-1, y, -1), Block::Planks);
        }
        put_door(&mut world, door, true);
        let starts = [west, east, south];
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let (mut found, mut surveys) = (Found::default(), Surveys::default());
            for i in order {
                found.add(&mut surveys, &world, starts[i]).expect("it's a room");
            }
            assert_eq!(found.rooms.len(), 3, "{order:?}");
            assert!(found.rooms.iter().all(|room| !room.doors.is_empty()), "{order:?}");
            assert_eq!(all_joined(&found.rooms, |p| found.at(p)).len(), 1, "{order:?}");
            let sizes = found.rooms.iter().map(|room| room.cells.len()).sum::<usize>();
            let all = Room::joined(&found.rooms, &[0, 1, 2]).expect("it's not too big");
            assert_eq!(all.cells.len(), sizes, "{order:?}: the door is in one of them");
            assert!(all.cells.contains(&door));
            // Heat goes between those on opposite sides, whichever has the door.
            let mut rooms = found.rooms;
            let warmth = |p: IVec3| if p == west { 20.0 } else { 0.0 };
            for (room, i) in rooms.iter_mut().zip(order) {
                room.temperature = warmth(starts[i]);
            }
            let next_door = beyond_doors(&rooms);
            for (room, i) in rooms.iter().zip(order) {
                for (p, beyond) in &room.doors {
                    let there: Vec<_> = next_door[beyond].iter().filter(|(side, _)| *side == *p - *beyond).collect();
                    let is_to_west = i == 1 && beyond.x < p.x;
                    assert!(matches!(there[..], [(_, t)] if (*t == 20.0) == is_to_west), "{order:?}: {there:?}");
                }
            }
        }
    }

    #[test]
    fn rooms_are_joined_for_smoke_whatever_order_they_are_in() {
        // In a row, each with a door to the next. The last leads to one that isn't simulated.
        let long = |length: i32| -> Vec<Room> {
            let room = |i: i32| {
                let first = IVec3::X * i * length;
                let cells = (0..length).map(|x| first + IVec3::X * x).collect();
                let last = first + IVec3::X * (length - 1);
                let mut doors = vec![(last, last + IVec3::X)];
                doors.extend((i > 0).then_some((first, first - IVec3::X)));
                Room { cells, doors, ..Room::default() }
            };
            (0..3).map(room).collect()
        };
        let joined = |rooms: &[Room]| {
            let of: Places<_, _> =
                rooms.iter().enumerate().flat_map(|(i, r)| r.cells.iter().map(move |&p| (p, i))).collect();
            let all = all_joined(rooms, |p| of.get(&p).copied());
            assert_eq!(all.len(), 1);
            Room::joined(rooms, &all[0]).map(|r| (r.cells.len(), r.holes))
        };
        let out = Some((300, vec![(IVec3::X * 299, IVec3::X)]));
        let mut rooms = long(100);
        for _ in 0..3 {
            assert_eq!(joined(&rooms), out);
            rooms.rotate_left(1);
        }
        let mut big = long(100);
        big[1].too_big = true;
        assert_eq!(joined(&big), None);

        // Also if one was found from the other side of the seam.
        let around = IVec3::X * crate::torus::AROUND;
        let mut rooms = long(100);
        rooms[1].cells = rooms[1].cells.iter().map(|&p| p + around).collect();
        rooms[1].doors.iter_mut().for_each(|(p, beyond)| (*p, *beyond) = (*p + around, *beyond + around));
        let all = Room::joined(&rooms, &[0, 1, 2]).expect("it's not too big");
        let along = || all.cells.iter().map(|p| p.x);
        assert_eq!(along().max().zip(along().min()).map(|(most, least)| most - least), Some(299));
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
        end(&mut world, long);
        let mut surveys = Surveys::default();
        surveys.pass();
        assert!(surveys.room(&world, start + IVec3::X * (long - 1)).is_none());
        assert!(!surveys.of.contains_key(&start), "that's too far");
        assert!(surveys.room(&world, start).is_none());
        let beside = surveys.of[&start];
        assert!(surveys.all[&beside].cells.len() < MAX_ROOM / 2, "it stopped where it's known");
        // That wall is far from where it was asked first.
        end(&mut world, 40);
        surveys.pass();
        assert_eq!(surveys.room(&world, start).map(|room| room.cells.len()), Some(40 * 9));
    }

    /// Two closed rooms with a wall between them, and their middles.
    fn two() -> (World, [IVec3; 2]) {
        let (mut world, middle) = closed();
        let other = middle + IVec3::X * 4;
        let shell = cells(-2, 3).filter(|c| c.x > -2);
        shell.for_each(|c| world.set(other + c, if c.abs().max_element() == 2 { Block::Planks } else { Block::Air }));
        (world, [middle, other])
    }

    /// Take some blocks out of a wall, from its lowest row on.
    fn open(world: &mut World, wall: IVec3, blocks: usize) {
        cells(-1, 2).filter(|c| c.x == 0).take(blocks).for_each(|c| world.set(wall + c, Block::Air));
    }

    #[test]
    fn a_big_opening_to_the_outdoors_means_that_it_is_no_room() {
        for (blocks, is_room) in [(1, true), (4, true), (6, false), (9, false)] {
            let (mut world, middle) = closed();
            // These are in the order in which they're next to each other.
            open(&mut world, middle + IVec3::X * 2, blocks);
            assert_eq!(Room::around(&world, middle).is_some(), is_room, "{blocks}");
        }
    }

    /// That it's the same room from everywhere in it, and how big that is.
    fn size_from_everywhere(world: &World, inside: impl Iterator<Item = IVec3>) -> Option<usize> {
        let sizes: Vec<_> = inside.map(|p| Room::around(world, p).map(|room| room.cells.len())).collect();
        assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
        sizes[0]
    }

    #[test]
    fn one_may_see_out_several_ways_from_a_spot_in_a_room() {
        // A doorway, a window across from it, and a hole for smoke over the middle.
        let (mut world, middle) = closed();
        for hole in [(2, -1, 0), (2, 0, 0), (-2, 0, 0), (0, 2, 0)] {
            world.set(middle + IVec3::from(hole), Block::Air);
        }
        assert!(!is_indoors(&world, middle), "it's no test of that");
        assert_eq!(size_from_everywhere(&world, cells(-1, 2).map(|c| middle + c)), Some(27 + 4));
    }

    /// A closed space from a corner on, so big, with only air around it. It's nowhere near the ground.
    fn hollow(size: IVec3) -> (World, IVec3) {
        let mut world = made::world(1, 2);
        let first = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 40;
        for c in cells(-10, 24).filter(|c| c.y < 14) {
            let is_near = c.cmpge(IVec3::NEG_ONE).all() && c.cmple(size).all();
            let is_wall = is_near && !(c.cmpge(IVec3::ZERO).all() && c.cmplt(size).all());
            world.set(first + c, if is_wall { Block::Planks } else { Block::Air });
        }
        (world, first)
    }

    fn inside(first: IVec3, size: IVec3) -> impl Iterator<Item = IVec3> {
        cells(0, size.max_element()).filter(move |c| c.cmplt(size).all()).map(move |c| first + c)
    }

    #[test]
    fn a_hall_with_a_doorway_by_its_corner_is_a_room() {
        for (long, wide) in [(10, 1), (12, 2)] {
            let size = IVec3::new(long, 2, long);
            let (mut world, first) = hollow(size);
            (0..2).for_each(|y| (0..wide).for_each(|x| world.set(first + IVec3::new(x, y, -1), Block::Air)));
            assert!(!is_indoors(&world, first + IVec3::Z * (wide - 1)), "it's no test of that");
            let cells = (long * long * 2 + wide * 2) as usize;
            assert_eq!(size_from_everywhere(&world, inside(first, size)), Some(cells), "{long}");
        }
    }

    #[test]
    fn who_stands_by_a_hole_in_a_sloped_roof_does_not_make_it_no_room_below() {
        // The roof goes up by one block each, to the east.
        let (mut world, first) = hollow(IVec3::new(5, 6, 5));
        for c in cells(-1, 7).filter(|c| c.x < 6 && c.z < 6) {
            let (roof, is_side) = (c.x + 2, c.x < 0 || c.x > 4 || c.z < 0 || c.z > 4);
            let is_wall = c.y == -1 || c.y == roof.min(6) || is_side && c.y < roof;
            world.set(first + c, if is_wall { Block::Planks } else { Block::Air });
        }
        let hole = first + IVec3::new(2, 4, 2);
        assert_eq!(world.at(hole), Some(Block::Planks));
        world.set(hole, Block::Air);
        let mut surveys = Surveys::default();
        for outside in [hole - IVec3::X, hole + IVec3::Y] {
            assert!(surveys.room(&world, outside).is_none());
        }
        assert!(surveys.room(&world, first).is_some());
    }

    #[test]
    fn a_closed_room_stays_one_beside_something_that_is_none() {
        let (mut world, first) = hollow(IVec3::new(20, 3, 2));
        // A wall with a doorway, and gaps in all others beyond that.
        for (y, z) in (0..3).flat_map(|y| (0..2).map(move |z| (y, z))) {
            if y == 2 || z != 1 {
                world.set(first + IVec3::new(3, y, z), Block::Planks);
            }
            for x in (4..20).step_by(2) {
                for z in [-1, 2] {
                    world.set(first + IVec3::new(x, y, z), Block::Air);
                    world.set(first + IVec3::new(x + 1, 1, z), Block::Slab);
                }
            }
        }
        assert_eq!(size_from_everywhere(&world, inside(first, IVec3::new(3, 3, 2))), Some(18 + 2));
        assert_eq!(size(&world, first + 10 * IVec3::X), None);
    }

    #[test]
    fn a_big_opening_is_no_smaller_with_an_awning_at_one_end_of_it() {
        let (mut world, middle) = closed();
        open(&mut world, middle + IVec3::X * 2, 6);
        // Under the awning, it counts as indoors.
        let under = middle + IVec3::new(3, 0, -1);
        for y in -1..1 {
            world.set(under + IVec3::new(1, y, 0), Block::Planks);
        }
        [under + IVec3::Y, under - IVec3::Y * 2].map(|p| world.set(p, Block::Planks));
        assert!(is_indoors(&world, under), "it's no test of that");
        assert_eq!(size(&world, middle), None);
    }

    #[test]
    fn rooms_end_at_the_doorway_between_them() {
        let (mut world, [middle, other]) = two();
        open(&mut world, middle + IVec3::X * 2, 2);
        let doorway = middle + IVec3::new(2, -1, -1);
        // It's in one of the two.
        assert_eq!([middle, doorway, other].map(|p| size(&world, p)), [Some((29, 0)), Some((29, 0)), Some((27, 0))]);
        let ways = |p| Room::around(&world, p).map(|room| room.doors.len());
        assert_eq!([middle, other].map(ways), [Some(2); 2]);
        // Whatever becomes of the other.
        open(&mut world, other + IVec3::X * 2, 9);
        assert_eq!([middle, doorway].map(|p| size(&world, p)), [Some((27 + 2, 2)); 2]);
        assert_eq!(size(&world, other), None);
    }

    /// Houses 2 high, seen from above: planks, and which room each block of air is in.
    const HOUSES: [&[&str]; 7] = [
        &["###########", "#AAAA#BBBB#", "#AAAA#BBBB#", "#AAAAABBBB#", "#AAAA#BBBB#", "###A#######"],
        &["######    ", "#AAAA#    ", "#AAAA#####", "#AAAAAAAA#", "#AAAAAAAA#", "#AAAAAAAA#", "######A###"],
        // A low corridor is several rooms, as it's no wider than an opening, but it's all indoors.
        &["#########", "#BBB#   #", "#BBB#####", "##?######", "#???????#", "#???????#", "#####?###"],
        // A pillar, and beds in alcoves.
        &["#######", "#AAAAA#", "#AAAAA#", "#AA#AA#", "#AAAAA#", "#AAAAA#", "###A###"],
        &["#######", "#AA#AA#", "#AAAAA#", "#AAAAA#", "###A###"],
        // A barn with a double door, and one with a gate that's too big.
        &["#########", "#AAAAAAA#", "#AAAAAAA#", "#AAAAAAA#", "###AA####"],
        &["#########", "#.......#", "#.......#", "#.......#", "###...###"],
    ];

    #[test]
    fn houses_have_the_rooms_that_one_would_expect() {
        for house in HOUSES {
            let (mut world, first) = hollow(IVec3::ZERO);
            cells(-1, 1).for_each(|c| world.set(first + c, Block::Air));
            let plan = || (0..).zip(house).flat_map(|(z, row)| (0..).zip(row.chars()).map(move |(x, c)| (x, z, c)));
            for (x, z, c) in plan().filter(|(_, _, c)| *c != ' ') {
                for y in -1..3 {
                    let is_wall = c == '#' || y == -1 || y == 2;
                    world.set(first + IVec3::new(x, y, z), if is_wall { Block::Planks } else { Block::Air });
                }
            }
            let mut rooms = std::collections::BTreeMap::new();
            for (x, z, c) in plan().filter(|(_, _, c)| !"# ".contains(*c)) {
                for y in 0..2 {
                    let found = Room::around(&world, first + IVec3::new(x, y, z)).map(|room| room.cells);
                    assert_eq!(found.is_some(), c != '.', "{house:#?} at {x}, {z}");
                    let same = *rooms.entry(c).or_insert(found.clone()) == found;
                    assert!(same || c == '?', "{house:#?} at {x}, {z}");
                }
            }
            assert!(!rooms.contains_key(&'B') || rooms.get(&'A') != rooms.get(&'B'), "{house:#?}");
        }
    }

    #[test]
    fn what_is_too_open_is_in_no_room_also_right_by_the_doorway_to_one() {
        let (mut world, [middle, other]) = two();
        open(&mut world, middle + IVec3::X * 2, 2);
        // There are gaps over all of these.
        for c in cells(-1, 2).filter(|c| c.x == 0) {
            world.set(other + c + IVec3::X * 2, Block::Slab);
            world.set(other + IVec3::new(c.z, c.y, 2), Block::Slab);
        }
        assert_eq!(size(&world, middle), Some((27 + 2, 2)));
        cells(-1, 2).for_each(|c| assert_eq!(size(&world, other + c), None, "{c}"));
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
