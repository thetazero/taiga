//! The heat of blocks around rooms and fires, each with its own temperature. Once a second, a sweep passes heat between all of
//! them. That's too much for one tick, so each does a share of it, going by how warm everything was when the sweep began. What
//! comes of it only counts once all of that is done, so it's the same as if it were done at once.
//!
//! How much of it is extra, as it came from rooms and fires, is kept track of too, as how warm a block is doesn't tell: the sun
//! and the weather alone make some 20 degrees warmer than the air. Land is only simulated while there's noticeable extra heat
//! in it, or in what touches it.

use super::ABSOLUTE_ZERO;
use super::rooms::{Room, beyond_doors};
use crate::chunk::{HEIGHT, SIZE, all_columns};
use crate::hash::{HashMap, HashSet};
use crate::places::Places;
use crate::torus::{off, settle_chunk};
use crate::{Block, ChunkPos, Weather, World};
use glam::IVec3;
use taiga_matter::SIDES;
use taiga_matter::passing::{AIR_RESISTANCE, material, passes, stays_as_warm, under_snow};

/// Seconds between sweeps over the blocks.
pub(super) const SWEEP: f32 = 1.0;
/// How far around fires in the open blocks are simulated, at least. What their rays warm is only known once it's simulated.
pub(super) const MARGIN: i32 = 5;
/// How many degrees something has to be warmer or colder than if there were no rooms and fires for anyone to notice: less than
/// this is the same in whole degrees.
pub(super) const NOTICEABLE: f32 = 0.5;
/// With how much of that in the air of a room, or at the side of what's simulated, what it touches begins to be. Until then,
/// that's taken to never get any warmer, so there may be less than half as much as there will be.
const SPREADS: f32 = 0.2;
/// For how many sweeps land is kept with less than that in it and in what touches it, as starting again takes long, and for how
/// many however much there is, if it isn't loaded: it has cooled down by then.
const KEPT: u32 = 60;
const KEPT_AWAY: u32 = 1000;
/// Over how many ticks a sweep is spread. It has to be done before the next.
const SPREAD: usize = 50;
/// A temperature as it's stored: in steps of 1/512 of a degree, from -64 degrees. What's colder is less than 0, as an `i32`.
pub(super) fn pack(temperature: f32) -> u32 {
    // Quicker than `round`, for what's over 0.
    const OVER: f32 = 256.0;
    (((temperature.max(ABSOLUTE_ZERO) + 64.0 + OVER) * 512.0 + 0.5) as i32 - OVER as i32 * 512) as u32
}

pub(super) fn unpack(stored: u32) -> f32 {
    stored as i32 as f32 / 512.0 - 64.0
}

/// Whether that much of it can be noticed.
pub(super) fn is_noticeable(extra: f32) -> bool {
    extra.abs() >= NOTICEABLE
}

fn spreads(extra: f32) -> bool {
    extra.abs() >= SPREADS
}

/// How warm everything in a cube of `SIZE` is.
#[derive(Clone)]
pub(super) struct Warmth {
    /// Where there's air, what that was in the last sweep.
    pub(super) temperatures: Vec<u32>,
    /// How much warmer that is than if there were no rooms and fires, in degrees.
    pub(super) extra: Vec<f32>,
    /// Whether any of that is noticeable, and whether it then spreads past each of `SIDES`.
    is_heated: bool,
    reaches: [bool; 6],
}

impl Warmth {
    fn new(temperatures: Vec<u32>, extra: Vec<f32>) -> Self {
        let is_heated = extra.iter().any(|&e| is_noticeable(e));
        let reaches = SIDES.map(|side| {
            let is_beside = |c: IVec3| section_of(c + side) != IVec3::ZERO;
            is_heated && cells(0, SIZE).any(|c| is_beside(c) && spreads(extra[index(c)]))
        });
        Self { temperatures, extra, is_heated, reaches }
    }

    fn set(&mut self, i: usize, temperature: f32, extra: f32) {
        (self.temperatures[i], self.extra[i]) = (pack(temperature), extra);
        self.is_heated |= is_noticeable(extra);
    }
}

#[derive(Clone)]
pub(super) struct Section {
    pub(super) warmth: Warmth,
    /// Sweeps since something noticeable last touched it.
    unused: u32,
}

impl Section {
    pub(super) fn new(temperatures: Vec<u32>, extra: Vec<f32>) -> Self {
        Self { warmth: Warmth::new(temperatures, extra), unused: 0 }
    }
}

/// Whether to go on simulating land that nothing noticeable has touched for so many sweeps.
fn is_kept(is_heated: bool, is_loaded: bool, unused: u32) -> bool {
    unused < KEPT || is_heated && (is_loaded || unused < KEPT_AWAY)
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
#[derive(Default, Clone)]
pub(super) struct Blocks {
    /// Simulate all land around rooms and fires, whether or not heat gets there: see `full.rs`.
    pub(super) is_full: bool,
    /// By where they are in the middle of the world, counted in sections.
    pub(super) sections: HashMap<IVec3, Section>,
    sweep: Sweep,
}

/// A sweep that's under way. Everything in it is by section.
#[derive(Default, Clone)]
struct Sweep {
    /// Those whose turn is still to come, and how many have it in each tick.
    left: Vec<IVec3>,
    share: usize,
    /// What the temperatures in the others become.
    done: HashMap<IVec3, Warmth>,
    /// The heat that blocks get from flames and from the sun, per second, and how much of that is extra.
    gains: HashMap<IVec3, Vec<(usize, f32, f32)>>,
    /// The cells of rooms in it and right beside it, how warm they are, and how much of that is extra.
    airs: HashMap<IVec3, Vec<(IVec3, f32, f32)>>,
}

/// How many sections that nobody waits for begin to be simulated each time that heat goes on, in each `Job::Heat`. Working out
/// how warm all of one is takes long.
const NEW: usize = 2;

/// A section, and the cells around it.
const PADDED: i32 = SIZE + 2;

/// How much heat lava gives to what it lies against, per degree and side, per second. It clings to that and shines on it, so
/// it's far more than what passes between other blocks.
const CLINGS: f32 = 25.0;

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
    extra: Vec<f32>,
    /// Where there's lava.
    lava: Vec<IVec3>,
}

impl Default for Grid {
    fn default() -> Self {
        let all = |value: f32| vec![value; PADDED.pow(3) as usize];
        Self {
            mass: all(f32::INFINITY),
            resistance: all(AIR_RESISTANCE),
            temperature: all(0.0),
            extra: all(0.0),
            lava: Vec::new(),
        }
    }
}

impl Grid {
    fn set(&mut self, c: IVec3, mass: f32, resistance: f32, temperature: f32, extra: f32) {
        let i = padded(c);
        (self.mass[i], self.resistance[i], self.temperature[i]) = (mass, resistance, temperature);
        self.extra[i] = extra;
    }

    /// The heat that blocks get from the lava beside them, per second, by their `index`.
    fn from_lava(&self) -> HashMap<usize, f32> {
        // How many sides of each there's lava at, and how hot that is, all added up.
        let mut beside: HashMap<IVec3, (f32, f32)> = HashMap::default();
        for &lava in &self.lava {
            for c in SIDES.map(|side| lava + side).into_iter().filter(|&c| section_of(c) == IVec3::ZERO) {
                let (sides, hot) = beside.entry(c).or_default();
                (*sides, *hot) = (*sides + 1.0, *hot + self.temperature[padded(lava)]);
            }
        }
        let solid = beside.into_iter().filter(|(c, _)| self.mass[padded(*c)].is_finite());
        solid
            .map(|(c, (sides, hot))| {
                let mass = self.mass[padded(c)];
                // However light it is, it never gets hotter than the lava.
                let share = 1.0 - (-CLINGS * sides * SWEEP / mass).exp();
                (index(c), mass * share * (hot / sides - self.temperature[padded(c)]) / SWEEP)
            })
            .collect()
    }
}

/// Those that these cells are in, or touch.
pub(super) fn sections_touching<'a>(all: impl Iterator<Item = &'a IVec3>) -> HashSet<IVec3> {
    let near = all.flat_map(|&p| SIDES.into_iter().chain([IVec3::ZERO]).map(move |side| section_of(p + side)));
    near.filter(|s| (0..HEIGHT / SIZE).contains(&s.y)).collect()
}

/// A section and all that touch it.
fn cells_around(s: IVec3) -> impl Iterator<Item = IVec3> {
    cells(-1, 2).map(move |c| s + c)
}

/// Those that are simulated for fires in these cells.
fn sections_around<'a>(all: impl Iterator<Item = &'a IVec3>) -> HashSet<IVec3> {
    let corners = all.flat_map(|&p| cells(0, 2).map(move |c| section_of(p + (c * 2 - 1) * MARGIN)));
    corners.filter(|s| (0..HEIGHT / SIZE).contains(&s.y)).collect()
}

impl Blocks {
    pub(super) fn at(&self, p: IVec3) -> Option<f32> {
        self.sections.get(&section_of(p)).map(|s| unpack(s.warmth.temperatures[index(p)]))
    }

    /// How much of that is extra.
    pub(super) fn extra_at(&self, p: IVec3) -> f32 {
        self.sections.get(&section_of(p)).map_or(0.0, |s| s.warmth.extra[index(p)])
    }

    /// A cell in what's simulated, also in the sweep that's under way.
    fn each_now(&mut self, p: IVec3) -> impl Iterator<Item = &mut Warmth> {
        let s = section_of(p);
        self.sections.get_mut(&s).map(|section| &mut section.warmth).into_iter().chain(self.sweep.done.get_mut(&s))
    }

    /// Change how warm a cell is, because of something that isn't the weather.
    pub(super) fn change(&mut self, p: IVec3, to: impl Fn(f32) -> f32) {
        let i = index(p);
        for warmth in self.each_now(p) {
            let before = unpack(warmth.temperatures[i]);
            let after = to(before);
            warmth.set(i, after, warmth.extra[i] + after - before);
        }
    }

    /// Start simulating what noticeable extra heat gets to: what touches rooms or blocks with that, the roofs that the sun
    /// warms those through, as in `sunny`, and what's around fires and the like that aren't in a room. That's at once for those and the rooms with any of the cells `at_once` in them, and only
    /// some at a time for the rest, like burrows.
    pub(super) fn cover(
        &mut self,
        world: &World,
        rooms: &[Room],
        open_fires: &[IVec3],
        sunny: &[IVec3],
        at_once: &[IVec3],
        weather: &Weather,
    ) {
        let (first, rest): (Vec<_>, Vec<_>) =
            rooms.iter().filter(|r| spreads(r.extra)).partition(|r| at_once.iter().any(|p| r.cells.contains(p)));
        let mut first = sections_touching(first.iter().flat_map(|r| &r.cells));
        first.extend(sections_around(open_fires.iter()));
        if self.is_full {
            let cells = rooms.iter().flat_map(|r| &r.cells).chain(open_fires);
            let near: HashSet<_> = cells.map(|&p| section_of(p)).collect();
            let around = near.iter().flat_map(|&s| cells_around(s));
            first.extend(around.filter(|s| (0..HEIGHT / SIZE).contains(&s.y)).map(settled));
        }
        let mut rest = sections_touching(rest.iter().flat_map(|r| &r.cells));
        rest.extend(sunny.iter().map(|&p| section_of(p)));
        let is_loaded = |s: &IVec3| world.chunk(ChunkPos::new(s.x, s.z)).is_some();
        for (&s, section) in self.sections.iter().filter(|(s, _)| is_loaded(s)) {
            let reached =
                SIDES.iter().zip(section.warmth.reaches).filter(|(_, reaches)| *reaches).map(|(side, _)| s + side);
            // What isn't loaded doesn't cool down, so it isn't kept for this.
            rest.extend(reached.filter(|s| (0..HEIGHT / SIZE).contains(&s.y) && is_loaded(s)).map(settled));
        }
        let rest = rest.difference(&first).map(|s| (*s, false));
        let mut new = 0;
        for (s, is_first) in first.iter().map(|s| (*s, true)).chain(rest) {
            if let Some(section) = self.sections.get_mut(&s) {
                section.unused = 0;
            } else if (is_first || new < NEW) && world.chunk(ChunkPos::new(s.x, s.z)).is_some() {
                new += usize::from(!is_first);
                let temperatures = cells(0, SIZE).map(|c| pack(world.unheated(weather, s * SIZE + c))).collect();
                self.sections.insert(s, Section::new(temperatures, vec![0.0; CELLS]));
            }
        }
    }

    /// Start to pass heat between rooms and the blocks around them, and from block to block. The last sweep has to be finished.
    /// `caught` is what blocks get from flames and from the sun, per second, and how much of that is extra. `sunlit` is only the
    /// sun's.
    pub(super) fn sweep(
        &mut self,
        world: &World,
        rooms: &mut [Room],
        caught: impl Iterator<Item = (IVec3, f32, f32)>,
        sunlit: &Places<IVec3, f32>,
        weather: &Weather,
    ) {
        let next_door = beyond_doors(rooms);
        for room in rooms.iter_mut() {
            room.sweep(world, self, sunlit, &next_door, weather);
        }
        self.sections.retain(|&s, section| {
            section.unused += 1;
            let is_loaded = world.chunk(ChunkPos::new(s.x, s.z)).is_some();
            is_kept(section.warmth.is_heated, is_loaded, section.unused)
        });
        let left: Vec<_> = self.sections.keys().copied().collect();
        self.sweep = Sweep { share: left.len().div_ceil(SPREAD), left, ..Sweep::default() };
        for (p, heat, extra) in caught {
            self.sweep.gains.entry(section_of(p)).or_default().push((index(p), heat, extra));
        }
        for (p, temperature, extra) in rooms.iter().flat_map(|r| r.cells.iter().map(|&p| (p, r.temperature, r.extra))) {
            // That's known already, and until it's done, rooms go by it.
            self.each_now(p).for_each(|warmth| warmth.set(index(p), temperature, extra));
            let near: HashSet<_> = cells(0, 2).map(|c| section_of(p + c * 2 - 1)).collect();
            near.into_iter().for_each(|s| self.sweep.airs.entry(s).or_default().push((p, temperature, extra)));
        }
    }

    /// Do a tick's share of the sweep that's under way.
    pub(super) fn go_on(&mut self, world: &World, weather: &Weather) {
        self.do_some(self.sweep.share, world, weather);
    }

    /// Do all that's left of it. From now on, what it comes to is how warm everything is.
    pub(super) fn finish(&mut self, world: &World, weather: &Weather) {
        self.do_some(self.sweep.left.len(), world, weather);
        for (s, warmth) in std::mem::take(&mut self.sweep).done {
            self.sections.get_mut(&s).expect("they're only let go of when a sweep starts").warmth = warmth;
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

    /// How warm it gets in a section.
    fn swept(&self, world: &World, weather: &Weather, s: IVec3) -> Warmth {
        let origin = s * SIZE;
        let (mut gains, mut extra_gains) = (vec![0.0; CELLS], vec![0.0; CELLS]);
        for &(i, heat, extra) in self.sweep.gains.get(&s).into_iter().flatten() {
            gains[i] += heat;
            extra_gains[i] += extra;
        }
        let mut grid = self.grid(world, weather, s);
        for &(p, temperature, extra) in self.sweep.airs.get(&s).into_iter().flatten() {
            let c = off(p, origin);
            if c.cmpge(IVec3::NEG_ONE).all() && c.cmple(IVec3::splat(SIZE)).all() {
                grid.set(c, f32::INFINITY, AIR_RESISTANCE, temperature, extra);
            }
        }
        // None of that is extra, as it's as hot there without rooms and fires. So it's only simulated around what matters.
        grid.from_lava().into_iter().for_each(|(i, heat)| gains[i] += heat);
        // A column at a time, so that the compiler does several cells at once.
        const N: usize = SIZE as usize;
        let (mut temperatures, mut extras) = (Vec::with_capacity(CELLS), Vec::with_capacity(CELLS));
        for (x, z) in all_columns() {
            let first = padded(IVec3::new(x, 0, z));
            let column =
                |of: &[f32], from: usize| -> [f32; N] { of[from..from + N].try_into().expect("it's that long") };
            let (resistance, temperature) = (column(&grid.resistance, first), column(&grid.temperature, first));
            let mass = column(&grid.mass, first);
            let extra = column(&grid.extra, first);
            let of = index(IVec3::new(x, 0, z));
            let (mut heat, mut extra_heat) = (column(&gains, of), column(&extra_gains, of));
            for step in [1, PADDED as usize, (PADDED * PADDED) as usize] {
                for from in [first - step, first + step] {
                    let (resistance_there, there) = (column(&grid.resistance, from), column(&grid.temperature, from));
                    let extra_there = column(&grid.extra, from);
                    for i in 0..N {
                        let passes = passes(resistance[i], resistance_there[i]);
                        heat[i] += passes * (there[i] - temperature[i]);
                        extra_heat[i] += passes * (extra_there[i] - extra[i]);
                    }
                }
            }
            temperatures.extend((0..N).map(|i| pack(temperature[i] + heat[i] * SWEEP / mass[i])));
            extras.extend((0..N).map(|i| extra[i] + extra_heat[i] * SWEEP / mass[i]));
        }
        Warmth::new(temperatures, extras)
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
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, resistance, air, 0.0);
                    continue;
                };
                if block.is_lava() {
                    grid.lava.push(IVec3::new(x, y, z));
                }
                if stays_as_warm(block, around.is_some()) {
                    let temperature = world.unheated(weather, p);
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, m.resistance(), temperature, 0.0);
                    continue;
                }
                let (stored, extra) = match section.filter(|_| within.contains(&y)) {
                    Some(Section { warmth, .. }) => {
                        let i = first + y as usize;
                        (Some(unpack(warmth.temperatures[i])), warmth.extra[i])
                    }
                    None => (self.at(p), self.extra_at(p)),
                };
                let temperature = stored.or_else(|| ground.as_mut()?.at(p.y)).unwrap_or(outdoors);
                // What ice doesn't get warm, it takes from what's around it.
                let too_warm = if block.is_any_ice() { temperature.max(0.0) } else { 0.0 };
                let (temperature, extra) = (temperature - too_warm, extra - too_warm);
                grid.set(IVec3::new(x, y, z), m.mass, m.resistance(), temperature, extra);
            }
        }
        grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_around_players_and_fires_is_there_at_once_and_the_rest_soon() {
        let mut world = crate::made::world(1, 1);
        world.prepare(8, 8);
        let at = IVec3::new(8, crate::made::GROUND + 2, 8);
        let room = |p: IVec3| Room { cells: [p].into_iter().collect(), extra: 1.0, ..Room::default() };
        let burrows: Vec<_> = (0..4).map(|i| room(at + IVec3::Y * SIZE * i)).collect();
        let weather = Weather::new(1, 0.0);
        let begun = |at_once: &[IVec3], times: usize| {
            let mut blocks = Blocks::default();
            (0..times).for_each(|_| blocks.cover(&world, &burrows, &[], &[], at_once, &weather));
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
    fn land_is_kept_for_as_long_as_there_is_noticeable_extra_heat_in_it() {
        assert!(is_kept(false, true, KEPT - 1) && !is_kept(false, true, KEPT));
        assert!(is_kept(true, true, u32::MAX), "however long that takes");
        assert!(is_kept(true, false, KEPT) && !is_kept(true, false, KEPT_AWAY));
        assert!(!is_noticeable(0.4) && is_noticeable(0.6) && is_noticeable(-0.6));
    }

    #[test]
    fn heat_reaches_what_it_is_noticeable_beside() {
        let mut extra = vec![0.0; CELLS];
        extra[index(IVec3::new(SIZE - 1, 3, 3))] = 1.0;
        extra[index(IVec3::new(3, 0, 3))] = -1.0;
        extra[index(IVec3::new(3, 3, 0))] = 0.1;
        let reaches = Warmth::new(vec![0; CELLS], extra).reaches;
        let sides: Vec<_> = SIDES.into_iter().zip(reaches).filter(|r| r.1).map(|r| r.0).collect();
        assert_eq!(sides, [IVec3::X, IVec3::NEG_Y]);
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
