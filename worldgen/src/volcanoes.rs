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
use taiga_matter::noise::{fractal, hash, hash01, mix, place_hash01, smoothstep};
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

/// How far it is from the middle to the shore, in blocks, of the smallest and the biggest.
const RADII: [f32; 2] = [120.0, 175.0];
/// How high the rim is over the ocean, for each block from there to the shore. Ice dragons nest higher up than any.
const HIGH: f32 = 0.56;
/// How much steeper it is by the rim than by the shore.
const STEEPER: f32 = 1.7;
/// How far the pit's edge is from the middle, in blocks.
const PITS: [f32; 2] = [21.0, 29.0];
/// How many blocks its walls take from the top to the bottom.
const WALL: f32 = 7.0;
/// How high over the ocean the lava in it stands, how deep it is, and how deep in the middle.
pub const LAVA: i32 = 14;
const LAVA_DEEP: f32 = 4.0;
/// How far the edge goes in and out at most, where the shore is at 1.
const RAGGED: f32 = 0.16;
/// How far from the middle there's nothing of one any more, in the same way. Its foot is that wide under water.
const OUT: f32 = 1.7;
/// How steep it is under water.
const FOOT: f32 = 0.45;

/// How high over the ocean its beaches go, and the woods on its good soil.
const BEACH: i32 = 3;
const WOODS: f32 = 26.0;

#[derive(Clone, Debug)]
pub struct Volcano {
    /// Its middle, along x and z.
    pub middle: IVec2,
    /// How far the shore is from there, if it were round.
    pub radius: f32,
    /// How high the rim is over the ocean.
    pub high: f32,
    /// How far the edge of the pit is from the middle.
    pub pit: f32,
    salt: u32,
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
        let high = radius * HIGH * (0.9 + 0.15 * random(1));
        Self { middle: IVec2::ZERO, radius, high, pit: mix(PITS, random(2)), salt }
    }

    /// How far a column is from the middle along x and z, the short way around the world.
    pub(crate) fn off(&self, x: i32, z: i32) -> Vec2 {
        let (x, z) = (x as f32, z as f32);
        Vec2::new(x - closest(self.middle.x as f32, x), z - closest(self.middle.y as f32, z))
    }

    pub(crate) fn is_by(&self, x: i32, z: i32) -> bool {
        self.off(x, z).length() <= self.radius * OUT
    }

    /// How high it is somewhere, over the ocean: less than 0 at its foot. It's `None` where there's nothing of it.
    fn rise(&self, off: Vec2) -> Option<f32> {
        let far = off.length();
        if far > self.radius * OUT {
            return None;
        }
        let uneven = |salt: u32, across: f32| fractal(self.salt ^ salt, off.x / across, off.y / across, 3);
        // Gullies run down it, and its shore has bays. The pit stays round, for there to be room all around it.
        let ragged = RAGGED * uneven(1, self.radius * 0.45) * smoothstep(self.pit, self.radius * 0.8, far);
        // 0 at the rim, 1 at the shore.
        let down = (far - self.pit) / (self.radius - self.pit) + ragged;
        if down >= 1.0 {
            return Some((1.0 - down) * self.radius * FOOT);
        }
        let flank = self.high * (1.0 - down.max(0.0)).powf(STEEPER);
        // The rim is higher on one side than on the other.
        let rim = flank + 7.0 * uneven(2, self.pit * 1.5) * smoothstep(0.35, 0.0, down) + 1.2 * uneven(3, 11.0);
        let floor = LAVA as f32 - LAVA_DEEP * smoothstep(self.pit - WALL, self.pit * 0.4, far);
        let wall = smoothstep(self.pit - WALL, self.pit, far + 1.5 * uneven(4, 6.0));
        Some(mix([floor, rim], wall))
    }
}

/// The volcano that a column is on or by, if any, and how far it is from its middle.
pub(crate) fn at(seed: u32, x: i32, z: i32) -> Option<(Volcano, Vec2)> {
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
    let rise = at(seed, x, z).and_then(|(volcano, off)| volcano.rise(off));
    rise.map_or(height, |rise| height.max(WATER_LEVEL as f32 + rise))
}

/// Whether a column is on one of them or right by it, so that there are no caves, boulders or the like.
pub(crate) fn is_by(seed: u32, x: i32, z: i32) -> bool {
    at(seed, x, z).is_some()
}

/// The y of the highest lava in a column, if there's any, given how high the ground is there.
pub fn lava(seed: u32, x: i32, z: i32, y: i32) -> Option<i32> {
    let (volcano, off) = at(seed, x, z)?;
    let top = WATER_LEVEL + LAVA;
    (off.length() < volcano.pit && y < top).then_some(top)
}

/// The top of the ground on one of them, and what's under that, given how high it is there. It's `None` where that's good
/// soil, on which there grows what grows anywhere.
pub(crate) fn ground(seed: u32, x: i32, z: i32, y: i32) -> Option<[Block; 2]> {
    let (volcano, off) = at(seed, x, z)?;
    let up = y - WATER_LEVEL;
    let uneven = fractal(volcano.salt ^ 5, off.x / 19.0, off.y / 19.0, 3);
    if off.length() < volcano.pit {
        // It cooled where it splashed.
        let is_glass = up <= LAVA + 2 && place_hash01(seed ^ 0x70CD, x, z) < 0.5;
        return Some(if is_glass { [Block::Obsidian; 2] } else { [Block::Basalt; 2] });
    }
    match up {
        // What it stands on is as it was.
        _ if up < -DEEP * 3 => None,
        ..=BEACH => Some([Block::BlackSand; 2]),
        // Tongues of rock come down through the woods.
        _ if (up as f32) < WOODS * (1.0 + uneven) && uneven > -0.22 => None,
        _ if uneven > 0.3 => Some([Block::BlackSand, Block::Basalt]),
        _ => Some([Block::Basalt; 2]),
    }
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
    fn one_is_a_mountain_with_a_deep_pit_that_can_be_climbed() {
        for v in (0..40).map(|i| Volcano::new(hash(i, 0, 0))) {
            let ways = || (0..24).map(|i| Vec2::from_angle(i as f32 / 24.0 * TAU));
            for way in ways() {
                let rise = |far: i32| v.rise(way * far as f32);
                let rim = (0..80).filter_map(rise).fold(0.0, f32::max);
                assert!(rim > LAVA as f32 + 25.0 && WATER_LEVEL as f32 + rim < 158.0, "{rim} {v:?}");
                let outside: Vec<_> = (v.pit as i32 + 2..).map_while(rise).collect();
                assert!(outside.windows(2).all(|w| (w[0] - w[1]).abs() < 2.5), "{v:?}");
                assert!(*outside.last().unwrap() < -15.0, "its foot goes down to the bottom");
            }
            assert!(v.rise(Vec2::ZERO).unwrap() < LAVA as f32 - 3.0);
        }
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
    fn lava_is_only_in_the_pit() {
        let v = all(1)[0].clone();
        let lava = |by: IVec2| {
            let p = v.middle + by;
            lava(1, p.x, p.y, generate::bare_ground(1, p.x, p.y))
        };
        assert_eq!(lava(IVec2::ZERO), Some(WATER_LEVEL + LAVA));
        let far = (0..24).map(|i| (Vec2::from_angle(i as f32 / 24.0 * TAU) * (v.pit + 2.0)).as_ivec2());
        assert!(far.into_iter().all(|by| lava(by).is_none()));
    }

    #[test]
    fn the_lake_is_lava_from_its_floor_to_its_top() {
        let v = &all(1)[0];
        let pos = ChunkPos { x: v.middle.x.div_euclid(SIZE), z: v.middle.y.div_euclid(SIZE) };
        let chunk = generate_new(1, pos);
        let (forges, i) = crate::forges::by(1, v.middle.x, v.middle.y).expect("each has one");
        let forge = &forges[i];
        for (x, z) in all_columns() {
            let ground = generate::bare_ground(1, pos.x * SIZE + x, pos.z * SIZE + z);
            let top = WATER_LEVEL + LAVA;
            let on_lake = v.off(pos.x * SIZE + x, pos.z * SIZE + z).as_ivec2();
            // Neither the wall of the pit nor the island.
            if ground >= top || forge.has_column(v.middle + on_lake) {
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
