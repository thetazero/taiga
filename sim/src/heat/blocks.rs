//! The heat of blocks around rooms and fires, each with its own temperature. Once a second, a sweep passes heat between all of
//! them. That's too much for one tick, so each does a share of it, going by how warm everything was when the sweep began. What
//! comes of it only counts once all of that is done, so it's the same as if it were done at once.

use super::ABSOLUTE_ZERO;
use super::passing::{AIR_RESISTANCE, material, passes, under_snow};
use super::rooms::Room;
use crate::chunk::{HEIGHT, SIZE, all_columns};
use crate::hash::{HashMap, HashSet};
use crate::places::Places;
use crate::torus::{off, settle_chunk};
use crate::{Block, ChunkPos, Weather, World};
use glam::IVec3;

/// Seconds between sweeps over the blocks.
pub(super) const SWEEP: f32 = 1.0;
/// How far around rooms blocks are simulated, at least, and for how many sweeps after there's no room.
pub(super) const MARGIN: i32 = 5;
const KEPT: u32 = 1000;
/// Over how many ticks a sweep is spread. It has to be done before the next.
const SPREAD: usize = 50;
/// How many sweeps there are between looking whether one that's near no room is as warm by now as if it had never been, give
/// or take so many degrees. Then it isn't kept. Trees are up to about 5 degrees behind the weather by themselves.
const LOOKS: u32 = 60;
const SETTLED: f32 = 5.0;

/// A temperature as it's stored: in steps of 1/512 of a degree, from -64 degrees. What's colder is less than 0, as an `i32`.
pub(super) fn pack(temperature: f32) -> u32 {
    // Quicker than `round`, for what's over 0.
    const OVER: f32 = 256.0;
    (((temperature.max(ABSOLUTE_ZERO) + 64.0 + OVER) * 512.0 + 0.5) as i32 - OVER as i32 * 512) as u32
}

pub(super) fn unpack(stored: u32) -> f32 {
    stored as i32 as f32 / 512.0 - 64.0
}

/// The temperature of everything in a cube of `SIZE`. Where there's air, what that was in the last sweep.
pub(super) struct Section {
    pub(super) temperatures: Vec<u32>,
    /// Sweeps since it was last near a room.
    pub(super) unused: u32,
}

impl Section {
    /// Whether nothing in it is warmer or colder than if nothing had ever heated it.
    fn is_settled(&self, world: &World, weather: &Weather, s: IVec3) -> bool {
        let is_usual = |p: IVec3| (unpack(self.temperatures[index(p)]) - world.unheated(weather, p)).abs() < SETTLED;
        // What isn't loaded can't be told.
        let is_there = world.chunk(ChunkPos::new(s.x, s.z)).is_some();
        let holds = |p: IVec3| world.at(p).is_some_and(|b| material(b).is_some());
        is_there && cells(0, SIZE).map(|c| s * SIZE + c).filter(|p| holds(*p)).all(is_usual)
    }
}

pub(super) const CELLS: usize = (SIZE * SIZE * SIZE) as usize;

pub(super) fn section_of(p: IVec3) -> IVec3 {
    settled(p.div_euclid(IVec3::splat(SIZE)))
}

pub(super) fn settled(section: IVec3) -> IVec3 {
    let pos = settle_chunk(ChunkPos::new(section.x, section.z));
    IVec3::new(pos.x, section.y, pos.z)
}

pub(super) fn index(p: IVec3) -> usize {
    let p = p.rem_euclid(IVec3::splat(SIZE));
    ((p.x * SIZE + p.z) * SIZE + p.y) as usize
}

/// All cells of a cube from `from` up to `to`, without it.
pub(super) fn cells(from: i32, to: i32) -> impl Iterator<Item = IVec3> {
    let along = move || from..to;
    along().flat_map(move |x| along().flat_map(move |z| along().map(move |y| IVec3::new(x, y, z))))
}

/// The heat of blocks, wherever it's simulated.
#[derive(Default)]
pub(super) struct Blocks {
    /// By where they are in the middle of the world, counted in sections.
    pub(super) sections: HashMap<IVec3, Section>,
    sweep: Sweep,
}

/// A sweep that's under way. Everything in it is by section.
#[derive(Default)]
struct Sweep {
    /// Those whose turn is still to come, and how many have it in each tick.
    left: Vec<IVec3>,
    share: usize,
    /// What the temperatures in the others become.
    done: HashMap<IVec3, Vec<u32>>,
    /// The heat that blocks get from flames and from the sun, per second.
    gains: HashMap<IVec3, Vec<(usize, f32)>>,
    /// The cells of rooms in it and right beside it, and how warm they are.
    airs: HashMap<IVec3, Vec<(IVec3, f32)>>,
}

/// How many sections that nobody waits for begin to be simulated each time that heat goes on, every `HEAT_TICKS`. Working out
/// how warm all of one is takes long.
const NEW: usize = 2;

/// A section, and the cells around it.
const PADDED: i32 = SIZE + 2;

fn padded(p: IVec3) -> usize {
    (((p.x + 1) * PADDED + p.z + 1) * PADDED + p.y + 1) as usize
}

/// The cells of a section, and those around it, as a sweep sees them.
struct Grid {
    /// Heat it takes to warm each by a degree. Air and water have no end of it, as what becomes of those isn't up to sweeps.
    mass: Vec<f32>,
    /// What each keeps in, from its middle to its faces.
    resistance: Vec<f32>,
    temperature: Vec<f32>,
}

impl Default for Grid {
    fn default() -> Self {
        let all = |value: f32| vec![value; PADDED.pow(3) as usize];
        Self { mass: all(f32::INFINITY), resistance: all(AIR_RESISTANCE), temperature: all(0.0) }
    }
}

impl Grid {
    fn set(&mut self, c: IVec3, mass: f32, resistance: f32, temperature: f32) {
        let i = padded(c);
        (self.mass[i], self.resistance[i], self.temperature[i]) = (mass, resistance, temperature);
    }
}

/// Those that are simulated for what's in these cells.
fn sections_around<'a>(all: impl Iterator<Item = &'a IVec3>) -> HashSet<IVec3> {
    let corners = all.flat_map(|&p| cells(0, 2).map(move |c| section_of(p + (c * 2 - 1) * MARGIN)));
    corners.filter(|s| (0..HEIGHT / SIZE).contains(&s.y)).collect()
}

impl Blocks {
    pub(super) fn at(&self, p: IVec3) -> Option<f32> {
        self.sections.get(&section_of(p)).map(|s| unpack(s.temperatures[index(p)]))
    }

    /// Change how warm a cell is, also in the sweep that's under way.
    pub(super) fn change(&mut self, p: IVec3, to: impl Fn(f32) -> f32) {
        let s = section_of(p);
        let now = self.sections.get_mut(&s).map(|section| &mut section.temperatures);
        for temperatures in now.into_iter().chain(self.sweep.done.get_mut(&s)) {
            let temperature = &mut temperatures[index(p)];
            *temperature = pack(to(unpack(*temperature)));
        }
    }

    /// Start simulating what's around rooms, and around fires and the like that aren't in one. That's at once for those and
    /// the rooms with any of the cells `at_once` in them, and only some at a time for the rest, like burrows.
    pub(super) fn cover(
        &mut self,
        world: &World,
        rooms: &[Room],
        open_fires: &[IVec3],
        at_once: &[IVec3],
        weather: &Weather,
    ) {
        let (first, rest): (Vec<_>, Vec<_>) = rooms.iter().partition(|r| at_once.iter().any(|p| r.cells.contains(p)));
        let first = sections_around(first.iter().flat_map(|r| &r.cells).chain(open_fires));
        let rest = sections_around(rest.iter().flat_map(|r| &r.cells));
        let rest = rest.difference(&first).map(|s| (*s, false));
        let mut new = 0;
        for (s, is_first) in first.iter().map(|s| (*s, true)).chain(rest) {
            if let Some(section) = self.sections.get_mut(&s) {
                section.unused = 0;
            } else if (is_first || new < NEW) && world.chunk(ChunkPos::new(s.x, s.z)).is_some() {
                new += usize::from(!is_first);
                let temperatures = cells(0, SIZE).map(|c| pack(world.unheated(weather, s * SIZE + c))).collect();
                self.sections.insert(s, Section { temperatures, unused: 0 });
            }
        }
    }

    /// Start to pass heat between rooms and the blocks around them, and from block to block. The last sweep has to be finished.
    /// `caught` is what blocks get from flames and from the sun, per second.
    pub(super) fn sweep(
        &mut self,
        world: &World,
        rooms: &mut [Room],
        caught: &[&Places<IVec3, f32>],
        weather: &Weather,
    ) {
        for room in rooms.iter_mut() {
            room.sweep(world, self, weather);
        }
        self.sections.retain(|&s, section| {
            section.unused += 1;
            // Not all in the same sweep.
            let looks = section.unused > 1
                && section.unused.wrapping_add(s.dot(IVec3::new(1, 7, 31)) as u32).is_multiple_of(LOOKS);
            section.unused < KEPT && !(looks && section.is_settled(world, weather, s))
        });
        let left: Vec<_> = self.sections.keys().copied().collect();
        self.sweep = Sweep { share: left.len().div_ceil(SPREAD), left, ..Sweep::default() };
        for (&p, &heat) in caught.iter().flat_map(|c| c.iter()) {
            self.sweep.gains.entry(section_of(p)).or_default().push((index(p), heat));
        }
        for (p, temperature) in rooms.iter().flat_map(|r| r.cells.iter().map(|&p| (p, r.temperature))) {
            // That's known already, and until it's done, rooms go by it.
            self.change(p, |_| temperature);
            let near: HashSet<_> = cells(0, 2).map(|c| section_of(p + c * 2 - 1)).collect();
            near.into_iter().for_each(|s| self.sweep.airs.entry(s).or_default().push((p, temperature)));
        }
    }

    /// Do a tick's share of the sweep that's under way.
    pub(super) fn go_on(&mut self, world: &World, weather: &Weather) {
        self.do_some(self.sweep.share, world, weather);
    }

    /// Do all that's left of it. From now on, what it comes to is how warm everything is.
    pub(super) fn finish(&mut self, world: &World, weather: &Weather) {
        self.do_some(self.sweep.left.len(), world, weather);
        for (s, temperatures) in std::mem::take(&mut self.sweep).done {
            self.sections.get_mut(&s).expect("they're only let go of when a sweep starts").temperatures = temperatures;
        }
    }

    fn do_some(&mut self, count: usize, world: &World, weather: &Weather) {
        for s in self.sweep.left.split_off(self.sweep.left.len().saturating_sub(count)) {
            if world.chunk(ChunkPos::new(s.x, s.z)).is_some() {
                let swept = self.swept(world, weather, s);
                self.sweep.done.insert(s, swept);
            }
        }
    }

    /// What the temperatures in a section become.
    fn swept(&self, world: &World, weather: &Weather, s: IVec3) -> Vec<u32> {
        let origin = s * SIZE;
        let mut gains = vec![0.0; CELLS];
        for &(i, heat) in self.sweep.gains.get(&s).into_iter().flatten() {
            gains[i] += heat;
        }
        let mut grid = self.grid(world, weather, s);
        for &(p, temperature) in self.sweep.airs.get(&s).into_iter().flatten() {
            let c = off(p, origin);
            if c.cmpge(IVec3::NEG_ONE).all() && c.cmple(IVec3::splat(SIZE)).all() {
                grid.set(c, f32::INFINITY, AIR_RESISTANCE, temperature);
            }
        }
        // A column at a time, so that the compiler does several cells at once.
        const N: usize = SIZE as usize;
        let mut swept = Vec::with_capacity(CELLS);
        for (x, z) in all_columns() {
            let first = padded(IVec3::new(x, 0, z));
            let column =
                |of: &[f32], from: usize| -> [f32; N] { of[from..from + N].try_into().expect("it's that long") };
            let (resistance, temperature) = (column(&grid.resistance, first), column(&grid.temperature, first));
            let mass = column(&grid.mass, first);
            let mut heat = column(&gains, index(IVec3::new(x, 0, z)));
            for step in [1, PADDED as usize, (PADDED * PADDED) as usize] {
                for from in [first - step, first + step] {
                    let (resistance_there, there) = (column(&grid.resistance, from), column(&grid.temperature, from));
                    for i in 0..N {
                        heat[i] += passes(resistance[i], resistance_there[i]) * (there[i] - temperature[i]);
                    }
                }
            }
            swept.extend((0..N).map(|i| pack(temperature[i] + heat[i] * SWEEP / mass[i])));
        }
        swept
    }

    /// A section as it is, without rooms.
    fn grid(&self, world: &World, weather: &Weather, s: IVec3) -> Grid {
        let origin = s * SIZE;
        let within = 0..SIZE;
        let outdoors: Vec<_> = (-1..=SIZE).map(|y| weather.outdoors((origin + IVec3::Y * y).as_vec3())).collect();
        let mut grid = Grid::default();
        for (x, z) in (-1..=SIZE).flat_map(|x| (-1..=SIZE).map(move |z| (x, z))) {
            // Nothing touches the edges.
            let ys = match (within.contains(&x), within.contains(&z)) {
                (true, true) => -1..SIZE + 1,
                (false, false) => continue,
                _ => within.clone(),
            };
            let bottom = origin + IVec3::new(x, 0, z);
            let chunk = world.chunk(ChunkPos::of_block(bottom.x, bottom.z));
            let blocks = chunk.map(|c| c.column(bottom.x, bottom.z));
            let section = self.sections.get(&section_of(bottom));
            let mut ground = world.ground_in(bottom.x, bottom.z);
            let first = index(bottom);
            for y in ys {
                let p = bottom + IVec3::Y * y;
                // What's above the world is air.
                let block = match usize::try_from(p.y) {
                    Ok(y) => blocks.map(|b| b.get(y).copied().unwrap_or_default()),
                    Err(_) => None,
                };
                let block = block.unwrap_or(Block::Stone);
                let around = world.around(p, block);
                let block = around.unwrap_or(block);
                let outdoors = outdoors[(y + 1) as usize];
                let Some(m) = material(block) else {
                    let snow = block.lying_snow().map_or(0.0, |(layers, _)| f32::from(layers));
                    let resistance = under_snow(snow);
                    let underground = ground.as_ref().is_some_and(|g| p.y <= g.column.top);
                    let air = if underground { world.air_underground(p) } else { None }.unwrap_or(outdoors);
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, resistance, air);
                    continue;
                };
                if block.is_water() || around.is_some() {
                    // That's up to `water.rs`.
                    let temperature = world.unheated(weather, p);
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, m.resistance(), temperature);
                    continue;
                }
                let stored = match within.contains(&y) {
                    true => section.map(|s| unpack(s.temperatures[first + y as usize])),
                    false => self.at(p),
                };
                let temperature = stored.or_else(|| ground.as_mut()?.at(p.y)).unwrap_or(outdoors);
                let temperature = if block.is_any_ice() { temperature.min(0.0) } else { temperature };
                grid.set(IVec3::new(x, y, z), m.mass, m.resistance(), temperature);
            }
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::PlaceSet;

    #[test]
    fn what_is_around_players_and_fires_is_there_at_once_and_the_rest_soon() {
        let mut world = crate::made::world(1, 1);
        world.prepare(8, 8);
        let at = IVec3::new(8, crate::made::GROUND + 2, 8);
        let room = |p: IVec3| Room {
            cells: [p].into_iter().collect(),
            holes: Vec::new(),
            fires: Vec::new(),
            makes_smoke: 0.0,
            heat: 0.0,
            temperature: 0.0,
            smoke: 0.0,
            smoky: PlaceSet::default(),
        };
        let burrows: Vec<_> = (0..4).map(|i| room(at + IVec3::Y * SIZE * i)).collect();
        let weather = Weather::new(1, 0.0);
        let begun = |at_once: &[IVec3], times: usize| {
            let mut blocks = Blocks::default();
            (0..times).for_each(|_| blocks.cover(&world, &burrows, &[], at_once, &weather));
            blocks.sections.len()
        };
        let all = begun(&[], 100);
        assert!(all >= 2 * NEW, "{all}");
        assert_eq!((begun(&[], 1), begun(&[], 2)), (NEW, 2 * NEW));
        let everywhere: Vec<_> = burrows.iter().flat_map(|r| r.cells.iter().copied()).collect();
        assert_eq!(begun(&everywhere, 1), all);
    }

    #[test]
    fn what_is_beside_water_with_a_block_in_it_touches_water() {
        let mut world = crate::made::world(1, 1);
        world.prepare(8, 8);
        let weather = Weather::new(1, 0.0);
        let p = IVec3::new(8, crate::made::GROUND + 20, 8);
        let touches = |world: &World| {
            let grid = Blocks::default().grid(world, &weather, section_of(p));
            let i = padded(p - section_of(p) * SIZE);
            (grid.mass[i], grid.resistance[i], grid.temperature[i])
        };
        world.set(p, Block::Water);
        let water = touches(&world);
        for block in [Block::Ladder, Block::Slab] {
            world.set_soaked(p, block, None);
            assert_ne!(touches(&world), water, "{block:?}");
            world.wet(p);
            assert_eq!(touches(&world), water, "{block:?}");
        }
    }

    #[test]
    fn temperatures_are_stored_as_they_are() {
        for temperature in [-273.0, -100.25, -64.0, -63.5, 0.0, 21.75, 2500.0] {
            assert_eq!(unpack(pack(temperature)), temperature);
        }
        // As in saves.
        assert_eq!((pack(-64.0), pack(0.0)), (0, 64 * 512));
    }
}
