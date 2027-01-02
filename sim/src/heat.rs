//! How warm it is. What holds heat passes it to what it touches, all by one rule (`passing.rs`). What holds it is simulated
//! as closely as it matters:
//!
//! - Where rooms and fires make it noticeably warmer, every block has its own temperature (`blocks.rs`), and the air in a room
//!   has one (`rooms.rs`).
//!   Outdoors, that's up to the weather (`weather.rs` in `taiga-climate`), however much heat goes into it.
//! - Elsewhere, the ground (`ground.rs`) and water (`water.rs`) are simulated in columns, which also pass heat to those
//!   beside them (`sideways.rs`). That's what heat from rooms goes to.
//! - Flames radiate heat to whatever they can see (`flames.rs`), and the sun straight down (`sun.rs`): that doesn't warm the
//!   air on its way. None of it is lost: what it runs into gets it, or the air in front of that. The sun's gets through what
//!   lets daylight by, so a room with a glass roof gets warm from what it shines on in there. Frost walkers and the breath
//!   of ice dragons are like campfires that give off less than no heat, so they take it from the same places.
//!
//! The rest of the game only needs three things of it:
//!
//! - `Sim::pass_heat` lets heat pass near rooms, and `World::pass_heat` in the ground and water of a chunk, when it's its turn.
//! - `World::catch_up_heat` does that for all the time that a chunk wasn't there.
//! - `World::temperature`, or `Sim::temperature`, is how warm a place is, whichever of them it's up to. Everything goes by
//!   that.

mod blocks;
mod flames;
mod full;
mod ground;
pub mod report;
mod rooms;
#[cfg(test)]
mod shelters;
mod sideways;
mod truth;
mod water;

pub(crate) use flames::{FIRE_HEAT, PLAYER_HEAT, TORCH_HEAT};
pub use full::Off;
pub(crate) use ground::Far;
pub use rooms::room_around;
pub(crate) use taiga_matter::SIDES;
pub use taiga_matter::passing::lets_air_by;
pub(crate) use taiga_matter::passing::{AIR_RESISTANCE, WATER_MASS};
pub(crate) use water::Warms;
pub(crate) use water::snow_on_ice;
pub use water::{DEEPEST, PastAir, Water};
pub(crate) use water::{MELTING, loses};

use crate::chunk::{HEIGHT, SIZE};
use crate::fires::Fire;
use crate::hash::HashMap;
use crate::places::{PlaceSet, Places};
use crate::snow::Past;
use crate::torus::off;
use crate::{BODY, Block, ChunkPos, Point, Setting, Sim, Weather, World};
use blocks::{Blocks, SWEEP, Section, is_noticeable};
use flames::{Flame, Hits, radiates};
use glam::IVec3;
use rooms::{Found, Notes, Simulated, Surveys, behind_walls, is_there, only_smoke, smoke_for, sun_through};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use taiga_chunks::chunk_manager::heated::{CELLS, Heated, cells, section_of, settled};
pub(crate) use taiga_chunks::chunk_manager::rooms::Rooms;
use taiga_chunks::chunk_manager::rooms::all_joined;
pub use taiga_chunks::chunk_manager::rooms::{Room, Spread, spread};
use taiga_matter::passing::material;

/// Thicker smoke than this chokes, where 1 is the thickest.
const CHOKING: f32 = 0.5;
/// How thick the smoke that rises from a fire is, and how high it stays that thick, in blocks.
const RISING_SMOKE: f32 = 0.5;
const SMOKE_RISES: i32 = 4;
/// How far to the side it stays that thick, where a roof leads it there.
const SMOKE_GOES_ALONG: i32 = 8;
/// How far smoke is followed up outdoors, in blocks, and how many cells are searched there for a way up.
const RISE: i32 = 12;
const SEARCHED: usize = 600;
/// How many steps there are to a degree of extra heat in saves.
const EXTRA_STEPS: f32 = 512.0;
/// How much colder the heaviest rain makes whoever it falls on.
const RAIN_CHILL: f32 = 6.0;

/// What gives off heat.
#[derive(Clone, Copy)]
pub(crate) struct Warm {
    pub pos: IVec3,
    /// How much, per second. It's less than 0 for what takes heat.
    pub heat: f32,
    /// Where it radiates from, if it does, like flames.
    pub flame: Option<Point>,
    /// How much smoke it makes, next to a campfire.
    pub smoke: f32,
    /// Frost walkers don't notice what's in one.
    pub in_burrow: bool,
    /// It's an animal whose turn it isn't. It warms the room that it's in like any other, but where there was none before,
    /// nobody looks for one yet, as that takes long.
    pub waits: bool,
    /// It's a fire that goes places. Outdoors, it only warms whoever is near: the land it comes past isn't simulated for that,
    /// which takes long.
    pub moves: bool,
}

/// How warm it is where a player is, and why.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Here {
    /// Their room, in `World::rooms`.
    place: Option<usize>,
    pub outdoors: f32,
    /// How warm it is where they are, if that isn't in a room.
    unheated: f32,
    /// How much warmer they feel because of flames they're in sight of, and the sun. See `feels_warmer`.
    pub radiation: f32,
    pub in_water: bool,
    /// How warm that is.
    pub(crate) water: f32,
    /// How hard it's raining on them, 0 to 1.
    pub rained_on: f32,
}

impl Here {
    /// They go. There are other rooms by the time they're back.
    pub(crate) fn leave_room(&mut self) {
        self.place = None;
    }
}

impl Default for Here {
    fn default() -> Self {
        Self {
            place: None,
            outdoors: 10.0,
            unheated: 10.0,
            radiation: 0.0,
            in_water: false,
            water: 0.0,
            rained_on: 0.0,
        }
    }
}

#[cfg(test)]
impl Here {
    pub(crate) fn in_room(i: usize) -> Self {
        Self { place: Some(i), ..Self::default() }
    }
}

/// How warm it is around the players.
#[derive(Clone)]
pub struct Heat {
    /// How warm it is, while heat passes. Otherwise, `ChunkManager` has that: see `with_heated`.
    heated: Heated,
    /// What else there is to each room in that.
    notes: Vec<Notes>,
    /// How many of those have anything that gives off heat in them, or are still warm from that. The rest are behind their
    /// walls, which heat gets through, so they're found again for each sweep, from a cell in each.
    main_rooms: usize,
    /// The cells of all rooms.
    in_rooms: Places<IVec3, usize>,
    behind: Vec<IVec3>,
    blocks: Blocks,
    flames: Vec<Flame>,
    /// What those hit in the last few sweeps, on average, and how many there were since that was last empty.
    hits: Hits,
    sweeps: u32,
    /// The heat that blocks, ice and snow got from that, per second.
    caught: Places<IVec3, f32>,
    /// The roofs of rooms that the sun makes noticeably warmer, and what it shines on over those.
    sunny: Vec<IVec3>,
    /// Where something grows in a room: those are simulated even if nothing in them gives off heat.
    sheltered: Vec<IVec3>,
    /// Seconds since the last sweep.
    unswept: f32,
    surveys: Surveys,
    /// Rooms with smoke whose land isn't there now. It's back in them once that is.
    away: Vec<Room>,
}

impl Default for Heat {
    fn default() -> Self {
        Self {
            heated: Heated::default(),
            notes: Vec::new(),
            main_rooms: 0,
            in_rooms: Places::default(),
            behind: Vec::new(),
            blocks: Blocks::default(),
            flames: Vec::new(),
            hits: HashMap::default(),
            sweeps: 0,
            caught: Places::default(),
            sunny: Vec::new(),
            sheltered: Vec::new(),
            unswept: 0.0,
            surveys: Surveys::default(),
            away: Vec::new(),
        }
    }
}

impl Heat {
    /// Do something with how warm it is in a world, which is taken out of that for as long.
    pub(crate) fn with_heated<T>(&mut self, world: &mut World, does: impl FnOnce(&mut Self, &World) -> T) -> T {
        self.heated = std::mem::take(&mut world.chunks.heated);
        let done = does(self, world);
        world.chunks.heated = std::mem::take(&mut self.heated);
        done
    }

    /// `heads` are where the players' are, and `grows` where something grows, so that it matters how warm that is. Call `feel`
    /// for each player afterwards.
    pub(crate) fn tick(
        &mut self,
        world: &World,
        heads: &[IVec3],
        grows: impl Iterator<Item = IVec3>,
        warm: &[Warm],
        weather: &Weather,
        dt: f32,
    ) {
        // Those that were left may still be warm.
        let air = |p: &IVec3| world.at(*p).is_some_and(|b| material(b).is_none());
        let warmed =
            self.heated.rooms.iter().zip(&self.notes).take(self.main_rooms).filter(|(_, n)| is_noticeable(n.extra));
        let left: Vec<_> = warmed.filter_map(|(r, _)| r.cells.iter().copied().find(air)).collect();
        let smoky = self.smoky_rooms(world);
        let surveys = &mut self.surveys;
        surveys.pass();
        let mut found = Found::default();
        for &head in heads {
            found.add(surveys, world, head);
        }
        self.flames.clear();
        let flames = warm.iter().filter_map(|w| Some(Flame { at: w.flame?, radiates: radiates(w.heat) }));
        self.flames.extend(flames.filter(|f| world.at(f.at.floor().as_ivec3()).is_some()));
        for start in left {
            found.add(surveys, world, start);
        }
        for old in &smoky {
            // There may be a wall through it by now. If it's open to the sky, there's no need to ask for each cell.
            let air = old.smoky.iter().filter(|&&p| world.at(p).is_some_and(|b| material(b).is_none()));
            air.copied().take_while(|&p| found.add(surveys, world, p).is_some()).for_each(drop);
        }
        let mut open_fires = Vec::new();
        for w in warm.iter().filter(|w| world.at(w.pos).is_some_and(lets_air_by)) {
            if w.waits && found.at(w.pos).is_none() && !self.in_rooms.contains_key(&w.pos) {
                continue;
            }
            if let Some(room) = found.add(surveys, world, w.pos) {
                room.notes.heat += w.heat - w.flame.map_or(0.0, |_| radiates(w.heat));
                if w.smoke > 0.0 {
                    room.add_smoke(w.pos, w.smoke);
                }
            } else if w.flame.is_some() && w.heat.abs() > TORCH_HEAT && !w.moves {
                // Torches hardly matter to what's around them.
                open_fires.push(w.pos);
            }
        }
        self.unswept += dt;
        if self.unswept >= SWEEP {
            self.sheltered = grows.filter(|&p| world.at(p).is_some()).collect();
        }
        self.sheltered.retain(|&p| found.add(surveys, world, p).is_some());
        found.add_beyond_doors(surveys, world);
        self.main_rooms = found.rooms.len();
        if self.unswept >= SWEEP {
            self.behind.clear();
            for start in behind_walls(world, &found.rooms) {
                if found.at(start).is_none() && found.add(surveys, world, start).is_some() {
                    self.behind.push(start);
                }
            }
        } else {
            for &start in self.behind.iter().filter(|&&p| world.at(p).is_some_and(lets_air_by)) {
                found.add(surveys, world, start);
            }
        }
        let before = std::mem::replace(&mut self.in_rooms, found.of);
        let mut rooms = found.rooms;
        if self.unswept >= SWEEP {
            self.finish(world, weather);
        }
        for room in &mut rooms {
            // The air that was already in a room keeps its temperature; the rest came from outside.
            let air = |&p: &IVec3| match before.get(&p).and_then(|&i| self.heated.rooms.get(i).zip(self.notes.get(i))) {
                Some((old, notes)) => (old.temperature, notes.extra),
                None => {
                    let temperature = self.heated.blocks.at(p).unwrap_or_else(|| world.unheated(weather, p));
                    (temperature, self.blocks.extra_at(p))
                }
            };
            let sum = room.cells.iter().map(air).fold((0.0, 0.0), |sum, air| (sum.0 + air.0, sum.1 + air.1));
            let count = room.cells.len() as f32;
            (room.temperature, room.notes.extra) = (sum.0 / count, sum.1 / count);
            // So does its smoke.
            room.smoke = smoky.iter().map(|old| smoke_for(old, world, room)).sum();
        }
        for joined in all_joined(&rooms, |p| self.in_rooms.get(&p).copied()) {
            let before = smoky.iter().flat_map(|old| old.smoky.iter().copied());
            if let [i] = joined[..]
                && rooms[i].doors.is_empty()
            {
                rooms[i].fill(before, dt);
            } else if joined.iter().any(|&i| rooms[i].smoke > 0.0 || rooms[i].notes.makes_smoke > 0.0) {
                let too_big = self.surveys.are_too_big(world, joined.iter().map(|&i| &*rooms[i]));
                joined.iter().for_each(|&i| rooms[i].too_big = too_big);
                match Simulated::joined(&rooms, &joined) {
                    Some(mut all) => {
                        all.fill(before, dt);
                        let thickness = all.thickness();
                        joined.iter().for_each(|&i| rooms[i].take_from(&all, &thickness));
                    }
                    None => joined.iter().for_each(|&i| rooms[i].smoke = 0.0),
                }
            }
        }
        // A player notices those.
        let fires = warm.iter().filter(|w| w.flame.is_some()).map(|w| w.pos);
        let at_once: Vec<_> = heads.iter().copied().chain(fires).collect();
        self.blocks.cover(&mut self.heated.blocks, world, &rooms, &open_fires, &self.sunny, &at_once, weather);
        if self.unswept >= SWEEP {
            self.unswept -= SWEEP;
            let airs = self.shine(world);
            let [sunlit, sunny_airs] = self.shine_sun(world, weather);
            for (p, heat) in airs.into_iter().chain(sunny_airs) {
                if let Some(&i) = self.in_rooms.get(&p) {
                    rooms[i].notes.heat += heat;
                }
            }
            // The sun shines on everything, so that's nothing extra, but what it does to a room is.
            let on_blocks = sunlit.iter().map(|(&p, &heat)| (p, heat, 0.0));
            let caught = self.caught.iter().map(|(&p, &heat)| (p, heat, heat)).chain(on_blocks);
            self.blocks.sweep(&mut self.heated.blocks, world, &mut rooms, caught, &sunlit, weather);
            // They begin as cold as outdoors, so whether the room is warm yet doesn't tell.
            self.sunny.clear();
            for roof in rooms.iter().flat_map(|r| &r.cells).map(|&p| p + IVec3::Y) {
                let sun = sun_through(world, &sunlit, roof).filter(|&(_, warmer)| is_noticeable(warmer));
                self.sunny.extend(sun.into_iter().flat_map(|(p, _)| [roof, p]));
            }
        }
        let (rooms, notes) = rooms.into_iter().map(|r| (r.room, r.notes)).unzip();
        (self.heated.rooms, self.notes) = (Rooms(Arc::new(rooms)), notes);
    }

    /// Between that, do a tick's share of what it takes.
    fn go_on(&mut self, world: &World, weather: &Weather) {
        self.blocks.go_on(&self.heated.blocks, world, weather);
    }

    /// Do all that's left of that.
    fn finish(&mut self, world: &World, weather: &Weather) {
        self.blocks.finish(&mut self.heated.blocks, world, weather);
    }

    /// The smoke in rooms, with those as one that open doors join.
    fn joined_smoke(&self, rooms: &Rooms) -> Vec<Room> {
        let joined = all_joined(rooms, |p| self.in_rooms.get(&p).copied()).into_iter();
        let smoky = joined.filter(|all| all.iter().any(|&i| rooms[i].smoke > 0.0));
        smoky.filter_map(|all| Some(only_smoke(&Room::joined(rooms, &all)?))).collect()
    }

    /// What smoke there was in rooms, and where, if their land is there. The rest is kept for when it is.
    fn smoky_rooms(&mut self, world: &World) -> Vec<Room> {
        let all = std::mem::take(&mut self.away).into_iter();
        let now = self.joined_smoke(&self.heated.rooms);
        let (there, away): (Vec<_>, Vec<_>) = all.chain(now).partition(|r| is_there(r, world));
        for room in away {
            // More may come to the same one while it's at the edge of the land that's there.
            match self.away.iter_mut().find(|r| r.cells.intersection(&room.cells).next().is_some()) {
                Some(same) => {
                    same.smoke = (same.smoke + room.smoke).min(same.cells.len() as f32);
                    same.smoky = same.cells.clone();
                }
                None => self.away.push(room),
            }
        }
        there
    }

    /// How warm it is where a player is, who stands here and whose head is in this cell.
    pub(crate) fn feel(&self, here: &mut Here, world: &World, feet: Point, head: IVec3, weather: &Weather) {
        let place = world.rooms().iter().position(|r| r.cells.contains(&head));
        let (outdoors, unheated) = (weather.outdoors(head.as_vec3()), world.unheated(weather, head));
        let radiation = self.feels_warmer(world, weather, feet + BODY);
        *here = Here { place, outdoors, unheated, radiation, ..*here };
    }

    /// Make what was just put in a cell as cold as outdoors, or as what was there if that's colder: the room's air, or a
    /// block that was dug out since the last sweep.
    fn chill(&mut self, p: IVec3, outdoors: f32) {
        let room = self.heated.room_temperature(p).unwrap_or(outdoors);
        self.blocks.change(&mut self.heated.blocks, p, |temperature| temperature.min(room).min(outdoors));
    }

    /// How many sections are simulated.
    #[cfg(test)]
    pub(crate) fn simulated(&self) -> usize {
        self.blocks.count()
    }

    /// Make what was just put in a cell this warm.
    fn set(&mut self, p: IVec3, temperature: f32) {
        self.blocks.change(&mut self.heated.blocks, p, |_| temperature);
    }

    /// Every simulated section, the temperatures in it, and how much of those is extra, in steps of 1/512 of a degree, for
    /// saving.
    pub(crate) fn saved<'a>(&'a self, now: &'a Heated) -> impl Iterator<Item = (IVec3, &'a [u32], Vec<i32>)> {
        self.blocks.sections.iter().map(|(&s, Section { warmth, .. })| {
            (s, &now.blocks.0[&s][..], warmth.extra.iter().map(|e| (e * EXTRA_STEPS).round() as i32).collect())
        })
    }

    /// The cells of every room with smoke in it, those where that is, and how much there is, for saving.
    pub(crate) fn saved_smoke(&self, now: &Heated) -> impl Iterator<Item = (Vec<IVec3>, Vec<IVec3>, f32)> {
        let rooms =
            self.joined_smoke(&now.rooms).into_iter().chain(self.away.iter().cloned()).filter(|r| r.smoke > 0.0);
        rooms.map(|r| (r.cells.iter().copied().collect(), r.smoke().map(|s| s.0).collect(), r.smoke))
    }

    /// Put back a room's smoke that was saved.
    pub(crate) fn restore_smoke(&mut self, cells: &[IVec3], smoky: &[IVec3], smoke: f32) {
        let cells = PlaceSet::from_iter(cells.iter().copied());
        if smoke > 0.0 && smoke <= cells.len() as f32 {
            self.away.push(Room { cells, smoky: smoky.iter().copied().collect(), smoke, ..Room::default() });
        }
    }

    /// Put back a section that was saved. Returns whether it makes sense. Older saves don't say what's extra: then what's in
    /// rooms and around fires is found again, and the rest is let go of.
    pub(crate) fn restore(&mut self, s: IVec3, temperatures: Vec<u32>, extra: &[i32]) -> bool {
        let fits = temperatures.len() == CELLS && (0..HEIGHT / SIZE).contains(&s.y);
        if fits {
            let mut extra: Vec<_> = extra.iter().map(|&e| e as f32 / EXTRA_STEPS).collect();
            extra.resize(CELLS, 0.0);
            self.heated.blocks.0.insert(settled(s), temperatures);
            self.blocks.sections.insert(settled(s), Section::new(extra));
        }
        fits
    }
}

impl World {
    /// The rooms that are simulated.
    pub fn rooms(&self) -> &[Room] {
        &self.chunks.heated.rooms
    }

    /// The one around a cell.
    pub fn room_at(&self, p: IVec3) -> Option<&Room> {
        self.chunks.heated.room_at(p)
    }

    /// How warm that is.
    pub fn room_temperature(&self, p: IVec3) -> Option<f32> {
        self.chunks.heated.room_temperature(p)
    }

    /// How warm a place is.
    pub fn temperature(&self, weather: &Weather, p: IVec3) -> f32 {
        self.chunks.temperature_by(|| weather.outdoors(p.as_vec3()), p)
    }

    /// How warm what's in each cell of a cube of `SIZE` is, along x, then y, then z. `None` is air that isn't in a room.
    pub fn warmth_in(&self, weather: &Weather, s: IVec3) -> Option<Vec<Option<f32>>> {
        let chunk = self.chunk(ChunkPos::new(s.x, s.z)).filter(|_| (0..HEIGHT / SIZE).contains(&s.y))?;
        let s = settled(s);
        let origin = s * SIZE;
        let in_here = |p: &IVec3| section_of(*p) == s;
        let mut indoors = Places::default();
        for room in self.rooms() {
            indoors.extend(room.cells.iter().copied().filter(in_here).map(|p| (p, room.temperature)));
        }
        let see = |c: IVec3| {
            let p = origin + c;
            let block = chunk.get(c.x, p.y, c.z);
            if lets_air_by(block) && !self.is_soaked_with(p, block) {
                return indoors.get(&p).copied();
            }
            Some(self.temperature(weather, p))
        };
        // `cells` goes along y, then z, then x.
        Some(cells(0, SIZE).map(|c| see(IVec3::new(c.y, c.z, c.x))).collect())
    }

    /// How thick the smoke in a cell is, 0 to 1.
    pub fn smoke_at(&self, p: IVec3) -> f32 {
        self.chunks.heated.smoke_at(p)
    }

    /// Whether smoke there chokes.
    pub(crate) fn chokes(&self, p: IVec3) -> bool {
        self.smoke_at(p) > CHOKING
    }

    /// The way that smoke from a fire goes, also outdoors: from one cell to the next, and never through anything. The second is
    /// whether it gets outdoors.
    pub fn smoke_path(&self, fire: IVec3) -> (Vec<IVec3>, bool) {
        let is_free = |p: IVec3| self.at(p).is_some_and(lets_air_by);
        let (mut way, gets_out) = self.chunks.heated.smoke_way(fire).unwrap_or((vec![fire], true));
        if !gets_out {
            return (way, false);
        }
        let out = way.pop().unwrap_or(fire);
        let outdoors = spread(out, is_free, |p| p.y >= out.y + RISE, SEARCHED);
        match outdoors.out {
            Some(top) => way.extend(outdoors.way_to(top)),
            None => way.extend((0..=RISE).map(|y| out + IVec3::Y * y).take_while(|&p| p == out || is_free(p))),
        }
        (way, true)
    }

    /// How thick smoke is in a cell, with what's only going past from a fire below, on its way out.
    pub(crate) fn smoke_passing(&self, fires: &[Fire], p: IVec3) -> f32 {
        let goes_past = |fire: &Fire| {
            let is_near = |(up, aside)| (1..=SMOKE_RISES).contains(&up) && aside <= SMOKE_GOES_ALONG;
            fire.smokes_past(self, p, SMOKE_RISES)
                || fire.smoke_to(p).is_some_and(is_near)
                    && self.smoke_path(fire.smokes).0.iter().any(|&cell| off(cell, p) == IVec3::ZERO)
        };
        self.smoke_at(p).max(if fires.iter().any(goes_past) { RISING_SMOKE } else { 0.0 })
    }

    /// Let heat pass for some seconds in the water and the ground of a chunk, and between those, the air and what's beside
    /// them.
    pub(crate) fn pass_heat(&mut self, pos: ChunkPos, weather: &Weather, heat: &Heat, seconds: f32) {
        self.change_ice(pos, weather, heat, seconds);
        self.change_ground(pos);
    }

    /// The water and the ground in a chunk get as warm as they should be by now: since some time, or if that isn't known,
    /// after all of the past.
    pub(crate) fn catch_up_heat(&mut self, pos: ChunkPos, past: &Past, from: Option<f64>) {
        self.catch_up_ice(pos, past, from);
        self.catch_up_ground(pos, past);
    }
}

impl Sim {
    /// The room that the player is in.
    pub fn room(&self) -> Option<&Room> {
        self.entities.me.here.place.and_then(|i| self.world.rooms().get(i))
    }

    /// The temperature of the air around the player.
    pub fn air(&self) -> f32 {
        self.room().map_or(self.entities.me.here.unheated, |room| room.temperature)
    }

    /// The temperature the player feels.
    pub fn felt(&self) -> f32 {
        let Here { in_water, water, radiation, rained_on, .. } = self.entities.me.here;
        if in_water { water } else { self.air() + radiation - RAIN_CHILL * rained_on }
    }

    /// Let heat pass for a while in and around rooms and fires, and tell how warm it is around the players.
    pub(crate) fn pass_heat(&mut self, dt: f32) {
        self.heat_fires(dt);
        let heads: Vec<_> = self.everyone().map(|p| p.player.head()).collect();
        let weather = self.weather();
        let warm: Vec<_> = self.warm().collect();
        let grows = self.crops.keys().copied().chain(self.world.roofed_bushes()).collect::<Vec<_>>().into_iter();
        if let Some(full) = &mut self.around.full_heat {
            full.tick(&self.around.world, &heads, grows.clone(), &warm, &weather, dt);
        }
        self.around
            .heat
            .with_heated(&mut self.around.world, |heat, world| heat.tick(world, &heads, grows, &warm, &weather, dt));
        for person in self.entities.me.all_mut() {
            let (feet, head) = (person.player.pos, person.player.head());
            self.around.heat.feel(&mut person.here, &self.around.world, feet, head, &weather);
        }
        self.warm_water();
        self.melt_ice();
        self.know_far_ground();
    }

    /// Between that, do a tick's share of what it takes.
    pub(crate) fn go_on_with_heat(&mut self) {
        let weather = self.weather();
        self.around.heat.with_heated(&mut self.around.world, |heat, world| heat.go_on(world, &weather));
        if let Some(full) = &mut self.around.full_heat {
            full.go_on(&self.around.world, &weather);
        }
    }
}

impl Setting {
    /// How warm it feels in a place, to any animal, if it's dry there.
    pub fn feels(&self, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.temperature(body.floor().as_ivec3()) + self.heat.feels_warmer(&self.world, &self.weather(), body)
    }
}

impl Sim {
    /// For a block that was just placed, or fell there. It's cold, or else digging out and placing blocks would warm a
    /// room for free.
    pub(crate) fn chill(&mut self, p: IVec3) {
        let weather = self.weather();
        let chill = |heat: &mut Heat, world: &World| {
            if world.at(p).is_some_and(Block::is_any_ice) {
                // It's always that cold while it's carried.
                heat.set(p, 0.0);
            } else if world.at(p).is_some_and(|b| !lets_air_by(b)) {
                heat.chill(p, weather.outdoors(p.as_vec3()));
            }
        };
        self.around.heat.with_heated(&mut self.around.world, chill);
        if let Some(full) = &mut self.around.full_heat {
            chill(full, &self.around.world);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::{Animal, Kind};
    use crate::jobs::Job;
    use crate::made;
    use glam::Vec3;

    /// A closed room high up in the air, 3 blocks in each direction, and its middle. It's midnight, so no sun warms it.
    fn closed() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        sim.time = 0.0;
        let middle = sim.world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 40;
        for c in cells(-2, 3) {
            let block = if c.abs().max_element() == 2 { Block::Planks } else { Block::Air };
            sim.world.set(middle + c, block);
        }
        (sim, middle)
    }

    /// How warm a place is by this.
    fn temperature(heat: &Heat, sim: &Sim, p: IVec3) -> f32 {
        heat.heated.temperature_by(&sim.world.chunks, || sim.weather().outdoors(p.as_vec3()), p)
    }

    /// Let heat pass for so many seconds, with these heads and what's warm there.
    fn pass(heat: &mut Heat, sim: &Sim, seconds: usize, heads: &[IVec3], warm: &[Warm]) {
        for _ in 0..seconds {
            heat.tick(&sim.world, heads, std::iter::empty(), warm, &sim.weather(), 1.0);
        }
    }

    #[test]
    fn a_frost_walker_cools_the_room_that_its_in() {
        let (sim, pos) = closed();
        let mut heat = Heat::default();
        let walker = Animal::at(Kind::FrostWalker, pos.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
        pass(&mut heat, &sim, 60, &[], &[walker.radiates_cold().expect("it's cold")]);
        for p in [pos, pos + IVec3::X * 2] {
            let warmer = temperature(&heat, &sim, p) - sim.weather().outdoors(p.as_vec3());
            assert!(warmer < -0.5, "{warmer}");
        }
    }

    #[test]
    fn what_an_animal_is_in_is_a_room_like_any_other_and_snow_on_it_keeps_it_warmer() {
        let (mut sim, pos) = closed();
        for in_burrow in [false, true] {
            let mut heat = Heat::default();
            pass(
                &mut heat,
                &sim,
                60,
                &[],
                &[Warm { pos, heat: 20.0, flame: None, smoke: 0.0, in_burrow, waits: false, moves: false }],
            );
            assert_eq!(heat.notes.iter().map(|n| n.heat).collect::<Vec<_>>(), [20.0]);
            let wall = pos + IVec3::X * 2;
            let warmer = |p: IVec3| temperature(&heat, &sim, p) - sim.weather().outdoors(p.as_vec3());
            assert!(warmer(pos) > warmer(wall) && warmer(wall) > 0.0, "{} and {}", warmer(pos), warmer(wall));
        }
        // The sun would warm the roof.
        sim.time = 0.5 * crate::DAY;
        let mut warmth = |snow: Block| {
            cells(-2, 3).filter(|c| c.y == 2).for_each(|c| sim.world.set(pos + c + IVec3::Y, snow));
            let mut heat = Heat::default();
            pass(
                &mut heat,
                &sim,
                600,
                &[],
                &[Warm { pos, heat: 200.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false }],
            );
            heat.heated.rooms[0].temperature
        };
        let (bare, snowed) = (warmth(Block::Air), warmth(Block::of_snow(5)));
        assert!(snowed > bare + 0.1, "{bare} {snowed}");
    }

    #[test]
    fn water_around_a_block_is_not_as_warm_as_the_room() {
        let (mut sim, pos) = closed();
        let mut heat = Heat::default();
        let feels = |sim: &Sim, heat: &Heat| temperature(&heat, &sim, pos);
        sim.world.set(pos, Block::Ladder);
        pass(
            &mut heat,
            &sim,
            60,
            &[],
            &[Warm { pos, heat: 5.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false }],
        );
        assert_eq!(Some(feels(&sim, &heat)), heat.heated.room_temperature(pos));
        sim.world.wet(pos);
        assert_eq!(feels(&sim, &heat), sim.world.unheated(&sim.weather(), pos));
    }

    #[test]
    fn a_deer_that_never_stops_walking_keeps_its_barn_as_warm_as_one_that_stands() {
        let warmth = |walks: bool| {
            let (mut sim, middle) = closed();
            let at = |x: i32| crate::Point::from((middle + IVec3::X * x).as_vec3() + glam::Vec3::new(0.5, 0.0, 0.5));
            let mut deer = crate::animals::Animal::at(crate::animals::Kind::Deer, at(0));
            deer.id = 7;
            sim.entities.animals = vec![deer].into();
            for i in 0..1200 {
                sim.ticks += Job::Heat.ticks();
                let deer = &mut sim.entities.animals[0];
                deer.hold_still();
                if walks {
                    deer.pos = at(i % 2);
                }
                sim.pass_heat(Job::Heat.seconds());
            }
            let outdoors = sim.weather().outdoors(middle.as_vec3());
            sim.world.room_temperature(middle).expect("it's a room") - outdoors
        };
        let [stands, walks] = [false, true].map(warmth);
        assert!(stands > 0.0 && (walks / stands - 1.0).abs() < 0.05, "{stands} and {walks}");
    }

    #[test]
    fn what_was_heated_is_simulated_until_it_has_cooled_down() {
        let (sim, pos) = closed();
        let mut heat = Heat::default();
        let warm = Warm { pos, heat: 50.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false };
        pass(&mut heat, &sim, 3, &[pos], &[warm]);
        assert!(!heat.blocks.sections.is_empty());
        // Nobody is there anymore, but a wall is still hot.
        (heat.heated.rooms, heat.main_rooms) = (Rooms::default(), 0);
        let wall = pos + IVec3::X * 2;
        let outdoors = sim.weather().outdoors(wall.as_vec3());
        heat.set(wall, outdoors + 40.0);
        pass(&mut heat, &sim, 65, &[], &[]);
        assert!(heat.blocks.sections.contains_key(&section_of(wall)));
        cells(-2, 3).for_each(|c| heat.set(pos + c, outdoors));
        pass(&mut heat, &sim, 65, &[], &[]);
        assert!(heat.blocks.sections.is_empty());
    }

    #[test]
    fn where_heat_makes_no_noticeable_difference_only_the_room_is_simulated() {
        let (sim, pos) = closed();
        let simulated = |heat: f32| {
            let warm = Warm { pos, heat, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false };
            let mut heat = Heat::default();
            pass(&mut heat, &sim, 60, &[], &[warm]);
            (heat.heated.rooms.len(), !heat.blocks.sections.is_empty())
        };
        assert_eq!((simulated(1.0), simulated(20.0)), ((1, false), (1, true)));
    }

    /// A closed room, and others like it in a row, with doors between them, of which these are open.
    fn row(doors: &[bool]) -> (Sim, Vec<IVec3>) {
        let (mut sim, first) = closed();
        if doors.len() > 8 {
            // That's past the land that's there.
            sim.world.prepare(first.x + 4 * doors.len() as i32, first.z);
        }
        let rooms: Vec<_> = (0..=doors.len() as i32).map(|i| first + IVec3::X * 4 * i).collect();
        for (&room, is_open) in rooms[1..].iter().zip(doors) {
            for c in cells(-2, 3) {
                let block = if c.abs().max_element() == 2 { Block::Planks } else { Block::Air };
                sim.world.set(room + c, block);
            }
            let door = if *is_open { [Block::OpenDoor, Block::OpenDoorTop] } else { [Block::Door, Block::DoorTop] };
            (-1..1).zip(door).for_each(|(y, block)| sim.world.set(room + IVec3::new(-2, y, 0), block));
        }
        (sim, rooms)
    }

    #[test]
    fn heat_goes_through_open_doors_from_room_to_room() {
        let warmth = |doors: &[bool]| {
            let (sim, rooms) = row(doors);
            let warm = Warm {
                pos: rooms[0],
                heat: 200.0,
                flame: None,
                smoke: 0.0,
                in_burrow: false,
                waits: false,
                moves: false,
            };
            let mut heat = Heat::default();
            pass(&mut heat, &sim, 120, &rooms[..1], &[warm]);
            let outdoors = sim.weather().outdoors(rooms[0].as_vec3());
            let warmer = |&p: &IVec3| heat.heated.room_temperature(p).map_or(0.0, |t| t - outdoors);
            rooms.iter().map(warmer).collect::<Vec<_>>()
        };
        let (shut, open) = (warmth(&[false, false]), warmth(&[true, true]));
        println!("{shut:?} {open:?}");
        assert!(shut[0] > open[0] + 1.0 && open[1] > shut[1] + 2.0, "{shut:?} {open:?}");
        assert!(open[0] > open[1] && open[1] > open[2] && open[2] > shut[2] + 0.5, "{shut:?} {open:?}");
    }

    #[test]
    fn smoke_does_not_come_and_go_in_a_house_too_big_for_it() {
        // 12 rooms, 5 blocks high. Not all of them are simulated, and those that are would fit.
        let (mut sim, rooms) = row(&[true; 11]);
        for &room in &rooms {
            for c in cells(-2, 5).filter(|c| c.x < 3 && c.z < 3 && c.y > 1) {
                let is_wall = c.x.abs() == 2 || c.z.abs() == 2 || c.y == 4;
                sim.world.set(room + c, if is_wall { Block::Planks } else { Block::Air });
            }
        }
        let warm =
            Warm { pos: rooms[0], heat: 0.0, flame: None, smoke: 1.0, in_burrow: false, waits: false, moves: false };
        let mut heat = Heat::default();
        for _ in 0..6 {
            pass(&mut heat, &sim, 1, &rooms[..1], &[warm]);
            let size: usize = heat.heated.rooms.iter().map(|room| room.cells.len()).sum();
            assert!((400..rooms::MAX_ROOM).contains(&size), "{size}");
            assert!(heat.heated.rooms.iter().all(|room| room.smoke == 0.0));
            assert!(heat.heated.smoke_way(rooms[0]).is_none());
        }
    }

    #[test]
    fn smoke_goes_through_open_doors_as_if_there_were_none() {
        let smoke = |doors: &[bool], chimney: bool| {
            let (mut sim, rooms) = row(doors);
            if chimney {
                (2..40).for_each(|y| sim.world.set(rooms[1] + IVec3::Y * y, Block::Air));
            }
            let warm = Warm {
                pos: rooms[0],
                heat: 0.0,
                flame: None,
                smoke: 2.0,
                in_burrow: false,
                waits: false,
                moves: false,
            };
            let mut heat = Heat::default();
            pass(&mut heat, &sim, 100, &rooms[..1], &[warm]);
            rooms.iter().map(|&p| heat.heated.room_at(p).map_or(0.0, |r| r.smoke)).collect::<Vec<_>>()
        };
        let shut = smoke(&[false], false);
        assert!(shut[0] > 26.0 && shut[1] == 0.0, "{shut:?}");
        let full = smoke(&[true], false);
        assert!(full.iter().all(|&s| s > 26.0), "{full:?}");
        // It gets out of the chimney of the second, and leaves what's over the doors.
        let out = smoke(&[true, true], true);
        assert!(out[0] < 12.0 && out[1] < 2.0 && out[2] < 1.0, "{out:?}");
    }

    #[test]
    fn a_cellar_with_ice_in_it_stays_cold_with_nobody_there() {
        let (mut sim, pos) = closed();
        // At night, so that the sun on its roof doesn't warm it.
        while sim.weather().outdoors(pos.as_vec3()) < 10.0 || sim.weather().at(pos.as_vec3()).sun > 0.0 {
            sim.time += 0.1 * crate::DAY;
            assert!(sim.time < crate::climate::YEAR, "there's a summer");
        }
        cells(-1, 2).filter(|c| c.y < 0).for_each(|c| sim.world.set(pos + c, Block::IceBlock));
        let mut heat = Heat::default();
        pass(&mut heat, &sim, 120, &[pos], &[]);
        pass(&mut heat, &sim, 300, &[], &[]);
        let room = heat.heated.room_temperature(pos).expect("it's still simulated");
        assert!(room < sim.weather().outdoors(pos.as_vec3()) - 0.5, "{room}");
    }

    #[test]
    fn a_body_warms_a_big_room_as_much_as_if_it_had_always_been_simulated() {
        let mut sim = made::sim(1, 2);
        sim.time = 0.0;
        let pos = sim.world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 40;
        for c in cells(-5, 5).filter(|c| (-2..3).contains(&c.y)) {
            let is_wall = c.y == -2 || c.y == 2 || [c.x, c.z].iter().any(|&i| i == -5 || i == 4);
            sim.world.set(pos + c, if is_wall { Block::Planks } else { Block::Air });
        }
        let body =
            Warm { pos, heat: PLAYER_HEAT, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false };
        let warmth = |simulated: &[IVec3]| {
            let mut heat = Heat::default();
            heat.blocks.cover(&mut heat.heated.blocks, &sim.world, &[], simulated, &[], &[], &sim.weather());
            pass(&mut heat, &sim, 200, &[pos], &[body]);
            heat.notes[0].extra
        };
        let (from_cold, always) = (warmth(&[]), warmth(&[pos]));
        assert!(from_cold > 0.4 && (from_cold / always - 1.0).abs() < 0.1, "{from_cold} {always}");
    }

    #[test]
    fn the_sun_warms_a_shed_through_its_roof() {
        let (mut sim, pos) = closed();
        cells(-2, 3).filter(|c| c.y == 2).for_each(|c| sim.world.set(pos + c + IVec3::Y, Block::Planks));
        let mut hours = (0..24 * 24).map(|h| Weather::new(1, f64::from(h) / 24.0 * crate::DAY));
        let weather = hours.find(|w| w.at(pos.as_vec3()).sun > 10.0).expect("there's a sunny day");
        let mut heat = Heat::default();
        for _ in 0..1200 {
            // Something grows there, and nothing gives off heat.
            heat.tick(&sim.world, &[], [pos].into_iter(), &[], &weather, 1.0);
        }
        let warmer = heat.heated.room_temperature(pos).expect("it's a room") - weather.outdoors(pos.as_vec3());
        assert!(warmer > 1.0, "{warmer}");
        assert!(heat.heated.blocks.at(pos + IVec3::Y * 2).is_some(), "its roof is simulated");
    }

    #[test]
    fn older_saves_that_do_not_say_what_is_extra_keep_only_what_is_heated() {
        let (sim, pos) = closed();
        let far = section_of(pos) - IVec3::Y * 2;
        let mut heat = Heat::default();
        for s in [section_of(pos), far] {
            assert!(heat.restore(s, vec![taiga_chunks::chunk_manager::heated::pack(15.0); CELLS], &[]));
        }
        let warm = Warm { pos, heat: 50.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false };
        pass(&mut heat, &sim, 3, &[], &[warm]);
        assert!(heat.heated.room_temperature(pos).expect("it's a room") > 10.0, "it's still as warm as it was");
        pass(&mut heat, &sim, 65, &[], &[warm]);
        let sections = &heat.blocks.sections;
        assert!(sections.contains_key(&section_of(pos)) && !sections.contains_key(&far));
    }

    #[test]
    fn what_is_extra_is_how_much_warmer_it_is_than_if_nothing_were_heated() {
        let (sim, pos) = closed();
        let mut heat = Heat::default();
        let warm = Warm { pos, heat: 200.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false };
        let is_right = |heat: &Heat| {
            for c in cells(-2, 3) {
                let p = pos + c;
                let warmer = heat.heated.blocks.at(p).expect("it's simulated") - sim.world.unheated(&sim.weather(), p);
                let extra = heat.blocks.extra_at(p);
                // Temperatures are kept in steps, which adds up.
                assert!((warmer - extra).abs() < 0.2, "{c}: {warmer} {extra}");
            }
        };
        pass(&mut heat, &sim, 600, &[], &[warm]);
        assert!(heat.notes[0].extra > 10.0);
        is_right(&heat);
        // Also as it cools down, and after it's saved.
        pass(&mut heat, &sim, 100, &[], &[]);
        is_right(&heat);
        let mut again = Heat::default();
        for (s, temperatures, extra) in heat.saved(&heat.heated) {
            assert!(again.restore(s, temperatures.to_vec(), &extra));
        }
        is_right(&again);
    }

    #[test]
    fn it_comes_to_the_same_however_much_of_it_each_tick_does() {
        let (sim, pos) = closed();
        let warm = [Warm { pos, heat: 50.0, flame: None, smoke: 0.0, in_burrow: false, waits: false, moves: false }];
        let after = |ticks: usize| {
            let mut heat = Heat::default();
            for _ in 0..5 {
                pass(&mut heat, &sim, 1, &[], &warm);
                (0..ticks).for_each(|_| heat.go_on(&sim.world, &sim.weather()));
            }
            heat.finish(&sim.world, &sim.weather());
            let mut all: Vec<_> = heat
                .saved(&heat.heated)
                .map(|(s, temperatures, extra)| (s.to_array(), temperatures.to_vec(), extra))
                .collect();
            all.sort();
            (all, heat.heated.rooms[0].temperature)
        };
        let at_once = after(0);
        assert!(at_once == after(3) && at_once == after(100));
        let mut heat = Heat::default();
        pass(&mut heat, &sim, 3, &[], &warm);
        // What's put there meanwhile stays that cold.
        let wall = pos + IVec3::X * 2;
        (0..100).for_each(|_| heat.go_on(&sim.world, &sim.weather()));
        heat.set(wall, -30.0);
        heat.finish(&sim.world, &sim.weather());
        assert_eq!(heat.heated.blocks.at(wall), Some(-30.0));
    }
}
