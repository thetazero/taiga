//! How warm it is. Blocks and air hold heat, and pass it to what they touch. Every block has its own
//! temperature. The air in a room has one; outdoors, it's up to the weather (`climate.rs`), however
//! much heat goes into it. That's for what's around rooms. Nothing warms the rest, so it's simulated more coarsely, in
//! `ground.rs` and `ice.rs`, and it's what heat from rooms goes to.
//!
//! Flames radiate some of their heat: that doesn't warm the air, but goes straight to whatever they can see. None of it is
//! lost: what it runs into gets it, or the air in front of that. Outdoors, the air stays as cold as ever.
//!
//! The sun radiates heat too (`sun.rs`), which glass lets through, unlike that of flames. So a room with a glass roof gets warm
//! from what it shines on in there.
//!
//! Frost walkers are like a few campfires that give off less than no heat, so they take it from the same places.
//!
//! `Heat::temperature` is how warm a place is, whichever of them it's up to. Everything goes by that.

pub mod report;

use crate::block::Table;
use crate::chunk::{HEIGHT, SIZE};
use crate::hands::{Step, march};
use crate::hash::{HashMap, HashSet};
use crate::places::{PlaceSet, Places, same};
use crate::snow::DEEPEST;
use crate::sun::{self, feels_like};
use crate::torus::{off, settle_chunk};
use crate::world::Lookup;
use crate::{BODY, Block, ChunkPos, Point, Sim, Weather, World};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, LazyLock};

/// Any bigger, and it's not a room.
const MAX_ROOM: usize = 512;
/// Nor is it with more of what's around it open than this.
const MAX_OPEN: f32 = 0.25;
/// Air is indoors if there's something this near, in blocks, in at least so many of the six directions.
const WALL_REACH: i32 = 8;
const WALLS: usize = 4;
/// How much smoke a fire makes, and how much clears from a room once it can, in blocks of air per second.
const FIRE_SMOKE: f32 = 0.5;
const SMOKE_CLEARS: f32 = 1.0;
/// Thicker smoke than this chokes, where 1 is the thickest.
const CHOKING: f32 = 0.5;
/// How thick the smoke that rises from a fire is, and how high it stays that thick, in blocks.
const RISING_SMOKE: f32 = 0.5;
const SMOKE_RISES: i32 = 4;
/// The heat that a fire gives off, per second, and a torch, and the player. Animals are in `Kind::heat`.
pub(crate) const FIRE_HEAT: f32 = 700.0;
pub(crate) const TORCH_HEAT: f32 = 50.0;
pub(crate) const PLAYER_HEAT: f32 = 20.0;
/// How much of the heat of flames and coals they radiate. The rest goes into the air.
const RADIATED: f32 = 0.5;
/// How far that gets, in blocks. From a fire, there's hardly any left by then.
const RADIATES: f32 = 16.0;
/// How much of it each ray carries, per second, at most, unless that takes more rays than a campfire has: those go everywhere
/// closely enough, however much they carry.
const RAY: f32 = 2.0;
const MOST_RAYS: f32 = RADIATED * FIRE_HEAT / RAY;
/// They go elsewhere in each sweep. What things get is the average of about this many, so that it's steady: snow melts by
/// whether it's warm enough right then. With 10 times as many rays, always the same, it'd be no closer.
const AVERAGED: f32 = 20.0;
/// Heat that's too little to keep track of, per second.
const NEGLIGIBLE: f32 = 0.001;
/// How far apart the sun's rays are in each sweep, in blocks along the ground. Like those of flames, they go elsewhere each time.
const SUN_RAYS_APART: f32 = 2.0;
/// The closest that something can be to a flame, in blocks.
const CLOSEST: f32 = 0.5;

/// How much colder the heaviest rain makes whoever it falls on.
const RAIN_CHILL: f32 = 6.0;

/// Heat it takes to warm a block of air by a degree.
const AIR_MASS: f32 = 5.0;
/// How much the air at a face of a block keeps in, and each layer of snow lying there.
pub(crate) const AIR_RESISTANCE: f32 = 2.5;
pub(crate) const SNOW_RESISTANCE: f32 = 0.6;
/// Heat it takes to warm a block of water by a degree, and what passes through one of ice, as in `Material`.
pub(crate) const WATER_MASS: f32 = 400.0;
pub(crate) const ICE_CONDUCTIVITY: f32 = 2.2;
/// The heat that a hole lets through per degree of difference. Each lets through that again for every other, as
/// there's a draft.
const HOLE: f32 = 4.0;
/// How much more that is in wind of 1.
const WIND_DRAFT: f32 = 1.0;
/// The same of earth, like most things are.
pub(crate) const EARTH_CONDUCTIVITY: f32 = 0.4;
pub(crate) const EARTH_MASS: f32 = 150.0;
/// Seconds between sweeps over the blocks.
const SWEEP: f32 = 1.0;
/// How far around rooms blocks are simulated, at least, and for how many sweeps after there's no room.
const MARGIN: i32 = 5;
const KEPT: u32 = 1000;

#[derive(Clone, Copy)]
struct Material {
    /// Heat that passes through a block of it, from one face to the opposite, per degree of difference.
    conductivity: f32,
    /// Heat it takes to warm a block of it by a degree.
    mass: f32,
}

/// `None` is air, or lets it by.
#[inline]
fn material(block: Block) -> Option<Material> {
    // It's asked all the time.
    static MATERIALS: LazyLock<Table<Option<Material>>> = LazyLock::new(|| Block::table(find_material));
    MATERIALS[block as usize]
}

fn find_material(block: Block) -> Option<Material> {
    let (conductivity, mass) = match block {
        _ if block.is_water() => (0.6, WATER_MASS),
        _ if block.is_any_ice() => (ICE_CONDUCTIVITY, 25.0 * f32::from(block.ice_layers().unwrap_or(8))),
        _ if !block.is_solid() || block.is_fence() || block.is_thin_log() => return None,
        _ if block.bed().is_some() || block.holds_things() || block.is_dug_out() => return None,
        _ if block.turner().is_some() || block.in_engine() => return None,
        Block::Stump | Block::Branches | Block::Mill => return None,
        _ if block.is_beehive() => return None,
        _ if block.is_log() => (0.22, 100.0),
        _ if block.is_stairs() => return find_material(block.whole()),
        // Half as thick as a whole block.
        _ if block.is_slab() => {
            let Material { conductivity, mass } = find_material(block.whole())?;
            (conductivity * 2.0, mass / 2.0)
        }
        Block::Planks | Block::Door | Block::DoorTop | Block::Bellows => (0.22, 100.0),
        // Nearly twice what planks let through, with the air at its faces.
        Block::Window | Block::Glass => (2.0, 20.0),
        // The best there is.
        Block::Clay => (0.15, 150.0),
        // They hold as much heat as stone, but keep it in better.
        Block::ClayBricks => (0.4, 250.0),
        Block::StoneBricks => (0.8, 250.0),
        Block::Mud => (0.67, 120.0),
        Block::Snow | Block::PackedSnow => (0.2, 30.0),
        _ if block.is_leaves() => (1.1, 20.0),
        _ if block.is_spring() => (0.8, 250.0),
        _ if block.is_rock() => (0.8, 250.0),
        _ => (EARTH_CONDUCTIVITY, EARTH_MASS),
    };
    Some(Material { conductivity, mass })
}

/// Whether air and smoke get through a block.
pub fn lets_air_by(block: Block) -> bool {
    material(block).is_none()
}

/// The heat that passes between two things per degree of difference, from what each keeps in.
fn passes(a: f32, b: f32) -> f32 {
    1.0 / (a + b)
}

impl Material {
    /// What half a block of it keeps in.
    fn resistance(self) -> f32 {
        0.5 / self.conductivity
    }
}

/// Nothing gets colder than this.
const ABSOLUTE_ZERO: f32 = -273.15;

/// A temperature as it's stored: in steps of 1/512 of a degree, from -64 degrees. What's colder is less than 0, as an `i32`.
fn pack(temperature: f32) -> u32 {
    // Quicker than `round`, for what's over 0.
    const OVER: f32 = 256.0;
    (((temperature.max(ABSOLUTE_ZERO) + 64.0 + OVER) * 512.0 + 0.5) as i32 - OVER as i32 * 512) as u32
}

fn unpack(stored: u32) -> f32 {
    stored as i32 as f32 / 512.0 - 64.0
}

/// The temperature of everything in a cube of `SIZE`. Where there's air, what that was in the last sweep.
struct Section {
    temperatures: Vec<u32>,
    /// Sweeps since it was last near a room.
    unused: u32,
}

const CELLS: usize = (SIZE * SIZE * SIZE) as usize;

fn section_of(p: IVec3) -> IVec3 {
    settled(p.div_euclid(IVec3::splat(SIZE)))
}

fn settled(section: IVec3) -> IVec3 {
    let pos = settle_chunk(ChunkPos::new(section.x, section.z));
    IVec3::new(pos.x, section.y, pos.z)
}

fn index(p: IVec3) -> usize {
    let p = p.rem_euclid(IVec3::splat(SIZE));
    ((p.x * SIZE + p.z) * SIZE + p.y) as usize
}

/// All cells of a cube from `from` up to `to`, without it.
fn cells(from: i32, to: i32) -> impl Iterator<Item = IVec3> {
    let along = move || from..to;
    along().flat_map(move |x| along().flat_map(move |z| along().map(move |y| IVec3::new(x, y, z))))
}

/// The heat of blocks, wherever it's simulated.
#[derive(Default)]
struct Blocks {
    /// By where they are in the middle of the world, counted in sections.
    sections: HashMap<IVec3, Section>,
}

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

impl Blocks {
    fn at(&self, p: IVec3) -> Option<f32> {
        self.sections.get(&section_of(p)).map(|s| unpack(s.temperatures[index(p)]))
    }

    /// Start simulating what's around rooms, and around fires and the like that aren't in one.
    fn cover(&mut self, world: &World, rooms: &[Room], open_fires: &[IVec3], weather: &Weather) {
        let mut near = HashSet::default();
        for &p in rooms.iter().flat_map(|r| &r.cells).chain(open_fires) {
            let corners = cells(0, 2).map(|c| section_of(p + (c * 2 - 1) * MARGIN));
            near.extend(corners.filter(|s| (0..HEIGHT / SIZE).contains(&s.y)));
        }
        for s in near {
            if let Some(section) = self.sections.get_mut(&s) {
                section.unused = 0;
            } else if world.chunk(ChunkPos::new(s.x, s.z)).is_some() {
                let temperatures = cells(0, SIZE).map(|c| pack(world.unheated(weather, s * SIZE + c))).collect();
                self.sections.insert(s, Section { temperatures, unused: 0 });
            }
        }
    }

    /// Pass heat between rooms and the blocks around them, and from block to block. `caught` is what blocks get from flames and
    /// from the sun, per second.
    fn sweep(&mut self, world: &World, rooms: &mut [Room], caught: &[&Places<IVec3, f32>], weather: &Weather) {
        for room in rooms.iter_mut() {
            room.sweep(world, self, weather);
        }
        self.sections.retain(|_, section| {
            section.unused += 1;
            section.unused < KEPT
        });
        let swept: Vec<_> = self
            .sections
            .keys()
            .filter(|s| world.chunk(ChunkPos::new(s.x, s.z)).is_some())
            .map(|&s| (s, self.swept(world, rooms, caught, weather, s)))
            .collect();
        for (s, temperatures) in swept {
            self.sections.get_mut(&s).expect("it was swept").temperatures = temperatures;
        }
    }

    /// What the temperatures in a section become.
    fn swept(
        &self,
        world: &World,
        rooms: &[Room],
        caught: &[&Places<IVec3, f32>],
        weather: &Weather,
        s: IVec3,
    ) -> Vec<u32> {
        let origin = s * SIZE;
        let mut gains = vec![0.0; CELLS];
        for (&p, heat) in caught.iter().flat_map(|c| c.iter()).filter(|(p, _)| section_of(**p) == s) {
            gains[index(p)] += *heat;
        }
        let mut grid = self.grid(world, weather, s);
        for room in rooms {
            for c in room.cells.iter().map(|&p| off(p, origin)) {
                if c.cmpge(IVec3::NEG_ONE).all() && c.cmple(IVec3::splat(SIZE)).all() {
                    grid.set(c, f32::INFINITY, AIR_RESISTANCE, room.temperature);
                }
            }
        }
        // A column at a time, so that the compiler does several cells at once.
        const N: usize = SIZE as usize;
        let mut swept = Vec::with_capacity(CELLS);
        for (x, z) in (0..SIZE).flat_map(|x| (0..SIZE).map(move |z| (x, z))) {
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
            let blocks = chunk.map(|c| c.column(bottom.x.rem_euclid(SIZE), bottom.z.rem_euclid(SIZE)));
            let section = self.sections.get(&section_of(bottom));
            let ground = world.column(bottom.x, bottom.z);
            let first = index(bottom);
            for y in ys {
                let p = bottom + IVec3::Y * y;
                // What's above the world is air.
                let block = match usize::try_from(p.y) {
                    Ok(y) => blocks.map(|b| b.get(y).copied().unwrap_or_default()),
                    Err(_) => None,
                };
                let block = block.unwrap_or(Block::Stone);
                let outdoors = outdoors[(y + 1) as usize];
                let Some(m) = material(block) else {
                    let snow = block.lying_snow().map_or(0.0, |(layers, _)| f32::from(layers));
                    let resistance = AIR_RESISTANCE + SNOW_RESISTANCE * snow;
                    let underground = ground.is_some_and(|g| g.at(p.y).is_some());
                    let air = if underground { world.air_underground(p) } else { None }.unwrap_or(outdoors);
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, resistance, air);
                    continue;
                };
                if block.is_water() {
                    // That's up to `ice.rs`.
                    let temperature = world.unheated(weather, p);
                    grid.set(IVec3::new(x, y, z), f32::INFINITY, m.resistance(), temperature);
                    continue;
                }
                let stored = match within.contains(&y) {
                    true => section.map(|s| unpack(s.temperatures[first + y as usize])),
                    false => self.at(p),
                };
                let temperature = stored.or_else(|| world.ground_at(p)).unwrap_or(outdoors);
                let temperature = if block.is_any_ice() { temperature.min(0.0) } else { temperature };
                grid.set(IVec3::new(x, y, z), m.mass, m.resistance(), temperature);
            }
        }
        grid
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub cells: PlaceSet<IVec3>,
    /// Where it's open to the outdoors: cells of it, and a side of each that is.
    pub holes: Vec<(IVec3, IVec3)>,
    /// Those with flames.
    pub fires: Vec<IVec3>,
    /// What fires, torches, the player and animals in it give off to the air, per second.
    heat: f32,
    pub temperature: f32,
    /// How much smoke is in it, in blocks of air, and the cells where that is, or will be.
    smoke: f32,
    smoky: PlaceSet<IVec3>,
}

impl Room {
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
    fn thickness(&self) -> BTreeMap<i32, f32> {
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
    fn fill(&mut self, before: impl Iterator<Item = IVec3>, dt: f32) {
        self.smoky = self.fires.iter().flat_map(|&fire| self.spread(fire).trapped()).collect();
        let (most, made) = (self.smoky.len() as f32, self.fires.len() as f32 * FIRE_SMOKE * dt);
        self.smoke = (self.smoke + made).min(most.max(self.smoke - SMOKE_CLEARS * dt));
        if self.smoke > most {
            // It's still clearing.
            self.smoky.extend(before.filter(|p| self.cells.contains(p)));
        }
    }

    /// Heat the air, by what gives off heat in it and by what's around it. The blocks around get the opposite of that in their sweep.
    fn sweep(&mut self, world: &World, blocks: &Blocks, weather: &Weather) {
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

pub(crate) const SIDES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y];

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
fn survey(world: &World, start: IVec3) -> Result<Room, PlaceSet<IVec3>> {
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
            room.fires.push(p);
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
    let few = (last.x - first.x + 1) * (last.z - first.z + 1) <= 16;
    few.then(|| all.map(|pos| (pos, world.chunk(pos).map(|c| c.stamp()))).collect())
}

type Stamps = Vec<(ChunkPos, Option<u64>)>;

/// Where `survey` found no room, so that it isn't asked again until something around there changes. Animals stand at the
/// same places for long.
#[derive(Default)]
struct NoRooms {
    last: Places<IVec3, Stamps>,
    now: Places<IVec3, Stamps>,
}

impl NoRooms {
    fn survey(&mut self, world: &World, start: IVec3) -> Option<Room> {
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
    fn pass(&mut self) {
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
fn behind_walls(world: &World, rooms: &[Room]) -> PlaceSet<IVec3> {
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

/// What gives off heat, besides fires.
#[derive(Clone, Copy)]
pub(crate) struct Warm {
    pub pos: IVec3,
    /// How much, per second. It's less than 0 for what takes heat.
    pub heat: f32,
    /// Where it radiates from, if it does, like flames.
    pub flame: Option<Point>,
    /// Burrows aren't simulated just because something lives there: there are too many.
    pub in_burrow: bool,
}

/// They're made anew each time, so these are the same only if it's the same ones.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Rooms(Arc<Vec<Room>>);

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

/// Something that radiates.
#[derive(Clone, Copy)]
struct Flame {
    at: Point,
    /// How much heat, per second. Less than 0 is cold.
    radiates: f32,
}

/// The heat that each cell catches, per second, by what it ran into and where it came from, and whether that's snow.
type Hits = HashMap<(IVec3, IVec3, bool), f32>;

/// What radiation ran into.
pub(crate) struct Hit {
    pub pos: IVec3,
    /// Where it came from.
    pub front: IVec3,
    /// Nothing but snow that lies there.
    pub snow: bool,
}

/// What a ray runs into in a cell that it goes through, if there's anything: what keeps air in, or the snow on the ground.
pub(crate) fn hit_by(world: &World, step: &Step, block: Block, from: impl Into<Vec3>, direction: Vec3) -> Option<Hit> {
    let from = from.into();
    let snow = world.snow_at(step.pos).filter(|&(layers, packed)| !packed || layers < 8);
    let hits_snow = snow.is_some_and(|(layers, _)| {
        let lowest = from.y + direction.y * if direction.y < 0.0 { step.leaves } else { step.enters };
        lowest - (step.pos.y as f32) < f32::from(layers) / 8.0
    });
    (hits_snow || !lets_air_by(block)).then_some(Hit { pos: step.pos, front: step.front, snow: hits_snow })
}

/// What radiation of flames from a point runs into first.
fn first_hit(world: &World, from: impl Into<Vec3>, direction: Vec3, reach: f32) -> Option<Hit> {
    let from = from.into();
    let blocks = Lookup::new(world, from.floor().as_ivec3());
    for step in march(from, direction, reach) {
        let block = blocks.at(step.pos)?;
        if let Some(hit) = hit_by(world, &step, block, from, direction) {
            return Some(hit);
        }
    }
    None
}

impl Flame {
    /// Add what each cell catches in a sweep to the average.
    fn shine(&self, world: &World, sweep: u32, hits: &mut Hits) {
        // Spread evenly over all directions, so that what something catches is as much as it looks big from there. Each
        // sweep's are in the gaps between the last ones': these two numbers leave the fewest.
        let along = (f64::from(sweep) * 0.754_877_666).fract() as f32;
        let turn = (f64::from(sweep) * 0.569_840_291).fract() as f32 * std::f32::consts::TAU;
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        let rays = (self.radiates.abs() / RAY).min(MOST_RAYS).ceil();
        for i in 0..rays as u32 {
            let y = 1.0 - 2.0 * (i as f32 + along) / rays;
            let (sin, cos) = (i as f32 * golden + turn).sin_cos();
            let direction = Vec3::new(cos, 0.0, sin) * (1.0 - y * y).sqrt() + Vec3::Y * y;
            if let Some(hit) = first_hit(world, self.at, direction, RADIATES) {
                *hits.entry((hit.pos, hit.front, hit.snow)).or_default() += self.radiates / rays / AVERAGED;
            }
        }
    }
}

/// What each sweep's rays are less of all that is averaged, see `AVERAGED`.
fn fade(hits: &mut Hits) {
    hits.retain(|_, heat| {
        *heat *= 1.0 - 1.0 / AVERAGED;
        heat.abs() > NEGLIGIBLE
    });
}

/// How much of the heat that a block's face gets goes into it. The rest goes to the air in front.
fn goes_into(world: &World, p: IVec3, snow: bool) -> f32 {
    goes_into_of(world.at(p).and_then(material).filter(|_| !snow))
}

fn goes_into_of(material: Option<Material>) -> f32 {
    AIR_RESISTANCE / (AIR_RESISTANCE + material.map_or(0.0, Material::resistance))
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

/// How warm it is around the players.
pub struct Heat {
    /// Those with players, or anything else that gives off heat, in them, and those still warm from that.
    rooms: Rooms,
    /// How many of those there are. The rest are behind their walls, which heat gets through, so they're found again
    /// for each sweep, from a cell in each.
    main_rooms: usize,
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
    /// What the sun's rays hit in the last few sweeps, on average, where blocks are simulated. What that does to water, ice
    /// and snow isn't up to this.
    sunlit: Hits,
    /// Where something grows in a room: those are simulated even if nothing in them gives off heat.
    sheltered: Vec<IVec3>,
    /// Seconds since the last sweep.
    unswept: f32,
    no_rooms: NoRooms,
}

impl Default for Heat {
    fn default() -> Self {
        Self {
            rooms: Rooms::default(),
            main_rooms: 0,
            behind: Vec::new(),
            blocks: Blocks::default(),
            here: Here::default(),
            flames: Vec::new(),
            hits: HashMap::default(),
            sweeps: 0,
            caught: Places::default(),
            sunlit: HashMap::default(),
            sheltered: Vec::new(),
            unswept: 0.0,
            no_rooms: NoRooms::default(),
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
        self.here.place.map(|i| &self.rooms[i])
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
    pub(crate) fn smoke_passing(&self, world: &World, p: IVec3) -> f32 {
        let below = (1..=SMOKE_RISES).filter_map(|y| world.at(p - IVec3::Y * y));
        let over_fire = below.take_while(|&b| lets_air_by(b)).any(Block::has_flames);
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

    /// How much warmer a body feels there for what radiates heat to it, in degrees.
    pub(crate) fn feels_warmer(&self, world: &World, weather: &Weather, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_at(world, body) + world.sun_on_body(weather, body)
    }

    /// How much warmer a body feels there because of flames it's in sight of, in degrees: the air would have to be that
    /// much warmer to pass it as much heat.
    pub fn radiation_at(&self, world: &World, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_of(world, body, |_| true)
    }

    /// The same for something that radiates cold. It would mostly feel its own, so it only feels what's warm.
    pub(crate) fn warm_radiation_at(&self, world: &World, body: impl Into<Point>) -> f32 {
        let body = body.into();
        self.radiation_of(world, body, |flame| flame.radiates > 0.0)
    }

    fn radiation_of(&self, world: &World, body: Point, counts: impl Fn(&&Flame) -> bool) -> f32 {
        let felt = |flame: &Flame| {
            let (to, distance) = (flame.at - body, flame.at.distance(body));
            let fire = flame.at.floor().as_ivec3();
            let blocked = || first_hit(world, body, to / distance, distance).is_some_and(|hit| !same(hit.pos, fire));
            if distance > RADIATES || (distance > CLOSEST && blocked()) {
                return 0.0;
            }
            // What passes through each block of a ball around it. A body only faces it with a quarter of its surface, as
            // balls do.
            let passes = flame.radiates / (4.0 * std::f32::consts::PI * distance.max(CLOSEST).powi(2));
            0.25 * feels_like(passes)
        };
        self.flames.iter().filter(counts).map(felt).sum()
    }

    /// The heat that something gets from flames, per second. If that's snow, all of it melts snow.
    pub(crate) fn caught(&self, p: IVec3) -> f32 {
        self.caught.get(&p).copied().unwrap_or(0.0)
    }

    /// How much warmer the air would have to be to melt snow as fast as flames do, by the top of it. However deep, what
    /// its sides catch melts it too.
    pub(crate) fn radiation_on_snow(&self, world: &World, top: IVec3) -> f32 {
        if self.caught.is_empty() {
            return 0.0;
        }
        let cells = (0..DEEPEST).map(|y| top - IVec3::Y * y).take_while(|&p| world.snow_at(p).is_some());
        feels_like(cells.map(|p| self.caught(p)).sum())
    }

    /// Let flames radiate. Returns what's left of that for the air, by cell: blocks that keep heat in better get hotter on
    /// their face, and so pass more of it on to the air in front.
    fn shine(&mut self, world: &World) -> Places<IVec3, f32> {
        fade(&mut self.hits);
        // At first there's nothing to average, as after loading, so make up for the sweeps before: rooms would cool down.
        let sweeps = if self.sweeps == 0 { AVERAGED as u32 } else { 1 };
        for _ in 0..sweeps {
            self.sweeps = self.sweeps.wrapping_add(1);
            for flame in &self.flames {
                flame.shine(world, self.sweeps, &mut self.hits);
            }
        }
        self.caught.clear();
        let mut airs = Places::default();
        for (&(p, front, snow), &heat) in &self.hits {
            let into = goes_into(world, p, snow);
            *self.caught.entry(p).or_default() += heat * into;
            *airs.entry(front).or_default() += heat * (1.0 - into);
        }
        airs
    }

    /// Let the sun shine on what's simulated. Returns the heat that each block gets, per second, and that the air gets, by
    /// cell, as in `shine`.
    fn shine_sun(&mut self, world: &World, weather: &Weather) -> [Places<IVec3, f32>; 2] {
        fade(&mut self.sunlit);
        let sun = weather.sun();
        let beam = sun::beam(sun);
        if beam > 0.0 {
            let turn = |by: f64| (f64::from(self.sweeps) * by).fract() as f32;
            let moved = [turn(0.754_877_666), turn(0.569_840_291)];
            let sections = || self.blocks.sections.keys().filter(|s| world.chunk(ChunkPos::new(s.x, s.z)).is_some());
            // It's about as cloudy everywhere in one.
            let sunshine = |s: IVec3| weather.at((s * SIZE + SIZE / 2).as_vec3()).sunshine;
            let sunshine: HashMap<_, _> = sections().map(|&s| (s, sunshine(s))).filter(|s| s.1 > 0.0).collect();
            let heat = beam * sun.y * SUN_RAYS_APART.powi(2) / AVERAGED;
            for (from, reach) in sun::rays(sunshine.keys().copied(), sun, SUN_RAYS_APART, moved) {
                let (Some(hit), left) = sun::shines_on(world, from, -sun, reach) else { continue };
                let Some(sunshine) = sunshine.get(&section_of(hit.pos)).filter(|_| !hit.snow) else { continue };
                let takes = world.at(hit.pos).map_or(1.0, sun::takes);
                *self.sunlit.entry((hit.pos, hit.front, false)).or_default() += heat * left * sunshine * takes;
            }
        }
        let [mut blocks, mut airs] = [Places::default(), Places::default()];
        for (&(p, front, snow), &heat) in &self.sunlit {
            let into = goes_into(world, p, snow);
            *blocks.entry(p).or_default() += heat * into;
            *airs.entry(front).or_default() += heat * (1.0 - into);
        }
        [blocks, airs]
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
        // With how many times as fast as usual each burns.
        fires: impl Iterator<Item = (IVec3, f32)>,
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
        let no_rooms = &mut self.no_rooms;
        no_rooms.pass();
        let mut find = |start: IVec3, rooms: &mut Vec<Room>| {
            if let Some(i) = rooms.iter().position(|r| r.cells.contains(&start)) {
                return Some(i);
            }
            rooms.push(no_rooms.survey(world, start)?);
            Some(rooms.len() - 1)
        };
        let mut rooms = Vec::new();
        for &head in heads {
            find(head, &mut rooms);
        }
        self.flames.clear();
        let mut open_fires = Vec::new();
        for (fire, burns) in fires {
            let Some(block) = world.at(fire).filter(|b| b.fire() > 0.0) else { continue };
            let heat = FIRE_HEAT * block.fire();
            self.flames.push(Flame { at: Point::from(fire.as_vec3() + 0.5), radiates: RADIATED * heat * burns });
            if let Some(i) = find(fire, &mut rooms) {
                // What it gives off otherwise is already counted.
                rooms[i].heat += (1.0 - RADIATED) * heat * (burns - 1.0);
            } else {
                open_fires.push(fire);
            }
        }
        let flames = warm.iter().filter_map(|w| Some(Flame { at: w.flame?, radiates: RADIATED * w.heat }));
        self.flames.extend(flames.filter(|f| world.at(f.at.floor().as_ivec3()).is_some()));
        for start in left {
            find(start, &mut rooms);
        }
        let (in_burrows, elsewhere): (Vec<&Warm>, Vec<_>) = warm.iter().partition(|w| w.in_burrow);
        for w in elsewhere.into_iter().filter(|w| world.at(w.pos).is_some_and(lets_air_by)) {
            if let Some(i) = find(w.pos, &mut rooms) {
                rooms[i].heat += w.heat * if w.flame.is_some() { 1.0 - RADIATED } else { 1.0 };
                if world.at(w.pos).is_some_and(|b| b.engine().is_some()) {
                    // They smoke like any other fire.
                    rooms[i].fires.push(w.pos);
                }
            } else if w.flame.is_some() && w.heat.abs() > TORCH_HEAT {
                // Torches hardly matter to what's around them.
                open_fires.push(w.pos);
            }
        }
        for w in in_burrows {
            if let Some(room) = rooms.iter_mut().find(|r| r.cells.contains(&w.pos)) {
                room.heat += w.heat;
            }
        }
        self.unswept += dt;
        if self.unswept >= SWEEP {
            self.sheltered = grows.filter(|&p| world.at(p).is_some() && is_indoors(world, p)).collect();
        }
        let mut open = PlaceSet::default();
        self.sheltered.retain(|&p| {
            if rooms.iter().any(|r| r.cells.contains(&p)) {
                return true;
            }
            if open.contains(&p) {
                return false;
            }
            match survey(world, p) {
                Ok(room) => rooms.push(room),
                Err(cells) => {
                    open.extend(cells);
                    return false;
                }
            }
            true
        });
        self.main_rooms = rooms.len();
        if self.unswept >= SWEEP {
            self.behind.clear();
            let mut not_rooms = PlaceSet::default();
            for start in behind_walls(world, &rooms) {
                if not_rooms.contains(&start) || rooms.iter().any(|r| r.cells.contains(&start)) {
                    continue;
                }
                match survey(world, start) {
                    Ok(room) => {
                        rooms.push(room);
                        self.behind.push(start);
                    }
                    Err(cells) => not_rooms.extend(cells),
                }
            }
        } else {
            for &start in self.behind.iter().filter(|&&p| world.at(p).is_some_and(lets_air_by)) {
                find(start, &mut rooms);
            }
        }
        self.blocks.cover(world, &rooms, &open_fires, weather);
        for room in &mut rooms {
            // The air that was already in a room keeps its temperature; the rest came from outside.
            let air = |&p: &IVec3| self.blocks.at(p).unwrap_or_else(|| world.unheated(weather, p));
            room.temperature = room.cells.iter().map(air).sum::<f32>() / room.cells.len() as f32;
            // So does its smoke.
            let kept = |old: &Room| {
                let shared = if old.smoke > 0.0 { old.cells.intersection(&room.cells).count() } else { 0 };
                old.smoke * shared as f32 / old.cells.len() as f32
            };
            room.smoke = self.rooms.iter().map(kept).sum();
            room.fill(self.rooms.iter().flat_map(|old| old.smoky.iter().copied()), dt);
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
        if let Some(section) = self.blocks.sections.get_mut(&section_of(p)) {
            let temperature = &mut section.temperatures[index(p)];
            *temperature = pack(unpack(*temperature).min(room).min(outdoors));
        }
    }

    /// Make what was just put in a cell this warm.
    fn set(&mut self, p: IVec3, temperature: f32) {
        if let Some(section) = self.blocks.sections.get_mut(&section_of(p)) {
            section.temperatures[index(p)] = pack(temperature);
        }
    }

    /// How warm a place is.
    pub fn temperature(&self, world: &World, weather: &Weather, p: IVec3) -> f32 {
        self.temperature_by(world, || weather.outdoors(p.as_vec3()), p)
    }

    /// The same, by how warm it is outdoors there.
    pub(crate) fn temperature_by(&self, world: &World, outdoors: impl Fn() -> f32, p: IVec3) -> f32 {
        let known = match world.at(p) {
            Some(block) if block.is_water() => None,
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
            if lets_air_by(chunk.get(c.x, p.y, c.z)) {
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

    /// Bring along what another world's `heat` has in the sections that a place is in. `to` is where a cell goes, and
    /// `outdoors` is how warm it is around there.
    pub(crate) fn bring(
        &mut self,
        heat: &Heat,
        is_near: impl Fn(IVec3) -> bool,
        to: impl Fn(IVec3) -> IVec3,
        outdoors: impl Fn(IVec3) -> f32,
    ) {
        for (&s, section) in heat.blocks.sections.iter().filter(|(s, _)| is_near(**s * SIZE + SIZE / 2)) {
            for (c, &temperature) in cells(0, SIZE).zip(&section.temperatures) {
                let p = to(s * SIZE + c);
                let s = section_of(p);
                if !(0..HEIGHT / SIZE).contains(&s.y) {
                    continue;
                }
                let new = self.blocks.sections.entry(s).or_insert_with(|| Section {
                    temperatures: cells(0, SIZE).map(|c| pack(outdoors(s * SIZE + c))).collect(),
                    unused: 0,
                });
                new.temperatures[index(p)] = temperature;
            }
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

impl Sim {
    /// The heat that a fire gives off, per second.
    pub(crate) fn fire_heat(&self, fire: IVec3) -> f32 {
        FIRE_HEAT * self.burns(fire) * self.world.at(fire).map_or(0.0, Block::fire)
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

    /// A world with nothing for a while around a cell in mid-air, and a flame there.
    fn lit() -> (World, IVec3, Heat) {
        let mut world = made::world(1, 2);
        let fire = world.prepare(0, 0).floor().as_ivec3() + IVec3::Y * 20;
        cells(-5, 6).for_each(|c| world.set(fire + c, Block::Air));
        let flames = vec![Flame { at: Point::from(fire.as_vec3() + 0.5), radiates: 100.0 }];
        (world, fire, Heat { flames, ..Heat::default() })
    }

    #[test]
    fn temperatures_are_stored_as_they_are() {
        for temperature in [-273.0, -100.25, -64.0, -63.5, 0.0, 21.75, 2500.0] {
            assert_eq!(unpack(pack(temperature)), temperature);
        }
        // As in saves.
        assert_eq!((pack(-64.0), pack(0.0)), (0, 64 * 512));
    }

    #[test]
    fn cold_is_heat_with_a_minus_sign() {
        let (mut world, fire, mut heat) = lit();
        world.set(fire + IVec3::X * 3, Block::Planks);
        let at = fire.as_vec3() + 0.5 - Vec3::X * 2.0;
        let (airs, felt) = (heat.shine(&world), heat.radiation_at(&world, at));
        let caught = heat.caught;
        let flames = vec![Flame { radiates: -heat.flames[0].radiates, ..heat.flames[0] }];
        let mut heat = Heat { flames, ..Heat::default() };
        let colder = heat.shine(&world);
        assert!(felt > 0.0 && heat.radiation_at(&world, at) == -felt);
        assert!(!caught.is_empty() && caught.iter().all(|(p, h)| heat.caught(*p) == -h));
        assert!(!airs.is_empty() && airs.iter().all(|(p, h)| colder[p] == -h));
    }

    #[test]
    fn all_that_is_radiated_gets_somewhere_once() {
        for wall in [Block::Stone, Block::Clay, Block::Window] {
            let (mut world, fire, mut heat) = lit();
            for c in cells(-3, 4).filter(|c| c.abs().max_element() == 3) {
                world.set(fire + c, wall);
            }
            for _ in 0..200 {
                heat.shine(&world);
            }
            let airs = heat.shine(&world);
            let (walls, air) = (heat.caught.values().sum::<f32>(), airs.values().sum::<f32>());
            assert!((walls + air - 100.0).abs() < 1.0 && air > 0.0, "{wall:?}: {walls} {air}");
            let faces = [IVec3::X, IVec3::Y, IVec3::NEG_Z].map(|side| heat.caught(fire + side * 3));
            assert!(faces.iter().all(|f| *f > 2.0 * heat.caught(fire + IVec3::new(3, 2, 2))), "{faces:?}");
        }
    }

    #[test]
    fn what_is_caught_is_steady_and_the_same_on_all_sides() {
        let (mut world, fire, mut heat) = lit();
        heat.flames[0].radiates = RADIATED * FIRE_HEAT;
        for c in cells(-4, 5).filter(|c| c.abs().max_element() == 4) {
            world.set(fire + c, Block::Stone);
        }
        (0..200).for_each(|_| drop(heat.shine(&world)));
        let sides =
            [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y].map(|side| fire + side * 4);
        let mut all = Vec::new();
        for _ in 0..50 {
            heat.shine(&world);
            all.extend(sides.map(|p| heat.caught(p)));
        }
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        assert!(all.iter().all(|h| (h / mean - 1.0).abs() < 0.25), "{mean} {all:?}");
        // It fades once the fire is out.
        heat.flames.clear();
        (0..200).for_each(|_| drop(heat.shine(&world)));
        assert!(heat.caught.is_empty());
    }

    /// Level ground, 9 blocks high in the air, with a roof of some block over it, and what the sun does to each in a sweep.
    fn sunlit(roof: Block, weather: &Weather) -> [f32; 2] {
        let mut world = made::world(1, 3);
        let p = world.prepare(0, 0).floor().as_ivec3();
        for (x, z) in (-40..=40).flat_map(|x| (-40..=40).map(move |z| (x, z))) {
            (0..60).for_each(|y| world.set(p + IVec3::new(x, y, z), Block::Air));
            world.set(p + IVec3::new(x, 9, z), Block::Dirt);
            world.set(p + IVec3::new(x, 12, z), roof);
        }
        let mut heat = Heat::default();
        heat.blocks.cover(&world, &[], &[p + IVec3::Y * 10], weather);
        let mut all = [Places::default(), Places::default()];
        for _ in 0..200 {
            heat.sweeps += 1;
            all = heat.shine_sun(&world, weather);
        }
        let [blocks, _] = all;
        let mean = |y: i32| {
            let near = (-4..=4).flat_map(|x| (-4..=4).map(move |z| p + IVec3::new(x, y, z)));
            near.map(|p| blocks.get(&p).copied().unwrap_or(0.0)).sum::<f32>() / 81.0
        };
        [mean(9), mean(12)]
    }

    #[test]
    fn the_sun_shines_through_glass_and_not_at_night_or_through_clouds() {
        let at = |t: f64| (Weather::new(1, t), Weather::new(1, t).at(Vec3::Y * 80.0));
        let hours = || (0..24 * 24).map(|h| at(f64::from(h) / 24.0 * crate::DAY));
        let best =
            |a: &(Weather, crate::climate::Local), b: &(Weather, crate::climate::Local)| a.1.sun.total_cmp(&b.1.sun);
        let (sunny, here) = hours().max_by(best).expect("a year has hours");
        let (night, _) = hours().find(|w| w.0.sun().y < 0.0 && w.1.clouds == 0.0).expect("there are clear nights");
        let (cloudy, _) = hours().find(|w| w.0.sun().y > 0.5 && w.1.clouds == 1.0).expect("there are thick clouds");
        let into = |block: Block| goes_into_of(material(block)) * here.sun;
        let [ground, _] = sunlit(Block::Air, &sunny);
        assert!((ground / into(Block::Dirt) - 1.0).abs() < 0.1, "all of it, once: {ground} of {}", here.sun);
        let [under_glass, glass] = sunlit(Block::Glass, &sunny);
        assert!((under_glass / ground - 0.8).abs() < 0.05 && glass == 0.0, "{under_glass} of {ground}");
        let [under_planks, planks] = sunlit(Block::Planks, &sunny);
        assert!(under_planks == 0.0 && (planks / into(Block::Planks) - 1.0).abs() < 0.1, "{under_planks} {planks}");
        assert_eq!((sunlit(Block::Glass, &night), sunlit(Block::Glass, &cloudy)), ([0.0; 2], [0.0; 2]));
    }

    #[test]
    fn radiation_gets_weaker_with_distance_and_not_through_walls() {
        let (mut world, fire, heat) = lit();
        let at = |world: &World, x: f32| heat.radiation_at(world, fire.as_vec3() + 0.5 + Vec3::X * x);
        let (near, far) = (at(&world, 2.0), at(&world, 4.0));
        assert!(near > 0.0 && (near / far - 4.0).abs() < 0.01, "{near} {far}");
        world.set(fire + IVec3::X * 3, Block::Planks);
        assert_eq!((at(&world, 2.0), at(&world, 4.0), at(&world, -4.0)), (near, 0.0, far));
    }
}
