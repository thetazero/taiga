//! The taiga: forest, bogs, lakes, rivers, and mountains with snow on top.
//! This is what the land is like at a place, by the seed. Chunks are made from that in `chunk_manager::generator`.

use crate::boulders;
use crate::caves;
use crate::coal;
use crate::copper;
use crate::craters;
use crate::giants;
use crate::iron;
use crate::lakes::Lake;
use crate::mines;
use crate::mountains::{self, Mountain};
use crate::plan::{SHORES, bend, plan};
use crate::rivers::{self, Lies, Tier};
use crate::rock;
use crate::soil::{self, BARELY, Soil};
use crate::volcanoes;
use glam::{IVec3, Vec2};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use taiga_matter::chunk::HEIGHT;
use taiga_matter::latitude::latitude;
use taiga_matter::noise::{self, fractal_over, mix, noise_over, place_hash, place_hash01, smoothstep};
use taiga_matter::reeds;
use taiga_matter::torus::{self, AROUND, wrap};
use taiga_matter::{Berry, Block, Bush};

pub use taiga_matter::WATER_LEVEL;

/// Trees are kept apart by standing at most one per square cell this wide.
pub const TREE_CELL: i32 = 4;
/// How far leaves reach sideways from a trunk, but for those of giants, and how far those do.
pub(crate) const TREE_REACH: i32 = 3;
pub const GIANT_REACH: i32 = 7;

/// How much of the ground under trees has sticks on it.
pub const STICKS: f32 = 0.05;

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
pub(crate) fn sunk(seed: u32, x: f32, z: f32) -> f32 {
    // From the middle of the ocean, whichever way around the world is shorter.
    let from = (z - OCEAN).rem_euclid(AROUND as f32);
    let from = from.min(AROUND as f32 - from);
    if from > SINKS + GULFS {
        return 0.0;
    }
    let from = from + GULFS * fractal_over(seed ^ 0x5EA, x, z, 3400.0, 3);
    DEEPEST * smoothstep(SINKS, 0.0, from.max(0.0)).powf(STEEPER)
}

/// The z of the middle of the ocean, and how far from it land starts to sink. It's farther south than where it's warmest,
/// so the ocean is wide, but starts as close to where the player does.
const OCEAN: f32 = 9500.0;
const SINKS: f32 = 5800.0;
/// How far land sinks in the middle, so that only the highest mountains stick out; and how gradually that starts.
const DEEPEST: f32 = 125.0;
const STEEPER: f32 = 1.8;
/// How far the coast is from where it'd be if it were straight, at most: there are gulfs and headlands.
const GULFS: f32 = 1500.0;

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

/// How high the ground is where the land would be this high, given how far it has sunk.
fn height_at(height: f32, sunk: f32) -> f32 {
    seabed(height, sunk).clamp(8.0, HEIGHT as f32 - 24.0)
}

/// The opening under a bridge, given how far the land has sunk. It moves along with the ground, or in the ocean it could be under
/// all of the world. There's none if nothing is left of it under enough rock.
fn sunk_opening([low, high]: [i32; 2], top: f32, sunk: f32) -> Option<[i32; 2]> {
    if sunk <= 0.0 {
        return Some([low, high]);
    }
    let moved = |y: i32| height_at(y as f32, sunk) as i32;
    // Lower where the rock over it would get too thin, so that the middle, where it's thinnest, doesn't close first.
    let highest = height_at(top, sunk) as i32 - mountains::THIN as i32;
    let (low, high) = (moved(low - 1) + 1, moved(high).min(highest));
    (high > low).then_some([low, high])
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
pub fn bare_ground(seed: u32, x: i32, z: i32) -> i32 {
    column(seed, x, z).height as i32 + salt(seed, x, z)
}

/// The y of the ground that a boulder would lie on, if there's room for one of this size: where it's dry and rather flat,
/// and not in a bog, where it would sink.
pub(crate) fn boulder_lies(seed: u32, x: i32, z: i32, size: f32) -> Option<i32> {
    let middle = column(seed, x, z);
    let base = middle.height as i32;
    if middle.away < size + 4.0 || volcanoes::is_by(seed, x, z) {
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

/// Whether there's water in a column, also if that's under a bridge of rock.
pub(crate) fn has_water(seed: u32, x: i32, z: i32) -> bool {
    let column = column(seed, x, z);
    let lowest = column.open.map_or(column.height as i32 + 1, |[low, _]| low);
    lowest <= column.level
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
    let here = lay(seed, fx, fz);
    let shaped = rivers::shape(seed, x, z, |bx, bz| {
        if (bx, bz) == (x, z) { here.lies() } else { lay(seed, bx as f32, bz as f32).lies() }
    });
    let (mut height, open) = rugged(seed, fx, fz, &here, shaped.away, shaped.height);
    if shaped.away > ISLAND_REACH {
        height = height.max(here.island);
    }
    let open = open.and_then(|open| sunk_opening(open, height, here.sunk));
    let height = volcanoes::shape(seed, x, z, height_at(height, here.sunk));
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
    if volcanoes::is_by(seed, middle_x, middle_z) {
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

/// What the land is like somewhere before it's known block by block: lakes and the valleys of rivers are there, but neither
/// the beds of those nor cliffs.
#[derive(Clone, Copy)]
struct Lay {
    height: f32,
    /// Whether it's in a big lake, or in the ocean, or in a crater that's as low.
    is_lake: bool,
    /// How far the closest smaller lake is, less than 0 in it, and the y of its highest water.
    pond: Option<(f32, f32)>,
    /// How much of a mountain range it's in, 0 to 1.
    range: f32,
    /// How much it's shaped by lakes and rivers, 0 to 1.
    by_water: f32,
    /// How boggy it is, 0 to 1.
    bog: f32,
    /// How high the island in a lake is that's here, or far below everything.
    island: f32,
    sunk: f32,
}

impl Lay {
    fn lies(&self) -> Lies {
        Lies { height: self.height, is_lake: self.is_lake, pond: self.pond }
    }
}

/// How many big lakes have islands.
const WITH_ISLANDS: f32 = 0.65;
/// Islands keep this far from rivers, in blocks.
const ISLAND_REACH: f32 = 20.0;

fn lay(seed: u32, x: f32, z: f32) -> Lay {
    type Known = Vec<Option<((u32, u32, u32), Lay)>>;
    /// How many places each thread remembers. A power of 2.
    const PLACES: usize = 1 << 13;
    thread_local! {
        static KNOWN: RefCell<Known> = RefCell::new(vec![None; PLACES]);
    }
    let key = (seed, x.to_bits(), z.to_bits());
    let index = place_hash(seed ^ 0xC02, (x * 4.0) as i32, (z * 4.0) as i32) as usize % PLACES;
    if let Some((_, lay)) = KNOWN.with_borrow(|known| known[index].filter(|k| k.0 == key)) {
        return lay;
    }
    let mut lay = lay_without_craters(seed, x, z);
    if !lay.is_lake {
        lay.height = craters::shape(seed, x, z, lay.height);
        lay.is_lake = craters::is_flooded(seed, x, z, lay.height);
    }
    KNOWN.with_borrow_mut(|known| known[index] = Some((key, lay)));
    lay
}

fn lay_without_craters(seed: u32, x: f32, z: f32) -> Lay {
    let laps = torus::laps(x.floor() as i32, z.floor() as i32);
    let p = Vec2::new(x - laps.x as f32, z - laps.y as f32);
    let (x, z) = (p.x, p.y);
    let q = bend(seed, p);
    let plan = plan(seed);
    let sunk = sunk(seed, x, z);
    let base = plan.land(q);

    // The lakes here, and the land that they'd like to have around them.
    let (mut by_lake, mut sum, mut total) = (0.0_f32, 0.0, 0.0);
    let (mut shore, mut pond) = (f32::INFINITY, None::<(f32, f32)>);
    let mut island = f32::MIN;
    for (_, placed, away) in plan.lakes_by(q) {
        let (lake, level) = (&placed.lake, WATER_LEVEL as f32 + placed.level);
        if lake.is_big() {
            if away < 0.0 {
                island = island.max(self::island(seed, x, z, lake, away));
                let height = level - lake.deep(away);
                return Lay { height, is_lake: true, pond: None, range: 0.0, by_water: 1.0, bog: 0.0, island, sunk };
            }
            shore = shore.min(away);
        } else if pond.is_none_or(|p| away < p.0) {
            pond = Some((away, level));
        }
        if away < 0.0 {
            // Water is a block deep at least.
            let height = level.floor() - lake.deep(away);
            return Lay { height, is_lake: false, pond, range: 0.0, by_water: 1.0, bog: 0.0, island, sunk };
        }
        // Some shores are steeper than others.
        let far = 35.0 + (SHORES - 35.0) * noise::hash01(lake.salt, 1, 0x540);
        let near = 1.0 - smoothstep(2.0, far, away);
        if near > 0.0 {
            by_lake = by_lake.max(near);
            let counts = near.powi(4);
            (sum, total) = (sum + counts * (level + 1.2 + 0.08 * away), total + counts);
        }
    }
    let (by_river, river) = rivers::valley(seed, p);
    let counts = by_river.powi(4);
    let (sum, total) = (sum + counts * river, total + counts);
    let by_water = by_lake.max(by_river);

    // What there'd be without all that.
    let hills = hills(seed, x, z, base);
    let mut land = base;
    // Neither by lakes nor by rivers. Those in the sea are smaller, so that islands are.
    let range = match range(seed, x, z) {
        0.0 => 0.0,
        range => range * (1.0 - by_water) * (1.0 - 0.6 * smoothstep(8.0, 60.0, sunk)),
    };
    let plain = if range > 0.0 { mountains::plain(seed, x, z, range) } else { 0.0 };
    land += hills * (1.0 - 0.6 * range);
    if sunk == 0.0 || base > 0.5 {
        // Only lakes are as low as lakes.
        land = land.max(0.5 + 0.1 * land.max(0.0));
    }
    let bog = bog(seed, x, z, base, shore, range) * smoothstep(2.0, 0.0, sunk);
    if bog > 0.0 {
        // Pools in the middle of it, and away from those, so that they're easy to get out of, hummocks.
        let wet = noise_over(seed ^ 0xB07, x, z, 17.0);
        // Not by rivers.
        let pool = smoothstep(0.22, 0.4, wet) * smoothstep(POOLS, 1.0, bog) * smoothstep(0.02, 0.0, by_water);
        let hummock = smoothstep(0.1, -0.1, wet) * noise_over(seed ^ 0xB08, x, z, 9.0).max(0.0);
        let flat = mix([0.6 + 1.2 * hummock, -3.5], pool);
        land = mix([land, flat], bog);
    }
    let mut height = WATER_LEVEL as f32 + land;
    if by_water > 0.0 {
        let fits = sum / total;
        // Rivers don't build land out into the sea.
        let builds = if fits > height { smoothstep(-2.5, 0.5, land + plain) } else { 1.0 };
        height = mix([height, fits], by_water * builds);
    }
    let height = height + plain;
    let is_lake = sunk > 0.0 && height < WATER_LEVEL as f32;
    Lay { height, is_lake, pond, range, by_water, bog, island, sunk }
}

/// Whether there's a big lake, the ocean or a flooded crater, and it's so deep, as far as can be told quickly.
pub fn is_deep_lake(seed: u32, x: i32, z: i32, deep: i32) -> bool {
    let (x, z) = (wrap(x) as f32, wrap(z) as f32);
    let q = bend(seed, Vec2::new(x, z));
    if let Some((_, placed, away)) = plan(seed).lakes_by(q).find(|(_, l, away)| l.lake.is_big() && *away < 0.0) {
        let bed = WATER_LEVEL as f32 - placed.lake.deep(away);
        return bed.max(island(seed, x, z, &placed.lake, away)) as i32 <= WATER_LEVEL - deep;
    }
    (sunk(seed, x, z) > 0.0 || craters::is_in(seed, x, z))
        && rough_height(seed, x as i32, z as i32) as i32 <= WATER_LEVEL - deep
}

/// The height of the land, before rivers and craters, unless it's in a big lake or the ocean.
pub(crate) fn dry_land(seed: u32, x: f32, z: f32) -> Option<f32> {
    let lay = lay_without_craters(seed, x, z);
    (!lay.is_lake).then_some(lay.height)
}

/// How high an island is, if there's one in a lake, so far from its shore, less than 0. Huge ones have a few big ones.
fn island(seed: u32, x: f32, z: f32, lake: &Lake, away: f32) -> f32 {
    let room = smoothstep(-20.0, -45.0, away);
    if room == 0.0 || noise::hash01(lake.salt, 0, 0x153) > WITH_ISLANDS {
        return f32::MIN;
    }
    let deep = lake.deep(away);
    let shape = if lake.is_huge() {
        fractal_over(seed ^ 0x151, x, z, 420.0, 4) + 0.12
    } else {
        noise_over(seed ^ 0x151, x, z, 95.0) + 0.15 * fractal_over(seed ^ 0x152, x, z, 25.0, 2)
    };
    WATER_LEVEL as f32 - deep + (13.0 + deep) * smoothstep(0.28, 0.75, shape) * room
}

/// How much higher hills make land that's so high over the lakes.
pub(crate) fn hills(seed: u32, x: f32, z: f32, base: f32) -> f32 {
    fractal_over(seed, x, z, 130.0, 4) * 13.0 * hilly(seed, x, z) * smoothstep(0.0, 12.0, base.abs())
}

/// How much hillier than usual the land is, and how much steeper small rivers are there.
pub(crate) fn hilly(seed: u32, x: f32, z: f32) -> f32 {
    0.45 + smoothstep(-0.3, 0.4, noise_over(seed ^ 0xE3, x, z, 1700.0))
}

/// Ranges of mountains, 0 (lowland) to 1 (the middle of one).
pub(crate) fn range(seed: u32, x: f32, z: f32) -> f32 {
    smoothstep(0.02, 0.42, fractal_over(seed ^ 0x51, x, z, 1000.0, 2))
}

/// Make mountains rugged, so far from water, given how high it is without that. Also returns from which y up to which
/// it's open under a bridge.
fn rugged(seed: u32, x: f32, z: f32, lay: &Lay, away: f32, height: f32) -> (f32, Option<[i32; 2]>) {
    let near = smoothstep(8.0, 27.0, away) * craters::spares(seed, x, z);
    if near == 0.0 || lay.range == 0.0 {
        return (height, None);
    }
    let foot = height - mountains::plain(seed, x, z, lay.range);
    let Mountain { rise, open } = mountains::shape(seed, x, z, |x, z| self::lay(seed, x, z).range);
    // Where the land under them is steep, bridges wouldn't hold.
    let open =
        open.filter(|_| near == 1.0 && lay.by_water == 0.0).map(|o| [(foot + o[0]) as i32 + 1, (foot + o[1]) as i32]);
    (mix([height, foot + rise], near), open)
}

/// How boggy it is, 0 to 1: in lowland that's hardly hilly, not right by big lakes, given how high the land is over those, how
/// far from one, and how mountainous.
fn bog(seed: u32, x: f32, z: f32, height: f32, shore: f32, range: f32) -> f32 {
    let mut bog = smoothstep(20.0, 13.0, height) * smoothstep(10.0, 50.0, shore);
    if bog > 0.0 {
        // Water stays on clay, and drains away through sand.
        let stays = 0.36 - 0.75 * drainage(seed, x, z);
        bog *= smoothstep(-0.1, 0.1, fractal_over(seed ^ 0xB06, x, z, 260.0, 2) + stays);
    }
    if bog > 0.0 {
        bog *= smoothstep(0.15, 0.0, range);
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
    rises(height(seed, x, z), |dx, dz| height(seed, x + dx, z + dz))
}

/// The same, given how high it is there, and at places beside it.
fn rises(here: f32, beside: impl Fn(i32, i32) -> f32) -> (f32, bool) {
    let sides = [(2, 0), (-2, 0), (0, 2), (0, -2)].map(|(dx, dz)| beside(dx, dz) - here);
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
pub struct Ground {
    pub(crate) top: Block,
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
    pub(crate) fn new(top: Block, under: Block) -> Self {
        Self { top, under, deep: 3, on_clay: false, coal: [0; 2] }
    }

    /// The same under a boulder, where nothing grows.
    pub(crate) fn without_top(self) -> Self {
        Self { top: self.under, ..self }
    }

    /// The block this far down.
    pub(crate) fn at(self, down: i32) -> Block {
        match down {
            _ if (self.coal[0]..self.coal[1]).contains(&down) => Block::CoalSeam,
            0 => self.top,
            _ if down <= self.deep => self.under,
            _ if self.on_clay && down <= self.deep + CLAY => Block::Clay,
            _ => Block::Stone,
        }
    }

    /// How far down it goes: there's only stone farther down than this.
    pub(crate) fn reaches(self) -> i32 {
        (self.deep + CLAY).max(self.coal[1])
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
struct Slopes {
    /// How far over the big lakes, and over the water that's nearest.
    up: f32,
    above_water: f32,
    /// How much it rises over four blocks.
    steep: f32,
    /// How far it is to a river.
    away: f32,
}

/// The ground where there's neither water, nor a bank, bog or high mountain. `patch` and `blend` make edges ragged.
fn earth(seed: u32, x: i32, z: i32, lies: &Slopes, forest: f32, patch: f32, blend: f32) -> Ground {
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
pub fn bare_surface(seed: u32, x: i32, z: i32, y: i32) -> Ground {
    let (x, z) = (wrap(x), wrap(z));
    if salt(seed, x, z) > 0 {
        return Ground::new(Block::RockSalt, Block::RockSalt);
    }
    let (fx, fz) = (x as f32, z as f32);
    let column = column(seed, x, z);
    if let Some(spring) = column.spring {
        return Ground::new(spring.block(), Block::Stone);
    }
    if craters::is_core(seed, x, z) {
        return Ground::new(Block::Stone, Block::Stone);
    }
    if let Some([top, under]) = volcanoes::ground(seed, x, z, y) {
        return Ground::new(top, under);
    }
    let up = y - WATER_LEVEL;
    let above_water = y - column.level;
    let bog = if up <= 1 { lay(seed, fx, fz).bog } else { 0.0 };
    let boggy = bog > if above_water < 0 { POOLS } else { BOG };
    if boggy && column.away >= 3.0 {
        let top = if above_water < 0 { Block::Peat } else { Block::BogMoss };
        let ground = Ground { on_clay: true, coal: coal::under_bog(seed, x, z), ..Ground::new(top, Block::Peat) };
        return Ground { top: ground.at(0), ..ground };
    }
    ground_at(seed, x, z, (y, column.level, column.away), || steepness(seed, x, z))
}

/// The ground of a column that's this high, by water at this level and this far from a river, where it's no bog. How much it
/// rises is as in `steepness`.
fn ground_at(
    seed: u32,
    x: i32,
    z: i32,
    (y, level, away): (i32, i32, f32),
    steepness: impl FnOnce() -> (f32, bool),
) -> Ground {
    let patch = fractal_over(seed ^ 0xA7, x as f32, z as f32, 24.0, 2);
    let (up, above_water) = (y - WATER_LEVEL, y - level);
    // Streams wash mud away.
    let patch = if level > WATER_LEVEL && above_water <= 1 { patch - 0.1 } else { patch };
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
            _ => Ground::new(Block::Mud, Block::Mud),
        };
    }
    let (steep, at_cliff) = steepness();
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
        let lies = Slopes { up: up as f32, above_water: above_water as f32, steep, away };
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

/// How high the ground of a column is, as in `glimpse`.
fn glimpse_height(seed: u32, x: i32, z: i32, lay: &Lay) -> f32 {
    volcanoes::shape(seed, x, z, glimpse_without_volcanoes(seed, x, z, lay))
}

fn glimpse_without_volcanoes(seed: u32, x: i32, z: i32, lay: &Lay) -> f32 {
    let height = rugged(seed, x as f32, z as f32, lay, f32::INFINITY, lay.height).0.max(lay.island);
    height_at(height, lay.sunk)
}

/// The same, as in `glimpse`.
pub fn rough_height(seed: u32, x: i32, z: i32) -> f32 {
    let (x, z) = (wrap(x), wrap(z));
    glimpse_height(seed, x, z, &lay(seed, x as f32, z as f32))
}

/// The same before there were volcanoes.
pub(crate) fn height_without_volcanoes(seed: u32, x: i32, z: i32) -> f32 {
    let (x, z) = (wrap(x), wrap(z));
    glimpse_without_volcanoes(seed, x, z, &lay(seed, x as f32, z as f32))
}

/// Faster than finding out what's really there, because it leaves out the beds of rivers, but not their valleys.
pub fn glimpse(seed: u32, x: i32, z: i32) -> Glimpse {
    let (x, z) = (wrap(x), wrap(z));
    let (fx, fz) = (x as f32, z as f32);
    let lay = lay(seed, fx, fz);
    let height = glimpse_height(seed, x, z, &lay);
    let up = height - WATER_LEVEL as f32;
    let (lift, forest) = (lift(seed, x, z), forest(seed, x, z, height as i32));
    let boggy = up < 2.0 && lay.bog > BOG;
    let lies = Slopes { up, above_water: up, steep: 0.0, away: f32::INFINITY };
    let volcanic = volcanoes::ground(seed, x, z, height as i32);
    let ground = match () {
        _ if volcanoes::lava(seed, x, z, height as i32).is_some() => Ground::new(Block::Lava, Block::Lava),
        _ if let Some([top, under]) = volcanic => Ground::new(top, under),
        _ if up < 0.0 => Ground::new(Block::Mud, Block::Mud),
        _ if boggy => Ground { on_clay: true, ..Ground::new(Block::BogMoss, Block::Peat) },
        _ if up + lift * 0.4 > TREE_LINE - 10.0 => Ground::new(Block::Stone, Block::Stone),
        _ => earth(seed, x, z, &lies, forest, 0.0, 0.0),
    };
    let top = ground.top;
    let wooded = match () {
        _ if up < 0.0 || up + lift > TREE_LINE - 5.0 => 0.0,
        _ if volcanic.is_some() => 0.0,
        _ if top == Block::Stone => CRACKS * smoothstep(0.0, 0.2, forest),
        _ => {
            let stands = stands(seed, x, z, ground.soil(up as i32), forest);
            stands.iter().map(|s| s.1).sum::<f32>()
        }
    };
    Glimpse { height, top: rock::instead(seed, (x, height as i32, z), top), wooded }
}

/// What a column of new land is like for plants. See `lie_for_plants`.
pub struct Lie {
    /// The top of the ground and its y.
    pub ground: (Block, i32),
    /// How likely there's a tree in its tree cell, one that's alive, and one with bark that animals eat.
    pub trees: f32,
    pub living: f32,
    pub barked: f32,
    /// How many cones hang on it, on average.
    pub cones: f32,
}

/// How many of the trees that there'd be are far enough from those in the cells beside theirs.
const APART: f32 = 0.776;

/// About as quick as `glimpse`, and it leaves out the same, but the ground is as varied as it really is.
pub fn lie_for_plants(seed: u32, x: i32, z: i32) -> Lie {
    let (x, z) = (wrap(x), wrap(z));
    let (fx, fz) = (x as f32, z as f32);
    let rough = |x: i32, z: i32| rough_height(seed, x, z);
    let lay = lay(seed, fx, fz);
    let height = glimpse_height(seed, x, z, &lay);
    let y = height as i32;
    let up = y - WATER_LEVEL;
    let boggy = up <= 1 && lay.bog > BOG;
    let ground = if boggy && up >= 0 {
        Ground { on_clay: true, ..Ground::new(Block::BogMoss, Block::Peat) }
    } else if let Some([top, under]) = volcanoes::ground(seed, x, z, y) {
        Ground::new(top, under)
    } else {
        ground_at(seed, x, z, (y, WATER_LEVEL, f32::INFINITY), || rises(height, |dx, dz| rough(x + dx, z + dz)))
    };
    let mut lie = Lie { ground: (ground.top, y), trees: 0.0, living: 0.0, barked: 0.0, cones: 0.0 };
    if up < 0 || up as f32 + lift(seed, x, z) > TREE_LINE - 5.0 {
        return lie;
    }
    let dead = if ground.top == Block::BogMoss { DEAD_IN_BOGS } else { DEAD };
    for (species, share) in trees_on(seed, x, z, &ground, up, forest(seed, x, z, y)).into_iter().flatten() {
        // Of spruces, only the bark of young ones is eaten, and only the others have cones.
        let young = match species {
            Species::Spruce if ground.top == Block::BogMoss => 1.0,
            Species::Spruce if ground.top == Block::Lichen => 0.0,
            Species::Spruce => YOUNG,
            _ => 0.0,
        };
        let barked = if species == Species::Spruce { young } else { 1.0 };
        let living = share * APART * (1.0 - dead);
        lie.trees += share * APART;
        lie.living += living;
        lie.barked += living * barked;
        lie.cones += living * (1.0 - young) * species.usual_cones();
    }
    lie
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

/// The same, given the ground, which may be such that none grow on it.
fn trees_on(seed: u32, x: i32, z: i32, ground: &Ground, above_water: i32, forest: f32) -> Option<[(Species, f32); 4]> {
    match ground.top {
        // A few find a crack to grow in.
        Block::Stone => Some([(Species::Pine, CRACKS * smoothstep(0.0, 0.2, forest) / 4.0); 4]),
        top if top == Block::BogMoss || top.earth().is_some() => {
            Some(stands(seed, x, z, ground.soil(above_water), forest))
        }
        _ => None,
    }
}

/// How many of the trees in new land are dead, and how many spruces young.
const DEAD: f32 = 0.05;
const DEAD_IN_BOGS: f32 = 0.12;
const YOUNG: f32 = 5.0 / 16.0;

/// How likely a column in the middle of a patch of berries has a bush, and one between patches.
pub const BERRIES_RICH: f32 = 0.3;
pub const BERRIES_SPARSE: f32 = 0.0004;

/// How likely a column has a berry bush, given the top of the ground.
pub fn berries(seed: u32, x: i32, z: i32, ground: Block) -> f32 {
    if Berry::on(ground).is_none() {
        return 0.0;
    }
    in_patches(seed ^ 0xBE, x, z, 0.67, BERRIES_SPARSE)
}

/// How likely a column between patches of clover has some.
const CLOVER_SPARSE: f32 = 0.0008;

/// The same for clover, which has patches as rich, but elsewhere, and twice as much of it on the ground it grows on.
pub fn clover(seed: u32, x: i32, z: i32, ground: Block) -> f32 {
    if ground.is_grassy() { in_patches(seed ^ 0xC10, x, z, 0.62, CLOVER_SPARSE) } else { 0.0 }
}

/// How likely a column has something that grows in rare, rich patches. They are where the noise is over `from`, and `sparse`
/// is how likely it is between them.
fn in_patches(seed: u32, x: i32, z: i32, from: f32, sparse: f32) -> f32 {
    let patch = smoothstep(from, from + 0.08, noise_over(seed, x as f32, z as f32, 40.0));
    sparse + (BERRIES_RICH - sparse) * patch
}

/// Whether nuggets can lie there: anywhere but in bogs.
fn is_dry(ground: Block) -> bool {
    use Block::{CoalSeam, CopperOre, Gravel, IronOre, Mud};
    ground.earth().is_some() || ground.is_stone() || matches!(ground, Gravel | Mud | CopperOre | IronOre | CoalSeam)
}

/// How much of the ground in woods has mushrooms on it.
pub const MUSHROOM_SHARE: f32 = 0.008;

/// How much of the ground around a column sedge grows on, given what that's made of, and whether it's by water.
pub fn sedge_share(seed: u32, x: i32, z: i32, ground: Block, on_shore: bool) -> f32 {
    let thick = || noise_over(seed ^ 0x5ED6, x as f32, z as f32, 8.0);
    match ground {
        Block::BogMoss => 0.65 - 0.5 * smoothstep(-0.2, 0.4, thick()),
        Block::Mud | Block::Grass | Block::LushGrass | Block::Moss | Block::Needles if on_shore => {
            0.6 - 0.5 * smoothstep(0.1, -0.3, thick())
        }
        _ => 0.0,
    }
}

/// The same for reeds, by water that the ground is this high above.
pub fn reed_share(seed: u32, x: i32, z: i32, (ground, y): (Block, i32), above_water: i32) -> f32 {
    if !reeds::root_in(ground, above_water) || (y - WATER_LEVEL) as f32 + lift(seed, x, z) >= TUNDRA {
        return 0.0;
    }
    reeds::density(noise_over(seed ^ 0x4EED, x as f32, z as f32, 14.0))
}

/// The same for low shrubs, which grow in patches.
pub fn shrub_share(seed: u32, x: i32, z: i32, ground: Block, slopes: bool) -> f32 {
    let share = match ground {
        Block::Moss | Block::Needles => 0.6,
        Block::BogMoss => 0.1,
        Block::Lichen => 0.2,
        Block::SandyLichen => 0.08,
        // They hide the steps.
        Block::Grass | Block::LushGrass if slopes => 0.3,
        _ => return 0.0,
    };
    share * smoothstep(-0.3, 0.4, noise_over(seed ^ 0x54, x as f32, z as f32, 10.0))
}

/// What grows or lies in a column, given the top of the ground, and whether that's on a slope.
pub fn plant(seed: u32, x: i32, z: i32, (ground, y): (Block, i32), slopes: bool) -> Option<Block> {
    let chance = place_hash01(seed ^ 0xF00D, x, z);
    let on_shore = (0..=2).contains(&(y - level(seed, x, z)));
    let sedge = || chance > 1.0 - sedge_share(seed, x, z, ground, on_shore);
    let reeds = || {
        place_hash01(seed ^ 0x4EEE, x, z) < reed_share(seed, x, z, (ground, y), y - level(seed, x, z))
            && by_water(seed, x, z)
    };
    let shrub = || (0.1..0.1 + shrub_share(seed, x, z, ground, slopes)).contains(&chance);
    match ground {
        _ if chance < berries(seed, x, z, ground) => Berry::on(ground).map(|b| b.bush(Bush::Ripe)),
        _ if place_hash01(seed ^ 0xC10E, x, z) < clover(seed, x, z, ground) => Some(Block::Clover),
        _ if is_dry(ground) && place_hash01(seed ^ 0xC0A, x, z) < copper::nuggets(seed, x, z) => {
            Some(Block::CopperNugget)
        }
        _ if is_dry(ground) && place_hash01(seed ^ 0xFE5, x, z) < iron::nuggets(seed, x, z) => Some(Block::IronNugget),
        _ if ground.is_forest_floor() && (0.06..0.06 + MUSHROOM_SHARE).contains(&chance) => Some(Block::Mushroom),
        Block::Gravel if chance > 0.93 => Some(Block::Pebbles),
        // What there is of basalt hasn't been worn to any.
        Block::Basalt | Block::Scoria | Block::Obsidian => None,
        _ if (ground.earth().is_some() || ground.is_stone() || ground == Block::Mud) && chance > 0.99 => {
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
    /// What pines and larches with lots of room and good soil become: see `giants`.
    GiantPine,
    GiantLarch,
}

impl Species {
    pub const ALL: [Self; 12] = [
        Self::Spruce,
        Self::Birch,
        Self::Pine,
        Self::Larch,
        Self::YoungSpruce,
        Self::YoungBirch,
        Self::YoungPine,
        Self::YoungLarch,
        Self::BogSpruce,
        Self::Dead,
        Self::GiantPine,
        Self::GiantLarch,
    ];

    pub fn log(self) -> Block {
        match self {
            Species::Spruce => Block::SpruceLog,
            Species::Birch | Species::YoungBirch => Block::ThinBirchLog,
            Species::Pine | Species::GiantPine => Block::PineLog,
            Species::Larch | Species::GiantLarch => Block::LarchLog,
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
            Species::Pine | Species::YoungPine | Species::GiantPine => Some(Block::PineLeaves),
            Species::Larch | Species::YoungLarch | Species::GiantLarch => Some(Block::LarchLeaves),
            Species::Dead => None,
        }
    }
}

impl Species {
    /// How high one is that stands here, if its `size` is this, up to 255.
    pub fn height(self, seed: u32, size: i32, (x, y, z): (i32, i32, i32)) -> i32 {
        let height = match self {
            // A few tower over the rest.
            Species::Spruce => 11 + size % 9 + if size >= 200 { 5 } else { 0 },
            Species::YoungSpruce | Species::YoungBirch | Species::YoungPine | Species::YoungLarch => 4 + size % 3,
            Species::Birch => 9 + size % 4,
            Species::Pine => 12 + size % 6,
            Species::Larch => 12 + size % 6,
            Species::GiantPine => 23 + size % 6,
            Species::GiantLarch => 28 + size % 7,
            Species::BogSpruce => 3 + size % 6,
            Species::Dead if size % 5 < 2 => 1,
            Species::Dead => 4 + size % 6,
        };
        // Smaller towards where none grow.
        match self {
            Species::Spruce | Species::Pine | Species::Larch | Species::GiantPine | Species::GiantLarch => {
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
    let (tree, size, soil) = usual_tree(seed, cell_x, cell_z)?;
    Some(giants::with_room(seed, tree, size, soil))
}

/// Decides how high a tree gets that grows in a column, of those of its kind.
pub fn size_in(seed: u32, x: i32, z: i32) -> i32 {
    (place_hash(seed ^ 0x9120, x, z) % 256) as i32
}

/// The same if each had as little room as most, with its `size` and the soil it's on.
pub(crate) fn usual_tree(seed: u32, cell_x: i32, cell_z: i32) -> Option<(Tree, i32, Soil)> {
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
    if caves::opens_at(seed, x, z) || mines::stands_at(seed, x, z) {
        return None;
    }
    let y = ground(seed, x, z);
    if (y - WATER_LEVEL) as f32 + lift(seed, x, z) > TREE_LINE - 5.0 || boulders::at(seed, x, z).is_some() {
        return None;
    }
    let forest = forest(seed, x, z, y);
    let ground = surface(seed, x, z, y);
    let above_water = y - level(seed, x, z);
    let soil = ground.soil(above_water);
    let stands = trees_on(seed, x, z, &ground, above_water, forest)?;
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
    let dead = if surface == Block::BogMoss { DEAD_IN_BOGS } else { DEAD };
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
    let young = species == Species::Spruce && surface != Block::Lichen && ((size % 16) as f32) < 16.0 * YOUNG;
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
    // Those that get higher with more room are as high as they'd be if they were planted here, or they'd go on growing.
    let size = if species.giant().is_some() { size_in(seed, x, z) } else { size };
    let height = species.grown(species.height(seed, size, (x, y, z)), fit);
    Some((Tree { x, y, z, height, species }, size, soil))
}

impl Species {
    /// How high one gets that would be this high where it has all it needs. Those in bogs are stunted as it is.
    pub fn grown(self, height: i32, fit: f32) -> i32 {
        if fit < 1.0 && self != Species::BogSpruce { ((height as f32 * fit) as i32).max(4).min(height) } else { height }
    }

    /// Whether its leaves turn yellow, and fall before winter.
    pub fn loses_leaves(self) -> bool {
        matches!(
            self,
            Species::Birch | Species::YoungBirch | Species::Larch | Species::YoungLarch | Species::GiantLarch
        )
    }

    /// How much of the top of one is only leaves.
    pub fn tip(self) -> i32 {
        match self {
            Species::Spruce | Species::GiantLarch => 2,
            Species::Pine | Species::GiantPine | Species::Dead => 0,
            _ => 1,
        }
    }
}

/// Trees that are shorter than this don't show from very far away, nor on the map.
const FULL_GROWN: i32 = 8;

impl Tree {
    /// Whether it shows from very far away, and on the map.
    pub fn shows_afar(&self) -> bool {
        self.height >= FULL_GROWN && self.species.leaves().is_some()
    }

    /// The same one, as seen from elsewhere around the world.
    pub fn moved(self, by: glam::IVec2) -> Self {
        Self { x: self.x + by.x, z: self.z + by.y, ..self }
    }

    /// Whether its trunk is in this column, of all those that have the same coordinates around the world.
    pub fn is_at(&self, x: i32, z: i32) -> bool {
        self.stems().any(|(stem_x, stem_z, _)| (stem_x, stem_z) == (x, z))
    }

    /// The lowest log. Those of giants have three more beside it.
    pub fn foot(&self) -> IVec3 {
        IVec3::new(self.x, self.y + 1, self.z)
    }

    /// The columns of its trunk, and how many logs are in each. The first is where it is.
    pub fn stems(&self) -> impl Iterator<Item = (i32, i32, i32)> {
        let Self { x, z, height, species, .. } = *self;
        let logs = (height - species.tip()).max(1);
        let is_giant = species.is_giant();
        let rest = giants::beside(x, z).into_iter().zip(giants::LOWER).filter(move |_| is_giant);
        std::iter::once((x, z, logs)).chain(rest.map(move |((x, z), lower)| (x, z, (logs - lower).max(1))))
    }

    /// The logs of its trunk.
    pub fn trunk(&self) -> impl Iterator<Item = IVec3> {
        let y = self.y;
        self.stems().flat_map(move |(x, z, logs)| (1..=logs).map(move |dy| IVec3::new(x, y + dy, z)))
    }

    /// Put all its blocks. Its `height` is where the trunk ends, or what hides its end.
    pub fn put(&self, seed: u32, put: &mut impl FnMut(i32, i32, i32, Block)) {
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
                Species::GiantPine => giants::pine(seed, self, put),
                Species::GiantLarch => giants::larch(seed, self, put),
                Species::Dead => {}
            }
        }
        self.trunk().for_each(|p| put(p.x, p.y, p.z, species.log()));
        giants::roots(self).for_each(|(p, block)| put(p.x, p.y, p.z, block));
    }
}

/// Fallen logs are kept apart by having at most one per square cell this wide.
pub const LOG_CELL: i32 = 10;
pub const LONGEST_LOG: i32 = 6;

/// Whether a tree's trunk or roots are where a log would lie.
fn is_blocked(log: &[IVec3], tree: &Tree) -> bool {
    let has_roots = |p: &IVec3| giants::roots(tree).any(|(root, _)| (root.x, root.z) == (p.x, p.z));
    log.iter().any(|p| tree.is_at(p.x, p.z) || has_roots(p))
}

/// The cells of the fallen log in a log cell, and which block it's made of, if there is one.
pub fn fallen_log(seed: u32, cell_x: i32, cell_z: i32) -> Option<(Vec<IVec3>, Block)> {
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
        top == y && soft && !by_water(seed, x, z) && !caves::opens_at(seed, x, z) && !mines::stands_at(seed, x, z)
    };
    if !cells.iter().all(lies) {
        return None;
    }
    // The roots of a giant reach into the cells beside its own.
    let cell = |v: i32| v.div_euclid(TREE_CELL);
    let (last_x, last_z) = (x + dx * (length - 1), z + dz * (length - 1));
    let near = (cell(x - 1)..=cell(last_x + 1)).flat_map(|x| (cell(z - 1)..=cell(last_z + 1)).map(move |z| (x, z)));
    let blocked = near.filter_map(|(x, z)| tree(seed, x, z)).any(|tree| is_blocked(&cells, &tree));
    (!blocked).then_some((cells, block))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_lie_neither_across_trunks_nor_on_roots() {
        let giant = Tree { x: 7, y: 60, z: 5, height: 25, species: Species::GiantPine };
        let log = |z: i32| (4..9).map(|x| IVec3::new(x, 61, z)).collect::<Vec<_>>();
        // Its trunk is at 5 and 6 along z, and its roots are beside that.
        let blocked: Vec<_> = (0..12).filter(|&z| is_blocked(&log(z), &giant)).collect();
        assert_eq!(blocked, [4, 5, 6, 7]);
        let usual = Tree { species: Species::Pine, ..giant };
        assert_eq!((0..12).filter(|&z| is_blocked(&log(z), &usual)).collect::<Vec<_>>(), [5]);
    }

    #[test]
    fn an_opening_under_a_bridge_sinks_no_deeper_than_the_seabed() {
        assert_eq!(sunk_opening([20, 40], 50.0, 0.0), Some([20, 40]), "nothing sank here");
        // It stands out of the water, and one can still pass.
        let [low, high] = sunk_opening([10, 60], 66.0, 30.0).unwrap();
        assert!(low > 10 && low < WATER_LEVEL && high == 60, "{low}, {high}");
        assert_eq!(sunk_opening([-17, -9], -4.0, 60.0), None, "it's too thin there");
        // The rock over the middle is the thinnest.
        let [middle, side] = [36, 33].map(|high| sunk_opening([17, high], 40.5, 20.0));
        assert!(middle.is_some() && side.is_some(), "{middle:?}, {side:?}");
    }

    #[test]
    fn mud_banks_are_mud_all_the_way_down_to_the_rock() {
        let bank = |x: i32| ground_at(1, x, 0, (WATER_LEVEL, WATER_LEVEL, 0.0), || (0.0, false));
        let muddy: Vec<_> = (0..200).map(bank).filter(|g| g.top == Block::Mud).collect();
        assert!(!muddy.is_empty());
        for ground in muddy {
            let blocks: Vec<_> = (0..6).map(|down| ground.at(down)).collect();
            assert_eq!(blocks, [[Block::Mud; 4].as_slice(), &[Block::Stone; 2]].concat());
        }
    }

    #[test]
    fn there_is_twice_as_much_clover_in_grass_as_berries() {
        let places = || (0..300).flat_map(|x| (0..300).map(move |z| (x * 13, z * 13)));
        let all = |share: fn(u32, i32, i32, Block) -> f32| -> f32 {
            (1..=4).flat_map(|seed| places().map(move |(x, z)| share(seed, x, z, Block::Grass))).sum()
        };
        let times = all(clover) / all(berries);
        assert!((1.8..2.2).contains(&times), "{times}");
    }
}
