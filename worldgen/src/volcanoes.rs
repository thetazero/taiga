//! Volcanoes: a few in the whole world, each an island far out in the warm ocean in the south, with a pit in its top that has lava
//! in it.
//!
//! They're put on top of the land once all else is planned, and only where there's nothing but deep ocean, so nothing anywhere
//! else depends on them.

use crate::generate::{self, WATER_LEVEL};
use crate::plan::{bend, plan};
use glam::{IVec2, Vec2};
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::ops::RangeInclusive;
use std::sync::Arc;
use taiga_matter::Block;
use taiga_matter::by_seed::BySeed;
use taiga_matter::lava::REACH;
use taiga_matter::noise::{fractal, hash, hash01, mix, noise, place_hash01, smoothstep};
use taiga_matter::torus::{AROUND, closest};

/// How many there are in the world, if there's room for as many.
const COUNT: RangeInclusive<u32> = 4..=7;
/// How many places are tried for each.
const TRIES: i32 = 400;
/// The first is one that players get to first: so far south, and at most so far to the east or west.
const FIRST_SOUTH: [f32; 2] = [4500.0, 7000.0];
const FIRST_ASIDE: f32 = 2500.0;
/// None has its middle farther north than this. It's how one tells that there's none without planning the world.
const NORTHMOST: f32 = 3300.0;
/// How far apart the middles of two are at least, in blocks.
const APART: f32 = 1400.0;
/// How deep the ocean has to be around one, in blocks.
const DEEP: i32 = 6;

/// How far it is from the middle to the shore, in blocks, of the smallest and the biggest, more or less.
const RADII: [f32; 2] = [135.0, 185.0];
/// How high the rim is over the ocean, for each block from there to the shore.
const HIGH: f32 = 0.52;
/// Up to the first it is as high as it would be, over the ocean, and beyond that ever less so: none gets to the second. Ice dragons
/// nest higher up than that.
const HIGHEST: [f32; 2] = [80.0, 106.0];
/// How much steeper it is by the rim than by the shore.
const STEEPER: f32 = 1.75;
/// How far the rim is from the middle, in blocks, and how far the floor of the crater reaches, of that.
const PITS: [f32; 2] = [42.0, 52.0];
const FLOOR: f32 = 0.62;
/// How high over the ocean the floor of the crater is, and the lava on it.
pub const LAVA: i32 = 15;
/// How much higher than that its heart lies, in the middle, on a mound. Its lava fills the crater up to there while players are
/// near, and runs out through the gap.
const HEART: i32 = 3;
/// How far from the heart the shell stood that someone built around it, and how high.
const SHELL: [f32; 2] = [3.6, 4.9];
const SHELL_HIGH: i32 = 6;
/// Smiths who worked with its lava had a forge just out of reach of that. How far from the heart its middle is, how far around the
/// crater from the middle of the gap, in radians, how far its walls are from its middle, and how high they were.
const FORGE: (f32, f32) = (40.0, 0.36);
const FORGE_HALF: i32 = 3;
const FORGE_HIGH: i32 = 4;
/// How far from its wall the lava that ran against it is piled up.
const PILED: i32 = 5;
/// How far from the middle there's nothing of one any more, where the shore is at 1. Its foot is that wide under water.
const OUT: f32 = 1.7;
/// How steep it is under water.
const FOOT: f32 = 0.45;
/// One side of the crater has slid into the sea. How wide the gap is there, from its middle, and by how much more with each block
/// farther out.
const GAP: f32 = 15.0;
const WIDENS: f32 = 0.16;
/// How many lava flows ran down it long ago, how far they pushed the shore out, and how high they stand over what's beside them.
const FLOWS: usize = 5;
const PUSHED: f32 = 22.0;
const THICK: f32 = 5.0;
/// How many smaller vents opened on its flanks.
const VENTS: usize = 3;
/// How many rocks stand in the sea around it.
const STACKS: usize = 7;

/// How high over the ocean its beaches go, and the woods on its good soil.
const BEACH: i32 = 2;
const WOODS: f32 = 30.0;

#[derive(Clone, Debug)]
pub struct Volcano {
    /// Its middle, along x and z.
    pub middle: IVec2,
    /// How far the shore is from there, if it were round.
    pub radius: f32,
    /// How high the rim is over the ocean.
    pub high: f32,
    /// How far the rim of the crater is from the middle.
    pub pit: f32,
    /// Which way its open side is.
    pub open: Vec2,
    salt: u32,
}

/// What one is like in a column.
struct Spot {
    /// How high it is, over the ocean: less than 0 at its foot.
    rise: f32,
    is: Lies,
}

/// What a column of one is part of.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Lies {
    /// The floor of the crater, and the bed that goes on from there through the gap to the sea.
    Bed,
    /// The walls around that.
    Wall,
    /// A flow from long ago.
    Flow,
    /// Red cinders, around a vent or along the rim.
    Cinders,
    Flank,
}

/// All that there are in the world. The first is the one that's closest to where players start.
pub fn all(seed: u32) -> Arc<Vec<Volcano>> {
    static KNOWN: BySeed<Arc<Vec<Volcano>>> = BySeed::new(100);
    KNOWN.get(seed, || Arc::new(sites(seed)))
}

fn sites(seed: u32) -> Vec<Volcano> {
    let count = COUNT.start() + hash(seed ^ 0x70CA, 0, 0) % (COUNT.end() - COUNT.start() + 1);
    let mut volcanoes: Vec<Volcano> = Vec::new();
    for i in 0..count as i32 {
        let place = |t: i32| {
            let random = |salt: i32| hash01(seed ^ 0x70CB, i, 2 * t + salt);
            let p = if i == 0 {
                Vec2::new((2.0 * random(0) - 1.0) * FIRST_ASIDE, mix(FIRST_SOUTH, random(1)))
            } else {
                (Vec2::new(random(0), random(1)) - 0.5) * AROUND as f32
            };
            p.as_ivec2()
        };
        let volcano = Volcano::new(hash(seed ^ 0x70CC, i, 0));
        let is_south = |p: &IVec2| p.y as f32 >= NORTHMOST;
        let is_apart = |p: &IVec2| volcanoes.iter().all(|v| v.off(p.x, p.y).length() > APART);
        let found = (0..TRIES)
            .map(place)
            .filter(is_south)
            .filter(is_apart)
            .find(|&p| is_open_sea(seed, p, volcano.radius * OUT));
        volcanoes.extend(found.map(|middle| Volcano { middle, ..volcano }));
    }
    volcanoes
}

/// Whether there's only deep ocean around a place: neither lakes nor islands.
fn is_open_sea(seed: u32, middle: IVec2, reach: f32) -> bool {
    let ring = |far: f32| (0..12).map(move |i| Vec2::from_angle(i as f32 / 12.0 * TAU) * far * reach);
    let mut all = [Vec2::ZERO].into_iter().chain(ring(0.35)).chain(ring(0.7)).chain(ring(1.0));
    let plan = plan(seed);
    all.all(|by| {
        let p = middle + by.as_ivec2();
        let at = p.as_vec2();
        generate::sunk(seed, at.x, at.y) > 0.0
            && generate::height_without_volcanoes(seed, p.x, p.y) as i32 <= WATER_LEVEL - DEEP
            && plan.lakes_by(bend(seed, at)).all(|(_, _, away)| away > reach)
    })
}

impl Volcano {
    /// What one is like, before it's anywhere.
    fn new(salt: u32) -> Self {
        let random = |i: i32| hash01(salt, i, 0x70C);
        let radius = mix(RADII, random(0));
        let high = radius * HIGH * (0.92 + 0.16 * random(1));
        let open = Vec2::from_angle(random(3) * TAU);
        Self { middle: IVec2::ZERO, radius, high, pit: mix(PITS, random(2)), open, salt }
    }

    /// How far a column is from the middle along x and z, the short way around the world.
    fn off(&self, x: i32, z: i32) -> Vec2 {
        let (x, z) = (x as f32, z as f32);
        Vec2::new(x - closest(self.middle.x as f32, x), z - closest(self.middle.y as f32, z))
    }

    fn random(&self, i: usize, salt: i32) -> f32 {
        hash01(self.salt ^ 0x51DE, i as i32, salt)
    }

    /// What it's like somewhere. It's `None` where there's nothing of it.
    fn spot(&self, off: Vec2) -> Option<Spot> {
        let far = off.length();
        if far > self.radius * OUT {
            return None;
        }
        let uneven =
            |salt: u32, p: Vec2, across: f32, count: u32| fractal(self.salt ^ salt, p.x / across, p.y / across, count);
        let way = off.normalize_or(Vec2::X);
        // Nothing about it is round, and the same way out is about the same all the way down.
        let bent =
            off + 11.0 * Vec2::new(uneven(1, off, 48.0, 2), uneven(2, off, 48.0, 2)) * smoothstep(8.0, 50.0, far);
        let far_bent = bent.length();
        let around = |salt: u32, times: f32| uneven(salt, way * times + far / 260.0, 1.0, 2);

        let (flow, vent) = (self.flow(off, far), self.vent(off));
        let shore = self.radius * (0.98 + 0.55 * around(3, 1.2) + 0.12 * around(16, 4.0)) + PUSHED * flow;
        let rim = self.pit * (1.0 + 0.22 * around(4, 1.6));
        // 0 at the rim, 1 at the shore.
        let down = (far_bent - rim) / (shore - rim).max(20.0);

        // It's highest across from the gap, and its rim is what was left standing.
        let facing = way.dot(self.open);
        let summit = self.high * (0.86 - 0.2 * facing + 0.3 * around(5, 2.3)) + 5.0 * uneven(6, off, 9.0, 2);
        let up = 1.0 - down.clamp(0.0, 1.0);
        let mut rise = if down >= 1.0 { (1.0 - down) * self.radius * FOOT } else { summit * up.powf(STEEPER) };
        // Water cut gullies into it, with sharp ribs between them.
        let ribs = 1.0 - 2.6 * around(7, 5.5).abs();
        rise += 11.0 * ribs * smoothstep(0.0, 0.25, down) * smoothstep(0.95, 0.5, down);
        rise += 3.5 * uneven(8, off, 21.0, 3) * smoothstep(1.1, 0.9, down);
        // Higher up, hard layers stick out as cliffs, with ledges on them.
        let layered = smoothstep(-0.1, 0.25, uneven(9, off, 60.0, 2)) * smoothstep(18.0, 34.0, rise);
        rise = mix([rise, terraced(rise, 9.0)], 0.85 * layered);
        rise += THICK * flow * smoothstep(0.02, 0.2, down) * smoothstep(1.3, 1.0, down);
        let mut is = if flow > 0.35 && down > 0.06 { Lies::Flow } else { Lies::Flank };
        if let Some((high, is_cinders)) = vent {
            rise += high;
            is = if is_cinders { Lies::Cinders } else { is };
        }
        if is == Lies::Flank && down < 0.16 + 0.3 * uneven(10, off, 26.0, 2) {
            is = Lies::Cinders;
        }

        // The crater: ledges go around it, as slices of its walls slid down.
        let mound = (HEART + LAVA) as f32 - 0.5 - 0.75 * (far - 1.6).max(0.0);
        let bed = (LAVA as f32 - 0.6 + 3.2 * uneven(11, off, 13.0, 3)).max(mound);
        // Rock keeps the lava in that's there, at the end of its reach.
        let bed = if far > REACH - 1.5 { bed.max(LAVA as f32 + 0.1) } else { bed };
        let floor = rim * FLOOR;
        if far_bent < rim {
            let wall = ((far_bent - floor) / (rim - floor)).clamp(0.0, 1.0);
            // More of it slid here than there.
            let steps = 2.2 + 1.6 * around(17, 1.9);
            let cut = wall * steps + 1.1 * uneven(12, off, 19.0, 3) * wall * (1.0 - wall) * 4.0;
            let slid = mix([wall, terraced(cut, 1.0) / steps], smoothstep(-0.3, 0.1, around(18, 2.7)));
            rise = mix([bed, rise.max(bed)], slid.clamp(0.0, 1.0));
            is = if wall <= 0.0 { Lies::Bed } else { Lies::Wall };
        }
        // The gap, and the fan of lava that ran out of it into the sea.
        let out = off.dot(self.open);
        if out > 0.0 {
            let aside = (off.perp_dot(self.open) + 14.0 * uneven(13, off, 55.0, 2)).abs();
            let wide = GAP + WIDENS * out;
            let gone = smoothstep(wide + 13.0, wide, aside);
            let end = self.radius * 1.04 + PUSHED * (1.0 + uneven(14, off, 30.0, 2));
            let along = ((out - floor) / (end - floor)).clamp(0.0, 1.0);
            // It cooled in ropes that run the way it went.
            let ropes = uneven(15, Vec2::new(off.dot(self.open) / 3.5, off.perp_dot(self.open)), 7.0, 3);
            let slope = mix([bed, 1.0], along.powf(0.8)) + 4.0 * ropes * smoothstep(0.0, 0.2, along);
            let slope = if out > end { (end - out) * FOOT } else { slope };
            if gone > 0.0 && (rise > slope || out > floor) {
                rise = mix([rise, slope], gone);
                is = if gone > 0.6 { Lies::Bed } else { Lies::Wall };
            }
        }
        let stack = self.stack(off);
        if stack > rise {
            (rise, is) = (stack, Lies::Wall);
        }
        Some(Spot { rise: capped(rise), is })
    }

    /// How much of a flow from long ago there is somewhere, 0 to 1.
    fn flow(&self, off: Vec2, far: f32) -> f32 {
        let one = |i: usize| {
            // Spread around it, but for where the gap is.
            let turn = 0.6 + (i as f32 + 0.2 + 0.6 * self.random(i, 0)) / FLOWS as f32 * (TAU - 1.2);
            let bend = 0.2 * noise(self.salt ^ 0xF10, far / 70.0, i as f32 * 7.3);
            let way = Vec2::from_angle(turn + bend).rotate(self.open);
            if off.dot(way) <= 0.0 {
                return 0.0;
            }
            // Some got to the sea and spread out there, and others stopped on the way.
            let end = self.radius * (0.5 + 0.8 * self.random(i, 9));
            let spreads = 1.0 + 2.6 * smoothstep(self.radius * 0.72, self.radius * 1.1, far);
            let edge = 5.0 * noise(self.salt ^ 0xF13, off.x / 11.0, off.y / 11.0);
            let wide = ((5.0 + 7.0 * self.random(i, 1)) * spreads + edge).max(1.0);
            smoothstep(wide, wide * 0.6, off.perp_dot(way).abs()) * smoothstep(end, end - 12.0, far + edge)
        };
        (0..FLOWS).map(one).fold(0.0, f32::max)
    }

    /// How much higher a smaller vent makes the ground, if there's one, and whether that's all cinders.
    fn vent(&self, off: Vec2) -> Option<(f32, bool)> {
        (0..VENTS).find_map(|i| {
            let turn = 1.0 + (i as f32 + self.random(i, 2)) / VENTS as f32 * (TAU - 2.0);
            let at = Vec2::from_angle(turn).rotate(self.open) * self.radius * (0.62 + 0.26 * self.random(i, 3));
            let wide = 17.0 + 12.0 * self.random(i, 4);
            let far = (off - at).length() + 3.0 * noise(self.salt ^ 0xF11, off.x / 9.0, off.y / 9.0);
            let up = 1.0 - far / wide;
            let hollow = 0.7 * wide * smoothstep(0.3 * wide, 0.0, far);
            (up > 0.0).then_some((up * wide * 0.8 - hollow, up > 0.15))
        })
    }

    /// The top of a rock in the sea around it, or far under that.
    fn stack(&self, off: Vec2) -> f32 {
        let one = |i: usize| {
            let turn = TAU * self.random(i, 5);
            let at = Vec2::from_angle(turn) * self.radius * (1.12 + 0.22 * self.random(i, 6));
            let (wide, high) = (3.0 + 4.0 * self.random(i, 7), 5.0 + 13.0 * self.random(i, 8));
            // Pillars of rock, some broken off lower down.
            let pillar = (off / 2.0).floor();
            let broken = 0.75 * hash01(self.salt ^ 0xF12, pillar.x as i32, pillar.y as i32);
            let far = (pillar * 2.0 + 1.0 - at).length() / wide;
            if far > 1.6 {
                return f32::NEG_INFINITY;
            }
            high * (1.0 - broken * far.min(1.0)) - (far - 0.8).max(0.0) * 3.0 * high
        };
        (0..STACKS).map(one).fold(f32::NEG_INFINITY, f32::max)
    }
}

impl Volcano {
    /// Where the middle of the forge is, from the heart, and which way its door is, away from there.
    fn forge_at(&self) -> (IVec2, IVec2) {
        let at = Vec2::from_angle(FORGE.1).rotate(self.open) * FORGE.0;
        let door = if at.x.abs() > at.y.abs() { Vec2::X * at.x.signum() } else { Vec2::Y * at.y.signum() };
        (at.as_ivec2(), door.as_ivec2())
    }

    /// What's left of the forge in a column, on ground that's so high over the ocean. Lava ran into it from the side of the heart
    /// once, and is rock now.
    fn forge(&self, off: IVec2, ground: i32) -> Vec<Block> {
        let (middle, door) = self.forge_at();
        let p = off - middle;
        if p.abs().max_element() > FORGE_HALF + PILED {
            return Vec::new();
        }
        let floor = self.spot(middle.as_vec2()).map_or(LAVA, |spot| spot.rise as i32) + 1;
        // How far it is from the middle towards the door, and aside.
        let (out, aside) = (p.dot(door), p.dot(door.perp()));
        let random = |salt: u32| hash01(self.salt ^ salt, p.x, p.y);
        // It's highest at the wall that it ran against and over, and lower to all sides.
        let piled = 3.6 - 0.75 * (out + FORGE_HALF).abs() as f32 - 0.5 * (aside.abs() - 2).max(0) as f32;
        let buried = (piled + 0.9 * random(0x5E13)) as i32;
        if p.abs().max_element() > FORGE_HALF {
            return if out < 0 {
                vec![Block::Basalt; (floor + buried - ground - 1).max(0) as usize]
            } else {
                Vec::new()
            };
        }
        let is_wall = p.abs().max_element() == FORGE_HALF;
        // The corners by the door stand best.
        let stood = if out > 0 && aside.abs() == FORGE_HALF { FORGE_HIGH + 1 } else { FORGE_HIGH };
        let kept = stood - (3.4 * random(0x5E14)) as i32 - i32::from(out == -FORGE_HALF);
        let is_door = out == FORGE_HALF && aside == 0;
        let at = |y: i32| match (is_wall, y) {
            (_, ..0) => Block::StoneBricks,
            (true, _) if is_door => Block::Air,
            (true, _) if y < kept => match hash01(self.salt ^ 0x5E15 ^ y as u32, p.x, p.y) {
                luck if luck < 0.35 => Block::CrackedStoneBricks,
                _ => Block::StoneBricks,
            },
            // What they worked with, along the wall beside the door.
            (false, 0) if out == 2 => match aside {
                2 => Block::Cast,
                1 => Block::Campfire,
                -2 => Block::IronIngots12,
                _ => Block::Air,
            },
            _ if y < buried && out < 2 => Block::Basalt,
            _ => Block::Air,
        };
        (ground + 1 - floor..FORGE_HIGH + 1).map(at).collect()
    }
}

/// How high the ground is that would be so high, if there weren't a highest.
fn capped(high: f32) -> f32 {
    let [from, top] = HIGHEST;
    if high < from { high } else { top - (top - from) * (-(high - from) / (top - from)).exp() }
}

/// So high, but mostly on steps this high, with cliffs between them.
fn terraced(high: f32, step: f32) -> f32 {
    let steps = high / step;
    (steps.floor() + smoothstep(0.55, 1.0, steps.fract())) * step
}

/// The volcano that a column is on or by, if any, and how far it is from its middle.
fn at(seed: u32, x: i32, z: i32) -> Option<(Volcano, Vec2)> {
    let south = closest(z as f32, AROUND as f32 / 4.0);
    if south < NORTHMOST - RADII[1] * OUT {
        return None;
    }
    // It's asked for each column of all land, by many threads at once, so each has its own.
    thread_local! {
        static LAST: RefCell<Option<(u32, Vec<Volcano>)>> = const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| {
        if last.as_ref().is_none_or(|l| l.0 != seed) {
            *last = Some((seed, all(seed).to_vec()));
        }
        last.iter().flat_map(|l| &l.1).find_map(|v| {
            let off = v.off(x, z);
            (off.length_squared() <= (v.radius * OUT).powi(2)).then(|| (v.clone(), off))
        })
    })
}

/// How high the ground is with volcanoes on it, given how high it is without them.
pub(crate) fn shape(seed: u32, x: i32, z: i32, height: f32) -> f32 {
    let rise = at(seed, x, z).and_then(|(volcano, off)| volcano.spot(off));
    rise.map_or(height, |spot| height.max(WATER_LEVEL as f32 + spot.rise))
}

/// Whether a column is on one of them or right by it, so that there are no caves, boulders or the like.
pub(crate) fn is_by(seed: u32, x: i32, z: i32) -> bool {
    at(seed, x, z).is_some()
}

/// The y of the highest lava in a column, if there's any, given how high the ground is there.
pub fn lava(seed: u32, x: i32, z: i32, y: i32) -> Option<i32> {
    let (volcano, off) = at(seed, x, z)?;
    let top = WATER_LEVEL + LAVA;
    (y < top && volcano.spot(off)?.is == Lies::Bed && off.length() < REACH).then_some(top)
}

/// What stands on the ground of a column, given how high that is: the heart, or what's left of the shell around that, or of the
/// forge. From the lowest up.
pub(crate) fn stands(seed: u32, x: i32, z: i32, top: i32) -> Vec<Block> {
    let Some((volcano, off)) = at(seed, x, z) else { return Vec::new() };
    let far = off.length();
    if off == Vec2::ZERO {
        return vec![Block::LavaHeart];
    }
    if !(SHELL[0]..SHELL[1]).contains(&far) {
        return volcano.forge(off.as_ivec2(), top - WATER_LEVEL);
    }
    // It burst on the side where the crater is open, and is worn down elsewhere.
    let whole = 0.55 - 0.45 * off.dot(volcano.open) / far;
    let left = whole + 0.5 * (hash01(volcano.salt ^ 0x5E11, x, z) - 0.5);
    let brick = |y: i32| match hash01(volcano.salt ^ 0x5E12 ^ y as u32, x, z) {
        luck if luck < 0.5 => Block::CrackedStoneBricks,
        _ => Block::StoneBricks,
    };
    (0..(left.max(0.0) * SHELL_HIGH as f32) as i32).map(brick).collect()
}

/// The top of the ground on one of them, and what's under that, given how high it is there. It's `None` where that's good
/// soil, on which there grows what grows anywhere.
pub(crate) fn ground(seed: u32, x: i32, z: i32, y: i32) -> Option<[Block; 2]> {
    let (volcano, off) = at(seed, x, z)?;
    let up = y - WATER_LEVEL;
    if up < -DEEP * 3 {
        // What it stands on is as it was.
        return None;
    }
    let uneven = |salt: u32, across: f32| fractal(volcano.salt ^ salt, off.x / across, off.y / across, 3);
    let luck = place_hash01(seed ^ 0x70CD, x, z);
    Some(match volcano.spot(off)?.is {
        // It cooled fast there, and broke.
        Lies::Bed | Lies::Flow if uneven(20, 9.0) > 0.12 && luck < 0.7 => [Block::Obsidian; 2],
        Lies::Bed | Lies::Flow | Lies::Wall => [Block::Basalt; 2],
        Lies::Cinders => [Block::Scoria; 2],
        Lies::Flank => match () {
            _ if up <= BEACH => [Block::BlackSand; 2],
            // Trees stand up to different heights on it, and least on its open side.
            _ if (up as f32) < WOODS * (1.0 + 1.2 * uneven(5, 40.0)) => return None,
            _ if uneven(21, 15.0) > 0.12 => [Block::BlackSand, Block::Basalt],
            _ => [Block::Basalt; 2],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunks::generate_new;
    use taiga_matter::chunk::{ChunkPos, SIZE, all_columns};

    #[test]
    fn there_are_a_few_in_each_world_all_in_the_south() {
        for seed in 1..3 {
            let volcanoes = all(seed);
            assert!(volcanoes.len() >= 3, "{} in {seed}", volcanoes.len());
            assert!(volcanoes.iter().all(|v| v.middle.y as f32 >= NORTHMOST), "{volcanoes:?}");
            assert!(volcanoes[0].middle.as_vec2().length() < 7500.0, "the first isn't too far away");
        }
    }

    #[test]
    fn one_is_a_mountain_that_can_be_walked_into_through_its_open_side() {
        for v in (0..40).map(|i| Volcano::new(hash(i, 0, 0))) {
            let rise = |way: Vec2, far: i32| v.spot(way * far as f32).map(|s| s.rise);
            let highest = |way: Vec2| (0..200).filter_map(|far| rise(way, far)).fold(0.0, f32::max);
            let ways = (0..48).map(|i| Vec2::from_angle(i as f32 / 48.0 * TAU));
            let top = ways.clone().map(highest).fold(0.0, f32::max);
            assert!((60.0..=HIGHEST[1]).contains(&top), "{top} {v:?}");
            assert!(ways.clone().filter(|&way| highest(way) > LAVA as f32 + 20.0).count() > 24, "{v:?}");
            let out: Vec<_> = (6..).map_while(|far| rise(v.open, far)).collect();
            assert!(out.iter().all(|&y| y < (LAVA + HEART + 4) as f32), "{out:?}");
            assert!(out[..v.radius as usize].windows(2).all(|w| (w[0] - w[1]).abs() < 3.0), "{out:?}");
            assert!(ways.clone().all(|way| rise(way, (v.radius * OUT) as i32 - 1).unwrap() < -10.0), "{v:?}");
        }
    }

    #[test]
    fn its_forge_is_half_buried_and_out_of_reach_of_the_lava() {
        for v in (0..20).map(|i| Volcano::new(hash(i, 0, 0))) {
            let (middle, door) = v.forge_at();
            let ground = v.spot(middle.as_vec2()).unwrap().rise as i32;
            let all: Vec<_> = (-3..=3).flat_map(|x| (-3..=3).map(move |z| middle + IVec2::new(x, z))).collect();
            assert!(all.iter().all(|p| p.as_vec2().length() > REACH), "{v:?}");
            let count = |block: Block| all.iter().flat_map(|&p| v.forge(p, ground)).filter(|&b| b == block).count();
            assert_eq!([Block::Cast, Block::Campfire, Block::IronIngots12].map(count), [1; 3]);
            assert!(count(Block::Basalt) > 10 && count(Block::StoneBricks) > 20);
            assert_eq!(v.forge(middle + door * 3, ground)[..2], [Block::Air; 2]);
        }
    }

    #[test]
    fn its_heart_is_open_to_the_sky_with_lava_below_it() {
        let v = &all(1)[0];
        let pos = ChunkPos { x: v.middle.x.div_euclid(SIZE), z: v.middle.y.div_euclid(SIZE) };
        let (chunk, at) = (generate_new(1, pos), v.middle - IVec2::new(pos.x, pos.z) * SIZE);
        let y = WATER_LEVEL + LAVA + HEART;
        assert_eq!([0, 1].map(|up| chunk.get(at.x, y + up, at.y)), [Block::LavaHeart, Block::Air]);
    }

    #[test]
    fn they_are_there_from_the_other_way_around_the_world_too() {
        let p = all(1)[0].middle;
        for lap in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::NEG_ONE] {
            assert!(is_by(1, p.x + lap.x * AROUND, p.y + lap.y * AROUND), "{lap}");
        }
        assert!(!is_by(1, p.x, 0) && !is_by(1, p.x, -p.y));
    }

    #[test]
    fn lava_is_only_around_the_heart() {
        let v = all(1)[0].clone();
        let lava = |by: IVec2| {
            let p = v.middle + by;
            lava(1, p.x, p.y, generate::bare_ground(1, p.x, p.y))
        };
        let there = (0..400).filter(|i| lava(IVec2::new(i % 20 * 2 - 20, i / 20 * 2 - 20)) == Some(WATER_LEVEL + LAVA));
        assert!(there.count() > 150);
        let far = (0..24).map(|i| (Vec2::from_angle(i as f32 / 24.0 * TAU) * (REACH + 1.5)).as_ivec2());
        assert!(far.into_iter().all(|by| lava(by).is_none()));
    }

    #[test]
    fn the_lake_is_lava_from_its_floor_to_its_top() {
        let v = &all(1)[0];
        let pos = ChunkPos { x: v.middle.x.div_euclid(SIZE), z: v.middle.y.div_euclid(SIZE) };
        let chunk = generate_new(1, pos);
        for (x, z) in all_columns() {
            let ground = generate::bare_ground(1, pos.x * SIZE + x, pos.z * SIZE + z);
            let top = WATER_LEVEL + LAVA;
            if ground >= top {
                continue;
            }
            assert!((ground + 1..=top).all(|y| chunk.get(x, y, z) == Block::Lava), "{x} {z} {ground}");
            assert_eq!(chunk.get(x, top + 1, z), Block::Air);
        }
    }

    #[test]
    fn far_away_they_look_as_high_as_they_are() {
        let v = all(1)[0].clone();
        for x in (-160..160).step_by(9) {
            let (x, z) = (v.middle.x + x, v.middle.y + 7);
            let (rough, real) = (generate::rough_height(1, x, z) as i32, generate::bare_ground(1, x, z));
            assert!(rough == real, "{x} {rough} {real}");
        }
    }
}
