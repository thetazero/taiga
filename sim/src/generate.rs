//! The taiga: forest, bogs, lakes, rivers, and mountains with snow on top.
//! A chunk depends only on the seed and its position.

use crate::boulders;
use crate::caves::{self, Hollow};
use crate::chunk::{Chunk, ChunkPos, HEIGHT, SIZE};
use crate::climate::latitude;
use crate::coal;
use crate::copper;
use crate::craters;
use crate::depths;
use crate::iron;
use crate::lairs;
use crate::lakes::{self, Basin};
use crate::mountains::{self, Mountain};
use crate::noise::{fractal_over, mix, noise_over, place_hash, place_hash01, smoothstep};
use crate::reeds;
use crate::rivers::{self, Tier};
use crate::soil::{self, BARELY, Soil};
use crate::torus::{self, AROUND, wrap};
use crate::{Berry, Block};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// The y of the highest water block of big lakes. Rivers and ponds are higher: see `level`.
pub const WATER_LEVEL: i32 = 48;
/// Trees are kept apart by standing at most one per square cell this wide.
pub const TREE_CELL: i32 = 4;
/// How far leaves reach sideways from a trunk.
pub(crate) const TREE_REACH: i32 = 3;

/// How much of the ground under trees has sticks on it.
const STICKS: f32 = 0.05;

/// Above this much over the water, steep ground is bare rock.
pub(crate) const ROCKY: i32 = 14;
/// Roughly how far over the water it's too high for trees, where the player starts.
const TREE_LINE: f32 = 78.0;
/// The same for anything but bare rock.
const MEADOWS: f32 = 125.0;

/// From how much `lift` on there's tundra.
const TUNDRA: f32 = 42.0;

/// How much higher up a place may as well be for what grows there, in blocks: it's colder in the north.
pub(crate) fn lift(seed: u32, x: i32, z: i32) -> f32 {
    let north = -latitude(z as f32);
    if north < 0.1 {
        return 0.0;
    }
    let ragged = 0.07 * fractal_over(seed ^ 0x7D4, x as f32, z as f32, 500.0, 3);
    95.0 * smoothstep(0.2, 0.75, north + ragged)
}

/// How far the land has sunk into the ocean, in blocks. The seabed isn't as deep as that: see `seabed`.
fn sunk(z: f32) -> f32 {
    // From the middle of the ocean, whichever way around the world is shorter.
    let from = (z - OCEAN).rem_euclid(AROUND as f32);
    let from = from.min(AROUND as f32 - from);
    DEEPEST * smoothstep(SINKS, 0.0, from).powf(STEEPER)
}

/// The z of the middle of the ocean, and how far from it land starts to sink. It's farther south than where it's warmest,
/// so the ocean is wide, but starts as close to where the player does.
const OCEAN: f32 = 9500.0;
const SINKS: f32 = 5800.0;
/// How far land sinks in the middle, so that only the highest mountains stick out; and how gradually that starts.
const DEEPEST: f32 = 125.0;
const STEEPER: f32 = 1.8;

/// How high the ground is where the land would be this high, given how far it has sunk. The deeper in the ocean, the
/// more it levels out, since there's only so much room below.
fn seabed(height: f32, sunk: f32) -> f32 {
    let under = WATER_LEVEL as f32 - height;
    if under <= 0.0 || sunk <= 0.0 {
        return height;
    }
    let level = WATER_LEVEL as f32 - SEABED * under / (SEABED + under);
    mix([height, level], smoothstep(0.0, 10.0, sunk))
}

/// The depth that the ocean gets close to, in blocks.
const SEABED: f32 = 45.0;

/// The y of the highest ground block in a column, or of the boulder that lies there.
pub fn ground(seed: u32, x: i32, z: i32) -> i32 {
    boulders::at(seed, x, z).map_or_else(|| bare_ground(seed, x, z), |[_, high]| high)
}

/// The lowest and highest y of the boulder in a column, if there's one.
pub fn boulder_at(seed: u32, x: i32, z: i32) -> Option<[i32; 2]> {
    boulders::at(seed, x, z)
}

/// As `ground`, without boulders.
pub(crate) fn bare_ground(seed: u32, x: i32, z: i32) -> i32 {
    column(seed, x, z).height as i32 + salt(seed, x, z)
}

/// The y of the ground that a boulder would lie on, if there's room for one of this size: where it's dry and rather flat,
/// and not in a bog, where it would sink.
pub(crate) fn boulder_lies(seed: u32, x: i32, z: i32, size: f32) -> Option<i32> {
    let middle = column(seed, x, z);
    let base = middle.height as i32;
    if middle.away < size + 4.0 {
        return None;
    }
    let side = size.ceil() as i32;
    let uneven = (size * 0.4) as i32;
    let mut around = [-side, 0, side].into_iter().flat_map(|dx| [-side, 0, side].map(|dz| (x + dx, z + dz)));
    let fits = |(x, z): (i32, i32)| {
        let Column { height, level, open, .. } = column(seed, x, z);
        let y = height as i32;
        y - level >= 2 && (y - base).abs() <= uneven.max(1) && open.is_none() && salt(seed, x, z) == 0
    };
    (around.all(fits) && bare_surface(seed, x, z, base).top != Block::BogMoss).then_some(base)
}

/// The y of the highest block of the water in a column, or close by. Where the ground is as high, it's dry.
pub fn level(seed: u32, x: i32, z: i32) -> i32 {
    column(seed, x, z).level
}

/// Whether there's water in a column.
pub fn is_wet(seed: u32, x: i32, z: i32) -> bool {
    let column = column(seed, x, z);
    (column.height as i32) < column.level
}

/// The lowest and highest y of the air under a bridge of rock, if there's one in a column.
pub fn under_bridge(seed: u32, x: i32, z: i32) -> Option<[i32; 2]> {
    column(seed, x, z).open
}

#[derive(Clone, Copy)]
struct Column {
    height: f32,
    /// As `level`.
    level: i32,
    /// How far it is to a river or pond, in blocks.
    away: f32,
    spring: Option<Tier>,
    /// As `under_bridge`.
    open: Option<[i32; 2]>,
}

fn column(seed: u32, x: i32, z: i32) -> Column {
    type Known = Vec<Option<((u32, i32, i32), Column)>>;
    /// How many columns each thread remembers. A power of 2.
    const COLUMNS: usize = 1 << 14;
    thread_local! {
        static KNOWN: RefCell<Known> = RefCell::new(vec![None; COLUMNS]);
    }
    // So that it's exactly the same from either side of the world.
    let (x, z) = (wrap(x), wrap(z));
    let (key, index) = ((seed, x, z), place_hash(seed ^ 0xC01, x, z) as usize % COLUMNS);
    if let Some((_, column)) = KNOWN.with_borrow(|known| known[index].filter(|k| k.0 == key)) {
        return column;
    }
    let (fx, fz) = (x as f32, z as f32);
    let shore = Shore::new(seed, fx, fz);
    let here = lie_by(seed, fx, fz, &shore);
    let land = |bx, bz| if (bx, bz) == (x, z) { here } else { lie(seed, bx as f32, bz as f32) };
    let shaped = rivers::shape(seed, x, z, land, shore.basin, |bx, bz| {
        let (fx, fz) = (bx as f32, bz as f32);
        let (is_lake, lie) = if (bx, bz) == (x, z) {
            (shore.is_lake(seed, fx, fz), here)
        } else {
            let shore = Shore::new(seed, fx, fz);
            (shore.is_lake(seed, fx, fz), lie_by(seed, fx, fz, &shore))
        };
        is_lake || craters::is_flooded(seed, fx, fz, lie)
    });
    let (mut height, open) = rugged(seed, fx, fz, &shore, shaped.away, shaped.height);
    if shaped.away > ISLAND_REACH {
        height = height.max(island(seed, fx, fz, &shore));
    }
    let height = seabed(height, sunk(fz)).clamp(8.0, HEIGHT as f32 - 24.0);
    let level = shaped.level.unwrap_or(WATER_LEVEL).max(WATER_LEVEL);
    let column = Column { height, level, away: shaped.away, spring: shaped.spring, open };
    KNOWN.with_borrow_mut(|known| known[index] = Some((key, column)));
    column
}

fn height(seed: u32, x: i32, z: i32) -> f32 {
    column(seed, x, z).height
}

/// Outcrops of rock salt are kept apart by having at most one per square cell this wide.
const SALT_CELL: i32 = 80;
/// How far one reaches from its middle.
const SALT_REACH: i32 = 3;

/// How far rock salt sticks out of the ground in a column: 0 if there's none.
fn salt(seed: u32, x: i32, z: i32) -> i32 {
    let (x, z) = (wrap(x), wrap(z));
    let (cell_x, cell_z) = (x.div_euclid(SALT_CELL), z.div_euclid(SALT_CELL));
    let h = place_hash(seed ^ 0x5A17, cell_x * SALT_CELL, cell_z * SALT_CELL);
    let spread = (SALT_CELL - 2 * SALT_REACH) as u32;
    let (middle_x, middle_z) = (
        cell_x * SALT_CELL + SALT_REACH + (h % spread) as i32,
        cell_z * SALT_CELL + SALT_REACH + (h / 1024 % spread) as i32,
    );
    let distance = ((x - middle_x) as f32).hypot((z - middle_z) as f32);
    let ragged = place_hash01(seed ^ 0x5A18, x, z);
    if distance + ragged > SALT_REACH as f32 {
        return 0;
    }
    // Neither in water or bogs, nor up on mountains.
    let up = height(seed, middle_x, middle_z) as i32 - WATER_LEVEL;
    if !(4..40).contains(&up) || height(seed, x, z) as i32 - level(seed, x, z).max(WATER_LEVEL) < 3 {
        return 0;
    }
    // Sheer, so that snow doesn't hide it.
    if distance < 1.5 { 3 + (ragged * 2.0) as i32 } else { 2 + (ragged * 2.0) as i32 }
}

/// How far it is to the big lake of a basin.
struct Shore {
    basin: Basin,
    /// From the shore, less than 0 in the lake. About 500 blocks are 1.
    from: f32,
    /// From the shore, 0, up to the edge of the basin, 1.
    up: f32,
}

impl Shore {
    fn new(seed: u32, x: f32, z: f32) -> Self {
        let basin = lakes::basin(seed, x, z);
        let land = basin.shore.max(0.0);
        Self { basin, from: basin.shore / 500.0, up: (land / (land + basin.inside).max(1.0)).powf(LOWLAND) }
    }

    /// Whether a column is in the lake, or in the ocean.
    fn is_lake(&self, seed: u32, x: f32, z: f32) -> bool {
        self.from < 0.0 || (sunk(z) > 0.0 && hills(seed, x, z, self) < sunk(z))
    }
}

/// How much of the land by lakes is low. At 1, it rises evenly.
const LOWLAND: f32 = 1.5;
/// How many have islands.
const WITH_ISLANDS: f32 = 0.65;
/// Islands keep this far from rivers, in blocks.
const ISLAND_REACH: f32 = 20.0;

/// The height of the land, before rivers.
pub(crate) fn lie(seed: u32, x: f32, z: f32) -> f32 {
    lie_by(seed, x, z, &Shore::new(seed, x, z))
}

fn lie_by(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let height = smooth_by(seed, x, z, shore);
    if shore.from < 0.0 { height } else { craters::shape(seed, x, z, lakes::shape(seed, x, z, height)) }
}

/// The same, without the hollows of smaller lakes, and without craters.
pub(crate) fn lie_without_hollows(seed: u32, x: f32, z: f32) -> f32 {
    smooth_by(seed, x, z, &Shore::new(seed, x, z))
}

/// The same, but `None` in big lakes and the ocean.
pub(crate) fn dry_land(seed: u32, x: f32, z: f32) -> Option<f32> {
    let shore = Shore::new(seed, x, z);
    (!shore.is_lake(seed, x, z)).then(|| smooth_by(seed, x, z, &shore))
}

/// How far land is over the lakes, before it sinks, without bogs.
fn hills(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let up = shore.up;
    let hills = fractal_over(seed, x, z, 130.0, 4) * 13.0 * smoothstep(0.0, 0.2, up);
    let mut height = 0.5 + 3.5 * smoothstep(0.0, 0.05, shore.from) + 32.0 * up + hills;

    // Ranges, with ridges along them.
    let range = range_by(seed, x, z, shore);
    if range > 0.0 {
        height += mountains::plain(seed, x, z, range);
    }
    // Only lakes are as low as lakes.
    height.max(0.5 + 0.1 * height.max(0.0))
}

fn smooth_by(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let sunk = sunk(z);
    if shore.from < 0.0 {
        let deep = 0.1 + shore.basin.deep * smoothstep(0.0, -shore.basin.deepens, shore.basin.shore);
        return WATER_LEVEL as f32 - deep - sunk;
    }
    let mut height = hills(seed, x, z, shore) - sunk;
    // Bogs end where the sea gets to them.
    let bog = bog(seed, x, z, shore) * smoothstep(2.0, 0.0, sunk);
    if bog > 0.0 {
        // Pools in the middle of it, and away from those, so that they're easy to get out of, hummocks.
        let wet = noise_over(seed ^ 0xB07, x, z, 17.0);
        let pool = smoothstep(0.22, 0.4, wet) * smoothstep(POOLS, 1.0, bog);
        let hummock = smoothstep(0.1, -0.1, wet) * noise_over(seed ^ 0xB08, x, z, 9.0).max(0.0);
        let flat = mix([0.6 + 1.2 * hummock, -3.5], pool);
        height = mix([height, flat], bog);
    }
    WATER_LEVEL as f32 + height
}

/// How high an island is, if there's one.
fn island(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let room = smoothstep(-0.04, -0.09, shore.from);
    if room == 0.0 || place_hash01(seed ^ 0x153, shore.basin.id.0, shore.basin.id.1) > WITH_ISLANDS {
        return f32::MIN;
    }
    let shape = noise_over(seed ^ 0x151, x, z, 95.0) + 0.15 * fractal_over(seed ^ 0x152, x, z, 25.0, 2);
    let island = smoothstep(0.28, 0.75, shape) * room;
    WATER_LEVEL as f32 - shore.basin.deep + (13.0 + shore.basin.deep) * island - sunk(z)
}

/// Ranges of mountains, 0 (lowland) to 1 (the middle of one).
fn range(seed: u32, x: f32, z: f32) -> f32 {
    smoothstep(0.02, 0.42, fractal_over(seed ^ 0x51, x, z, 1000.0, 2))
}

/// The same, but not by lakes. Those in the sea are smaller, so that islands are.
fn range_by(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let by_lake = smoothstep(0.02, 0.25, shore.up);
    if by_lake == 0.0 {
        return 0.0;
    }
    range(seed, x, z) * by_lake * (1.0 - 0.5 * smoothstep(8.0, 50.0, sunk(z)))
}

/// Make mountains rugged, so far from water, given how high it is without that. Also returns from which y up to which
/// it's open under a bridge.
fn rugged(seed: u32, x: f32, z: f32, shore: &Shore, away: f32, height: f32) -> (f32, Option<[i32; 2]>) {
    let near = smoothstep(8.0, 27.0, away) * craters::spares(seed, x, z);
    let range = range_by(seed, x, z, shore);
    if near == 0.0 || range == 0.0 {
        return (height, None);
    }
    let foot = height - mountains::plain(seed, x, z, range);
    let Mountain { rise, open } = mountains::shape(seed, x, z, |x, z| range_by(seed, x, z, &Shore::new(seed, x, z)));
    let open = open.filter(|_| near == 1.0).map(|o| [(foot + o[0]) as i32 + 1, (foot + o[1]) as i32]);
    (mix([height, foot + rise], near), open)
}

/// How boggy it is, 0 to 1: in lowland that's hardly hilly, away from lakes, but not far up from them.
fn bog(seed: u32, x: f32, z: f32, shore: &Shore) -> f32 {
    let mut bog = smoothstep(0.62, 0.4, shore.up) * smoothstep(0.02, 0.1, shore.from);
    if bog > 0.0 {
        // Water stays on clay, and drains away through sand.
        let stays = 0.3 - 0.75 * drainage(seed, x, z);
        bog *= smoothstep(-0.1, 0.1, fractal_over(seed ^ 0xB06, x, z, 260.0, 2) + stays);
    }
    if bog > 0.0 {
        bog *= smoothstep(0.15, 0.0, range(seed, x, z));
        // The hills there'd be.
        bog *= smoothstep(0.5, 0.25, noise_over(seed, x, z, 130.0));
    }
    bog
}

/// From how boggy on it's a bog, and from where on that has pools. In between, it keeps them from other water.
const BOG: f32 = 0.9;
const POOLS: f32 = 0.96;

/// How much the ground rises over four blocks, and whether it's at the bottom of a cliff.
fn steepness(seed: u32, x: i32, z: i32) -> (f32, bool) {
    let here = height(seed, x, z);
    let sides = [(2, 0), (-2, 0), (0, 2), (0, -2)].map(|(dx, dz)| height(seed, x + dx, z + dz) - here);
    let (lowest, highest) = (sides.into_iter().fold(0.0, f32::min), sides.into_iter().fold(0.0, f32::max));
    ((sides[0] - sides[1]).abs().max((sides[2] - sides[3]).abs()), highest > 7.0 && lowest > -3.0)
}

/// About how wide regions of one kind of soil are, in blocks.
const REGION: f32 = 2200.0;

/// Something that differs from region to region, 0 to 1, and is mostly close to either.
fn channel(seed: u32, x: f32, z: f32) -> f32 {
    smoothstep(-0.32, 0.32, fractal_over(seed, x, z, REGION, 2))
}

/// How well water drains away, from clay, 0, to sand, 1.
fn drainage(seed: u32, x: f32, z: f32) -> f32 {
    channel(seed ^ 0x501, x, z)
}

/// How much soil there is on the rock, from scraped bare, 0, to buried, 1.
fn cover(seed: u32, x: f32, z: f32) -> f32 {
    channel(seed ^ 0x502, x, z)
}

fn fertility(seed: u32, x: f32, z: f32) -> f32 {
    channel(seed ^ 0x503, x, z)
}

/// What's in the ground of a column, from the top down.
#[derive(Clone, Copy, Debug)]
struct Ground {
    top: Block,
    under: Block,
    /// How many blocks of `under` there are.
    deep: i32,
    /// Whether there's clay under that.
    on_clay: bool,
    /// From how many blocks down to how many there's coal instead, as in `coal::under_bog`.
    coal: [i32; 2],
}

/// How thick that is.
const CLAY: i32 = 2;

impl Ground {
    fn new(top: Block, under: Block) -> Self {
        Self { top, under, deep: 3, on_clay: false, coal: [0; 2] }
    }

    /// The block this far down.
    fn at(self, down: i32) -> Block {
        match down {
            _ if (self.coal[0]..self.coal[1]).contains(&down) => Block::CoalSeam,
            0 => self.top,
            _ if down <= self.deep => self.under,
            _ if self.on_clay && down <= self.deep + CLAY => Block::Clay,
            _ => Block::Stone,
        }
    }

    /// What trees find in it, this high over water.
    fn soil(self, above_water: i32) -> Soil {
        let found = (0..soil::ROOTS).map_while(|down| self.at(down).feeds());
        let (depth, water, food) = found.fold((0.0, 0.0, 0.0), |sum, b| (sum.0 + 1.0, sum.1 + b.0, sum.2 + b.1));
        let some = f32::max(depth, 1.0);
        Soil { depth, water: water / some + soil::by_water(above_water as f32), food: food / some }
    }
}

/// What the shape of the land does to its soil.
struct Lies {
    /// How far over the big lakes, and over the water that's nearest.
    up: f32,
    above_water: f32,
    /// How much it rises over four blocks.
    steep: f32,
    /// How far it is to a river.
    away: f32,
}

/// The ground where there's neither water, nor a bank, bog or high mountain. `patch` and `blend` make edges ragged.
fn earth(seed: u32, x: i32, z: i32, lies: &Lies, forest: f32, patch: f32, blend: f32) -> Ground {
    let (fx, fz) = (x as f32, z as f32);
    let drainage = drainage(seed, fx, fz);
    // What `hills` adds: soil and water gather in hollows.
    let ridge = fractal_over(seed, fx, fz, 130.0, 2);
    let ragged = patch + 0.4 * blend;
    let deep = 2.2 + 5.0 * cover(seed, fx, fz) - 3.5 * ridge - 0.35 * lies.steep - lies.up / 60.0 + 1.5 * ragged;
    let wet = 0.95 - 0.9 * drainage - 0.5 * ridge + 0.25 * smoothstep(6.0, 0.0, lies.above_water) - lies.up / 150.0
        + 0.15 * ragged;
    // Rivers leave silt.
    let rich = fertility(seed, fx, fz) + 0.5 * smoothstep(16.0, 3.0, lies.away) + 0.2 * ragged;
    let tundra = lift(seed, x, z) + (patch + blend) * 12.0 > TUNDRA;
    if deep < 0.7 {
        return Ground::new(if patch > 0.1 { Block::Gravel } else { Block::Stone }, Block::Stone);
    }
    let deep = (deep as i32).clamp(1, soil::ROOTS - 1);
    let on_clay = drainage < 0.3 && deep > 2;
    if wet < 0.25 && rich < 0.75 && deep > 1 {
        let bare = patch + blend * 0.2 > 0.35;
        let top = if bare { Block::Sand } else { Block::SandyLichen };
        return Ground { deep, on_clay, ..Ground::new(top, Block::Sand) };
    }
    if rich > 0.75 && deep > 1 && !tundra {
        return Ground { deep, on_clay, ..Ground::new(Block::LushGrass, Block::DarkEarth) };
    }
    let top = match () {
        _ if tundra && wet < 0.5 => Block::Lichen,
        _ if tundra => Block::Moss,
        // Too thin for more.
        _ if deep < 2 && ragged < 0.2 => Block::Lichen,
        _ if forest + patch * 0.15 + blend * 0.1 < 0.04 => Block::Grass,
        _ if wet < 0.4 && ragged > -0.1 => Block::Lichen,
        _ if patch + blend * 0.12 < -0.22 => Block::Needles,
        _ => Block::Moss,
    };
    Ground { deep, on_clay, ..Ground::new(top, Block::Dirt) }
}

/// What's in the ground of a column that's this high.
fn surface(seed: u32, x: i32, z: i32, y: i32) -> Ground {
    if boulders::at(seed, x, z).is_some() {
        return Ground::new(Block::Stone, Block::Stone);
    }
    bare_surface(seed, x, z, y)
}

/// The same without boulders.
fn bare_surface(seed: u32, x: i32, z: i32, y: i32) -> Ground {
    let (x, z) = (wrap(x), wrap(z));
    if salt(seed, x, z) > 0 {
        return Ground::new(Block::RockSalt, Block::RockSalt);
    }
    let (fx, fz) = (x as f32, z as f32);
    let patch = fractal_over(seed ^ 0xA7, fx, fz, 24.0, 2);
    let column = column(seed, x, z);
    if let Some(spring) = column.spring {
        return Ground::new(spring.block(), Block::Stone);
    }
    if craters::is_core(seed, x, z) {
        return Ground::new(Block::Stone, Block::Stone);
    }
    let up = y - WATER_LEVEL;
    let above_water = y - column.level;
    let bog = if up <= 1 && sunk(fz) < 0.2 { bog(seed, fx, fz, &Shore::new(seed, fx, fz)) } else { 0.0 };
    let boggy = bog > if above_water < 0 { POOLS } else { BOG };
    if boggy && column.away >= 3.0 {
        let top = if above_water < 0 { Block::Peat } else { Block::BogMoss };
        let ground = Ground { on_clay: true, coal: coal::under_bog(seed, x, z), ..Ground::new(top, Block::Peat) };
        return Ground { top: ground.at(0), ..ground };
    }
    // Streams wash mud away.
    let patch = if column.level > WATER_LEVEL && above_water <= 1 { patch - 0.1 } else { patch };
    if above_water < 0 {
        let block = match patch {
            p if p > 0.1 => Block::Clay,
            p if p < -0.25 => Block::Gravel,
            _ => Block::Mud,
        };
        return Ground::new(block, block);
    }
    if above_water <= 1 && patch < 0.25 {
        // Banks: mostly mud, with clay and gravel showing through.
        return match patch {
            p if p > 0.1 => Ground::new(Block::Clay, Block::Clay),
            p if p < -0.3 => Ground::new(Block::Gravel, Block::Gravel),
            _ => Ground::new(Block::Mud, Block::Dirt),
        };
    }
    let (steep, at_cliff) = steepness(seed, x, z);
    let high = up as f32 + patch * 30.0 + lift(seed, x, z) * 0.4;
    if up > ROCKY && at_cliff && patch > -0.15 {
        // What fell off it.
        Ground::new(Block::Gravel, Block::Stone)
    } else if up > ROCKY && steep + patch * 5.0 > 7.5 {
        Ground::new(Block::Stone, Block::Stone)
    } else if high > TREE_LINE - 10.0 {
        // On ledges, there's soil for a while still.
        match () {
            _ if steep > 3.5 || high > MEADOWS => {
                Ground::new(if patch > 0.2 { Block::Gravel } else { Block::Stone }, Block::Stone)
            }
            _ if patch > 0.15 => Ground::new(Block::Lichen, Block::Dirt),
            _ if patch < -0.2 => Ground::new(Block::Moss, Block::Dirt),
            _ => Ground::new(Block::Grass, Block::Dirt),
        }
    } else {
        let lies = Lies { up: up as f32, above_water: above_water as f32, steep, away: column.away };
        // They blend into each other.
        let blend = place_hash01(seed ^ 0xB1E, x, z) - 0.5;
        earth(seed, x, z, &lies, forest(seed, x, z, y), patch, blend)
    }
}

/// The y and the block of the top of the ground in a column.
pub fn top(seed: u32, x: i32, z: i32) -> (i32, Block) {
    let y = ground(seed, x, z);
    (y, surface(seed, x, z, y).top)
}

/// How wooded a column is if the soil allows it, roughly -1 (a clearing) to 1. Thins out up a mountain.
fn forest(seed: u32, x: i32, z: i32, y: i32) -> f32 {
    let thinning = smoothstep(40.0, TREE_LINE, (y - WATER_LEVEL) as f32 + lift(seed, x, z));
    // There are more meadows toward the sea.
    let thinning = thinning + 0.3 * smoothstep(0.2, 0.8, latitude(z as f32));
    fractal_over(seed ^ 0xF0, x as f32, z as f32, 70.0, 2) + 0.28 - thinning * 0.6
}

/// Roughly what a column is like, for looking at the whole world at once. See `glimpse`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glimpse {
    /// The y of the ground, which may be under water.
    pub height: f32,
    /// The top of the ground.
    pub top: Block,
    /// How much of it is covered by trees, 0 to 1.
    pub wooded: f32,
}

impl Glimpse {
    pub fn is_wet(&self) -> bool {
        self.height < WATER_LEVEL as f32
    }
}

/// Much faster than finding out what's really there, because it leaves out rivers and ponds: those take working out
/// where all the water around comes from.
pub fn glimpse(seed: u32, x: i32, z: i32) -> Glimpse {
    let (x, z) = (wrap(x), wrap(z));
    let (fx, fz) = (x as f32, z as f32);
    let shore = Shore::new(seed, fx, fz);
    let mut height = smooth_by(seed, fx, fz, &shore);
    if shore.from >= 0.0 {
        height = craters::shape(seed, fx, fz, height);
    }
    let height = rugged(seed, fx, fz, &shore, f32::INFINITY, height).0.max(island(seed, fx, fz, &shore));
    let height = seabed(height, sunk(fz)).clamp(8.0, HEIGHT as f32 - 24.0);
    let up = height - WATER_LEVEL as f32;
    let (lift, forest) = (lift(seed, x, z), forest(seed, x, z, height as i32));
    let boggy = up < 2.0 && sunk(fz) < 0.2 && bog(seed, fx, fz, &shore) > BOG;
    let lies = Lies { up, above_water: up, steep: 0.0, away: f32::INFINITY };
    let ground = match () {
        _ if up < 0.0 => Ground::new(Block::Mud, Block::Mud),
        _ if boggy => Ground { on_clay: true, ..Ground::new(Block::BogMoss, Block::Peat) },
        _ if up + lift * 0.4 > TREE_LINE - 10.0 => Ground::new(Block::Stone, Block::Stone),
        _ => earth(seed, x, z, &lies, forest, 0.0, 0.0),
    };
    let top = ground.top;
    let wooded = match () {
        _ if up < 0.0 || up + lift > TREE_LINE - 5.0 => 0.0,
        _ if top == Block::Stone => CRACKS * smoothstep(0.0, 0.2, forest),
        _ => {
            let stands = stands(seed, x, z, ground.soil(up as i32), forest);
            stands.iter().map(|s| s.1).sum::<f32>()
        }
    };
    Glimpse { height, top, wooded }
}

/// How likely there's a tree in a tree cell in a clearing, and how much likelier in the woods, if the soil feeds that many.
const WOODS: [f32; 2] = [0.04, 0.88];
/// The same for a pine on bare rock, in the woods.
const CRACKS: f32 = 0.1;

/// How likely there's each kind of tree in a tree cell. The better one does on the soil, the more of them there are, up to
/// as many as it feeds.
fn stands(seed: u32, x: i32, z: i32, soil: Soil, forest: f32) -> [(Species, f32); 4] {
    let (fx, fz) = (x as f32, z as f32);
    // Birches and pines take over toward the sea.
    let mild = 0.85 * smoothstep(0.25, 0.8, latitude(fz));
    // Where there's been light not long ago, birches still stand: by clearings, and in stands.
    let light = smoothstep(0.25, 0.15, forest).max(smoothstep(0.1, 0.3, noise_over(seed ^ 0x1B1, fx, fz, 300.0)));
    let larches = smoothstep(0.15, 0.25, fractal_over(seed ^ 0x1A4C, fx, fz, 400.0, 2));
    let all = [
        (Species::Spruce, 1.0 - mild),
        (Species::Birch, 0.08 + 0.5 * light + mild),
        (Species::Pine, 0.12 + 0.6 * mild),
        (Species::Larch, (0.04 + 0.6 * larches) * (1.0 - mild)),
    ];
    let likes = all.map(|(species, usual)| {
        let fit = species.fit(soil);
        (species, if fit < BARELY { 0.0 } else { usual * fit.powi(4) }, fit)
    });
    let total = likes.iter().map(|l| l.1).sum::<f32>().max(f32::MIN_POSITIVE);
    let open = WOODS[0] + WOODS[1] * smoothstep(-0.04, 0.2, forest);
    likes.map(|(species, likes, _)| {
        let fed = species.fed_by(soil.food) * (TREE_CELL * TREE_CELL) as f32;
        (species, likes / total * open * fed.min(1.0))
    })
}

pub fn generate(seed: u32, pos: ChunkPos) -> Chunk {
    let pos = torus::wrap_chunk(pos);
    let mut chunk = Chunk::default();
    let (ox, oz) = (pos.x * SIZE, pos.z * SIZE);
    let mut tops = Vec::with_capacity((SIZE * SIZE) as usize);
    for x in 0..SIZE {
        for z in 0..SIZE {
            let top = bare_ground(seed, ox + x, oz + z);
            let boulder = boulders::at(seed, ox + x, oz + z);
            tops.push(boulder.map_or(top, |[_, high]| high));
            let ground = bare_surface(seed, ox + x, oz + z, top);
            // Nothing grows right under one.
            let buried = boulder.is_some_and(|[low, _]| low == top + 1);
            let ground = if buried { Ground { top: ground.under, ..ground } } else { ground };
            let bridge = under_bridge(seed, ox + x, oz + z);
            // Dirt wouldn't hold.
            let ground = if bridge.is_some() { Ground::new(ground.top, Block::Stone) } else { ground };
            (0..=top).for_each(|y| chunk.set(x, y, z, ground.at(top - y)));
            if let Some([low, high]) = bridge {
                (low..=high).for_each(|y| chunk.set(x, y, z, Block::Air));
            }
            let copper = copper::ore(seed, ox + x, oz + z, top).into_iter().map(|y| (y, Block::CopperOre));
            let iron = iron::ore(seed, ox + x, oz + z, top).into_iter();
            let iron = iron.chain(craters::ore(seed, ox + x, oz + z, top));
            let coal = coal::seams(seed, ox + x, oz + z, top).into_iter().map(|y| (y, Block::CoalSeam));
            for (y, ore) in copper.chain(iron.map(|y| (y, Block::IronOre))).chain(coal) {
                if chunk.get(x, y, z) == Block::Stone {
                    chunk.set(x, y, z, ore);
                }
            }
            let level = level(seed, ox + x, oz + z);
            chunk.set_level(x, z, level);
            for y in top + 1..=level {
                chunk.set(x, y, z, Block::Water);
            }
            if let Some([low, high]) = boulder {
                (low..=high).for_each(|y| chunk.set(x, y, z, Block::Stone));
            }
        }
    }

    // Before anything grows, so that nothing does where the ground is gone.
    for cave in caves::near(seed, ox, oz, SIZE) {
        for (&(x, z), hollow) in &cave.hollows {
            let (cx, cz) = (x - ox, z - oz);
            if !(0..SIZE).contains(&cx) || !(0..SIZE).contains(&cz) {
                continue;
            }
            let top = &mut tops[(cx * SIZE + cz) as usize];
            for y in hollow.floor..=hollow.ceiling.max(if hollow.open { *top } else { 0 }) {
                chunk.set(cx, y, cz, Block::Air);
            }
            if hollow.open {
                *top = (*top).min(hollow.floor - 1);
                continue;
            }
            let (floor, lying) = caves::floor(seed, x, z);
            // Where that's rock, so it was before.
            if floor != Block::Stone || !chunk.get(cx, hollow.floor - 1, cz).is_rock() {
                chunk.set(cx, hollow.floor - 1, cz, floor);
            }
            if let Some(lying) = lying {
                chunk.set(cx, hollow.floor, cz, lying);
            }
        }
    }

    for system in depths::near(seed, ox, oz, SIZE) {
        system.carve(seed, &mut chunk, pos);
    }
    // Only now, as that may have taken what it would be on.
    for cave in caves::near(seed, ox, oz, SIZE) {
        let is_here = |x: i32, z: i32| (0..SIZE).contains(&(x - ox)) && (0..SIZE).contains(&(z - oz));
        if !cave.hollows.keys().any(|&(x, z)| is_here(x, z)) {
            continue;
        }
        for ((x, z), Hollow { floor, ceiling, .. }, [up, down]) in cave.dripstone(seed) {
            if !is_here(x, z) {
                continue;
            }
            let (cx, cz) = (x - ox, z - oz);
            if (floor..=ceiling).any(|y| chunk.get(cx, y, cz).is_dripstone()) {
                continue;
            }
            if up > 0 && chunk.get(cx, floor - 1, cz).is_solid() {
                chunk.set(cx, floor - 1, cz, Block::Stone);
                (floor..floor + up).for_each(|y| chunk.set(cx, y, cz, Block::Stalagmite));
            }
            if down > 0 && chunk.get(cx, ceiling + 1, cz).is_rock() {
                (ceiling + 1 - down..=ceiling).for_each(|y| chunk.set(cx, y, cz, Block::Stalactite));
            }
        }
    }

    // Trees rooted outside the chunk can reach into it.
    let cells = |o: i32| (o - TREE_REACH).div_euclid(TREE_CELL)..=(o + SIZE + TREE_REACH).div_euclid(TREE_CELL);
    for cx in cells(ox) {
        for cz in cells(oz) {
            let Some(tree) = tree(seed, cx, cz) else { continue };
            tree.put(seed, &mut |x, y, z, block| {
                let (x, z) = (x - ox, z - oz);
                if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&z) || !(0..HEIGHT).contains(&y) {
                    return;
                }
                // Leaves never replace anything; trunks replace leaves.
                let old = chunk.get(x, y, z);
                if old == Block::Air || (old.is_leaves() && !block.is_leaves()) {
                    chunk.set(x, y, z, block);
                }
            });
        }
    }

    let cells = |o: i32| (o - LONGEST_LOG).div_euclid(LOG_CELL)..=(o + SIZE).div_euclid(LOG_CELL);
    for (cx, cz) in cells(ox).flat_map(|cx| cells(oz).map(move |cz| (cx, cz))) {
        let Some((cells, block)) = fallen_log(seed, cx, cz) else { continue };
        for IVec3 { x, y, z } in cells.into_iter().map(|p| p - IVec3::new(ox, 0, oz)) {
            if (0..SIZE).contains(&x) && (0..SIZE).contains(&z) && chunk.get(x, y, z) == Block::Air {
                chunk.set(x, y, z, block);
            }
        }
    }

    for x in 0..SIZE {
        for z in 0..SIZE {
            let y = tops[(x * SIZE + z) as usize];
            let beside = |x: i32, z: i32| tops[(x.clamp(0, SIZE - 1) * SIZE + z.clamp(0, SIZE - 1)) as usize];
            let slopes =
                [beside(x - 1, z), beside(x + 1, z), beside(x, z - 1), beside(x, z + 1)].iter().any(|&b| b != y);
            let under_tree = || chunk.under_sky(x, z).iter().skip(y as usize + 2).any(|b| b.is_leaves());
            let sticks =
                || (place_hash01(seed ^ 0x57C, ox + x, oz + z) < STICKS && under_tree()).then_some(Block::Sticks);
            if let Some(plant) = plant(seed, ox + x, oz + z, (chunk.get(x, y, z), y), slopes).or_else(sticks)
                && chunk.get(x, y + 1, z) == Block::Air
                && (plant != Block::Reeds || chunk.get(x, y + 2, z) == Block::Air)
            {
                chunk.set(x, y + 1, z, plant);
                if plant == Block::Reeds {
                    chunk.set(x, y + 2, z, Block::ReedsTop);
                }
            }
        }
    }
    let top = |x: i32, z: i32| tops[((x - ox) * SIZE + z - oz) as usize];
    for (x, z, high) in lairs::ice(seed, (ox, oz), SIZE, top) {
        (top(x, z) + 1..=top(x, z) + high).for_each(|y| chunk.set(x - ox, y, z - oz, Block::IceBlock));
    }
    chunk
}

/// How likely a column in the middle of a patch of berries has a bush, and one between patches.
pub(crate) const BERRIES_RICH: f32 = 0.3;
pub(crate) const BERRIES_SPARSE: f32 = 0.0004;

/// How likely a column has a berry bush, given the top of the ground.
pub(crate) fn berries(seed: u32, x: i32, z: i32, ground: Block) -> f32 {
    if Berry::on(ground).is_none() {
        return 0.0;
    }
    let patch = smoothstep(0.67, 0.75, noise_over(seed ^ 0xBE, x as f32, z as f32, 40.0));
    BERRIES_SPARSE + (BERRIES_RICH - BERRIES_SPARSE) * patch
}

/// Whether nuggets can lie there: anywhere but in bogs.
fn is_dry(ground: Block) -> bool {
    use Block::{CoalSeam, CopperOre, Gravel, IronOre, Mud, Stone};
    ground.earth().is_some() || matches!(ground, Gravel | Mud | Stone | CopperOre | IronOre | CoalSeam)
}

/// What grows or lies in a column, given the top of the ground, and whether that's on a slope.
pub(crate) fn plant(seed: u32, x: i32, z: i32, (ground, y): (Block, i32), slopes: bool) -> Option<Block> {
    let chance = place_hash01(seed ^ 0xF00D, x, z);
    let wooded = matches!(ground, Block::Needles | Block::Moss | Block::Lichen);
    let on_shore = (0..=2).contains(&(y - level(seed, x, z)));
    let sedge = || {
        let thick = noise_over(seed ^ 0x5ED6, x as f32, z as f32, 8.0);
        match ground {
            Block::BogMoss => chance > 0.35 + 0.5 * smoothstep(-0.2, 0.4, thick),
            Block::Mud | Block::Grass | Block::LushGrass | Block::Moss | Block::Needles => {
                on_shore && chance > 0.4 + 0.5 * smoothstep(0.1, -0.3, thick)
            }
            _ => false,
        }
    };
    let reeds = || {
        let stand = || reeds::density(noise_over(seed ^ 0x4EED, x as f32, z as f32, 14.0));
        reeds::root_in(ground, y - level(seed, x, z))
            && place_hash01(seed ^ 0x4EEE, x, z) < stand()
            && (y - WATER_LEVEL) as f32 + lift(seed, x, z) < TUNDRA
            && by_water(seed, x, z)
    };
    // Low shrubs grow in patches.
    let shrub = || {
        let share = match ground {
            Block::Moss | Block::Needles => 0.6,
            Block::BogMoss => 0.1,
            Block::Lichen => 0.2,
            Block::SandyLichen => 0.08,
            // They hide the steps.
            Block::Grass | Block::LushGrass if slopes => 0.3,
            _ => return false,
        };
        let dense = smoothstep(-0.3, 0.4, noise_over(seed ^ 0x54, x as f32, z as f32, 10.0));
        (0.1..0.1 + share * dense).contains(&chance)
    };
    match ground {
        _ if chance < berries(seed, x, z, ground) => Berry::on(ground).map(|b| b.bush(true)),
        _ if is_dry(ground) && place_hash01(seed ^ 0xC0A, x, z) < copper::nuggets(seed, x, z) => {
            Some(Block::CopperNugget)
        }
        _ if is_dry(ground) && place_hash01(seed ^ 0xFE5, x, z) < iron::nuggets(seed, x, z) => Some(Block::IronNugget),
        _ if wooded && (0.06..0.068).contains(&chance) => Some(Block::Mushroom),
        Block::Gravel if chance > 0.93 => Some(Block::Pebbles),
        _ if (ground.earth().is_some() || matches!(ground, Block::Mud | Block::Stone)) && chance > 0.99 => {
            Some(Block::Pebbles)
        }
        _ if on_shore && slopes && chance > 0.94 => Some(Block::Pebbles),
        _ if reeds() => Some(Block::Reeds),
        _ if sedge() => Some(Block::Sedge),
        _ if shrub() => Some(Block::Shrub),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Species {
    Spruce,
    Birch,
    /// On dry, rocky ground.
    Pine,
    Larch,
    YoungSpruce,
    /// These only ever grow from saplings.
    YoungBirch,
    YoungPine,
    YoungLarch,
    /// Stunted, in bogs.
    BogSpruce,
    /// Dead: a bare trunk, or a stump.
    Dead,
}

impl Species {
    pub fn log(self) -> Block {
        match self {
            Species::Spruce => Block::SpruceLog,
            Species::Birch | Species::YoungBirch => Block::ThinBirchLog,
            Species::Pine => Block::PineLog,
            Species::Larch => Block::LarchLog,
            Species::YoungSpruce | Species::BogSpruce => Block::ThinSpruceLog,
            Species::YoungPine => Block::ThinPineLog,
            Species::YoungLarch => Block::ThinLarchLog,
            Species::Dead => Block::DeadLog,
        }
    }

    pub fn leaves(self) -> Option<Block> {
        match self {
            Species::Spruce | Species::YoungSpruce | Species::BogSpruce => Some(Block::SpruceLeaves),
            Species::Birch | Species::YoungBirch => Some(Block::BirchLeaves),
            Species::Pine | Species::YoungPine => Some(Block::PineLeaves),
            Species::Larch | Species::YoungLarch => Some(Block::LarchLeaves),
            Species::Dead => None,
        }
    }
}

impl Species {
    /// How high one is that stands here, if its `size` is this, up to 255.
    pub(crate) fn height(self, seed: u32, size: i32, (x, y, z): (i32, i32, i32)) -> i32 {
        let height = match self {
            // A few tower over the rest.
            Species::Spruce => 11 + size % 9 + if size >= 200 { 5 } else { 0 },
            Species::YoungSpruce | Species::YoungBirch | Species::YoungPine | Species::YoungLarch => 4 + size % 3,
            Species::Birch => 9 + size % 4,
            Species::Pine => 12 + size % 6,
            Species::Larch => 12 + size % 6,
            Species::BogSpruce => 3 + size % 6,
            Species::Dead if size % 5 < 2 => 1,
            Species::Dead => 4 + size % 6,
        };
        // Smaller towards where none grow.
        match self {
            Species::Spruce | Species::Pine | Species::Larch => {
                let up = (y - WATER_LEVEL) as f32 + lift(seed, x, z);
                (height as f32 * (1.0 - 0.45 * smoothstep(TREE_LINE - 35.0, TREE_LINE - 5.0, up))) as i32
            }
            _ => height,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tree {
    pub x: i32,
    /// The ground it stands on.
    pub y: i32,
    pub z: i32,
    pub height: i32,
    pub species: Species,
}

/// Whether something here would be in the way of getting out of the water.
fn by_water(seed: u32, x: i32, z: i32) -> bool {
    let near = || -2..=2;
    near().any(|dx| near().any(|dz| is_wet(seed, x + dx, z + dz)))
}

/// The tree in a tree cell, if there is one.
pub fn tree(seed: u32, cell_x: i32, cell_z: i32) -> Option<Tree> {
    let laps = torus::laps(cell_x * TREE_CELL, cell_z * TREE_CELL);
    let tree = tree_here(seed, cell_x - laps.x / TREE_CELL, cell_z - laps.y / TREE_CELL)?;
    Some(tree.moved(laps))
}

fn tree_here(seed: u32, cell_x: i32, cell_z: i32) -> Option<Tree> {
    let h = place_hash(seed ^ 0x7EE, cell_x * TREE_CELL, cell_z * TREE_CELL);
    let place = |cell_x: i32, cell_z: i32| {
        let h = place_hash(seed ^ 0x7EE, cell_x * TREE_CELL, cell_z * TREE_CELL);
        // Not in the last row of a cell, so that trunks never touch.
        let spread = TREE_CELL as u32 - 1;
        (cell_x * TREE_CELL + (h % spread) as i32, cell_z * TREE_CELL + (h / 16 % spread) as i32)
    };
    let (x, z) = place(cell_x, cell_z);
    // Nor do they look like a single one.
    let crowded = [(-1, 0), (0, -1), (-1, -1), (-1, 1)].into_iter().any(|(dx, dz)| {
        let (other_x, other_z) = place(cell_x + dx, cell_z + dz);
        (x - other_x).abs().max((z - other_z).abs()) < 3
    });
    if crowded {
        return None;
    }
    let chance = place_hash01(seed ^ 0xB1, cell_x * TREE_CELL, cell_z * TREE_CELL);
    // Too much for even the densest forest, so don't look further.
    if chance > 0.95 {
        return None;
    }
    let y = ground(seed, x, z);
    if (y - WATER_LEVEL) as f32 + lift(seed, x, z) > TREE_LINE - 5.0 || boulders::at(seed, x, z).is_some() {
        return None;
    }
    let forest = forest(seed, x, z, y);
    let ground = surface(seed, x, z, y);
    let soil = ground.soil(y - level(seed, x, z));
    let stands = match ground.top {
        // A few find a crack to grow in.
        Block::Stone => [(Species::Pine, CRACKS * smoothstep(0.0, 0.2, forest) / 4.0); 4],
        Block::BogMoss => stands(seed, x, z, soil, forest),
        _ if ground.top.earth().is_some() => stands(seed, x, z, soil, forest),
        _ => return None,
    };
    let surface = ground.top;
    if chance >= stands.iter().map(|s| s.1).sum() {
        return None;
    }
    // Springs are for finding.
    if !rivers::springs_near(seed, x, z, 5).is_empty() {
        return None;
    }
    if surface == Block::BogMoss && by_water(seed, x, z) {
        return None;
    }
    let dead = if surface == Block::BogMoss { 0.12 } else { 0.05 };
    let species = if place_hash01(seed ^ 0xBB, cell_x * TREE_CELL, cell_z * TREE_CELL) < dead {
        Species::Dead
    } else {
        // Out of those that there could be.
        let mut left = chance;
        let found = stands.into_iter().find(|&(_, share)| {
            let found = left < share;
            left -= share;
            found
        })?;
        match found.0 {
            Species::Spruce if surface == Block::BogMoss => Species::BogSpruce,
            species => species,
        }
    };
    let size = (h >> 12) as i32 & 0xFF;
    let young = species == Species::Spruce && surface != Block::Lichen && size % 16 < 5;
    let species = if young { Species::YoungSpruce } else { species };
    // Its branches would keep swimmers from getting out.
    if young && by_water(seed, x, z) {
        return None;
    }
    let fit = match species {
        Species::Spruce | Species::Pine | Species::Larch | Species::Birch if surface != Block::Stone => {
            species.fit(soil)
        }
        _ => 1.0,
    };
    let height = species.grown(species.height(seed, size, (x, y, z)), fit);
    Some(Tree { x, y, z, height, species })
}

impl Species {
    /// How high one gets that would be this high where it has all it needs. Those in bogs are stunted as it is.
    pub(crate) fn grown(self, height: i32, fit: f32) -> i32 {
        if fit < 1.0 && self != Species::BogSpruce { ((height as f32 * fit) as i32).max(4).min(height) } else { height }
    }

    /// Whether its leaves turn yellow, and fall before winter.
    pub fn loses_leaves(self) -> bool {
        matches!(self, Species::Birch | Species::YoungBirch | Species::Larch | Species::YoungLarch)
    }

    /// How much of the top of one is only leaves.
    pub(crate) fn tip(self) -> i32 {
        match self {
            Species::Spruce => 2,
            Species::Pine | Species::Dead => 0,
            _ => 1,
        }
    }
}

impl Tree {
    /// The same one, as seen from elsewhere around the world.
    pub(crate) fn moved(self, by: glam::IVec2) -> Self {
        Self { x: self.x + by.x, z: self.z + by.y, ..self }
    }

    /// Whether it stands in this column, of all those that have the same coordinates around the world.
    pub(crate) fn is_at(&self, x: i32, z: i32) -> bool {
        (self.x, self.z) == (x, z)
    }

    /// The lowest log.
    pub(crate) fn foot(&self) -> IVec3 {
        IVec3::new(self.x, self.y + 1, self.z)
    }

    /// From there up to its top, which may be only leaves.
    pub(crate) fn column(&self) -> impl Iterator<Item = IVec3> {
        let Self { x, y, z, height, .. } = *self;
        (1..=height).map(move |dy| IVec3::new(x, y + dy, z))
    }

    /// The logs of its trunk.
    pub(crate) fn trunk(&self) -> impl Iterator<Item = IVec3> {
        let Self { x, y, z, height, species } = *self;
        (1..=(height - species.tip()).max(1)).map(move |dy| IVec3::new(x, y + dy, z))
    }

    /// Put all its blocks. Its `height` is where the trunk ends, or what hides its end.
    pub(crate) fn put(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
        let Self { x, y, z, height, species } = *self;
        let top = y + height;
        let tip = species.tip();
        if let Some(leaves) = species.leaves() {
            // A disk of leaves, as squares of the radius: 0 is one block, 1 a plus, 2 a square and so on.
            // Of those at its edge, some are missing.
            let mut disk = |y: i32, squared: i32, missing: f32| {
                let reach = -TREE_REACH..=TREE_REACH;
                for (dx, dz) in reach.clone().flat_map(|dx| reach.clone().map(move |dz| (dx, dz))) {
                    let d = dx * dx + dz * dz;
                    let gone = |dx: i32, dz: i32| {
                        dx * dx + dz * dz > 1 && place_hash01(seed ^ y as u32, x + dx, z + dz) < missing
                    };
                    // Those on the corners have to be next to others.
                    let inward = (dx - dx.signum(), dz - dz.signum());
                    let alone = d == 5 && gone(inward.0, dz) && gone(dx, inward.1);
                    let gone = gone(dx, dz) || alone;
                    if d <= squared && !gone {
                        put(x + dx, y, z + dz, leaves);
                    }
                }
            };
            match species {
                Species::Spruce => {
                    // A spire of tiers that droop: each widens downwards, then starts over.
                    let bulk = place_hash(seed ^ 0xB01, x, z);
                    // In among others, the lower branches die.
                    let skirt = 2 + (bulk >> 8) as i32 % 4;
                    let tier: &[i32] = match bulk % 4 {
                        0 => &[1, 2, 2],
                        1 | 2 => &[2, 2, 4],
                        _ => &[2, 4, 5],
                    };
                    // Small ones have branches too.
                    let crown = (height - skirt).max(tip + 1);
                    for down in -1..crown {
                        let squared = match down {
                            ..=0 => 0,
                            _ if down * 3 < crown => [1, 1, 2][down as usize % 3],
                            _ => tier[down as usize % tier.len()],
                        };
                        disk(top - down, squared, 0.1);
                    }
                }
                Species::Birch => {
                    for (down, squared) in [(-1, 0), (0, 1), (1, 2), (2, 1), (3, 2), (4, 1)] {
                        disk(top - down, squared, 0.5);
                    }
                }
                Species::Pine => {
                    // A bare trunk, with clumps of needles at the ends of a few branches.
                    for (down, squared) in [(-2, 0), (-1, 2), (0, 4), (1, 5), (2, 2)] {
                        disk(top - down, squared, 0.3);
                    }
                    let turn = place_hash(seed ^ 0x9134, x, z) as usize;
                    // Small ones have fewer.
                    for (i, down) in [4, 5, 7, 8].into_iter().enumerate().filter(|(_, down)| *down < height - 1) {
                        let (dx, dz) = [(1, 0), (0, 1), (-1, 0), (0, -1)][(turn + i * 3) % 4];
                        for (ax, ay, az) in [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)] {
                            put(x + dx * 2 + ax, top - down + ay, z + dz * 2 + az, leaves);
                        }
                    }
                }
                Species::Larch => {
                    // Ragged branches, with the trunk showing in between.
                    disk(top + 1, 0, 0.0);
                    disk(top, 0, 0.0);
                    for down in 1..height - 4 {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let random = place_hash01(seed ^ (down as u32) << 8, x + dx, z + dz);
                            if random < 0.55 {
                                put(x + dx, top - down, z + dz, leaves);
                            }
                            if random < 0.2 && down * 5 > height * 2 {
                                put(x + dx * 2, top - down, z + dz * 2, leaves);
                            }
                        }
                    }
                }
                Species::YoungSpruce => {
                    // A cone, down to the ground.
                    for down in -1..height {
                        let squared = match down {
                            ..=0 => 0,
                            _ if down == height - 1 => 2,
                            _ => down % 2,
                        };
                        disk(top - down, squared, 0.4);
                    }
                }
                Species::YoungBirch => {
                    // A wisp of a crown.
                    for (down, squared) in
                        [(-1, 0), (0, 1), (1, 1), (2, 1)].into_iter().filter(|(down, _)| *down < height)
                    {
                        disk(top - down, squared, 0.0);
                    }
                }
                Species::YoungPine => {
                    // Bushy, but already bare at the bottom.
                    for (down, squared) in
                        [(-1, 0), (0, 1), (1, 2), (2, 1)].into_iter().filter(|(down, _)| *down < height)
                    {
                        disk(top - down, squared, 0.0);
                    }
                }
                Species::YoungLarch => {
                    disk(top + 1, 0, 0.0);
                    disk(top, 0, 0.0);
                    for down in 1..height - 1 {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            if place_hash01(seed ^ (down as u32) << 8, x + dx, z + dz) < 0.6 {
                                put(x + dx, top - down, z + dz, leaves);
                            }
                        }
                    }
                }
                Species::BogSpruce => {
                    // A scrawny, ragged spike.
                    disk(top + 1, 0, 0.0);
                    disk(top, 0, 0.0);
                    for y in y + 2..top {
                        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            if place_hash01(seed ^ y as u32, x + dx, z + dz) < 0.4 {
                                put(x + dx, y, z + dz, leaves);
                            }
                        }
                    }
                }
                Species::Dead => {}
            }
        }
        for dy in 1..=(height - tip).max(1) {
            put(x, y + dy, z, species.log());
        }
    }
}

/// Fallen logs are kept apart by having at most one per square cell this wide.
const LOG_CELL: i32 = 10;
const LONGEST_LOG: i32 = 6;

/// The cells of the fallen log in a log cell, and which block it's made of, if there is one.
fn fallen_log(seed: u32, cell_x: i32, cell_z: i32) -> Option<(Vec<IVec3>, Block)> {
    let h = place_hash(seed ^ 0xFA11, cell_x * LOG_CELL, cell_z * LOG_CELL);
    if h % 100 >= 52 {
        return None;
    }
    let spread = (LOG_CELL - LONGEST_LOG) as u32;
    let (x, z) = (cell_x * LOG_CELL + (h / 128 % spread) as i32, cell_z * LOG_CELL + (h / 1024 % spread) as i32);
    let length = 3 + (h >> 16) as i32 % (LONGEST_LOG - 2);
    let (dx, dz, block) = if h >> 31 == 0 { (1, 0, Block::DeadLogX) } else { (0, 1, Block::DeadLogZ) };
    let y = ground(seed, x, z);
    if forest(seed, x, z, y) < 0.05 {
        return None;
    }
    let cells: Vec<_> = (0..length).map(|i| IVec3::new(x + dx * i, y + 1, z + dz * i)).collect();
    // Only where it lies flat.
    let lies = |&IVec3 { x, z, .. }: &IVec3| {
        let (top, block) = top(seed, x, z);
        let soft = block.earth().is_some();
        top == y && soft && !by_water(seed, x, z)
    };
    let blocked = |&IVec3 { x, z, .. }: &IVec3| {
        tree(seed, x.div_euclid(TREE_CELL), z.div_euclid(TREE_CELL)).is_some_and(|t| t.is_at(x, z))
    };
    (cells.iter().all(lies) && !cells.iter().any(blocked)).then_some((cells, block))
}
