//! How warm it is. What holds heat passes it to what it touches, all by one rule (`passing.rs`). What holds it is simulated
//! as closely as it matters:
//!
//! - Near rooms and fires, every block has its own temperature (`blocks.rs`), and the air in a room has one (`rooms.rs`).
//!   Outdoors, that's up to the weather (`climate.rs`), however much heat goes into it.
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
//! - `Heat::temperature`, or `Sim::temperature`, is how warm a place is, whichever of them it's up to. Everything goes by
//!   that.

mod blocks;
mod flames;
mod ground;
mod passing;
pub mod report;
mod rooms;
mod sideways;
mod water;

pub(crate) use flames::{FIRE_HEAT, PLAYER_HEAT, TORCH_HEAT};
pub(crate) use ground::{Far, Ground};
pub use passing::lets_air_by;
pub(crate) use passing::{AIR_RESISTANCE, SIDES, WATER_MASS};
pub use rooms::{Room, Spread, spread};
pub(crate) use rooms::{Rooms, is_indoors, is_same_wall};
pub(crate) use water::snow_on_ice;
pub use water::{DEEPEST, PastAir, Water};
pub(crate) use water::{MELTING, UNFROZEN, loses};

use crate::chunk::{HEIGHT, SIZE};
use crate::fires::Fire;
use crate::hash::HashMap;
use crate::places::{PlaceSet, Places};
use crate::snow::Past;
use crate::{BODY, Block, ChunkPos, Point, Sim, Weather, World};
use blocks::{Blocks, CELLS, SWEEP, Section, cells, section_of, settled};
use flames::{Flame, Hits, RADIATED};
use glam::IVec3;
use passing::material;
use rooms::{Found, Surveys, behind_walls};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Nothing gets colder than this.
const ABSOLUTE_ZERO: f32 = -273.15;
/// Thicker smoke than this chokes, where 1 is the thickest.
const CHOKING: f32 = 0.5;
/// How thick the smoke that rises from a fire is, and how high it stays that thick, in blocks.
const RISING_SMOKE: f32 = 0.5;
const SMOKE_RISES: i32 = 4;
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
}

/// How warm it is where a player is, and why.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Here {
    /// Their room, in `Heat::rooms`.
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
pub struct Heat {
    /// Those with players, or anything else that gives off heat, in them, and those still warm from that.
    rooms: Rooms,
    /// How many of those there are. The rest are behind their walls, which heat gets through, so they're found again
    /// for each sweep, from a cell in each.
    main_rooms: usize,
    /// The cells of all rooms.
    in_rooms: Places<IVec3, usize>,
    behind: Vec<IVec3>,
    blocks: Blocks,
    /// Where the player is.
    pub here: Here,
    flames: Vec<Flame>,
    /// What those hit in the last few sweeps, on average, and how many there were since that was last empty.
    hits: Hits,
    sweeps: u32,
    /// The heat that blocks, ice and snow got from that, per second.
    caught: Places<IVec3, f32>,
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
            rooms: Rooms::default(),
            main_rooms: 0,
            in_rooms: Places::default(),
            behind: Vec::new(),
            blocks: Blocks::default(),
            here: Here::default(),
            flames: Vec::new(),
            hits: HashMap::default(),
            sweeps: 0,
            caught: Places::default(),
            sheltered: Vec::new(),
            unswept: 0.0,
            surveys: Surveys::default(),
            away: Vec::new(),
        }
    }
}

impl Heat {
    pub(crate) fn shared_rooms(&self) -> &Rooms {
        &self.rooms
    }

    /// What a server told. The rooms come first, as it says which of them the player is in.
    pub(crate) fn learn(&mut self, rooms: Option<Rooms>, here: Option<Here>) {
        self.rooms = rooms.unwrap_or(std::mem::take(&mut self.rooms));
        self.here = here.unwrap_or(self.here);
    }

    /// The one the player is in.
    pub fn room(&self) -> Option<&Room> {
        self.here.place.and_then(|i| self.rooms.get(i))
    }

    /// The player goes. There are other rooms by the time they're back.
    pub(crate) fn leave_room(&mut self) {
        self.here.place = None;
    }

    /// Those that are simulated.
    pub fn rooms(&self) -> &[Room] {
        &self.rooms
    }

    /// The simulated room around a cell.
    pub fn room_at(&self, p: IVec3) -> Option<&Room> {
        self.rooms.iter().find(|r| r.cells.contains(&p))
    }

    /// How thick the smoke in a cell is, 0 to 1.
    pub fn smoke_at(&self, p: IVec3) -> f32 {
        let room = self.room_at(p).filter(|r| r.smoky.contains(&p));
        room.map_or(0.0, |r| r.thickness()[&p.y])
    }

    /// The same, with what's only rising past from a fire below.
    pub(crate) fn smoke_passing(&self, world: &World, fires: &[Fire], p: IVec3) -> f32 {
        let over_fire = fires.iter().any(|fire| fire.smokes_past(world, p, SMOKE_RISES));
        self.smoke_at(p).max(if over_fire { RISING_SMOKE } else { 0.0 })
    }

    /// Whether smoke there chokes.
    pub(crate) fn chokes(&self, p: IVec3) -> bool {
        self.smoke_at(p) > CHOKING
    }

    /// How warm the room around a cell is, if it's one that's simulated.
    pub fn room_temperature(&self, p: IVec3) -> Option<f32> {
        self.room_at(p).map(|r| r.temperature)
    }

    /// The temperature of the air around the player.
    pub fn air(&self) -> f32 {
        self.room().map_or(self.here.unheated, |room| room.temperature)
    }

    /// The temperature the player feels.
    pub fn felt(&self) -> f32 {
        let Here { in_water, water, radiation, rained_on, .. } = self.here;
        if in_water { water } else { self.air() + radiation - RAIN_CHILL * rained_on }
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
        let left: Vec<_> = self.rooms[..self.main_rooms]
            .iter()
            .filter_map(|r| {
                let air = |p: &IVec3| world.at(*p).is_some_and(|b| material(b).is_none());
                let p = r.cells.iter().copied().find(air)?;
                ((r.temperature - world.unheated(weather, p)).abs() > 1.0).then_some(p)
            })
            .collect();
        let smoky = self.smoky_rooms(world);
        let surveys = &mut self.surveys;
        surveys.pass();
        let mut found = Found::default();
        for &head in heads {
            found.add(surveys, world, head);
        }
        self.flames.clear();
        let flames = warm.iter().filter_map(|w| Some(Flame { at: w.flame?, radiates: RADIATED * w.heat }));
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
                room.heat += w.heat * if w.flame.is_some() { 1.0 - RADIATED } else { 1.0 };
                if w.smoke > 0.0 {
                    room.add_smoke(w.pos, w.smoke);
                }
            } else if w.flame.is_some() && w.heat.abs() > TORCH_HEAT {
                // Torches hardly matter to what's around them.
                open_fires.push(w.pos);
            }
        }
        self.unswept += dt;
        if self.unswept >= SWEEP {
            self.sheltered = grows.filter(|&p| world.at(p).is_some()).collect();
        }
        self.sheltered.retain(|&p| found.add(surveys, world, p).is_some());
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
        self.in_rooms = found.of;
        let mut rooms = found.rooms;
        if self.unswept >= SWEEP {
            self.blocks.finish(world, weather);
        }
        // A player notices those.
        let fires = warm.iter().filter(|w| w.flame.is_some()).map(|w| w.pos);
        let at_once: Vec<_> = heads.iter().copied().chain(fires).collect();
        self.blocks.cover(world, &rooms, &open_fires, &at_once, weather);
        for room in &mut rooms {
            // The air that was already in a room keeps its temperature; the rest came from outside.
            let air = |&p: &IVec3| self.blocks.at(p).unwrap_or_else(|| world.unheated(weather, p));
            room.temperature = room.cells.iter().map(air).sum::<f32>() / room.cells.len() as f32;
            // So does its smoke.
            room.smoke = smoky.iter().map(|old| old.smoke_for(world, room)).sum();
            room.fill(smoky.iter().flat_map(|old| old.smoky.iter().copied()), dt);
        }
        if self.unswept >= SWEEP {
            self.unswept -= SWEEP;
            let airs = self.shine(world);
            let [sunlit, sunny_airs] = self.shine_sun(world, weather);
            for (p, heat) in airs.into_iter().chain(sunny_airs) {
                if let Some(room) = rooms.iter_mut().find(|r| r.cells.contains(&p)) {
                    room.heat += heat;
                }
            }
            self.blocks.sweep(world, &mut rooms, &[&self.caught, &sunlit], weather);
        }
        self.rooms = Rooms(Arc::new(rooms));
    }

    /// What smoke there was in rooms, and where, if their land is there. The rest is kept for when it is.
    fn smoky_rooms(&mut self, world: &World) -> Vec<Room> {
        let all = std::mem::take(&mut self.away).into_iter();
        let now = self.rooms.iter().filter(|r| r.smoke > 0.0).map(Room::only_smoke);
        let (there, away): (Vec<_>, Vec<_>) = all.chain(now).partition(|r| r.is_there(world));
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
    pub(crate) fn feel(&mut self, world: &World, feet: Point, head: IVec3, weather: &Weather) {
        let place = self.rooms.iter().position(|r| r.cells.contains(&head));
        let (outdoors, unheated) = (weather.outdoors(head.as_vec3()), world.unheated(weather, head));
        let radiation = self.feels_warmer(world, weather, feet + BODY);
        self.here = Here { place, outdoors, unheated, radiation, ..self.here };
    }

    /// Make what was just put in a cell as cold as outdoors, or as what was there if that's colder: the room's air, or a
    /// block that was dug out since the last sweep.
    fn chill(&mut self, p: IVec3, outdoors: f32) {
        let room = self.room_temperature(p).unwrap_or(outdoors);
        self.blocks.change(p, |temperature| temperature.min(room).min(outdoors));
    }

    /// Make what was just put in a cell this warm.
    fn set(&mut self, p: IVec3, temperature: f32) {
        self.blocks.change(p, |_| temperature);
    }

    /// How warm a place is.
    pub fn temperature(&self, world: &World, weather: &Weather, p: IVec3) -> f32 {
        self.temperature_by(world, || weather.outdoors(p.as_vec3()), p)
    }

    /// The same, by how warm it is outdoors there.
    pub(crate) fn temperature_by(&self, world: &World, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        let known = match world.at(p) {
            Some(block) if block.is_water() || world.is_soaked_with(p, block) => None,
            Some(block) if !lets_air_by(block) => self.blocks.at(p),
            _ => self.room_temperature(p),
        };
        known.unwrap_or_else(|| world.unheated_by(outdoors, p))
    }

    /// How warm what's in each cell of a cube of `SIZE` is, along x, then y, then z. `None` is air that isn't in a room.
    pub fn seen(&self, world: &World, weather: &Weather, s: IVec3) -> Option<Vec<Option<f32>>> {
        let chunk = world.chunk(ChunkPos::new(s.x, s.z)).filter(|_| (0..HEIGHT / SIZE).contains(&s.y))?;
        let s = settled(s);
        let origin = s * SIZE;
        let in_here = |p: &IVec3| section_of(*p) == s;
        let mut indoors = Places::default();
        for room in self.rooms.iter() {
            indoors.extend(room.cells.iter().copied().filter(in_here).map(|p| (p, room.temperature)));
        }
        let see = |c: IVec3| {
            let p = origin + c;
            let block = chunk.get(c.x, p.y, c.z);
            if lets_air_by(block) && !world.is_soaked_with(p, block) {
                return indoors.get(&p).copied();
            }
            Some(self.temperature(world, weather, p))
        };
        // `cells` goes along y, then z, then x.
        Some(cells(0, SIZE).map(|c| see(IVec3::new(c.y, c.z, c.x))).collect())
    }

    /// Every simulated section, and the temperatures in it, for saving.
    pub(crate) fn saved(&self) -> impl Iterator<Item = (IVec3, &[u32])> {
        self.blocks.sections.iter().map(|(&s, section)| (s, &section.temperatures[..]))
    }

    /// The cells of every room with smoke in it, those where that is, and how much there is, for saving.
    pub(crate) fn saved_smoke(&self) -> impl Iterator<Item = (Vec<IVec3>, Vec<IVec3>, f32)> {
        let rooms = self.rooms.iter().chain(&self.away).filter(|r| r.smoke > 0.0);
        rooms.map(|r| (r.cells.iter().copied().collect(), r.smoke().map(|s| s.0).collect(), r.smoke))
    }

    /// Put back a room's smoke that was saved.
    pub(crate) fn restore_smoke(&mut self, cells: &[IVec3], smoky: &[IVec3], smoke: f32) {
        let cells = PlaceSet::from_iter(cells.iter().copied());
        if smoke > 0.0 && smoke <= cells.len() as f32 {
            self.away.push(Room { cells, smoky: smoky.iter().copied().collect(), smoke, ..Room::default() });
        }
    }

    /// Put back a section that was saved. Returns whether it makes sense.
    pub(crate) fn restore(&mut self, s: IVec3, temperatures: Vec<u32>) -> bool {
        let fits = temperatures.len() == CELLS && (0..HEIGHT / SIZE).contains(&s.y);
        if fits {
            self.blocks.sections.insert(settled(s), Section { temperatures, unused: 0 });
        }
        fits
    }
}

impl World {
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
    /// Let heat pass for a while in and around rooms and fires, and tell how warm it is around the players.
    pub(crate) fn pass_heat(&mut self, dt: f32) {
        let heads: Vec<_> = self.everyone().map(|p| p.player.head()).collect();
        let weather = self.weather();
        let warm: Vec<_> = self.warm().collect();
        let grows = self.crops.keys().copied().chain(self.world.roofed_bushes()).collect::<Vec<_>>().into_iter();
        self.heat.tick(&self.world, &heads, grows, &warm, &weather, dt);
        self.each(|sim| sim.heat.feel(&sim.world, sim.player.pos, sim.player.head(), &weather));
        self.warm_water();
        self.melt_ice();
        self.know_far_ground();
    }

    /// Between that, do a tick's share of what it takes.
    pub(crate) fn go_on_with_heat(&mut self) {
        let weather = self.weather();
        self.heat.blocks.go_on(&self.world, &weather);
    }

    /// How warm it feels in a place, to any animal, if it's dry there.
    pub fn feels(&self, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.temperature(body.floor().as_ivec3()) + self.heat.feels_warmer(&self.world, &self.weather(), body)
    }

    /// For a block that was just placed, or fell there. It's cold, or else digging out and placing blocks would warm a
    /// room for free.
    pub(crate) fn chill(&mut self, p: IVec3) {
        if self.world.at(p).is_some_and(Block::is_any_ice) {
            // It's always that cold while it's carried.
            self.heat.set(p, 0.0);
        } else if self.world.at(p).is_some_and(|b| !lets_air_by(b)) {
            self.heat.chill(p, self.weather().outdoors(p.as_vec3()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made;

    /// A closed room high up in the air, 3 blocks in each direction, and its middle.
    fn closed() -> (Sim, IVec3) {
        let mut sim = made::sim(1, 2);
        let middle = sim.world.prepare(8, 8).floor().as_ivec3() + IVec3::Y * 40;
        for c in cells(-2, 3) {
            let block = if c.abs().max_element() == 2 { Block::Planks } else { Block::Air };
            sim.world.set(middle + c, block);
        }
        (sim, middle)
    }

    /// Let heat pass for so many seconds, with these heads and what's warm there.
    fn pass(heat: &mut Heat, sim: &Sim, seconds: usize, heads: &[IVec3], warm: &[Warm]) {
        for _ in 0..seconds {
            heat.tick(&sim.world, heads, std::iter::empty(), warm, &sim.weather(), 1.0);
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
                &[Warm { pos, heat: 5.0, flame: None, smoke: 0.0, in_burrow, waits: false }],
            );
            assert_eq!(heat.rooms().iter().map(|r| r.heat).collect::<Vec<_>>(), [5.0]);
            let wall = pos + IVec3::X * 2;
            let warmer =
                |p: IVec3| heat.temperature(&sim.world, &sim.weather(), p) - sim.weather().outdoors(p.as_vec3());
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
                1500,
                &[],
                &[Warm { pos, heat: 200.0, flame: None, smoke: 0.0, in_burrow: false, waits: false }],
            );
            heat.rooms()[0].temperature
        };
        let (bare, snowed) = (warmth(Block::Air), warmth(Block::of_snow(5)));
        assert!(snowed > bare + 0.1, "{bare} {snowed}");
    }

    #[test]
    fn water_around_a_block_is_not_as_warm_as_the_room() {
        let (mut sim, pos) = closed();
        let mut heat = Heat::default();
        let feels = |sim: &Sim, heat: &Heat| heat.temperature(&sim.world, &sim.weather(), pos);
        sim.world.set(pos, Block::Ladder);
        pass(
            &mut heat,
            &sim,
            60,
            &[],
            &[Warm { pos, heat: 5.0, flame: None, smoke: 0.0, in_burrow: false, waits: false }],
        );
        assert_eq!(Some(feels(&sim, &heat)), heat.room_temperature(pos));
        sim.world.wet(pos);
        assert_eq!(feels(&sim, &heat), sim.world.unheated(&sim.weather(), pos));
    }

    #[test]
    fn a_deer_that_never_stops_walking_keeps_its_barn_as_warm_as_one_that_stands() {
        let warmth = |walks: bool| {
            let (mut sim, middle) = closed();
            let at = |x: i32| crate::Point::from((middle + IVec3::X * x).as_vec3() + glam::Vec3::new(0.5, 0.0, 0.5));
            let mut deer = crate::animals::Animal::at(crate::animals::Kind::Deer, at(0));
            deer.tag = 7;
            sim.animals.all = vec![deer];
            for i in 0..1200 {
                sim.ticks += crate::HEAT_TICKS;
                let deer = &mut sim.animals.all[0];
                deer.previous_pos = deer.pos;
                if walks {
                    deer.pos = at(i % 2);
                }
                sim.pass_heat(crate::HEAT_TICKS as f32 * crate::TICK);
            }
            let outdoors = sim.weather().outdoors(middle.as_vec3());
            sim.heat.room_temperature(middle).expect("it's a room") - outdoors
        };
        let [stands, walks] = [false, true].map(warmth);
        assert!(stands > 0.0 && (walks / stands - 1.0).abs() < 0.05, "{stands} and {walks}");
    }

    #[test]
    fn what_was_heated_is_simulated_until_it_has_cooled_down() {
        let (sim, pos) = closed();
        let mut heat = Heat::default();
        pass(&mut heat, &sim, 1, &[pos], &[]);
        assert!(heat.blocks.sections.len() > 1);
        // Nobody is there anymore, but a wall is still hot.
        (heat.rooms, heat.main_rooms) = (Rooms::default(), 0);
        let wall = pos + IVec3::X * 2;
        let outdoors = sim.weather().outdoors(wall.as_vec3());
        heat.set(wall, outdoors + 40.0);
        pass(&mut heat, &sim, 65, &[], &[]);
        assert_eq!(heat.blocks.sections.keys().collect::<Vec<_>>(), [&section_of(wall)]);
        cells(-2, 3).for_each(|c| heat.set(pos + c, outdoors));
        pass(&mut heat, &sim, 65, &[], &[]);
        assert!(heat.blocks.sections.is_empty());
    }

    #[test]
    fn it_comes_to_the_same_however_much_of_it_each_tick_does() {
        let (sim, pos) = closed();
        let warm = [Warm { pos, heat: 50.0, flame: None, smoke: 0.0, in_burrow: false, waits: false }];
        let after = |ticks: usize| {
            let mut heat = Heat::default();
            for _ in 0..5 {
                pass(&mut heat, &sim, 1, &[], &warm);
                (0..ticks).for_each(|_| heat.blocks.go_on(&sim.world, &sim.weather()));
            }
            heat.blocks.finish(&sim.world, &sim.weather());
            let mut all: Vec<_> = heat.saved().map(|(s, temperatures)| (s.to_array(), temperatures.to_vec())).collect();
            all.sort();
            (all, heat.rooms()[0].temperature)
        };
        let at_once = after(0);
        assert!(at_once == after(3) && at_once == after(100));
        let mut heat = Heat::default();
        pass(&mut heat, &sim, 1, &[], &warm);
        // What's put there meanwhile stays that cold.
        let wall = pos + IVec3::X * 2;
        (0..100).for_each(|_| heat.blocks.go_on(&sim.world, &sim.weather()));
        heat.set(wall, -30.0);
        heat.blocks.finish(&sim.world, &sim.weather());
        assert_eq!(heat.blocks.at(wall), Some(-30.0));
    }
}
